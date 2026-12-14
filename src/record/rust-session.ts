/* DAW handoff bridge. Rust owns source routing, note lifetimes, MIDI bytes and the
   session/README schema. The host owns dates, opaque metadata identity and WAV parts. */
import {NoteInstruments} from '../audio/audio-instruments.js';
import type {LogEvent, Manifest, MidiTrack, NoteSessionApi, SessionInfo, SessionTake} from './note-session.js';

export interface RustSessionCore {
  memory: WebAssembly.Memory;
  note_session_version(): number;
  note_session_new(bytes: number): number;
  note_session_input(handle: number): number;
  note_session_run(handle: number, mode: number): number;
  note_session_output(handle: number): number;
  note_session_output_len(handle: number): number;
  note_session_free(handle: number): void;
}
const FUNCTIONS = ['note_session_version', 'note_session_new', 'note_session_input', 'note_session_run',
  'note_session_output', 'note_session_output_len', 'note_session_free'] as const;
export function readRustSessionCore(exports: WebAssembly.Exports): RustSessionCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust session export is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust session export is missing its memory.');
  const core = exports as unknown as RustSessionCore;
  if (core.note_session_version() !== 1) throw new Error('Rust session export has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustSessionBackend extends Omit<NoteSessionApi, 'PPQ'> { readonly backend: 'rust' }

type ObjectFields = Record<string, unknown>;
function object(value: unknown): ObjectFields {
  return value !== null && typeof value === 'object' ? value as ObjectFields : {};
}
function scalar(value: unknown): unknown {
  if (typeof value === 'number') {
    if (Object.is(value, -0)) return {__note_number: '-0'};
    if (!Number.isFinite(value)) return {__note_number: String(value)};
  }
  return typeof value === 'number' || typeof value === 'string' || typeof value === 'boolean' || value == null ? value : undefined;
}
function fields(value: unknown, keys: readonly string[]): ObjectFields {
  const source = object(value), out: ObjectFields = {};
  for (const key of keys) if (source[key] !== undefined) out[key] = scalar(source[key]);
  return out;
}
const LOG = ['f', 't', 'on', 'midi', 'vel', 'src', 'track', 'inst', 'keyUp', 'cc', 'value', 'bend'];
function logs(value: LogEvent[] | null | undefined): unknown { return value?.map(event => fields(event, LOG)); }
function trackList(value: MidiTrack[] | undefined): unknown {
  return value?.map(track => ({...fields(track, ['src', 'name', 'channel', 'instrument', 'program']),
    events: track.events.map(event => fields(event, ['f', 'type', 'midi', 'vel', 'end', 'cc', 'value', 'bend', 'program']))}));
}
function take(value: SessionTake, date = false): ObjectFields {
  return {...fields(value, ['bpm', 'id', 'mode']), midiEvents: logs(value.midiEvents),
    ...(date ? {recorded: new Date(value.createdAt || Date.now()).toISOString()} : {})};
}
function key(value: unknown): unknown { return value == null ? value : fields(value, ['root', 'mode', 'name', 'sf', 'mi']); }

// Rust strings are UTF-8; JS can also hold isolated UTF-16 units. Escape only at
// the wire boundary, including the escape marker itself, so no title is lost.
function wireString(value: string): string {
  let out = '';
  for (let i = 0; i < value.length; i++) {
    const unit = value.charCodeAt(i);
    if (unit === 0xfdd0) { out += '\ufdd0e'; continue; }
    if (unit >= 0xd800 && unit <= 0xdbff && i + 1 < value.length) {
      const next = value.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) { out += value[i] + value[++i]; continue; }
    }
    out += unit >= 0xd800 && unit <= 0xdfff ? '\ufdd0u' + unit.toString(16) : value[i];
  }
  return out;
}
function hostString(value: string): string {
  return value.replace(/\ufdd0(e|u[0-9a-f]{4})/g, (_match, code: string) =>
    code === 'e' ? '\ufdd0' : String.fromCharCode(parseInt(code.slice(1), 16)));
}

