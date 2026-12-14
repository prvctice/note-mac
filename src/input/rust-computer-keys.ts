/* Event/DOM effects for the shared key state. No pitch calculation or binding
   policy lives here. Each instance owns its native state and listener lifetime. */
import type {NoteBus, NoteOn} from '../core/note-bus.js';
import type {ComputerKeysBackend, ComputerKeysHost, ComputerKeysInput, ComputerKeysTarget} from './computer-keys.js';
export interface RustComputerKeysCore {
  note_computer_keys_version(): number;
  note_computer_keys_binding(index: number, field: number): number;
  note_computer_keys_new(): number;
  note_computer_keys_reset(id: number): void;
  note_computer_keys_held(id: number, index: number, field: number): number;
  note_computer_keys_free(id: number): void;
  note_computer_keys_live(kind: number): number;
  note_computer_keys_operation(owner: number, up: number): number;
  note_computer_keys_key(id: number, unit: number): void;
  note_computer_keys_advance(id: number, kind: number, a: number, b: number): number;
  note_computer_keys_value(id: number, field: number): number;
  note_computer_keys_operation_free(id: number): void;
}
const FUNCTIONS = ['note_computer_keys_version', 'note_computer_keys_binding', 'note_computer_keys_new',
  'note_computer_keys_reset', 'note_computer_keys_held', 'note_computer_keys_free', 'note_computer_keys_live',
  'note_computer_keys_operation', 'note_computer_keys_key', 'note_computer_keys_advance', 'note_computer_keys_value', 'note_computer_keys_operation_free'] as const;
export function readRustComputerKeysCore(exports: WebAssembly.Exports): RustComputerKeysCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust computer keys is missing ' + name);
  const core = exports as unknown as RustComputerKeysCore;
  if (core.note_computer_keys_version() !== 1) throw new Error('Rust computer keys has an unsupported ABI; rebuild the website.');
  return core;
}
export function createRustComputerKeysBackend(exports: WebAssembly.Exports): ComputerKeysBackend {
  const core = readRustComputerKeysCore(exports), bindings: string[] = [], keymap = new Map<string, number>();
  for (let index = 0; ; index++) {
    const key = core.note_computer_keys_binding(index, 0);
    if (key < 0) break;
    const text = String.fromCharCode(key); bindings.push(text); keymap.set(text, core.note_computer_keys_binding(index, 1));
  }
  function attach(target: ComputerKeysTarget, bus: NoteBus, host: ComputerKeysHost): ComputerKeysInput {
    const owner = core.note_computer_keys_new();
    if (!owner) throw new Error('Rust computer keys could not allocate its state.');
    const held = new Map<string, number>();
    let disposed = false, downAdded = false, upAdded = false;
    function run(up: boolean, event: KeyboardEvent): void {
      if (disposed) return;
      const id = core.note_computer_keys_operation(owner, Number(up));
      if (!id) throw new Error('Rust computer keys could not allocate an event.');
      const notes: NoteOn[] = [];
      const value = (field = 0): number => core.note_computer_keys_value(id, field);
      function key(text: unknown): void {
        // Event keys are strings. A non-string cannot equal Escape or a string
        // Map key; preserve that without introducing an extra coercion callback.
        if (typeof text === 'string') for (let i = 0; i < text.length; i++) core.note_computer_keys_key(id, text.charCodeAt(i));
      }
      let reply = 0, a = 0, b = 0;
      try {
        while (!disposed) {
          const effect = core.note_computer_keys_advance(id, reply, a, b);
          reply = 0; a = b = 0;
          switch (effect) {
            case 1: {
              let flag: unknown;
              switch (value()) { case 0: flag = event.repeat; break; case 1: flag = event.metaKey; break; case 2: flag = event.ctrlKey; break; case 3: flag = event.altKey; break; }
              reply = 1; a = Number(!!flag); break;
            }
            case 2: key(event.key); reply = 2; break;
            // A text field, or the keys playing something else (the drums: host.plays, keys-target.ts): no note starts.
            // A key held from before still ends on its release (keyup is not gated). Focus never decides what they play.
            case 3: {const el = event.target as Element | null, plays = host.plays; reply = 1; a = Number(!!(el && el.closest && el.closest('input,select,textarea,[contenteditable="true"]')) || (!!plays && !plays.call(host))); break;}
            case 4: key(event.key.toLowerCase()); reply = 2; break;
            case 5: {const call = host.escape; if (!disposed) call.call(host); break;}
            case 6: {const call = host.octave; if (!disposed) call.call(host, value() as -1 | 1); break;}
            case 7: {const call = host.ensureAudio; if (!disposed) call.call(host); break;}
            case 8: {const call = bus.normalize; if (disposed) break; const note = call.call(bus, {source: 'computer', offset: value()}); reply = 3; a = notes.push(note); break;}
            case 9: {const midi = notes[value() - 1].midi; reply = 4; a = midi; b = Number(midi !== undefined); break;}
            case 10: held.set(bindings[value()], value(1) ? value(2) : undefined as unknown as number); break;
            case 11: {const call = bus.on; if (!disposed) call.call(bus, notes[value() - 1]); break;}
            case 12: held.delete(bindings[value()]); break;
            case 13: {
              // This release was committed before the callback lookup. Finish
              // it even if that lookup disposes the input; ownership has already
              // left held, so disposal cannot release this pitch a second time.
              const midi = value(), call = bus.off; call.call(bus, {source: 'computer', midi}); break;
            }
            case 100: case 101: return;
            default: throw new Error('Rust computer keys could not complete the event.');
          }
        }
      } finally { core.note_computer_keys_operation_free(id); }
    }
    const down = (event: KeyboardEvent): void => run(false, event), up = (event: KeyboardEvent): void => run(true, event);
    function dispose(): void {
      if (disposed) return;
      disposed = true;
      const pitches: number[] = [];
      for (let index = 0, count = core.note_computer_keys_held(owner, 0, 0); index < count; index++) {
        if (core.note_computer_keys_held(owner, index, 2)) pitches.push(core.note_computer_keys_held(owner, index, 3));
      }
      core.note_computer_keys_free(owner); held.clear();
      let first: unknown, failed = false;
      const attempt = (fn: () => void): void => { try { fn(); } catch (error) { if (!failed) { first = error; failed = true; } } };
      if (downAdded) attempt(() => target.removeEventListener?.('keydown', down));
      if (upAdded) attempt(() => target.removeEventListener?.('keyup', up));
      for (const midi of pitches) attempt(() => bus.off({source: 'computer', midi}));
      if (failed) throw first;
    }
    try {
      // Mark before registration: a custom target can attach then throw.
      downAdded = true; target.addEventListener('keydown', down);
      upAdded = true; target.addEventListener('keyup', up);
    } catch (error) { try { dispose(); } catch { /* preserve the registration error */ } throw error; }
    return {backend: 'rust', held, reset() {
      if (disposed) throw new Error('Rust computer keys has been disposed.');
      core.note_computer_keys_reset(owner); held.clear();
    }, dispose};
  }
  return {keymap, attach};
}
