/* Kits, saved effects chains, characters and saved sounds as files of their own. The
   work is native (src-tauri/src/library_files.rs; the formats in rust/note-file); this module asks for it and says how
   it went, as src/desktop/instrument-files.ts does for instruments.

   - Drum kits (.notekit, the kit with its samples): the kit's own Menu in the Drums panel (a right-click on one of
     your kits): Export kit…; the kit Menu's Import kit… and File → Import kit…. A kit you have already (the same
     sound) is the answer; otherwise it arrives as a new kit of yours (its name made unique).
   - Saved effects chains (.notechain, plain JSON): each of your chains in the Mixer's chain chooser has a Menu
     (a right-click on its row): Rename…, Export as file…, Delete… (asks first; to the Trash). Import chain… in the
     chooser and File → Import chain…. Shipped chains have none. A strip that loaded a chain keeps its effects.
   - Characters (.notecharacter, plain JSON): in the pro view's sound page only (a right-click on a character).
   - Save sound as instrument… (a track's ⋯ Menu): the track's instrument as it sounds there, as a new instrument of
     yours (Sound panel → Custom). The track is not changed; the Mixer's effects stay with the track (chains).
   - Files from Finder (instrument, kit and chain files: a double-click, a drop on the Dock icon or the window) wait
     natively and are added one at a time (snapshot.songs.instrumentsWaiting; connectInstrumentFiles takes them).
   News is a toast, a refusal an alert (src/ui/notify.ts). */
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {alert, toast} from '../ui/notify.js';
import type {InstrumentFileSaved, LibraryFileImported} from '../platform/protocol.generated.js';

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const tauri = (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__;
/** Whether files can be saved and imported here (the desktop app). */
export const libraryFilesHere = (): boolean => !!tauri;
const invoke = <T>(command: string, args: Record<string, unknown> = {}): Promise<T> => {
  if (!tauri) return Promise.reject(Error('Files are a desktop feature.'));
  return tauri.core.invoke<T>(command, {version: DESKTOP_BRIDGE_VERSION, ...args});
};
const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');
const quoted = (name: string) => '“' + name + '”';
const WHERE: Record<LibraryFileImported['kind'], string> = {instrument: 'your instruments', kit: 'your kits', chain: 'your chains', character: 'your characters'};

/** What an import says. */
export function addedLine(done: LibraryFileImported): string {
  return done.existing ? quoted(done.name) + ' is in ' + WHERE[done.kind] + ' already.' : 'Added ' + quoted(done.name) + ' to ' + WHERE[done.kind] + '.';
}
/** What an export says: where the file went. */
export function savedLine(saved: InstrumentFileSaved, name: string): string {
  const file = saved.path.split(/[\\/]/).filter(Boolean).pop() || '';
  return 'Saved ' + quoted(name) + ' as ' + (saved.folder && file ? saved.folder + '/' + file : file) + '.';
}

let busy = false;
/** A second import or export while one runs (its chooser may still be open) is not started, and says so. */
export const sayBusy = (): void => toast('NOTE is still busy with another file. Try again when it is done.', {key: 'files-busy'});
async function once<T>(work: () => Promise<T>): Promise<T | null> {
  if (busy) { sayBusy(); return null; }
  busy = true;
  try { return await work(); } catch (error) { void alert(message(error)); return null; } finally { busy = false; }
}
async function exporting(command: string, id: string, name: string): Promise<void> {
  await once(async () => { const saved = await invoke<InstrumentFileSaved | null>(command, {id}); if (saved) toast(savedLine(saved, name)); });
}
async function importing(command: string, args: Record<string, unknown> = {}): Promise<LibraryFileImported | null> {
  return once(async () => { const done = await invoke<LibraryFileImported | null>(command, args); if (done) toast(addedLine(done)); return done; });
}

/** The kit's Menu: Export kit… */
export const exportKit = (id: string, name: string): Promise<void> => exporting('desktop_kit_file_export', id, name);
/** File → Import kit…, the kit Menu's Import kit… */
export const importKit = (): Promise<LibraryFileImported | null> => importing('desktop_kit_file_import');
/** A chain's Menu: Export as file… */
export const exportChain = (id: string, name: string): Promise<void> => exporting('desktop_chain_file_export', id, name);
/** File → Import chain…, the chain chooser's Import chain… */
export const importChain = (): Promise<LibraryFileImported | null> => importing('desktop_chain_file_import');
/** A chain's Menu: Rename… (the page has the name). */
export async function renameChain(id: string, name: string): Promise<boolean> {
  return !!(await once(() => invoke<LibraryFileImported>('desktop_chain_rename', {id, name})));
}
/** A chain's Menu: Delete…, once asked. Answers whether it went. */
export async function deleteChain(id: string, name: string): Promise<boolean> {
  const done = await once(() => invoke<LibraryFileImported>('desktop_chain_delete', {id}));
  if (done) toast(quoted(name) + ' was moved to the Trash. Songs that use it keep their effects.');
  return !!done;
}
/** The pro view's character Menu: Export as file… */
export const exportCharacter = (id: string, name: string): Promise<void> => exporting('desktop_character_file_export', id, name);
/** The pro view's Import character… */
export const importCharacter = (): Promise<LibraryFileImported | null> => importing('desktop_character_file_import');
/** A track's ⋯ → Save sound as instrument… (`track` 0-based), named `name`. Answers the instrument made. */
export async function saveTrackSound(track: number, name: string): Promise<LibraryFileImported | null> {
  return once(async () => {
    const done = await invoke<LibraryFileImported>('desktop_track_save_instrument', {track, name});
    toast('Saved ' + quoted(done.name) + ' to your instruments.');
    return done;
  });
}
/** The next file from Finder (an instrument, kit or chain file). */
export const importWaiting = (): Promise<LibraryFileImported | null> => importing('desktop_library_file_import', {source: 'waiting'});
/** Whether an import or export runs now (a file from Finder waits for it). */
export const libraryFilesBusy = (): boolean => busy;
