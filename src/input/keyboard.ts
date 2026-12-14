/* Browser composition for the shared Rust pointer-keyboard controller. DOM
   key lookup stays available before initialization; playing policy fails closed. */
import type {NoteBus} from '../core/note-bus.js';
export interface KeyboardHost { ensureAudio(): void }
export interface KeyboardInput {
  reset(): void;
  readonly held: ReadonlyMap<number, number>;
  readonly backend?: 'rust';
  /** Terminal listener/note/capture cleanup. Reset remains forget-only. */
  dispose?(): void;
}
export interface KeyAtPoint { key: number; el: Element }
export {keyAt} from './rust-keyboard-input.js';
export interface KeyboardBackend {
  readonly backend: 'rust';
  attach(surface: HTMLElement, bus: NoteBus, host: KeyboardHost): KeyboardInput;
}
let backend: KeyboardBackend | undefined, used = false;
export function installRustKeyboardInput(next: KeyboardBackend): void {
  if (used) throw new Error('The Rust keyboard input model is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust keyboard input model is required.');
  backend = next;
}
function required(): KeyboardBackend {
  if (!backend) throw new Error('The Rust keyboard input model has not been initialized.');
  used = true; return backend;
}
export function keyboardInputBackend(): 'rust' { return required().backend; }
export function attachKeyboard(surface: HTMLElement, bus: NoteBus, host: KeyboardHost): KeyboardInput {
  return required().attach(surface, bus, host);
}
