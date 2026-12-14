/* Browser references/effects for focused-key activation. Rust owns held state;
   the existing normalizer and note bus own musical meaning and audio voices. */
import type {KeyActivation, KeyActivationBackend, KeyActivationHost} from './key-activation.js';
import type {NoteBus, NoteOn} from '../core/note-bus.js';
export interface RustKeyActivationCore {
  note_key_activation_version(): number;
  note_key_activation_new(): number;
  note_key_activation_free(owner: number): void;
  note_key_activation_live(kind: number): number;
  note_key_activation_operation(owner: number, command: number, key: number): number;
  note_key_activation_advance(operation: number, kind: number, a: number, b: number): number;
  note_key_activation_value_len(operation: number): number;
  note_key_activation_value(operation: number, index: number): number;
  note_key_activation_operation_free(operation: number): void;
  note_key_activation_dispose(owner: number): void;
  note_key_activation_cleanup_len(owner: number): number;
  note_key_activation_cleanup(owner: number, index: number, field: number): number;
}
const FUNCTIONS = ['note_key_activation_version','note_key_activation_new','note_key_activation_free','note_key_activation_live',
  'note_key_activation_operation','note_key_activation_advance','note_key_activation_value_len','note_key_activation_value',
  'note_key_activation_operation_free','note_key_activation_dispose','note_key_activation_cleanup_len','note_key_activation_cleanup'] as const;
