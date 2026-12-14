/* The computer keyboard's shared Rust input model. The browser owns listeners,
   event objects and focus inspection; Rust owns bindings and captured pitches. */
import type {NoteBus} from '../core/note-bus.js';
export interface ComputerKeysHost {
  ensureAudio(): void;
  escape(): void;
  octave(delta: -1 | 1): void;
  /** False while the keys play something else (the drums: src/input/keys-target.ts): no note starts, as in a text field;
      a note held from before still ends on its key's release. Absent: always true. */
  plays?(): boolean;
}
export type ComputerKeysTarget = Pick<Window, 'addEventListener'> & Partial<Pick<Window, 'removeEventListener'>>;
export interface ComputerKeysInput {
  readonly backend?: 'rust';
  reset(): void;
  /** Detach this input and release its captured pitches. Idempotent. */
  dispose(): void;
  readonly held: ReadonlyMap<string, number>;
}
export interface ComputerKeysBackend {
  readonly keymap: ReadonlyMap<string, number>;
  attach(target: ComputerKeysTarget, bus: NoteBus, host: ComputerKeysHost): ComputerKeysInput;
}
let backend: ComputerKeysBackend | undefined, used = false, ready = false;
const entries = new Map<string, number>(), methods = new Map<PropertyKey, unknown>();
function requireCatalog(): void {
  if (!ready) throw new Error('The Rust computer-key bindings have not been initialized.');
  used = true;
}
/** Stable, readable metadata; authored bindings come only from Rust. */
export const KEYMAP: ReadonlyMap<string, number> = new Proxy(entries, {
  get(target, key) {
    requireCatalog();
    if (key === 'set' || key === 'delete' || key === 'clear') throw new TypeError('Computer-key bindings are read-only.');
    if (key === 'forEach') {
      if (!methods.has(key)) methods.set(key, (callback: (value: number, key: string, map: ReadonlyMap<string, number>) => void, receiver?: unknown) =>
        target.forEach((value, key) => callback.call(receiver, value, key, KEYMAP)));
      return methods.get(key);
    }
    const value = Reflect.get(target, key, target);
    if (typeof value !== 'function') return value;
    if (!methods.has(key)) methods.set(key, value.bind(target));
    return methods.get(key);
  },
});
export function installRustComputerKeys(next: ComputerKeysBackend): void {
  if (used) throw new Error('The Rust computer-key model is already in use.');
  entries.clear(); for (const [key, offset] of next.keymap) entries.set(key, offset);
  backend = next; ready = true;
}
export function attachComputerKeys(target: ComputerKeysTarget, bus: NoteBus, host: ComputerKeysHost): ComputerKeysInput {
  if (!backend) throw new Error('The Rust computer-key model has not been initialized.');
  used = true; return backend.attach(target, bus, host);
}
