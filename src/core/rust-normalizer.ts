/* Browser boundary for the Rust musical core. JavaScript owns DOM measurements and the note objects that carry
   live Web Audio voices. Pitch, scale, canvas, geometry and velocity rules run in the compiled Rust module.
   The cached scale and canvas lists deliberately update only on rebuild(), just like the production normalizer. */
import type {NormalizerHost, NoteNormalizer, NoteOn, RawNoteOn} from './note-normalizer.js';

export interface RustNoteCore {
  note_core_version(): number;
  note_transpose(midi: number, root: number): number;
  note_scale_len(scale: number): number;
  note_scale_pc(scale: number, index: number, root: number): number;
  note_quantize(input: number, root: number, scaleMask: number, enabled: number): number;
  note_canvas_len(low: number, high: number, root: number, scaleMask: number, enabled: number): number;
  note_canvas_at(index: number, low: number, high: number, root: number, scaleMask: number, enabled: number): number;
  note_canvas_index(x: number, length: number): number;
  note_position_x(midi: number, low: number, high: number, root: number, viewportWidth: number,
    compact: number, rectLeft: number, rectWidth: number): number;
  note_position_y(midi: number): number;
  note_velocity(source: number, value: number): number;
}

const EXPORTS: readonly (keyof RustNoteCore)[] = ['note_core_version', 'note_transpose', 'note_scale_len',
  'note_scale_pc', 'note_quantize', 'note_canvas_len', 'note_canvas_at', 'note_canvas_index',
  'note_position_x', 'note_position_y', 'note_velocity'];
const SCALE_IDS: Readonly<Record<string, number>> = {
  minorPentatonic: 0, majorPentatonic: 1, naturalMinor: 2, major: 3, chromatic: 4,
};

/** Reject a missing or incompatible build before the instrument starts playing. */
export function readRustNoteCore(exports: WebAssembly.Exports): RustNoteCore {
  for (const name of EXPORTS) if (typeof exports[name] !== 'function') throw new Error('Rust note core is missing ' + name);
  const core = exports as unknown as RustNoteCore;
  if (core.note_core_version() !== 1) throw new Error('Rust note core has an unsupported ABI version; rebuild the website.');
  return core;
}

export function createRustNoteNormalizer(host: NormalizerHost, core: RustNoteCore): NoteNormalizer {
  let keyLow = 48, keyHigh = 72, scaleMask = 0;
  let scalePcs: number[] = [], canvasNotes: number[] = [];
  const root = (): number => host.settings().root || 0;
  const transpose = (midi: number): number => core.note_transpose(midi, root());
  const pitchLow = (): number => transpose(keyLow);
  const pitchHigh = (): number => transpose(keyHigh + 12);
  const quantize = (input: number): number => core.note_quantize(input, root(), scaleMask, Number(host.settings().scaleMode === 'scale'));

  function rebuild(): void {
    const settings = host.settings(), r = settings.root || 0;
    const scale = SCALE_IDS[settings.scale as string] ?? 0, enabled = Number(settings.scaleMode === 'scale');
    scalePcs = Array.from({length: core.note_scale_len(scale)}, (_, index) => core.note_scale_pc(scale, index, r));
    scaleMask = 0;
    for (const pc of scalePcs) if (Number.isInteger(pc) && pc >= 0 && pc < 12) scaleMask |= 1 << pc;
    canvasNotes = Array.from({length: core.note_canvas_len(keyLow, keyHigh, r, scaleMask, enabled)},
      (_, index) => core.note_canvas_at(index, keyLow, keyHigh, r, scaleMask, enabled));
  }
  function canvasPitch(x: number): number {
    return canvasNotes[core.note_canvas_index(x, canvasNotes.length)];
  }
  function position(midi: number): {x: number; y: number} {
    const rect = host.keyBounds(midi);
    return {
      x: core.note_position_x(midi, keyLow, keyHigh, root(), host.viewportWidth(), Number(host.compact()), rect?.left ?? 0, rect?.width ?? 0),
      y: core.note_position_y(midi),
    };
  }
  function normalize(raw: RawNoteOn): NoteOn {
    switch (raw.source) {
      case 'keys':
        return {source: 'keys', midi: quantize(raw.key), velocity: core.note_velocity(0, raw.touch), x: position(transpose(raw.key)).x};
      case 'computer': {
        const key = keyLow + raw.offset;
        return {source: 'computer', midi: quantize(key), velocity: core.note_velocity(1, 0), x: position(transpose(key)).x};
      }
      case 'midi': {
        const midi = quantize(raw.note);
        return {source: 'midi', midi, velocity: core.note_velocity(2, raw.velocity), x: position(midi).x};
      }
      case 'canvas':
        return {source: 'canvas', midi: canvasPitch(raw.x), velocity: core.note_velocity(3, raw.y), x: raw.x, y: raw.y};
      case 'a11y':
        return {source: 'a11y', midi: quantize(raw.key), velocity: core.note_velocity(4, 0)};
      case 'facade':
        return {source: 'facade', midi: raw.midi, velocity: core.note_velocity(5, raw.velocity ?? 0.7)};
      case 'demo':
        return {source: 'demo', midi: raw.midi, velocity: core.note_velocity(6, raw.velocity), voice: raw.voice};
      case 'loop':
        return {source: 'loop', track: raw.track, midi: raw.midi, velocity: core.note_velocity(7, raw.velocity), voice: raw.voice};
    }
  }
  return {
    get keyLow() { return keyLow; }, get keyHigh() { return keyHigh; },
    setKeys(low, high) { keyLow = low; keyHigh = high; },
    pitchLow, pitchHigh, transpose, quantize, rebuild,
    get scalePcs() { return scalePcs; }, get canvasNotes() { return canvasNotes; },
    canvasPitch, position, normalize,
  };
}
