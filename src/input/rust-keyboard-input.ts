/* Platform effects for the shared pointer-keyboard model. Notes/elements and
   captured methods live only for their synchronous operation; Rust owns held
   pointers, transition decisions, touch-depth arithmetic and capture lifetimes. */
import type {KeyboardBackend, KeyboardHost, KeyboardInput, KeyAtPoint} from './keyboard.js';
import type {NoteBus, NoteOn} from '../core/note-bus.js';
export interface RustKeyboardInputCore {
  note_keyboard_input_version(): number;
  note_keyboard_input_new(): number;
  note_keyboard_input_free(owner: number): void;
  note_keyboard_input_live(kind: number): number;
  note_keyboard_input_operation(owner: number, command: number): number;
  note_keyboard_input_advance(operation: number, kind: number, a: number, b: number): number;
  note_keyboard_input_value_len(operation: number): number;
  note_keyboard_input_value(operation: number, index: number): number;
  note_keyboard_input_operation_free(operation: number): void;
  note_keyboard_input_dispose(owner: number): void;
  note_keyboard_input_cleanup_len(owner: number, kind: number): number;
  note_keyboard_input_cleanup(owner: number, kind: number, index: number): number;
}
const FUNCTIONS = ['note_keyboard_input_version','note_keyboard_input_new','note_keyboard_input_free','note_keyboard_input_live',
  'note_keyboard_input_operation','note_keyboard_input_advance','note_keyboard_input_value_len','note_keyboard_input_value',
  'note_keyboard_input_operation_free','note_keyboard_input_dispose','note_keyboard_input_cleanup_len','note_keyboard_input_cleanup'] as const;
