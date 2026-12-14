/* The looper's home in the core: the looper (note-looper.js's NoteLooper.create) with the instrument's tracks
   (src/core/tracks.ts TRACK_COUNT, or options.tracks), its local autosave
   (NoteLooper.persist into the library's IndexedDB, restored paused on load) and its publish. main.js creates it at
   boot (the instrument's parts: src/core/instrument.ts). The Tracks band (transport-ui.js) only
   renders it: it subscribes to every publish and to save failures.

   Each publish lets the instrument follow the armed track (followArmedTrack),
   then to the subscribers in order (a subscriber added later hears the last publish at once, so nothing is missed
   while the page scripts load). A loop that could not be saved, or restored, is reported to the storage error channel
   and told to onFailure listeners in its words (SAVE_FAILED, SAVE_FULL, SAVE_TOO_LONG, RESTORE_FAILED); a listener
   added after a failed restore hears it at once, and a listener that throws never stops the others or later saves.
   Import-only. */
import type {SessionStore} from '../core/host.js';
import type {NoteStorageApi} from '../core/storage.js';
import type {LoopTiming} from '../audio/click.js';
import type {Looper, LooperOptions, LooperState, LoopStorage, NoteLooperApi} from './note-looper.js';
import {trackCount} from '../core/tracks.js';

export type {Looper, LooperState};
export interface LoopStore { changed(): void; flush(): Promise<unknown>; restore(): Promise<boolean> }
export interface LooperHostOptions {
  NoteLooper: Pick<NoteLooperApi, 'create' | 'persist'>;
  /** The click's timing for the tracks (click.loopTiming(): meter, click, countIn, cancel, lookahead, lead, interval). */
  timing: LoopTiming;
  /** Loop playback remembered on ('1', the default) or off ('0'): NoteStorage's tracksLoop. This host is its one owner
      (the desktop engine keeps its own loop): it reads it here and writes what its looper publishes (rememberLoop). */
  loopOn(): boolean;
  rememberLoop?(on: boolean): void;
  clock(): number;
  tempo(): number;
  noteOn: LooperOptions['noteOn'];
  noteOff: LooperOptions['noteOff'];
  followArmedTrack(): void;
  library: {getLoop: LoopStorage['get']; saveLoop: LoopStorage['put']; deleteLoop: LoopStorage['remove']};
  /** The storage error channel (NoteStorage.report). */
  report: NoteStorageApi['report'];
  store: SessionStore;
  /** How many tracks (default src/core/tracks.ts TRACK_COUNT). */
  tracks?: number;
}
export interface LooperHost {
  readonly looper: Looper;
  /** fn(state) on every publish; called at once with the last one. Returns the unsubscribe. */
  subscribe(fn: (state: LooperState) => void): () => void;
  /** fn(text) when a save fails. */
  onFailure(fn: (text: string) => void): () => void;
  /** The pending save, now (pagehide, hidden). */
  flush(): Promise<unknown>;
  /** The restore under way since creation. */
  readonly restored: Promise<boolean>;
}

export const SAVE_FAILED = 'Couldn\'t save the loop.', SAVE_FULL = 'Couldn\'t save the loop. Storage is full.',
  SAVE_TOO_LONG = 'This loop is too long to save.', RESTORE_FAILED = 'Couldn\'t restore the loop.';
/** The name of the error NoteLooper.persist reports for a loop too large to keep (note-looper.ts LOOP_TOO_LARGE). */
const TOO_LARGE = 'LoopTooLargeError';

export function createLooperHost(o: LooperHostOptions): LooperHost {
  const subscribers: ((state: LooperState) => void)[] = [], failures: ((text: string) => void)[] = [];
  let last: LooperState | null = null, loopStore: LoopStore | null = null, restoreFailed: string | null = null;
  // Each listener on its own: one that throws is rethrown later, never in the way of the rest.
  const tell = (fn: (text: string) => void, text: string): void => { try { fn(text); } catch (error) { setTimeout(() => { throw error; }, 0); } };
  function publish(s: LooperState): void {
    o.followArmedTrack();
    if (last && !!last.loop !== !!s.loop) o.rememberLoop?.(!!s.loop);
    last = s;
    for (const fn of [...subscribers]) fn(s);
  }
  const looper = o.NoteLooper.create({...o.timing, tracks: trackCount(o.tracks), loop: o.loopOn(), clock: o.clock, tempo: o.tempo,
    noteOn: o.noteOn, noteOff: o.noteOff, onChange: () => loopStore?.changed(), onState: publish});
  looper.clear();
  const failed = (error: unknown, operation: 'write' | 'read'): void => {
    const failure = o.report({id: 'loop', key: 'note-library/media note:current-loop', kind: 'indexeddb', operation, error});
    const text = operation === 'read' ? RESTORE_FAILED : failure.name === TOO_LARGE ? SAVE_TOO_LONG : failure.quota ? SAVE_FULL : SAVE_FAILED;
    if (operation === 'read') restoreFailed = text;
    for (const fn of [...failures]) tell(fn, text);
  };
  loopStore = o.NoteLooper.persist({looper, tempo: o.tempo, message: 'Loop restored · paused', onError: failed,
    storage: {get: o.library.getLoop, put: o.library.saveLoop, remove: o.library.deleteLoop}});
  const restored = loopStore.restore();
  return {
    looper,
    subscribe(fn) { subscribers.push(fn); if (last) fn(last); return () => { const at = subscribers.indexOf(fn); if (at >= 0) subscribers.splice(at, 1); }; },
    onFailure(fn) { failures.push(fn); if (restoreFailed) tell(fn, restoreFailed); return () => { const at = failures.indexOf(fn); if (at >= 0) failures.splice(at, 1); }; },
    flush: () => loopStore!.flush(),
    restored,
  };
}
