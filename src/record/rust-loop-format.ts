/* Stored-loop bridge. Rust validates the schema, repairs IDs and normalizes take groups.
   The host transfers plain data through handle-owned buffers and keeps JS object identity for tidy(). */
import type {Layer, LoopData, LoopFormatBackend, StoredLoop} from './loop-format.js';

export interface RustLoopFormatCore {
  memory: WebAssembly.Memory;
  note_loop_format_version(): number;
  note_loop_format_new(bytes: number): number;
  note_loop_format_input(handle: number): number;
  note_loop_format_run(handle: number, mode: number): number;
  note_loop_format_output(handle: number): number;
  note_loop_format_output_len(handle: number): number;
  note_loop_format_free(handle: number): void;
}
const FUNCTIONS = ['note_loop_format_version', 'note_loop_format_new', 'note_loop_format_input', 'note_loop_format_run',
  'note_loop_format_output', 'note_loop_format_output_len', 'note_loop_format_free'] as const;
export function readRustLoopFormatCore(exports: WebAssembly.Exports): RustLoopFormatCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust loop format is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust loop format is missing its memory.');
  const core = exports as unknown as RustLoopFormatCore;
  if (core.note_loop_format_version() !== 2) throw new Error('Rust loop format has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustLoopFormatBackend extends LoopFormatBackend { readonly backend: 'rust' }

// UTF-8 cannot encode isolated JS surrogate units. Replacement preserves the UTF-16
// length used by the schema; accepted instrument strings are restored verbatim below.
function unicode(value: string): string {
  let out = '';
  for (let i = 0; i < value.length; i++) {
    const unit = value.charCodeAt(i);
    if (unit >= 0xd800 && unit <= 0xdbff && i + 1 < value.length) {
      const next = value.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) { out += value[i] + value[++i]; continue; }
    }
    out += unit >= 0xd800 && unit <= 0xdfff ? '\ufffd' : value[i];
  }
  return out;
}
function scalar(value: unknown): unknown {
  if (typeof value === 'string') return unicode(value);
  if (typeof value === 'number' || typeof value === 'boolean' || value == null) return value;
  return null;
}
function object(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' ? value as Record<string, unknown> : null;
}
function fields(value: Record<string, unknown>, names: readonly string[]): Record<string, unknown> {
  return Object.fromEntries(names.filter(name => value[name] !== undefined).map(name => [name, scalar(value[name])]));
}
// A part's fades are pairs of numbers.
function fades(value: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(['fadeIn', 'fadeOut'].filter(name => value[name] !== undefined)
    .map(name => [name, Array.isArray(value[name]) ? (value[name] as unknown[]).map(scalar) : scalar(value[name])]));
}
// Project only persisted fields. Unknown metadata and cyclic extra fields cannot
// affect the validator; non-JSON scalar types remain invalid without serialization errors.
function note(value: unknown): unknown {
  const source = object(value);
  return source && fields(source, ['id', 'beat', 'duration', 'midi', 'velocity', 'raw']);
}
function layer(value: unknown, audio = false): unknown {
  if (Array.isArray(value)) return value.map(note);
  const source = object(value);
  if (!source) return null;
  // An audio part's take (version 3, read by a host with audio tracks only).
  const clip = audio && source.audio !== undefined ? {audio: object(source.audio) ? {...fields(object(source.audio)!, ['id', 'at', 'tempo', 'gain']), ...fades(object(source.audio)!)} : scalar(source.audio)} : {};
  return {...fields(source, ['track', 'group', 'take', 'active', 'trimmed', 'loopEnd']), ...clip,
    ...(source.span === undefined ? {} : {span:Array.isArray(source.span) ? source.span.map(scalar) : scalar(source.span)}),
    notes: Array.isArray(source.notes) ? source.notes.map(note) : scalar(source.notes),
    ...(source.moves === undefined ? {} : {moves: structuredClone(source.moves)})};
}
function stored(value: StoredLoop | null | undefined, audio = false): {data: unknown; instruments: unknown[]} {
  const source = object(value);
  if (!source) return {data: null, instruments: []};
  const data = fields(source, ['version', 'length']);
  data.layers = Array.isArray(source.layers) ? source.layers.map(l => layer(l, audio)) : scalar(source.layers);
  // Version 3's track kinds and song sound (a host with audio tracks only); the sound as plain JSON data.
  const extra = source as Record<string, unknown>;
  if (audio && extra.kinds !== undefined) data.kinds = Array.isArray(extra.kinds) ? extra.kinds.map(scalar) : scalar(extra.kinds);
  if (audio && extra.sound !== undefined) { try { data.sound = JSON.parse(JSON.stringify(extra.sound)); } catch { data.sound = null; } }
  // The tracks the song uses (version 2 and later; a host whose songs choose their count: the desktop's reader).
  if (audio && extra.tracks !== undefined) data.tracks = scalar(extra.tracks);
  // Each track's own name (the desktop's reader; the website's leaves them, as an older build does).
  if (audio && extra.names !== undefined) data.names = Array.isArray(extra.names) ? extra.names.map(scalar) : scalar(extra.names);
  let instruments: unknown[] = [];
  for (const key of ['muted', 'soloed', 'quantize', 'quantizeStrength', 'instruments', 'cycle']) {
    const value = source[key];
    if (value === undefined) continue;
    if (key === 'instruments' && Array.isArray(value)) instruments = value;
    data[key] = Array.isArray(value) ? value.map(scalar) : scalar(value);
  }
  return {data, instruments};
}

export function createRustLoopFormatBackend(exports: WebAssembly.Exports): RustLoopFormatBackend {
  const core = readRustLoopFormatCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function run<T>(mode: number, request: unknown): T {
    // Keep -0 in validated note/track/cycle fields. The marker cannot collide with
    // projected user objects; strings containing it are escaped by JSON.stringify.
    const json = JSON.stringify(request, (_key, value: unknown) => Object.is(value, -0) ? {__noteNegativeZero: true} : value)
      .replaceAll('{"__noteNegativeZero":true}', '-0');
    const bytes = encoder.encode(json), handle = core.note_loop_format_new(bytes.length);
    if (!handle) throw new Error('Rust loop format could not allocate its input.');
    try {
      new Uint8Array(core.memory.buffer, core.note_loop_format_input(handle), bytes.length).set(bytes);
      const status = core.note_loop_format_run(handle, mode);
      if (status === 2) throw new RangeError('Invalid array length');
      if (status !== 1) throw new Error('Rust loop format could not decode its request.');
      const result = new Uint8Array(core.memory.buffer, core.note_loop_format_output(handle), core.note_loop_format_output_len(handle));
      return JSON.parse(decoder.decode(result)) as T;
    } finally { core.note_loop_format_free(handle); }
  }
  return {
    backend: 'rust',
    sanitize(value, tracks, audio) {
      const {data, instruments} = stored(value, !!audio);
      const clean = run<LoopData | null>(0, {data, tracks: scalar(tracks), ...(audio ? {audio: true} : {})});
      if (clean) for (let i = 0; i < clean.instruments.length; i++) {
        if (clean.instruments[i] !== null) clean.instruments[i] = instruments[i] as string;
      }
      return clean;
    },
    tidy(layers, skip) {
      const changes = run<number[]>(1, {skip: String(skip), layers: layers.map(l => ({group: String(l.group), active: l.active === true}))});
      for (let i = 0; i < changes.length; i++) {
        const layer: Layer = layers[i];
        if (changes[i] === 1) { delete layer.group; delete layer.take; delete layer.active; }
        else if (changes[i] === 2 || changes[i] === 3) layer.active = changes[i] === 3;
      }
    },
  };
}
