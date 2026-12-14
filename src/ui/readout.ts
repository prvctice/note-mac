/* The readout: what is sounding, whatever played it (the canvas, the keys, computer keys, MIDI, playback). One or two
   notes name the last note struck; three or more name the chord. The Display in the rail carries it (the
   note-readout event, and the store's session.readout for a late listener); the fingertip tag (#note-tag) repeats it
   under the finger, and the pitch guide (#pitch-guide) shows only while a finger is on the canvas. The same seam
   carries the tempo, the key and the instrument's name (publish, key, sound).

   Also the hint: the first note marks the session played (session.played; the first-run guide's step 1 hears it). Its
   prompt on the scene (#hint) went on 2026-11-11; the page has none, and hiding it does nothing.

   Both are note bus destinations ('readout' and 'hint'); main.js subscribes them in the bus's order. Import-only. */
import type {Emit, SessionStore, Timers} from '../core/host.js';
import type {NoteDestination} from '../core/note-bus.js';

/** Fingers never land together: a chord settles this long before it is named. */
export const READOUT_SETTLE_MS = 60;
/** With nothing sounding this long, the Display lets the name go. */
export const READOUT_SILENCE_MS = 1200;

export interface ReadoutDetail { note?: string; bpm?: number; key?: string; sound?: string }

export interface ElementLike {
  textContent: string | null;
  style: {left: string; top: string};
  classList: {toggle(name: string, on?: boolean): unknown; add(name: string): void};
}
export interface ReadoutHost {
  document: {getElementById(id: string): unknown};
  /** The held pitches, in strike order (the note bus's held map). */
  held(): ReadonlyMap<number, unknown>;
  /** Fingers on the canvas right now. */
  pointers(): number;
  emit: Emit;
  store: SessionStore;
  timers?: Timers;
}
export interface Readout {
  readonly backend?: 'rust';
  dispose(): void;
  /** Announces any of the readouts as they are (note-readout, session.readout). */
  publish(detail: ReadoutDetail): void;
  /** The key's name, announced when it changed. */
  key(name: string): void;
  /** The instrument's name, announced when it changed. */
  sound(name: string): void;
  /** A note started or stopped. now: name it at once (the first note out of silence), else after the settle. */
  update(now?: boolean): void;
  /** Moves the fingertip tag (viewport px). */
  moveTag(x: number, y: number): void;
  /** The note or chord named now ('' once it has been let go). */
  readonly note: string;
  /** The 'readout' destination: the name follows every light. */
  readonly destination: NoteDestination;
}

export interface Hint {
  readonly backend?: 'rust';
  dispose(): void;
  hide(): void;
  /** The 'hint' destination: the first note hides it. */
  readonly destination: NoteDestination;
}

export interface ReadoutBackend {
  createReadout(host: ReadoutHost): Readout;
  createHint(document: {getElementById(id: string): unknown}, gone?: () => void): Hint;
}
let backend: ReadoutBackend | undefined, used = false;
export function installRustReadout(next: ReadoutBackend): void {
  if (used) throw new Error('The Rust readout is already in use.');
  backend = next;
}
function required(): ReadoutBackend {
  if (!backend) throw new Error('The Rust readout has not been initialized.');
  used = true; return backend;
}
export function createReadout(host: ReadoutHost): Readout { return required().createReadout(host); }
export function createHint(document: {getElementById(id: string): unknown}, gone?: () => void): Hint {
  return required().createHint(document, gone);
}
