/* NOTE's custom DOM events in one typed list: each name with its detail. Window events go out through windowEvent()
   (or the one emitter built on it, src/core/host.ts's windowEmitter, which main.ts hands the modules it makes);
   startup.js, a classic script, dispatches its two by name. Listeners read the detail through these types.

   Window events: dispatched on window, listened to on window. */
export interface NoteWindowEvents {
  /** Any of the instrument's readouts changed (src/ui/readout.ts); the Display listens. */
  'note-readout': {note?: string; bpm?: number; key?: string; sound?: string};
  /** One mixer strip's values changed (src/audio/mixer.ts); the Mixer listens. */
  'note-mixer': {channel: string; values: unknown};
  /** Recording started, is starting or stopping, or stopped (src/record/recorder.ts). */
  'note-recording': {state?: 'idle' | 'starting' | 'recording' | 'stopping'; active: boolean; starting: boolean; stopping: boolean};
  /** A MIDI program change or control change arrived (main.js); the scene shell steps scenes on program change. */
  'note-midi-control': {type: 'program' | 'cc'; number: number; value: number; channel: number};
  /** Scenes that could not load, or a stale release (scene-notice.js); the scene shell shows the line. */
  'note-scene-notice': {scenes: string[]; text: string; stale: boolean; error: string};
  /** The scene shell showed a scene and look. */
  'note-scene-shown': {id: string; name: string; look: string; accent: string};
  /** Takes or setups changed in the local library (main.js, plain Event). */
  'note-library-change': null;
  /** Startup recovery took over (startup.js, plain Event); playing stops. */
  'note-interrupted': null;
  /** The recovery screen is up (startup.js; waiting: it only offers to keep waiting): the loading cover is gone
      (note-intro.js), and unless waiting, main.js takes input out of play. */
  'note-recovery': {waiting: boolean};
  /** A write to the browser's storage failed (storage.ts: localStorage, sessionStorage, or an IndexedDB save reported
      to it, such as the loop's). quota: the browser said storage is full. */
  'note-storage-error': StorageErrorDetail;
  /** A panel asks the one transport (transport-ui.ts) to play or stop, or record, as Space or ⌘R would
      (src/ui/transport-ask.ts; a floating panel window asks through the shared store instead). */
  'note-transport-ask': {name: 'playStop' | 'record'};
}

/** What a failed storage operation reports (storage.ts). */
export interface StorageErrorDetail {
  /** The registry id (storage.ts STORAGE_KEYS or STORAGE_RECORDS), e.g. 'settings', 'loop'. */
  id: string;
  /** The key or store as the browser knows it, e.g. 'note.settings', 'note-library/media note:current-loop'. */
  key: string;
  kind: 'local' | 'session' | 'indexeddb';
  operation: 'read' | 'write' | 'remove';
  quota: boolean;
  name: string;
  message: string;
}

/** Element events: dispatched on, and listened to on, one element. */
export interface NoteElementEvents {
  /** The Display's zones moved (note-display.js, on the Display host); the transport doors follow. */
  'note-display-zones': unknown;
  /** Direct entry asked for the tempo editor (src/ui/sound-controls.ts, on the bpm readout; plain Event). */
  'note-edit-tempo': null;
}

export type NoteWindowEventName = keyof NoteWindowEvents;
export type NoteElementEventName = keyof NoteElementEvents;

export const WINDOW_EVENTS = [
  'note-readout', 'note-mixer', 'note-recording', 'note-midi-control',
  'note-scene-notice', 'note-scene-shown', 'note-library-change', 'note-interrupted', 'note-recovery', 'note-storage-error',
  'note-transport-ask',
] as const satisfies readonly NoteWindowEventName[];

export const ELEMENT_EVENTS = ['note-display-zones', 'note-edit-tempo'] as const satisfies readonly NoteElementEventName[];

/** The CustomEvent for a window event with its typed detail. */
export function windowEvent<K extends NoteWindowEventName>(name: K, detail: NoteWindowEvents[K]): CustomEvent<NoteWindowEvents[K]> {
  return new CustomEvent(name, {detail});
}