export function readRustKeyActivationCore(exports: WebAssembly.Exports): RustKeyActivationCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust key activation is missing ' + name);
  const core = exports as unknown as RustKeyActivationCore;
  if (core.note_key_activation_version() !== 1) throw new Error('Rust key activation has an unsupported ABI; rebuild the website.');
  return core;
}
interface Captured {receiver: unknown; fn: Function}
const SKIPPED = Symbol('disposed key activation');
export function createRustKeyActivationBackend(exports: WebAssembly.Exports): KeyActivationBackend {
  const core = readRustKeyActivationCore(exports);
  return {backend: 'rust', create(bus: NoteBus, host: KeyActivationHost): KeyActivation {
    const owner = core.note_key_activation_new();
    if (!owner) throw new Error('Rust key activation could not allocate its controller.');
    const held = new Map<Element, number>(), ids = new WeakMap<Element, number>(), elements = new Map<number, Element>();
    const ending = new Map<number, number>(), lateCleanup = new Set<number>();
    let disposed = false, next = 0, depth = 0;
    function id(key: Element): number {
      let value = ids.get(key);
      if (value === undefined) {
        if (next === 0xffffffff) throw new Error('Rust key activation exhausted element identities.');
        value = ++next; ids.set(key, value);
      }
      elements.set(value, key); return value;
    }
    function capture(receiver: unknown, field: PropertyKey): Captured | typeof SKIPPED {
      const fn = (receiver as Record<PropertyKey, Function>)[field];
      return disposed ? SKIPPED : {receiver, fn};
    }
    function invoke(method: Captured, args: unknown[]): unknown {
      return disposed ? SKIPPED : Reflect.apply(method.fn, method.receiver, args);
    }
    function call(receiver: unknown, field: PropertyKey, args: unknown[]): unknown {
      const method = capture(receiver, field); return method === SKIPPED ? SKIPPED : invoke(method, args);
    }
    function off(midi: number, cleanup = false): void {
      if (cleanup && ending.has(midi)) return;
      const method = bus.off; if (!cleanup && disposed) return;
      const previous = ending.get(midi) || 0; ending.set(midi, previous + 1);
      let failed = false, first: unknown;
      try { Reflect.apply(method, bus, [{source: 'a11y', midi}]); }
      catch (error) {failed = true; first = error;}
      finally {
        if (previous) ending.set(midi, previous);
        else {
          ending.delete(midi);
          // A nested on can acquire after the current off has already removed
          // its old voice. Drain that receipt only after same-pitch off unwinds.
          if (lateCleanup.delete(midi)) try {off(midi, true);} catch (error) {if (!failed) {failed = true; first = error;}}
        }
      }
      if (failed) throw first;
    }
    function releaseLate(midi: number): void {
      if (ending.has(midi)) lateCleanup.add(midi);
      else off(midi, true);
    }
    function run(command: number, key = 0): void {
      if (disposed) return;
      const operation = core.note_key_activation_operation(owner, command, key);
      if (!operation) throw new Error('Rust key activation could not allocate an operation.');
      const references: unknown[] = [];
      const keep = (value: unknown): number => references.push(value);
      const get = <T>(reference: number): T => references[reference - 1] as T;
      let kind = 0, a = 0, b = 0; depth++;
      try {
        while (!disposed) {
          const code = core.note_key_activation_advance(operation, kind, a, b);
          const fields = Array.from({length: core.note_key_activation_value_len(operation)}, (_, i) => core.note_key_activation_value(operation, i));
          if (code === 0) return;
          if (code < 0) throw new Error('Rust key activation received an invalid or disposed operation.');
          kind = 0; a = b = 0;
          switch (code) {
            case 1: a = Number(!!call(host, 'ready', [])); kind = 1; break;
            case 2: call(host, 'ensureAudio', []); break;
            case 3: {
              const method = capture(bus, 'normalize'); if (method === SKIPPED) break;
              const dataset = (elements.get(fields[0]) as HTMLElement).dataset; if (disposed) break;
              const value = dataset.midi; if (disposed) break;
              const pitch = Number(value); if (disposed) break;
              const note = invoke(method, [{source: 'a11y', key: pitch}]);
              if (!disposed && note !== SKIPPED) {a = keep(note); kind = 2;} break;
            }
            case 4: {const midi = get<NoteOn>(fields[0]).midi; a = midi; b = Number(midi !== undefined); kind = 3; break;}
            case 5: held.set(elements.get(fields[0])!, fields[1] ? fields[2] : undefined as unknown as number); break;
            case 6: held.delete(elements.get(fields[0])!); break;
            case 7: {
              const method = capture(bus, 'on'); if (method === SKIPPED) break;
              const midi = fields[1] ? fields[2] : undefined;
              try { invoke(method, [get<NoteOn>(fields[0])]); }
              catch (error) { if (disposed && midi !== undefined) {try {releaseLate(midi);} catch { /* retain note-on failure */ }} throw error; }
              // A host can complete voice acquisition after its callback disposes
              // this owner. The returned receipt requires a final release attempt.
              if (disposed && midi !== undefined) releaseLate(midi); break;
            }
            case 8: off(fields[0]); break;
            case 9: call(api, 'release', [elements.get(fields[0])!]); break;
            default: throw new Error('Rust key activation returned an unknown effect.');
          }
        }
      } finally {
        references.length = 0; core.note_key_activation_operation_free(operation);
        if (--depth === 0) for (const [key, element] of elements) if (!held.has(element)) elements.delete(key);
      }
    }
    function dispose(): void {
      if (disposed) return;
      disposed = true; core.note_key_activation_dispose(owner);
      const notes: number[] = [];
      for (let i = 0; i < core.note_key_activation_cleanup_len(owner); i++) {
        if (core.note_key_activation_cleanup(owner, i, 1)) notes.push(core.note_key_activation_cleanup(owner, i, 2));
      }
      core.note_key_activation_free(owner); held.clear(); elements.clear();
      let failed = false, first: unknown;
      for (const midi of new Set(notes)) try {off(midi, true);} catch (error) {if (!failed) {failed = true; first = error;}}
      if (failed) throw first;
    }
    const api: KeyActivation = {
      press(key) {if (disposed) throw new Error('The Rust key activation controller has been disposed.'); run(0, id(key));},
      release(key) {if (!disposed) run(1, id(key));},
      releaseAll() {run(2);}, held,
    };
    Object.defineProperties(api, {backend: {value: 'rust'}, dispose: {value: dispose}});
    return api;
  }};
}
