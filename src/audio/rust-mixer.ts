/* Browser object reads, audio graph writes and UI events for the shared mixer.
   Rust owns shape/value policy and the order of application changes. */
import type {MixerShape} from './mixer-shape.js';
import type {Mixer, MixerHost} from './mixer.js';
import type {StripValues, MixerValues, ChannelId} from './audio-engine.js';
import {NoteTransport} from './audio-transport.js';
import {trackCount, trackIds, trackChannel} from '../core/tracks.js';
export interface RustMixerCore {
  memory: WebAssembly.Memory;
  note_mixer_version(): number;
  note_mixer_new(): number;
  note_mixer_free(id: number): void;
  note_mixer_request(owner: number): number;
  note_mixer_input(id: number, bytes: number): number;
  note_mixer_step(id: number): number;
  note_mixer_output(id: number): number;
  note_mixer_output_len(id: number): number;
  note_mixer_request_free(id: number): void;
  note_mixer_gain(db: number): number;
  note_mixer_range(key: number, upper: number): number;
  note_mixer_band(band: number, field: number): number;
  note_mixer_ramp(): number;
  note_mixer_route(tracks: number, kind: number, track: number, trackNumber: number, armed: number, armedNumber: number): number;
}
const FUNCTIONS = ['note_mixer_version','note_mixer_new','note_mixer_free','note_mixer_request','note_mixer_input','note_mixer_step',
  'note_mixer_output','note_mixer_output_len','note_mixer_request_free','note_mixer_gain','note_mixer_range','note_mixer_band','note_mixer_ramp','note_mixer_route'] as const;
