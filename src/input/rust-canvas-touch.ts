/* Platform effects for the Rust playing-surface model. Opaque host references
   stay alive through the outermost synchronous operation, preserving a drag's
   old record/voice when callbacks reset or replace its pointer. */
import type {CanvasBackend, CanvasHost, CanvasInput, PointerClaim, DuckDrag} from './canvas-touch.js';
import type {NoteBus, NoteOn, Voice} from '../core/note-bus.js';
export interface RustCanvasInputCore {
  note_canvas_version(): number;
  note_canvas_new(): number;
  note_canvas_free(id: number): void;
  note_canvas_live(kind: number): number;
  note_canvas_pointers(id: number): number;
  note_canvas_has_reference(id: number, reference: number): number;
  note_canvas_operation(owner: number, code: number): number;
  note_canvas_advance(id: number, kind: number, a: number, b: number): number;
  note_canvas_value_len(id: number): number;
  note_canvas_value(id: number, index: number): number;
  note_canvas_operation_free(id: number): void;
  note_canvas_dispose(id: number): void;
  note_canvas_cleanup_len(id: number, kind: number): number;
  note_canvas_cleanup(id: number, kind: number, index: number, field: number): number;
}
const FUNCTIONS = ['note_canvas_version','note_canvas_new','note_canvas_free','note_canvas_live','note_canvas_pointers',
  'note_canvas_has_reference','note_canvas_operation','note_canvas_advance','note_canvas_value_len','note_canvas_value',
  'note_canvas_operation_free','note_canvas_dispose','note_canvas_cleanup_len','note_canvas_cleanup'] as const;
