/* Typed Tracks edit effects. Live note/clip arrays and looper method receivers
   stay in the host; Rust owns gesture math, no-op rules and command ordering. */
import type {TimelineEditBackend} from './timeline-edit.js';
import type {TimelineClipNote, TimelineEdit, TimelineLooper} from './note-timeline.js';
import {lanes} from './timeline-edit.js';

export interface RustTimelineEditCore {
  note_timeline_edit_version(): number;
  note_timeline_edit_lane(track: number, lanes: number): number;
  note_timeline_edit_clamp(value: number, low: number, high: number): number;
  note_timeline_edit_offset(value: number, offset: number, subtract: number): number;
  note_timeline_edit_new(code: number, a: number, b: number, c: number, d: number, flags: number, lanes: number): number;
  note_timeline_edit_key(id: number, unit: number): void;
  note_timeline_edit_sample(id: number, a: number, b: number, c: number, d: number): void;
  note_timeline_edit_advance(id: number, kind: number, a: number, b: number): number;
  note_timeline_edit_value(id: number, index: number): number;
  note_timeline_edit_item(id: number, index: number, member: number): number;
  note_timeline_edit_free(id: number): void;
  note_timeline_edit_live(): number;
  note_timeline_edit_grid_step(pixelsPerBeat: number, bar: number, beat: number): number;
  note_timeline_edit_snap_beat(beat: number, grid: number, free: number): number;
}
const FUNCTIONS = ['note_timeline_edit_version', 'note_timeline_edit_lane', 'note_timeline_edit_clamp',
  'note_timeline_edit_offset',
  'note_timeline_edit_new', 'note_timeline_edit_key', 'note_timeline_edit_sample', 'note_timeline_edit_advance',
  'note_timeline_edit_value', 'note_timeline_edit_item', 'note_timeline_edit_free', 'note_timeline_edit_live',
  'note_timeline_edit_grid_step', 'note_timeline_edit_snap_beat'] as const;
export function readRustTimelineEditCore(exports: WebAssembly.Exports): RustTimelineEditCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust timeline editing is missing ' + name);
  const core = exports as unknown as RustTimelineEditCore;
  if (core.note_timeline_edit_version() !== 1) throw new Error('Rust timeline editing has an unsupported ABI; rebuild the website.');
  return core;
}
interface NoteInput { id?: number; beat?: number; midi?: number; duration?: number; velocity?: number; track?: number }
interface Inputs { looper?: TimelineLooper; note?: NoteInput; notes?: readonly NoteInput[]; ids?: readonly number[]; clip?: readonly TimelineClipNote[]; key?: string }
interface Captured { receiver: unknown; method: Function }
const numeric = (value: unknown): number => typeof value === 'number' ? value : NaN;