export function readRustMixerCore(exports: WebAssembly.Exports): RustMixerCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust mixer is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust mixer is missing its memory.');
  const core = exports as unknown as RustMixerCore;
  if (core.note_mixer_version() !== 1) throw new Error('Rust mixer has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustMixer extends Mixer { readonly backend: 'rust'; dispose(): void }
export interface RustMixerBackend { shape(tracks?: number): MixerShape; create(host: MixerHost): RustMixer }
type Wire = {kind: string; value?: unknown};
interface Context {
  refs: unknown[];
  settings?: ReturnType<MixerHost['settings']>;
  valuesMethod?: MixerShape['values'];
  emitMethod?: MixerHost['emit'];
  setMethod?: Mixer['set'];
}
const none: Wire = {kind: 'none'};
const reply = (kind: string, value: unknown): Wire => ({kind, value});
const keyNames = ['level','pan','low','mid','high'] as const;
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
const context = (): Context => ({refs: [undefined]});
const reference = (c: Context, value: unknown): number => c.refs.push(value) - 1;
export function createRustMixerBackend(exports: WebAssembly.Exports): RustMixerBackend {
  const core = readRustMixerCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function run(owner: number, command: Wire, c: Context, effect: (action: Wire, c: Context) => Wire, check = (): void => {}): unknown {
    check(); const request = core.note_mixer_request(owner);
    if (!request) throw new Error('The Rust mixer has been disposed.');
    let input: unknown = {command};
    try {
      for (;;) {
        check();
        const bytes = encoder.encode(JSON.stringify(input, (_key, v: unknown) => typeof v === 'string' ? wireString(v) : v));
        const pointer = core.note_mixer_input(request, bytes.length);
        new Uint8Array(core.memory.buffer, pointer, bytes.length).set(bytes);
        if (core.note_mixer_step(request) !== 1) throw new Error('Rust mixer could not decode a command or host reply.');
        const action = JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer, core.note_mixer_output(request), core.note_mixer_output_len(request))),
          (_key, v: unknown) => typeof v === 'string' ? hostString(v) : v) as Wire;
        if (action.kind === 'complete') {
          const out = action.value as Wire;
          if (out.kind === 'value') return c.refs[out.value as number];
          if (out.kind === 'normalized') return Object.fromEntries(out.value as [string, StripValues][]);
          return out.value;
        }
        if (action.kind === 'failed') {
          const failure = action.value as Wire;
          throw new Error(failure.kind === 'unknownChannel' ? 'Unknown mixer channel: ' + failure.value : failure.kind === 'disposed' ? 'The Rust mixer has been disposed.' : 'Rust mixer received an invalid host reply.');
        }
        if (action.kind !== 'effect') throw new Error('Rust mixer did not produce an effect.');
        input = {reply: effect(action.value as Wire, c)};
      }
    } finally { core.note_mixer_request_free(request); }
  }
  function shapeEffect(action: Wire, c: Context): Wire {
    if (action.kind === 'object') {const value = c.refs[action.value as number]; return reply('bool', !!value && typeof value === 'object');}
    if (action.kind === 'number') {
      const v = action.value as {object: number; key: string}, value = (c.refs[v.object] as Record<string, unknown>)[v.key];
      return typeof value === 'number' ? reply('number', Object.is(value, -0) ? '-0' : String(value)) : {kind: 'ignore'};
    }
    if (action.kind === 'property') {
      const v = action.value as {object: number; channel: string}, value = c.refs[v.object];
      return reply('value', reference(c, value && (value as Record<string, unknown>)[v.channel]));
    }
    throw new Error('Rust mixer returned an unknown shape effect: ' + action.kind);
  }
  // These are shared and frozen just as the original engine's constants were.
  const bandTypes: readonly BiquadFilterType[] = ['lowshelf','peaking','highshelf'];
  function band(index: number): Readonly<{type: BiquadFilterType; frequency: number; Q?: number}> {
    const record: {type: BiquadFilterType; frequency: number; Q?: number} = {type: bandTypes[core.note_mixer_band(index, 2)], frequency: core.note_mixer_band(index, 0)};
    const q = core.note_mixer_band(index, 1); if (!Number.isNaN(q)) record.Q = q;
    return Object.freeze(record);
  }
  const bands: MixerShape['bands'] = Object.freeze({low: band(0), mid: band(1), high: band(2)});
  const ranges = Object.freeze(Object.fromEntries(keyNames.map((key, i) => [key, Object.freeze([core.note_mixer_range(i, 0), core.note_mixer_range(i, 1)])]))) as MixerShape['ranges'];
  const defaults = (channel: string): StripValues => run(0, {kind: 'defaults', value: channel === 'master' ? 'master' : ''}, context(), shapeEffect) as StripValues;
  const gain = (db: number): number => core.note_mixer_gain(db);
  const ramp = core.note_mixer_ramp();
  function shape(count?: number): MixerShape {
    const tracks = trackCount(count);
    if (tracks >= 2 ** 32) throw new RangeError('Invalid array length');
    const trackStrips = trackIds(tracks).map(trackChannel), strips = Object.freeze([...trackStrips, 'master']), channels = Object.freeze([...trackStrips, 'backing']);
    const values = (channel: string, patch?: unknown, base?: unknown): StripValues => {
      const c = context();
      return run(0, {kind: 'values', value: {shape: {tracks}, channel, patch: reference(c, patch), base: reference(c, base)}}, c, shapeEffect) as StripValues;
    };
    const normalize = (mixer: unknown): MixerValues => {
      const c = context();
      return run(0, {kind: 'normalize', value: {shape: {tracks}, mixer: reference(c, mixer)}}, c, shapeEffect) as MixerValues;
    };
    const channelFor = (owner?: string | null, armed?: number): ChannelId => {
      const parsed = NoteTransport.parse(owner || 'player');
      let route: number;
      if (parsed.kind === 'loop') {const track = parsed.track; route = core.note_mixer_route(tracks, 1, track ?? NaN, Number(typeof track === 'number'), NaN, 0);}
      else if (parsed.kind === 'demo') route = core.note_mixer_route(tracks, 2, NaN, 0, NaN, 0);
      else route = core.note_mixer_route(tracks, 0, NaN, 0, armed ?? NaN, Number(typeof armed === 'number'));
      return route === -1 ? 'backing' : trackChannel(route);
    };
    return Object.freeze({tracks, strips, channels, bands, ranges, defaults, values, normalize, gain, channelFor, RAMP: ramp});
  }
  function create(host: MixerHost): RustMixer {
    const {shape} = host, id = core.note_mixer_new();
    let disposed = false;
    const check = (): void => {if (disposed) throw new Error('The Rust mixer has been disposed.');};
    function effect(action: Wire, c: Context): Wire {
      const value = action.value;
      switch (action.kind) {
        case 'captureValues': c.valuesMethod = shape.values; return none;
        case 'captureEmit': c.emitMethod = host.emit; return none;
        case 'captureSet': c.setMethod = api.set; return none;
        case 'stored': {const mix = host.settings().mixer; return reply('value', reference(c, mix && (mix as Record<string, unknown>)[value as string]));}
        case 'get': return reply('value', reference(c, api.get(value as string)));
        case 'values': {const v = value as {channel: string; patch: number; base: number}; return reply('value', reference(c, Reflect.apply(c.valuesMethod!, shape, [v.channel, c.refs[v.patch], c.refs[v.base]])));}
        case 'captureSettings': c.settings = host.settings(); return none;
        case 'normalizeSettings': c.settings!.mixer = shape.normalize(c.settings!.mixer); return none;
        case 'store': {const v = value as {channel: string; values: number}; (c.settings!.mixer as Record<string, unknown>)[v.channel] = c.refs[v.values]; return none;}
        case 'save': host.save(); return none;
        case 'engine': {const v = value as {channel: string; values: number}; host.engine.setMixer(v.channel, c.refs[v.values] as StripValues); return none;}
        case 'publish': api.publish(value as string); return none;
        case 'set': {const v = value as {channel: string; patch: number}; Reflect.apply(c.setMethod!, api, [v.channel, c.refs[v.patch]]); return none;}
        case 'defaults': return reply('value', reference(c, shape.defaults(value as string)));
        case 'channels': return reply('channels', shape.strips);
        case 'emit': {const v = value as {channel: string; values: number}; Reflect.apply(c.emitMethod!, host, ['note-mixer', {channel: v.channel, values: c.refs[v.values]}]); return none;}
        default: throw new Error('Rust mixer returned an unknown application effect: ' + action.kind);
      }
    }
    const execute = (command: Wire, c = context()): unknown => run(id, command, c, effect, check);
    const api: RustMixer = {
      backend: 'rust', channels: shape.strips,
      get: channel => execute({kind: 'get', value: channel}) as StripValues,
      set(channel, patch) {const c = context(); return execute({kind: 'set', value: {channel, patch: reference(c, patch)}}, c) as StripValues;},
      reset: channel => {execute({kind: 'reset', value: channel || null});},
      meter: channel => {check(); return host.engine.meter(channel);},
      publish: channel => {execute({kind: 'publish', value: channel || null});},
      dispose() {if (!disposed) {disposed = true; core.note_mixer_free(id);}},
    };
    return api;
  }
  return {shape, create};
}