export function readRustCanvasInputCore(exports: WebAssembly.Exports): RustCanvasInputCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust canvas input is missing ' + name);
  const core = exports as unknown as RustCanvasInputCore;
  if (core.note_canvas_version() !== 1) throw new Error('Rust canvas input has an unsupported ABI; rebuild the website.');
  return core;
}
interface Captured { receiver: unknown; fn: Function }
interface SceneReference { claim: PointerClaim; event: PointerEvent }
const SKIPPED = Symbol('disposed canvas operation');
export function createRustCanvasInputBackend(exports: WebAssembly.Exports): CanvasBackend {
  const core = readRustCanvasInputCore(exports);
  return {backend: 'rust', attach(canvas: HTMLCanvasElement, bus: NoteBus, host: CanvasHost): CanvasInput {
    const owner = core.note_canvas_new();
    if (!owner) throw new Error('Rust canvas input could not allocate its state.');
    let disposed = false, depth = 0, nextReference = 0;
    const references = new Map<number, unknown>(), pendingNotes = new Map<number, NoteOn>();
    const endingInteractions = new Map<number, number>(), endingNotes = new Map<number, number>(), endingCaptures = new Map<number, number>();
    const registered: [string, (e: PointerEvent) => void][] = [];
    function check(): void { if (disposed) throw new Error('The Rust canvas input has been disposed.'); }
    function keep(value: unknown): number {
      check(); if (nextReference === 0xffffffff) throw new Error('Rust canvas input host references exhausted.');
      const id = ++nextReference; references.set(id, value); return id;
    }
    function get<T>(id: number): T {
      if (!references.has(id)) throw new Error('Rust canvas input referenced an unowned host value.');
      return references.get(id) as T;
    }
    function capture(receiver: unknown, key: PropertyKey): Captured | typeof SKIPPED {
      const fn = (receiver as Record<PropertyKey, Function>)[key];
      return disposed ? SKIPPED : {receiver, fn};
    }
    function invoke(call: Captured, args: unknown[]): unknown {
      if (disposed) return SKIPPED;
      return Reflect.apply(call.fn, call.receiver, args);
    }
    function call(receiver: unknown, key: PropertyKey, args: unknown[]): unknown {
      const captured = capture(receiver, key); return captured === SKIPPED ? SKIPPED : invoke(captured, args);
    }
    function off(midi: number, cleanup = false): void {
      if (cleanup && endingNotes.has(midi)) return;
      const fn = bus.off;
      if (!cleanup && disposed) return;
      const nesting = endingNotes.get(midi) || 0; endingNotes.set(midi, nesting + 1);
      try { Reflect.apply(fn, bus, [{source: 'canvas', midi}]); } finally { if (nesting) endingNotes.set(midi, nesting); else endingNotes.delete(midi); }
    }
    function endScene(reference: number, scene: SceneReference, event: PointerEvent, cleanup = false): void {
      if (cleanup && endingInteractions.has(reference)) return;
      const fn = scene.claim.up;
      if (!cleanup && disposed) return;
      const nesting = endingInteractions.get(reference) || 0; endingInteractions.set(reference, nesting + 1);
      try { Reflect.apply(fn, scene.claim, [event]); } finally { if (nesting) endingInteractions.set(reference, nesting); else endingInteractions.delete(reference); }
    }
    function endDuck(reference: number, pet: DuckDrag, cleanup = false): void {
      if (cleanup && endingInteractions.has(reference)) return;
      const fn = pet.endDrag;
      if (!cleanup && disposed) return;
      const nesting = endingInteractions.get(reference) || 0; endingInteractions.set(reference, nesting + 1);
      try { Reflect.apply(fn, pet, []); } finally { if (nesting) endingInteractions.set(reference, nesting); else endingInteractions.delete(reference); }
    }
    function releaseCapture(id: number): void {
      if (endingCaptures.has(id)) return;
      if (canvas.hasPointerCapture(id)) {
        endingCaptures.set(id, 1);
        try { canvas.releasePointerCapture(id); } finally { endingCaptures.delete(id); }
      }
    }
    function sweep(): void {
      if (depth || disposed) return;
      for (const id of references.keys()) if (!core.note_canvas_has_reference(owner, id)) references.delete(id);
    }
    function run(command: number, event?: PointerEvent): void {
      if (disposed) return;
      const operation = core.note_canvas_operation(owner, command);
      if (!operation) throw new Error('Rust canvas input could not allocate an operation.');
      depth++;
      let kind = 0, a = 0, b = 0;
      try {
        while (!disposed) {
          const code = core.note_canvas_advance(operation, kind, a, b);
          const fields = Array.from({length: core.note_canvas_value_len(operation)}, (_, i) => core.note_canvas_value(operation, i));
          if (code === 0) return;
          if (code < 0) {
            if (fields[0] === 5) throw get(fields[1]);
            if (fields[0] === 3 || fields[0] === 4) throw new TypeError('The active pointer interaction was released during its callback.');
            throw new Error('Rust canvas input received an invalid or disposed operation.');
          }
          kind = 0; a = b = 0;
          switch (code) {
            // A position is the surface's own (offsetX/offsetY: the scene's opening, which the split view moves right of
            // the side panel), so x and y are fractions of the surface; an event without them (a host's own, the
            // surface filling the window) reads its client coordinates.
            case 1: {
              const field = fields[0], offset = field === 0 ? event!.offsetX : field === 1 ? event!.offsetY : undefined;
              kind = 1; a = typeof offset === 'number' ? offset : event![(['clientX','clientY','pointerId'] as const)[field]]; break;
            }
            case 2: {
              const viewport = call(host, 'viewport', []); if (viewport === SKIPPED || disposed) break;
              const v = viewport as {width: number; height: number}; a = v.width; if (disposed) break; b = v.height; kind = 4; break;
            }
            case 3: {
              const viewport = call(host, 'viewport', []); if (viewport === SKIPPED || disposed) break;
              a = (viewport as {width: number}).width; kind = 1; break;
            }
            case 4: {
              const claim = call(host, 'claim', [fields[0], fields[1], event]);
              if (claim === SKIPPED) break;
              if (disposed) { if (claim) endScene(0, {claim: claim as PointerClaim, event: event!}, event!, true); break; }
              a = claim ? keep({claim, event}) : 0; kind = 3; break;
            }
            case 5: {
              const pet = call(host, 'duck', [fields[0], fields[1]]);
              if (pet === SKIPPED) break;
              if (disposed) { if (pet) endDuck(0, pet as DuckDrag, true); break; }
              a = pet ? keep(pet) : 0; kind = 3; break;
            }
            case 6: call(host, 'ensureAudio', []); break;
            case 7: {
              const code = fields[0], receiver = code <= 2 ? canvas : code === 3 ? host : bus;
              const key = ['setPointerCapture','hasPointerCapture','releasePointerCapture','tag','voiceAt','drag'][code];
              const captured = capture(receiver, key); if (captured === SKIPPED) break;
              a = keep(captured); kind = 3; break;
            }
            case 8: {
              try { invoke(get<Captured>(fields[0]), [fields[1]]); }
              catch (error) {
                if (disposed) { try { releaseCapture(fields[1]); } catch { /* preserve the capture error */ } }
                throw error;
              }
              // A custom capture method may finish acquiring after disposal's
              // first cleanup pass, just like a synchronously returning timer.
              if (disposed) releaseCapture(fields[1]); break;
            }
            case 9: { const result = invoke(get<Captured>(fields[0]), [fields[1]]); if (result !== SKIPPED) {a = Number(!!result); kind = 2;} break; }
            case 10: {
              const id = fields[1], nesting = endingCaptures.get(id) || 0; endingCaptures.set(id, nesting + 1);
              try { invoke(get<Captured>(fields[0]), [id]); }
              finally { if (nesting) endingCaptures.set(id, nesting); else endingCaptures.delete(id); }
              break;
            }
            case 11: { const style = canvas.style; if (!disposed) style.cursor = fields[0] ? 'grabbing' : ''; break; }
            case 12: call(event, 'preventDefault', []); break;
            // The fingertip tag follows the pointer in page coordinates: the surface's position, plus where the surface is.
            case 13: {
              const page = typeof event?.offsetX === 'number' && typeof event.offsetY === 'number';
              invoke(get<Captured>(fields[0]), page ? [fields[1] + event!.clientX - event!.offsetX, fields[2] + event!.clientY - event!.offsetY] : [fields[1], fields[2]]); break;
            }
            case 14: {
              const note = call(bus, 'on', [{source: 'canvas', x: fields[0], y: fields[1]}]);
              if (note === SKIPPED) break;
              if (disposed) { off((note as NoteOn).midi, true); break; }
              pendingNotes.set(operation, note as NoteOn); a = keep(note); kind = 3; break;
            }
            case 15: a = get<NoteOn>(fields[0]).midi; kind = 1; break;
            case 16: {
              const voice = invoke(get<Captured>(fields[0]), [fields[1]]);
              if (voice === SKIPPED || disposed) break;
              a = voice ? keep(voice) : 0; kind = 3; break;
            }
            case 17: invoke(get<Captured>(fields[0]), [{source: 'canvas', midi: fields[1], x: fields[2], y: fields[3], dx: fields[4], dy: fields[5], voice: get<Voice>(fields[6]), bend: fields[7]}]); break;
            case 18: off(fields[0]); break;
            case 19: call(host, 'released', []); break;
            case 20: {
              const scene = get<SceneReference>(fields[0]); scene.event = event!;
              call(scene.claim, 'move', [fields[1], fields[2], event]); break;
            }
            case 21: { const scene = get<SceneReference>(fields[0]); scene.event = event!; endScene(fields[0], scene, event!); break; }
            case 22: call(get<DuckDrag>(fields[0]), 'moveDrag', [fields[1], fields[2]]); break;
            case 23: endDuck(fields[0], get<DuckDrag>(fields[0])); break;
            default: throw new Error('Rust canvas input returned an unknown effect.');
          }
        }
      } finally {
        pendingNotes.delete(operation); core.note_canvas_operation_free(operation); depth--; sweep();
      }
    }
    const down = (event: PointerEvent): void => run(0, event), move = (event: PointerEvent): void => run(1, event), up = (event: PointerEvent): void => run(2, event);
    function dispose(): void {
      if (disposed) return;
      disposed = true;
      core.note_canvas_dispose(owner);
      const list = (kind: number): number[] => Array.from({length: core.note_canvas_cleanup_len(owner, kind)}, (_, i) => core.note_canvas_cleanup(owner, kind, i, 0));
      const notes = list(0), captures = list(1);
      const scene = core.note_canvas_cleanup_len(owner, 2) ? core.note_canvas_cleanup(owner, 2, 0, 1) : 0;
      const duck = core.note_canvas_cleanup_len(owner, 3) ? core.note_canvas_cleanup(owner, 3, 0, 1) : 0;
      core.note_canvas_free(owner);
      let failed = false, first: unknown;
      const attempt = (fn: () => void): void => { try { fn(); } catch (error) { if (!failed) { failed = true; first = error; } } };
      try {
        for (const [type, fn] of registered) attempt(() => canvas.removeEventListener?.(type, fn as EventListener));
        registered.length = 0;
        if (scene) attempt(() => { const value = get<SceneReference>(scene); endScene(scene, value, value.event, true); });
        if (duck) attempt(() => endDuck(duck, get<DuckDrag>(duck), true));
        const released = new Set<number>();
        const release = (midi: number): void => { if (released.has(midi)) return; released.add(midi); off(midi, true); };
        for (const midi of notes) attempt(() => release(midi));
        for (const note of pendingNotes.values()) attempt(() => release(note.midi));
        if (scene || duck) attempt(() => { canvas.style.cursor = ''; });
        for (const id of captures) attempt(() => releaseCapture(id));
      } finally { references.clear(); pendingNotes.clear(); }
      if (failed) throw first;
    }
    try {
      for (const [type, fn] of [['pointerdown', down], ['pointermove', move], ['pointerup', up], ['pointercancel', up], ['lostpointercapture', up]] as const) {
        registered.push([type, fn]); canvas.addEventListener(type, fn);
        if (disposed) throw new Error('The Rust canvas input was disposed during registration.');
      }
      const result: CanvasInput = {reset() { check(); run(3); }, get pointers() { return disposed ? 0 : core.note_canvas_pointers(owner); }};
      Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value: dispose}}); return result;
    } catch (error) { try { dispose(); } catch { /* preserve the registration error */ } throw error; }
  }};
}