// Opaque metadata is neither copied nor inspected by the host adapter. Reference
// tokens keep manifest() identity and permit cyclic metadata until pack's JSON
// serialization, where the original API also reports a cyclic-value error.
class References {
  private readonly values: unknown[] = [];
  value(value: unknown, consumed: readonly string[] = []): unknown {
    const type = typeof value;
    if (value === null || !['object', 'function', 'symbol', 'bigint'].includes(type)) return scalar(value);
    const index = this.values.push(value) - 1;
    return {__noteSessionHostRef: index, ...(type === 'bigint' ? {__noteSessionBigInt: String(value)} : {}), ...fields(value, consumed)};
  }
  session(value: SessionInfo | null | undefined): ObjectFields {
    const source = object(value);
    return {...fields(value, ['bpm', 'meter', 'busDelayFrames']), key: key(source.key),
      scale: this.value(source.scale), grid: this.value(source.grid, ['source']), voice: this.value(source.voice, ['name']),
      scene: this.value(source.scene), loop: this.value(source.loop)};
  }
  manifest(value: Manifest): ObjectFields {
    return {format: value.format, version: value.version, app: fields(value.app, ['name', 'release']),
      take: fields(value.take, ['name', 'id', 'recorded', 'mode', 'seconds', 'takeSeconds', 'sampleRate', 'frames', 'preRollFrames', 'preRollSeconds']),
      tempo: {...fields(value.tempo, ['bpm']), meter: value.tempo.meter.map(scalar), grid: this.value(value.tempo.grid, ['source'])},
      key: key(value.key), scale: this.value(value.scale), voice: this.value(value.voice), scene: this.value(value.scene),
      loop: this.value(value.loop), files: fields(value.files, ['mix', 'midi', 'readme']),
      midi: {...fields(value.midi, ['format', 'ppq', 'busDelayFrames']), tracks: value.midi.tracks.map(t => fields(t, ['name', 'channel', 'notes', 'instrument']))}};
  }
  readonly revive = (_key: string, value: unknown): unknown => {
    if (typeof value === 'string') return hostString(value);
    const record = object(value);
    if (typeof record.__noteSessionHostRef === 'number') return this.values[record.__noteSessionHostRef];
    if (typeof record.__note_number === 'string') return Number(record.__note_number);
    return value;
  };
}

export function createRustSessionBackend(exports: WebAssembly.Exports): RustSessionBackend {
  const core = readRustSessionCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  const instruments = NoteInstruments.list.map(i => ({id: i.id, name: i.name, program: i.gm}));
  function run<T>(mode: number, data: unknown, refs = new References(), binary = false): T {
    const bytes = encoder.encode(JSON.stringify({data, instruments}, (_key, value: unknown) =>
      typeof value === 'string' ? wireString(value) : value)), handle = core.note_session_new(bytes.length);
    if (!handle) throw new Error('Rust session export could not allocate its input.');
    try {
      new Uint8Array(core.memory.buffer, core.note_session_input(handle), bytes.length).set(bytes);
      if (core.note_session_run(handle, mode) !== 1) throw new Error('Rust session export could not decode its request.');
      const result = new Uint8Array(core.memory.buffer, core.note_session_output(handle), core.note_session_output_len(handle));
      return (binary ? result.slice() : JSON.parse(decoder.decode(result), refs.revive)) as T;
    } finally { core.note_session_free(handle); }
  }
  return {
    backend: 'rust',
    keySignature(root, mode) { return run(0, {root: scalar(root), mode: scalar(mode)}); },
    tracks(events, options = {}) { return run(1, {events: logs(events), options: fields(options, ['rate', 'end', 'tracks'])}); },
    takeTracks(value, session, rate, frames, count) {
      const refs = new References();
      return run(2, {take: take(value), session: refs.session(session), rate: scalar(rate), frames: scalar(frames), count: scalar(count)}, refs);
    },
    midi(options = {}) {
      return run(3, {...fields(options, ['bpm', 'meter', 'name', 'rate', 'offset', 'end', 'format', 'ppq']), key: key(options.key), tracks: trackList(options.tracks)}, undefined, true);
    },
    midiFile(value, session, options = {}) {
      const refs = new References();
      return run(4, {take: take(value), session: refs.session(session),
        options: {...fields(options, ['rate', 'frames', 'offset', 'name', 'format', 'tracks']), trackList: trackList(options.trackList)}}, refs, true);
    },
    manifest(options) {
      const refs = new References();
      return run(5, {...fields(options, ['rate', 'frames', 'offset', 'release']), take: take(options.take, true), session: refs.session(options.session),
        files: fields(options.files, ['base', 'mix', 'midi']), trackList: trackList(options.trackList)}, refs);
    },
    readme(value) { const refs = new References(); return run(6, refs.manifest(value), refs); },
    pack(options) {
      const refs = new References();
      const result = run<{manifest: Manifest; midi: number[]; readme: string; names: string[]}>(7,
        {...fields(options, ['rate', 'frames', 'offset', 'base', 'release', 'format', 'tracks']), take: take(options.take, true), session: refs.session(options.session)}, refs);
      const midi = new Uint8Array(result.midi);
      return {manifest: result.manifest, midi, entries: [
        {name: result.names[0], data: options.wav}, {name: result.names[1], data: midi},
        {name: result.names[2], data: JSON.stringify(result.manifest, null, 2) + '\n'}, {name: result.names[3], data: result.readme},
      ]};
    },
  };
}
