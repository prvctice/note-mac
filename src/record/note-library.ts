/* Local library. A save is confirmed only after its IndexedDB transaction commits.

   An ES module exporting one object (its renameTake calls this.updateTake, so its methods are not exported one by one).
   It reads takes through note-take.js and scene names through scene-catalog.js's window.NoteScenes (a classic <head>
   script, src/globals.d.ts), when called. */
import type {Take, TakeRecord, LoadedTake} from './note-take.js';
import {NoteTake} from './note-take.js';
import type {Pcm} from './note-wav.js';

/** The scene catalog (scene-catalog.js's window.NoteScenes), as the library reads it. */
interface SceneRecord { name?: string; poster?: string }
/** A take's payload in the media store. */
export interface TakeMedia { id: string; media?: Blob; pcm?: Pcm | null }
export interface StorageStatus { usage: number | undefined; quota: number | undefined; persistent: boolean }
type StoreName = 'setups' | 'takes' | 'media';
let connection: Promise<IDBDatabase> | null | undefined;
function open(): Promise<IDBDatabase> {
  if (connection) return connection;
  connection = new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('note-library', 1);
    request.onupgradeneeded = () => {
      for (const name of ['setups', 'takes', 'media'] as const) request.result.createObjectStore(name, {keyPath:'id'});
    };
    request.onsuccess = () => {
      const db = request.result;
      db.onversionchange = () => { db.close(); connection = null; };
      resolve(db);
    };
    request.onerror = () => { connection = null; reject(request.error); };
    request.onblocked = () => { connection = null; reject(new Error('Close other NOTE tabs and try again.')); };
  });
  return connection;
}
// run(tx) returns the request (or {result}) whose result the transaction resolves with once it commits.
async function transaction(stores: StoreName[], mode: IDBTransactionMode, run: (tx: IDBTransaction) => {readonly result?: unknown} | void): Promise<unknown> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(stores, mode);
    let result: {readonly result?: unknown} | void;
    tx.oncomplete = () => resolve(result?.result);
    tx.onabort = tx.onerror = () => reject(tx.error || new Error('Local save failed.'));
    try { result = run(tx); } catch (error) { tx.abort(); reject(error); }
  });
}
const list = (store: StoreName) => transaction([store], 'readonly', tx => tx.objectStore(store).getAll());
const put = (store: StoreName, value: unknown) => transaction([store], 'readwrite', tx => tx.objectStore(store).put(value));
const remove = (store: StoreName, id: string) => transaction([store], 'readwrite', tx => tx.objectStore(store).delete(id));
const LOOP_ID = 'note:current-loop';
// Legacy fallback for the 8 scenes this map originally knew. Once scene-catalog.js
// loads (wave 2), window.NoteScenes is the source of truth for all 11 scenes,
// including Signal, Night Passage and Constellation, and understands
// legacy/alias world values a saved setup might carry.
const scenes: Record<string, string> = {pool:'Pool',cloud:'Galaxy',ink:'Ink',prism:'Prism',overflow:'Dance Floor',garden:'Living Garden',aquarium:'Aquarium'};
function catalogScene(world: string) {
  // Absent where a test runs the library without the catalog.
  const NoteScenes = window.NoteScenes as NoteScenesApi | undefined;
  if (!NoteScenes) return null;
  return NoteScenes.byId(world) || NoteScenes.resolve(world);
}
const NoteLibrary = {
  id: () => crypto.randomUUID(),
  sceneName: (world: string) => catalogScene(world)?.name || scenes[world] || 'NOTE',
  thumbnail: (world: string) => catalogScene(world)?.poster || 'assets/scenes/'+(scenes[world] ? world : 'pool')+(world === 'garden' ? '.png' : '.jpg'),
  listSetups: () => list('setups'),
  saveSetup: (setup: unknown) => put('setups', setup),
  deleteSetup: (id: string) => remove('setups', id),
  // Rows come back as schema 2 takes (note-take.js). Older or polluted rows are rewritten as their record, which
  // also drops any File a schema 1 save stored beside the media.
  listTakes: () => transaction(['takes'], 'readwrite', tx => {
    const store = tx.objectStore('takes'), request = store.getAll(), result: {result?: LoadedTake[]} = {};
    request.onsuccess = () => {
      result.result = request.result.map((row: Take) => { const take = NoteTake.fromRecord(row); if (NoteTake.stale(row)) store.put(take); return take; });
    };
    return result;
  }) as Promise<LoadedTake[]>,
  // Resolves with the record written, once the media and its record have committed together.
  async saveTake(take: Take): Promise<TakeRecord> {
    const record = NoteTake.toRecord(take);
    await transaction(['takes','media'], 'readwrite', tx => {
      tx.objectStore('takes').put(record);
      tx.objectStore('media').put({id:take.id, media:take.media, pcm:take.pcm});
    });
    return record;
  },
  // Change stored fields of a take (name, downloaded); the merged row is rewritten as its record.
  async updateTake(id: string, changes: Partial<Take>): Promise<void> {
    await transaction(['takes'], 'readwrite', tx => {
      const store=tx.objectStore('takes'), request=store.get(id);
      request.onsuccess=()=>{if(request.result)store.put(NoteTake.toRecord({...NoteTake.fromRecord(request.result),...changes}));};
    });
  },
  renameTake(id: string, name: string): Promise<void> { return this.updateTake(id, {name}); },
  getTake: (id: string) => transaction(['media'], 'readonly', tx => tx.objectStore('media').get(id)) as Promise<TakeMedia | undefined>,
  deleteTake: (id: string) => transaction(['takes','media'], 'readwrite', tx => {
    tx.objectStore('takes').delete(id);tx.objectStore('media').delete(id);
  }),
  // Several takes and their media in one transaction: if any delete fails, none of them is gone.
  deleteTakes: (ids: Iterable<string>) => transaction(['takes','media'], 'readwrite', tx => {
    const takes = tx.objectStore('takes'), media = tx.objectStore('media');
    for (const id of ids) if (id !== LOOP_ID) { takes.delete(id); media.delete(id); }
  }),
  // The current phrase loop lives in the media store under a reserved id (takes use UUIDs), so v1 stays.
  getLoop: () => transaction(['media'], 'readonly', tx => tx.objectStore('media').get(LOOP_ID)).then(row => (row as {loop?: unknown} | undefined)?.loop || null),
  saveLoop: (loop: unknown) => put('media', {id:LOOP_ID, loop}),
  deleteLoop: () => remove('media', LOOP_ID),
  async storageStatus(): Promise<StorageStatus> {
    const estimate = await navigator.storage?.estimate?.();
    const persistent = await navigator.storage?.persisted?.();
    return {usage:estimate?.usage,quota:estimate?.quota,persistent:!!persistent};
  },
  protect: () => navigator.storage?.persist?.() || Promise.resolve(false)
};
export type NoteLibraryApi = typeof NoteLibrary;

export {LOOP_ID, NoteLibrary};

