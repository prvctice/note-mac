/* Small shared types for the modules main.js creates and wires (audio, recording, the keyboard and readout UI): how
   they announce window events, their timers, and the part of the store they publish to. Types only, plus the one
   emitter main.js hands them. Import-only. */
import type {NoteWindowEventName, NoteWindowEvents} from './events.js';
import type {AppStore} from './store.js';

/** Dispatches a window event (events.ts): a CustomEvent with its detail, or a plain Event when the detail is null. */
export type Emit = <K extends NoteWindowEventName>(name: K, detail: NoteWindowEvents[K]) => void;

/** The store as these modules use it: they publish session facts and read the current session. */
export type SessionStore = Pick<AppStore, 'get' | 'setSession'>;

export interface Timers {
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(id: unknown): void;
}
export const defaultTimers: Timers = {
  setTimeout: (fn, ms) => setTimeout(fn, ms),
  clearTimeout: id => clearTimeout(id as ReturnType<typeof setTimeout>),
};

/** The window emitter: events.ts's names on `target` (the page's window). */
export function windowEmitter(target: {dispatchEvent(event: Event): boolean}): Emit {
  return (name, detail) => { target.dispatchEvent(detail === null ? new Event(name) : new CustomEvent(name, {detail})); };
}