export function createRustTimelineEditBackend(exports: WebAssembly.Exports): TimelineEditBackend {
  const core = readRustTimelineEditCore(exports);
  let publicEdit: TimelineEdit;
  const lane = (track: unknown): number => core.note_timeline_edit_lane(numeric(track), lanes());
  function run<T>(code: number, input: Inputs = {}, a = 0, b = 0, c = 0, d = 0, flags = 0): T {
    const id = core.note_timeline_edit_new(code, a, b, c, d, flags, lanes());
    if (!id) throw new Error('Rust timeline editing could not allocate an operation.');
    const references: unknown[] = [undefined], looper = input.looper!;
    const keep = (value: unknown): number => references.push(value) - 1;
    const value = (index = 0): number => core.note_timeline_edit_value(id, index);
    const item = (index: number, member: number): number => core.note_timeline_edit_item(id, index, member);
    const sample = (a: number | undefined, b: number | undefined, c: number | undefined, d: number | undefined): void => core.note_timeline_edit_sample(id, a as number, b as number, c as number, d as number);
    const offset = (v: number, by: number, subtract = 0): number => core.note_timeline_edit_offset(v, by, subtract);
    const captured = (index: number): Captured => references[index] as Captured;
    let iterator: Iterator<number> | undefined, closeIterator = false, failed = false;
    let reply = 0, x = 0, y = 0;
    function method(index: number): Captured {
      switch (index) {
        case 0: return {receiver: looper, method: looper.quantized!};
        case 1: return {receiver: looper, method: looper.deleteNotes!};
        case 2: return {receiver: looper, method: looper.editNotes!};
        case 3: return {receiver: publicEdit, method: publicEdit.move};
        case 4: return {receiver: publicEdit, method: publicEdit.grid};
        case 5: return {receiver: looper, method: looper.addNote!};
        default: throw new Error('Unknown Rust timeline method.');
      }
    }
    try {
      if (input.key !== undefined) for (let index = 0; index < input.key.length; index++) core.note_timeline_edit_key(id, input.key.charCodeAt(index));
      for (;;) {
        const effect = core.note_timeline_edit_advance(id, reply, x, y);
        reply = 0; x = y = 0;
        if (effect >= 100) {
          let result: unknown;
          switch (effect) {
            case 100: result = value(); break;
            case 101: result = !!value(); break;
            case 102: result = null; break;
            case 103: result = {dBeat: value(), dPitch: value(1)}; break;
            case 104: result = {start: value(), end: value(1)}; break;
            case 105: {
              const notes = Array.from({length: value(3)}, (_, index) => ({beat: item(index, 0), midi: item(index, 1), duration: item(index, 2), velocity: item(index, 3)}));
              result = value(1) ? {notes, span: value(), from: value(2)} : {notes, span: value()}; break;
            }
            case 106: result = references[value()]; break;
            case 107: result = []; break;
            case 108: result = {notes: references[value()], span: value(1), from: value(2)}; break;
            default: throw new Error('Unknown Rust timeline result.');
          }
          return result as T;
        }
        switch (effect) {
          case 1:
            reply = 1;
            switch (value()) {
              case 0: x = input.notes!.length; break;
              case 1: x = input.ids!.length; break;
              case 2: x = input.clip!.length; break;
              case 3: x = input.note!.beat!; break;
              case 4: x = input.note!.duration!; break;
              case 5: x = input.note!.id!; break;
              case 6: x = numeric(input.notes![0].track); break;
              default: throw new Error('Unknown Rust timeline input.');
            }
            break;
          case 2: reply = 1; x = looper.length; break;
          case 3: reply = 2; x = Number(!!looper && typeof method(value()).method === 'function'); break;
          case 4: reply = 3; x = keep(method(value())); break;
          case 5: {
            reply = 5;
            switch (value()) {
              case 0: for (const n of input.notes!) sample(n.beat, n.beat, n.midi, n.midi); break;
              case 1: reply = 3; x = keep(input.notes!.map(n => ({id: n.id, beat: offset(n.beat!, value(1)), midi: offset(n.midi!, value(2))}))); break;
              case 2: for (const beat of input.notes!.map(n => n.beat!)) sample(beat, 0, 0, 0); break;
              case 3: for (const end of input.notes!.map(n => offset(n.beat!, n.duration!))) sample(end, 0, 0, 0); break;
              case 4: reply = 3; x = keep(input.notes!.map(n => ({beat: offset(n.beat!, value(1), 1), midi: n.midi!, duration: n.duration!, velocity: n.velocity!}))); break;
              case 5: {const n = input.note!; sample(n.beat, n.midi, n.duration, n.velocity); break;}
              default: throw new Error('Unknown Rust timeline projection.');
            }
            break;
          }
          case 6: {
            const movement = publicEdit.clampMove(input.notes as {beat: number; midi: number}[], value(), value(1), value(2));
            reply = 4; x = movement.dBeat; y = movement.dPitch; break;
          }
          case 7: {
            let result: unknown;
            const kind = value();
            switch (kind) {
              case 0: reply = 1; x = +looper.quantized!(value(1)); continue;
              case 1: result = looper.deleteNotes!(input.ids!); break;
              case 2: reply = 2; x = Number(!!looper.deleteNote!(value(1))); continue;
              case 3: {
                const call = captured(value(1));
                const changes = Array.from({length: value(2)}, (_, index) => item(index, 4)
                  ? {id: item(index, 0), duration: item(index, 3)}
                  : {id: item(index, 0), beat: item(index, 1), midi: item(index, 2)});
                result = call.method.call(call.receiver, changes); break;
              }
              case 4: {
                const call = value(1) ? captured(value(1)) : {receiver: looper, method: looper.addNote!};
                result = call.method.call(call.receiver, value(2), {beat: value(3), midi: value(4), duration: value(5), velocity: value(6)}); break;
              }
              case 5: result = looper.clearTrack(value(1)); break;
              case 6: result = looper.regionMove!(value(1), {dBeat: value(2), ...(value(4) ? {track: value(3)} : {})}); break;
              case 7: result = looper.regionDelete!(value(1)); break;
              case 8: result = looper.regionDuplicate!(value(1)); break;
              case 9: result = looper.regionSplit!(value(1), value(2)); break;
              case 10: result = looper.regionLoop!(value(1), value(2)); break;
              case 11: {const call = captured(value(1)); reply = 1; x = call.method.call(call.receiver, looper, value(2)); continue;}
              case 12: {const call = captured(value(1)); result = call.method.call(call.receiver, looper, input.notes, value(2), value(3)); break;}
              case 13: {const call = captured(value(1)); result = call.method.call(call.receiver, references[value(2)]); break;}
              default: throw new Error('Unknown Rust timeline call.');
            }
            reply = 3; x = keep(result); break;
          }
          case 8: {
            const batch = value(), track = value(1), at = value(2);
            const result = looper.batch!(() => run(batch ? 21 : 20, input, track, at));
            reply = 3; x = keep(result); break;
          }
          case 9: iterator = input.ids![Symbol.iterator](); break;
          case 10: {closeIterator = false; const next = iterator!.next(); reply = 6; if (!next.done) {x = next.value; y = 1; closeIterator = true;} else iterator = undefined; break;}
          case 11: {
            const track = value(), at = value(1);
            const mapped = input.clip!.map(note => run(22, {...input, note}, track, at));
            reply = 3; x = keep(mapped); break;
          }
          case 12: {
            const mapped = references[value()] as (number | null | undefined)[];
            reply = 3; x = keep(mapped.filter(id => id != null)); break;
          }
          case 13: reply = 1; x = +((looper.trackInfo()[value()] || {}) as {notes?: number}).notes!; break;
          default: throw new Error('Rust timeline editing could not complete the operation.');
        }
      }
    } catch (error) { failed = true; throw error; }
    finally {
      try {
        // Like the original for-of, close after a body failure, but not when
        // iterator.next itself throws. A cleanup error cannot replace the body.
        if (closeIterator && iterator) {
          try { iterator.return?.(); } catch (error) { if (!failed) throw error; }
        }
      } finally { core.note_timeline_edit_free(id); }
    }
  }
  const edit: TimelineEdit = {
    grid: (looper, track) => run(0, {looper}, track),
    clampMove: (notes, beat, pitch, length) => run(1, {notes}, beat, pitch, length),
    dragMove: (note, beats, rows, grid, free) => run(2, {note}, beats, rows, grid, 0, Number(free)),
    dragResize: (note, beats, grid, free) => run(3, {note}, beats, grid, 0, 0, Number(free)),
    dragRegion: (start, beats, step, free) => run(4, {}, start, beats, step, 0, Number(free)),
    loopTimes: (span, beats) => run(5, {}, span, beats),
    cycleBars: (a, b, bar) => run(6, {}, a, b, bar),
    move: (looper, notes, beat, pitch) => run(7, {looper, notes}, beat, pitch),
    resize: (looper, note, duration) => run(8, {looper, note}, duration),
    remove: (looper, ids) => run(9, {looper, ids}),
    add: (looper, track, beat, midi, grid) => run(10, {looper}, track, beat, midi ?? 0, grid, Number(midi != null)),
    place: (looper, track, clip, at) => run(11, {looper, clip}, track, at),
    clip: notes => run(12, {notes}),
    nudge: (looper, notes, key, big) => run(13, {looper, notes, key}, 0, 0, 0, 0, Number(big)),
    clearTrack: (looper, track) => run(14, {looper}, track),
    regionMove: (looper, layer, beat, track) => run(15, {looper}, layer, beat, track ?? 0, 0, Number(track != null)),
    regionDelete: (looper, layer) => run(16, {looper}, layer),
    regionDuplicate: (looper, layer) => run(17, {looper}, layer),
    regionSplit: (looper, layer, beat) => run(18, {looper}, layer, beat),
    regionLoop: (looper, layer, times) => run(19, {looper}, layer, times),
    gridStep: (pixelsPerBeat, bar, beat = 1) => core.note_timeline_edit_grid_step(pixelsPerBeat, bar, beat),
    snapBeat: (beat, grid, free) => core.note_timeline_edit_snap_beat(beat, grid, Number(free)),
  };
  publicEdit = edit;
  return {backend: 'rust', edit, bind(next) { publicEdit = next; }, lane,
    clamp: (value, low, high) => core.note_timeline_edit_clamp(value, low, high)};
}
