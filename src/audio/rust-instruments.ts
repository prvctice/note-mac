/* Host effects for the shared instrument-selection controller. The existing
   settings and looper objects retain their identity; Rust decides each read,
   write, preparation and deferred follow in the original callback order. */
import type {InstrumentSelection, InstrumentsHost, InstrumentSettings, SoundKey} from './instruments.js';
import type {Looper} from '../record/note-looper.js';
import {trackCount} from '../core/tracks.js';

export interface RustInstrumentsCore {
  memory: WebAssembly.Memory;
  note_instruments_version(): number;
  note_instruments_buffer(owner: number): number;
  note_instruments_input(id: number, bytes: number): number;
  note_instruments_new(buffer: number): number;
  note_instruments_free(id: number): void;
  note_instruments_step(buffer: number): number;
  note_instruments_output(buffer: number): number;
  note_instruments_output_len(buffer: number): number;
  note_instruments_buffer_free(buffer: number): void;
}
const FUNCTIONS = ['note_instruments_version','note_instruments_buffer','note_instruments_input','note_instruments_new',
  'note_instruments_free','note_instruments_step','note_instruments_output','note_instruments_output_len','note_instruments_buffer_free'] as const;
export function readRustInstrumentsCore(exports: WebAssembly.Exports): RustInstrumentsCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust instruments are missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust instruments are missing their memory.');
  const core = exports as unknown as RustInstrumentsCore;
  if (core.note_instruments_version() !== 1) throw new Error('Rust instruments have an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustInstrumentSelection extends InstrumentSelection { readonly backend: 'rust'; dispose(): void }
type Wire = {kind: string; value?: unknown};
type TrackLooper = Required<Pick<Looper, 'instrument' | 'setInstrument'>> & Pick<Looper, 'armed'>;
type LoopSlot = 'selection' | 'keep' | 'query';
interface Context {
  loops: Partial<Record<LoopSlot, TrackLooper | null>>;
  settings?: InstrumentSettings;
  stash?: Record<string, unknown>;
  stashName?: string;
  incoming?: Record<string, unknown>;
  prepareReceiver?: InstrumentsHost['engine'];
  prepare?: InstrumentsHost['engine']['prepare'];
  references: Map<number, unknown>;
  nextReference: number;
}
const none: Wire = {kind: 'none'};
const reply = (kind: string, value: unknown): Wire => ({kind, value});
const soundKeys: readonly SoundKey[] = ['attackMs','releaseMs','brightness','reverb'];
// Strings crossing the JSON transport preserve isolated UTF-16 code units.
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
  return value.replace(/\ufdd0(e|u[0-9a-f]{4})/g, (_match, code: string) => code === 'e' ? '\ufdd0' : String.fromCharCode(parseInt(code.slice(1), 16)));
}
function field(value: unknown, context: Context): Wire {
  if (value === undefined) return {kind: 'undefined'};
  if (value === null) return {kind: 'null'};
  if (typeof value === 'number') return reply('number', Object.is(value, -0) ? '-0' : String(value));
  if (typeof value === 'boolean') return reply('bool', value);
  if (typeof value === 'string') return reply('text', Array.from({length: value.length}, (_, i) => value.charCodeAt(i)));
  const id = ++context.nextReference; context.references.set(id, value);
  return reply('reference', {id, truthy: !!value});
}
function readField(value: Wire, context: Context): unknown {
  switch (value.kind) {
    case 'undefined': return undefined;
    case 'null': return null;
    case 'number': return value.value === 'inf' ? Infinity : value.value === '-inf' ? -Infinity : Number(value.value);
    case 'bool': return value.value;
    case 'text': return (value.value as number[]).map(unit => String.fromCharCode(unit)).join('');
    case 'reference': return context.references.get((value.value as {id: number}).id);
    default: throw new Error('Rust instruments returned an unknown sound value.');
  }
}
export function createRustInstrumentsBackend(exports: WebAssembly.Exports): (host: InstrumentsHost) => RustInstrumentSelection {
  const core = readRustInstrumentsCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function write(buffer: number, value: unknown): void {
    const bytes = encoder.encode(JSON.stringify(value, (_key, v: unknown) => typeof v === 'string' ? wireString(v) : v));
    const pointer = core.note_instruments_input(buffer, bytes.length);
    new Uint8Array(core.memory.buffer, pointer, bytes.length).set(bytes);
  }
  function read(buffer: number): Wire {
    return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer, core.note_instruments_output(buffer), core.note_instruments_output_len(buffer))),
      (_key, v: unknown) => typeof v === 'string' ? hostString(v) : v) as Wire;
  }
  return function create(host: InstrumentsHost): RustInstrumentSelection {
    const {Instruments} = host, tracks = trackCount(host.tracks);
    if (tracks >= 2 ** 32) throw new RangeError('Invalid array length');
    const setup = core.note_instruments_buffer(0);
    let id: number;
    try {
      write(setup, {tracks, catalog: {fallback: Instruments.FALLBACK, voices: Instruments.list.map(v => ({id: v.id,
        name: v.name, samples: v.samples, minAttackMs: v.minAttackMs,
        defaults: v.soundDefaults ? soundKeys.map(key => v.soundDefaults![key]) : null}))}});
      id = core.note_instruments_new(setup);
    } finally { core.note_instruments_buffer_free(setup); }
    if (!id) throw new Error('Rust instrument selection could not allocate its state.');
    let disposed = false;
    const check = (): void => { if (disposed) throw new Error('The Rust instrument selection has been disposed.'); };
    const context = (): Context => ({loops: {}, references: new Map(), nextReference: 0});
    function effect(action: Wire, c: Context): Wire {
      const value = action.value;
      switch (action.kind) {
        case 'captureLoop': {
          const loop = host.looper();
          c.loops[value as LoopSlot] = loop && loop.instrument && loop.setInstrument ? loop as TrackLooper : null;
          return reply('bool', !!c.loops[value as LoopSlot]);
        }
        case 'armed': return reply('value', field(c.loops[value as LoopSlot]!.armed, c));
        case 'track': {
          const v = value as {slot: LoopSlot; track: Wire};
          const found = c.loops[v.slot]!.instrument(readField(v.track, c) as number);
          return found === undefined ? {kind: 'undefined'} : reply('optionalText', found);
        }
        case 'setTrack': {
          const v = value as {slot: LoopSlot; track: Wire; id: string};
          c.loops[v.slot]!.setInstrument(readField(v.track, c) as number, v.id); return none;
        }
        case 'captureSettings': c.settings = host.settings(); return none;
        case 'selected': return reply('text', c.settings!.instrument);
        case 'currentSelected': return reply('text', host.settings().instrument);
        case 'releasePlayer': host.releasePlayer(); return none;
        case 'ensureSounds': c.settings!.instrumentSounds = c.settings!.instrumentSounds || {}; return none;
        case 'captureStash': c.stash = c.settings!.instrumentSounds!; c.stashName = c.settings!.instrument; return none;
        case 'readSound': return reply('value', field(c.settings![value as SoundKey], c));
        case 'stash': c.stash![c.stashName!] = Object.fromEntries((value as Wire[]).map((v, index) => [soundKeys[index], readField(v, c)])); return none;
        case 'storedSound': c.incoming = c.settings!.instrumentSounds![value as string] as Record<string, unknown>; return reply('bool', !!c.incoming);
        case 'defaultSound': c.incoming = Instruments.soundDefaults(value as string, host.defaults) as Record<string, unknown>; return none;
        case 'readIncoming': return reply('value', field(c.incoming![value as SoundKey], c));
        case 'writeSound': {const v = value as {key: SoundKey; value: Wire}; (c.settings! as Record<string, unknown>)[v.key] = readField(v.value, c); return none;}
        case 'selectSetting': c.settings!.instrument = value as string; return none;
        case 'resolveName': return reply('text', Instruments.resolve(value).name);
        case 'resolveSamples': return reply('bool', !!Instruments.resolve(value).samples);
        case 'has': return reply('bool', Instruments.has(value));
        case 'sound': host.sound(value as string); return none;
        case 'engineSelect': host.engine.selectInstrument(value as string); return none;
        case 'applyMinimums': Instruments.applyMinimums(c.settings!); return none;
        case 'save': host.save(); return none;
        case 'refresh': host.refreshControls(); return none;
        case 'ensureAudio': host.ensureAudio(); return none;
        case 'status': host.status(value as string); return none;
        case 'range': {const {low, high} = host.range(); return reply('range', [field(low, c), field(high, c)]);}
        case 'root': return reply('value', field(host.settings().root || 0, c));
        case 'beginPrepare': c.prepareReceiver = host.engine; c.prepare = c.prepareReceiver.prepare; return reply('bool', true);
        case 'parse': return reply('value', field(host.Transport.parse(value as string).track, c));
        case 'queueFollow': Promise.resolve().then(() => {
          if (disposed) return;
          const out = run({kind: 'followNow'});
          if (out.kind === 'select') api.select(out.value as string);
        }); return none;
        default: throw new Error('Rust instruments returned an unknown host effect: ' + action.kind);
      }
    }
    function step(buffer: number, input: unknown): Wire {
      check(); write(buffer, input);
      if (core.note_instruments_step(buffer) !== 1) throw new Error('Rust instruments could not decode a command or host reply.');
      const action = read(buffer);
      if (action.kind === 'failed') throw new Error(action.value === 'disposed' ? 'The Rust instrument selection has been disposed.' : 'Rust instruments received an invalid host reply.');
      return action;
    }
    function run(command: Wire): Wire {
      check(); const buffer = core.note_instruments_buffer(id), c = context();
      let input: unknown = {command};
      try {
        for (;;) {
          const action = step(buffer, input);
          if (action.kind === 'complete') return action.value as Wire;
          if (action.kind !== 'effect') throw new Error('Rust instruments did not produce an effect.');
          input = {reply: effect(action.value as Wire, c)};
        }
      } finally { core.note_instruments_buffer_free(buffer); }
    }
    async function runAsync(command: Wire): Promise<boolean> {
      check(); const buffer = core.note_instruments_buffer(id), c = context();
      let input: unknown = {command};
      try {
        for (;;) {
          const action = step(buffer, input);
          if (action.kind === 'complete') {
            const out = action.value as Wire;
            return out.kind === 'select' ? api.select(out.value as string) : out.value as boolean;
          }
          if (action.kind !== 'effect') throw new Error('Rust instruments did not produce an effect.');
          const operation = action.value as Wire;
          if (operation.kind === 'prepare') {
            const v = operation.value as {low: Wire; high: Wire};
            let ready = true;
            try { await Reflect.apply(c.prepare!, c.prepareReceiver, [readField(v.low, c) as number, readField(v.high, c) as number, {quiet: true}]); }
            catch (_) { ready = false; }
            input = {reply: reply('bool', ready)};
          } else if (operation.kind === 'beginPrepare') {
            // This read is part of the original try/await prepare expression.
            try { input = {reply: effect(operation, c)}; }
            catch (_) { input = {reply: reply('bool', false)}; }
          } else input = {reply: effect(operation, c)};
        }
      } finally { core.note_instruments_buffer_free(buffer); }
    }
    const api: RustInstrumentSelection = {
      backend: 'rust',
      select: value => runAsync({kind: 'select', value}),
      setTrackInstrument: (track, id) => runAsync({kind: 'setTrack', value: {track: field(track, context()), id}}),
      trackInstrument: track => run({kind: 'track', value: field(track, context())}).value as string,
      armedInstrument: () => run({kind: 'armed'}).value as string | null,
      keepTrackInstruments: value => { run({kind: 'keep', value}); },
      instrumentFor: value => run({kind: 'forOwner', value}).value as string,
      instrumentsInUse: () => run({kind: 'inUse'}).value as string[],
      usesPianoSamples: () => run({kind: 'usesSamples'}).value as boolean,
      followArmedTrack: () => { run({kind: 'follow'}); },
      dispose() { if (!disposed) { disposed = true; core.note_instruments_free(id); } },
    };
    return api;
  };
}