export function readRustKeyboardInputCore(exports: WebAssembly.Exports): RustKeyboardInputCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust keyboard input is missing ' + name);
  const core = exports as unknown as RustKeyboardInputCore;
  if (core.note_keyboard_input_version() !== 1) throw new Error('Rust keyboard input has an unsupported ABI; rebuild the website.');
  return core;
}
const ALIVE = (): boolean => true;
function lookup(doc: Pick<Document, 'elementFromPoint'>, x: number, y: number, alive: () => boolean): KeyAtPoint | null {
  const method = doc.elementFromPoint;
  if (!alive()) return null;
  const el = Reflect.apply(method, doc, [x, y]) as HTMLElement | null;
  if (!alive() || !el) return null;
  const first = el.dataset;
  if (!alive() || !first) return null;
  const second = el.dataset;
  if (!alive()) return null;
  const midi = second.midi;
  if (!alive() || !midi) return null;
  const third = el.dataset;
  if (!alive()) return null;
  const raw = third.midi;
  if (!alive()) return null;
  return {key: parseInt(raw!, 10), el};
}
/** DOM-only utility remains usable before WASM initialization. */
export function keyAt(doc: Pick<Document, 'elementFromPoint'>, x: number, y: number): KeyAtPoint | null {
  return lookup(doc, x, y, ALIVE);
}
interface Captured { receiver: unknown; fn: Function }
const SKIPPED = Symbol('disposed keyboard operation');
export function createRustKeyboardInputBackend(exports: WebAssembly.Exports): KeyboardBackend {
  const core = readRustKeyboardInputCore(exports);
  return {backend: 'rust', attach(surface: HTMLElement, bus: NoteBus, host: KeyboardHost): KeyboardInput {
    // Preserve the original document capture before acquiring any native owner.
    const doc = surface.ownerDocument;
    const owner = core.note_keyboard_input_new();
    if (!owner) throw new Error('Rust keyboard input could not allocate its state.');
    const held = new Map<number, number>();
    const registered: [string, (event: PointerEvent) => void][] = [];
    const endingNotes = new Map<number | undefined, number>(), lateCleanup = new Set<number | undefined>(), endingCaptures = new Set<number>();
    let disposed = false;
    const alive = (): boolean => !disposed;
    function capture(receiver: unknown, key: PropertyKey): Captured | typeof SKIPPED {
      const fn = (receiver as Record<PropertyKey, Function>)[key];
      return disposed ? SKIPPED : {receiver, fn};
    }
    function invoke(method: Captured, args: unknown[]): unknown {
      return disposed ? SKIPPED : Reflect.apply(method.fn, method.receiver, args);
    }
    function call(receiver: unknown, key: PropertyKey, args: unknown[]): unknown {
      const method = capture(receiver, key); return method === SKIPPED ? SKIPPED : invoke(method, args);
    }
    function off(midi: number | undefined, cleanup = false): void {
      if (cleanup && endingNotes.has(midi)) return;
      const method = bus.off;
      if (!cleanup && disposed) return;
      const depth = endingNotes.get(midi) || 0; endingNotes.set(midi, depth + 1);
      let failed = false, first: unknown;
      try { Reflect.apply(method, bus, [{source: 'keys', midi}]); }
      catch (error) {failed = true; first = error;}
      finally {
        if (depth) endingNotes.set(midi, depth);
        else {
          endingNotes.delete(midi);
          // A nested on can acquire after this off has removed its old voice.
          // Defer that receipt until the outermost same-pitch off has unwound.
          if (lateCleanup.delete(midi)) try {off(midi, true);} catch (error) {if (!failed) {failed = true; first = error;}}
        }
      }
      if (failed) throw first;
    }
    function releaseLate(midi: number | undefined): void {
      if (endingNotes.has(midi)) lateCleanup.add(midi);
      else off(midi, true);
    }
    function releaseCapture(pointer: number): void {
      if (endingCaptures.has(pointer)) return;
      endingCaptures.add(pointer);
      try { if (surface.hasPointerCapture?.(pointer)) surface.releasePointerCapture?.(pointer); }
      finally { endingCaptures.delete(pointer); }
    }
    function run(command: number, event?: PointerEvent): void {
      if (disposed) return;
      const operation = core.note_keyboard_input_operation(owner, command);
      if (!operation) throw new Error('Rust keyboard input could not allocate an operation.');
      const references: unknown[] = [];
      const keep = (value: unknown): number => references.push(value);
      const get = <T>(id: number): T => references[id - 1] as T;
      let kind = 0, a = 0, b = 0;
      try {
        while (!disposed) {
          const code = core.note_keyboard_input_advance(operation, kind, a, b);
          // Snapshot before any host getter: reentrant dispose frees the packet.
          const fields = Array.from({length: core.note_keyboard_input_value_len(operation)}, (_, i) => core.note_keyboard_input_value(operation, i));
          if (code === 0) return;
          if (code < 0) throw new Error('Rust keyboard input received an invalid or disposed operation.');
          kind = 0; a = b = 0;
          switch (code) {
            case 1: call(host, 'ensureAudio', []); break;
            case 2: a = event![(['clientX','clientY','pointerId'] as const)[fields[0]]]; kind = 1; break;
            case 3: {
              const key = lookup(doc, fields[0], fields[1], alive);
              if (disposed) break;
              kind = 3; if (key) { a = key.key; b = keep(key.el); } break;
            }
            case 4: {
              let receiver: unknown, key: string;
              if (fields[0] === 0) {receiver = surface; key = 'setPointerCapture';}
              else if (fields[0] === 1) {receiver = bus; key = 'normalize';}
              else {receiver = bus.normalizer; if (disposed) break; key = 'quantize';}
              const method = capture(receiver, key);
              if (method !== SKIPPED) {a = keep(method); kind = 2;} break;
            }
            case 5: {
              try { invoke(get<Captured>(fields[0]), [fields[1]]); }
              catch (error) { if (disposed) {try {releaseCapture(fields[1]);} catch { /* keep acquisition failure */ }} throw error; }
              if (disposed) releaseCapture(fields[1]); break;
            }
            case 6: {
              const bounds = call(get<Element>(fields[0]), 'getBoundingClientRect', []);
              if (bounds === SKIPPED || disposed) break;
              a = (bounds as DOMRect).top; if (disposed) break;
              b = (bounds as DOMRect).height; kind = 4; break;
            }
            case 7: {
              const note = invoke(get<Captured>(fields[0]), [{source: 'keys', key: fields[1], touch: fields[2]}]);
              if (note !== SKIPPED && !disposed) {a = keep(note); kind = 2;} break;
            }
            case 8: {const value = invoke(get<Captured>(fields[0]), [fields[1]]); if (value !== SKIPPED && !disposed) {a = value as number; kind = 1;} break;}
            case 9: {const midi = get<NoteOn>(fields[0]).midi; a = midi; b = Number(midi != null); kind = 5; break;}
            case 10: held.set(fields[0], fields[1] ? fields[2] : undefined as unknown as number); break;
            case 11: held.delete(fields[0]); break;
            case 12: held.clear(); break;
            case 13: call(event, 'preventDefault', []); break;
            case 14: {
              const method = capture(bus, 'on'); if (method === SKIPPED) break;
              const midi = fields[1] ? fields[2] : undefined;
              try { invoke(method, [get<NoteOn>(fields[0])]); }
              catch (error) { if (disposed) {try {releaseLate(midi);} catch { /* keep note-on failure */ }} throw error; }
              // A custom bus may finish creating its voice after disposal's
              // first cleanup pass. This is a receipt for that late acquisition.
              if (disposed) releaseLate(midi); break;
            }
            case 15: off(fields[0] ? fields[1] : undefined); break;
            default: throw new Error('Rust keyboard input returned an unknown effect.');
          }
        }
      } finally { references.length = 0; core.note_keyboard_input_operation_free(operation); }
    }
    const down = (event: PointerEvent): void => run(0, event), move = (event: PointerEvent): void => run(1, event), up = (event: PointerEvent): void => run(2, event);
    function dispose(): void {
      if (disposed) return;
      disposed = true; core.note_keyboard_input_dispose(owner);
      const list = (kind: number): number[] => Array.from({length: core.note_keyboard_input_cleanup_len(owner, kind)}, (_, i) => core.note_keyboard_input_cleanup(owner, kind, i));
      const notes = list(0), captures = list(1);
      core.note_keyboard_input_free(owner); held.clear();
      let failed = false, first: unknown;
      const attempt = (fn: () => void): void => { try {fn();} catch (error) {if (!failed) {failed = true; first = error;}} };
      for (const [type, fn] of registered) attempt(() => surface.removeEventListener?.(type, fn as EventListener));
      registered.length = 0;
      // One bus owns each pitch, even when several pointers currently name it.
      for (const midi of new Set(notes)) attempt(() => off(midi, true));
      for (const pointer of captures) attempt(() => releaseCapture(pointer));
      if (failed) throw first;
    }
    try {
      for (const [type, fn] of [['pointerdown', down], ['pointermove', move], ['pointerup', up], ['pointercancel', up]] as const) {
        registered.push([type, fn]); surface.addEventListener(type, fn);
        if (disposed) throw new Error('Rust keyboard input was disposed during registration.');
      }
      const result: KeyboardInput = {reset() { if (disposed) throw new Error('Rust keyboard input has been disposed.'); run(3); }, held};
      Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value: dispose}}); return result;
    } catch (error) { try {dispose();} catch { /* preserve the constructor failure */ } throw error; }
  }};
}
