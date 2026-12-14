/* Playing an on-screen key from the keyboard (a11y): Enter or Space on a focused key plays its pitch (the normalizer's
   'a11y' rule: the key's fingering transposed and, In key, snapped; velocity 0.7) until the key is released, loses
   focus or the window does. release-ui.js owns the keys' roles, labels and arrow-key focus, and calls this. Talks only
   to the note bus. Import-only (release-ui.js imports it). */
import type {NoteBus} from '../core/note-bus.js';

export interface KeyActivationHost {
  /** False while the instrument cannot play yet (the instrument's inputReady). */
  ready(): boolean;
  ensureAudio(): void;
}
export interface KeyActivation {
  /** Plays the key (a data-midi element) unless it is already down or the instrument is not ready. */
  press(key: HTMLElement): void;
  /** Releases the key if it is down. */
  release(key: Element): void;
  releaseAll(): void;
  readonly held: ReadonlyMap<Element, number>;
  readonly backend?: 'rust';
  /** Terminal cleanup; ordinary key/focus releases keep the controller alive. */
  dispose?(): void;
}

export interface KeyActivationBackend {
  readonly backend: 'rust';
  create(bus: NoteBus, host: KeyActivationHost): KeyActivation;
}
let backend: KeyActivationBackend | undefined, used = false;
export function installRustKeyActivation(next: KeyActivationBackend): void {
  if (used) throw new Error('The Rust key activation controller is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust key activation controller is required.');
  backend = next;
}
function required(): KeyActivationBackend {
  if (!backend) throw new Error('The Rust key activation controller has not been initialized.');
  used = true; return backend;
}
export function keyActivationBackend(): 'rust' { return required().backend; }
export function createKeyActivation(bus: NoteBus, host: KeyActivationHost): KeyActivation {
  return required().create(bus, host);
}
