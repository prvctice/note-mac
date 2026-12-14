/* The app's state in one place: `settings` (persisted through storage.ts) and `session` (this page only), with
   get / set / subscribe. No framework.

   Settings. The store holds the live settings object main.js plays with (main.js keeps reading and writing
   `settings.x` directly; the object is the same reference). A change is committed by main.js's saveSettings(),
   which is NoteStore.commitSettings(): subscribers hear of it, and the settings are written (coalesced, see
   storage.ts). set({settings: patch}) assigns the patch onto that object and commits. adoptSettings(object) makes a
   freshly loaded object the live one (startup, opening a setup).

   Session. Facts main.js and the UI share today through the DOM and globals (the scene on screen, the readout,
   recording, the metronome, mute, the open panel, MIDI, the look; the transport is the looper's own publish). Each write replaces the session
   object, so `get().session` can be compared by reference. Nothing here is persisted.

   Notifications are batched: every set/commit in one task is delivered together in a microtask, synchronously, in
   subscription order. A subscriber hears the changes made after it subscribed (a selector compares with the value it
   saw when it subscribed; a keys subscriber is told only of paths changed since), so when it subscribes within a
   batch makes no difference: the page's modules evaluate in one task (src/app.ts) where their tags each had a
   microtask checkpoint of their own. subscribe(keys, fn) runs fn(state, changed) when any listed path changed ('session',
   'session.scene', 'settings', 'settings.bpm'); subscribe(selector, fn) runs fn(value, previous) when the selected
   value changed (Object.is, or options.equals). Selecting a nested settings object that main.js mutates in place
   (worlds, mixer) needs a keys subscription or an equals that compares contents. A subscriber that throws does not
   stop the others; its error is rethrown on its own.

   A core file: every module that reads or writes the state imports it; never loaded by a script tag. */
import {NoteStorage} from './storage.js';
import type {Settings} from './settings.js';

export type RecordingState = 'idle' | 'starting' | 'recording' | 'stopping';
export interface SessionState {
  /** The scene on screen (main.js applyGround: its world id, 'cloud' for Galaxy). */
  scene: string | null;
  /** The look shown with it, by name ('' when the scene has none; scene-shell.js). */
  look: string | null;
  /** What the Display reads out (src/ui/readout.ts, also the note-readout event). */
  readout: {note: string; bpm: number | null; key: string; sound: string};
  /** Sound off (src/audio/live-audio.ts setMuted; ?mute=1 starts muted). */
  muted: boolean;
  /** The click is enabled (src/audio/click.ts sync). Whether it sounds right now is the instrument's metronomeState. */
  metronomeOn: boolean;
  /** A take (src/record/recorder.ts, also the note-recording event). */
  recording: {state: RecordingState; mode: 'video' | 'audio' | null};
  /** The MIDI input: the status line and the chosen keyboard's name (main.js). */
  midi: {status: string; device: string | null};
  /** The panel in front (src/ui/layer.ts): 'sound', 'play', 'library', 'devices' or 'mixer' (the panel's group),
      'record' (the record menu), 'about', or null. */
  panel: string | null;
  /** The instrument takes input (main.js: the opening scene has presented and no recovery screen is up; also
      the instrument's inputReady). */
  inputReady: boolean;
  /** The opening scene (Pool) has not presented its first frame: the loading cover holds (main.js; note-intro.js). */
  loading: boolean;
  /** A note has been played on this page (src/ui/readout.ts; the first-run guide's step 1 hears it). */
  played: boolean;
  /** The take's status line (src/record/recorder.ts, #record-status); the Library shows a copy. */
  recordStatus: string;
}

export interface AppState { readonly settings: Settings; readonly session: Readonly<SessionState> }
export type StatePath = 'settings' | 'session' | `settings.${string}` | `session.${keyof SessionState & string}`;
export interface StatePatch { settings?: Partial<Settings>; session?: Partial<SessionState> }

export interface SubscribeOptions<T> { equals?: (a: T, b: T) => boolean }
export interface AppStore {
  readonly backend?: 'rust';
  get(): AppState;
  set(patch: StatePatch): void;
  /** set({session: patch}). */
  setSession(patch: Partial<SessionState>): void;
  /** Make `settings` the live settings object (no write: the next commit writes it). Returns it. */
  adoptSettings<T extends Settings>(settings: T): T;
  /** The live settings changed (main.js saveSettings): notify, and write them (coalesced unless now). */
  commitSettings(options?: {now?: boolean}): void;
  subscribe(paths: readonly StatePath[], fn: (state: AppState, changed: readonly string[]) => void): () => void;
  subscribe<T>(selector: (state: AppState) => T, fn: (value: T, previous: T) => void, options?: SubscribeOptions<T>): () => void;
  /** Deliver pending notifications now (they otherwise go out in a microtask). */
  notify(): void;
}

export interface StoreOptions {
  settings?: Settings;
  session?: Partial<SessionState>;
  /** Persist the live settings (the app: NoteStorage.write('settings', …)). */
  persist?: ((settings: Settings, now: boolean) => void) | null;
  /** How a batch is scheduled (default queueMicrotask). */
  schedule?: (fn: () => void) => void;
  /** Where a subscriber's error is rethrown (default: a fresh task, like an event listener's). */
  rethrow?: (error: unknown) => void;
}

export {createStore, initialSession} from './store-backend.js';
import {createStore} from './store-backend.js';

/** The app's store; its settings are written through NoteStorage. */
export const NoteStore: AppStore = createStore({
  persist: (settings, now) => { NoteStorage.write('settings', settings, {now}); },
});
