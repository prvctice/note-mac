/* Recording-journal host effects. Rust owns event/source state, capture policy,
   frame math and pre-roll. This adapter only reads platform objects, preserves
   exposed object identity and measures the existing Web Audio output chain. */
import type {TakeLog, TakeLogHost, TakeLogSettings, TakeEvent, TakeSession, FramedEvent, SessionGrid} from './take-log.js';
import type {Looper} from './note-looper.js';
import type {KeySignature} from './note-session.js';

export interface RustTakeLogCore {
  memory: WebAssembly.Memory;
  note_take_log_version(): number;
  note_take_log_new(): number;
  note_take_log_free(id: number): void;
  note_take_log_open(id: number): number;
  note_take_log_request(id: number): number;
  note_take_log_input(id: number, bytes: number): number;
  note_take_log_step(id: number): number;
  note_take_log_failed(id: number): number;
  note_take_log_output(id: number): number;
  note_take_log_output_len(id: number): number;
  note_take_log_request_free(id: number): void;
}
const FUNCTIONS = ['note_take_log_version','note_take_log_new','note_take_log_free','note_take_log_open',
  'note_take_log_request','note_take_log_input','note_take_log_step','note_take_log_failed',
  'note_take_log_output','note_take_log_output_len','note_take_log_request_free'] as const;
export function readRustTakeLogCore(exports: WebAssembly.Exports): RustTakeLogCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust take journal is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust take journal is missing its memory.');
  const core = exports as unknown as RustTakeLogCore;
  if (core.note_take_log_version() !== 1) throw new Error('Rust take journal has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustTakeLog extends TakeLog { readonly backend: 'rust'; dispose(): void }
export interface RustTakeLogBackend { readonly backend: 'rust'; create(host: TakeLogHost): RustTakeLog }
type Wire = Record<string, unknown>;
type Action = {kind: string; value?: unknown};
type Reply = {kind: string; value?: unknown};
const none: Reply = {kind: 'none'};
const result = (kind: string, value?: unknown): Reply => ({kind, value});
const eventFields = ['on','midi','vel','cc','value','bend','keyUp','track','inst'] as const;

// The wire preserves isolated UTF-16 units while native Rust strings stay UTF-8.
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
function encode(_key: string, value: unknown): unknown {
  if (typeof value === 'string') return wireString(value);
  if (typeof value === 'number' && (!Number.isFinite(value) || Object.is(value, -0))) return {__noteJournalNumber: String(Object.is(value, -0) ? '-0' : value)};
  return value;
}
function decode(_key: string, value: unknown): unknown {
  if (typeof value === 'string') return hostString(value);
  if (value && typeof value === 'object' && '__noteJournalNumber' in value) {
    const number = String((value as Wire).__noteJournalNumber);
    return number === 'inf' ? Infinity : number === '-inf' ? -Infinity : Number(number);
  }
  return value;
}
function opaque(value: unknown): unknown {
  if (value === undefined) return {kind: 'undefined'};
  if (value === null) return {kind: 'null'};
  if (typeof value === 'number') return {kind: 'number', value: Object.is(value, -0) ? '-0' : String(value)};
  if (typeof value === 'boolean') return {kind: 'bool', value};
  if (typeof value === 'string') return {kind: 'text', value: Array.from({length: value.length}, (_, i) => value.charCodeAt(i))};
  return {kind: 'reference', value: {id: 0, truthy: !!value}};
}
interface Context {
  settings?: TakeLogSettings;
  loop?: Partial<Looper> | null;
  infoLoop?: Partial<Looper> | null;
  key?: KeySignature | null;
  scene?: TakeSession['scene'];
  scale?: unknown;
  finish?: TakeSession | null;
  target?: TakeSession | null;
  held?: Generator<{midi: number; owner: string}>;
}
function* heldNotes(held: ReadonlyMap<number, {voices: ReadonlyMap<string, unknown>}>): Generator<{midi: number; owner: string}> {
  // Map iterators stay live across yielded note callbacks, as Map.forEach did.
  for (const [midi, note] of held) for (const owner of note.voices.keys()) yield {midi, owner};
}

export function createRustTakeLogBackend(exports: WebAssembly.Exports): RustTakeLogBackend {
  const core = readRustTakeLogCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function create(host: TakeLogHost): RustTakeLog {
    const id = core.note_take_log_new(), delays: Record<number, number> = {};
    if (!id) throw new Error('Rust take journal could not allocate its state.');
    let session: TakeSession | null = null, disposed = false;
    const check = (): void => { if (disposed) throw new Error('The Rust take journal has been disposed.'); };
    function effect(action: Action, c: Context): Reply {
      const value = action.value;
      switch (action.kind) {
        case 'hasClock': return result('bool', !!host.ctx());
        case 'clock': return result('number', host.ctx()!.currentTime);
        case 'parse': return result('owner', host.Transport.parse(value as string));
        case 'instrument': return result('text', host.instrumentFor(value as string));
        case 'initialTempo': return result('number', host.settings().bpm);
        case 'captureSettings': c.settings = host.settings(); return none;
        case 'captureLoop': c.loop = host.looper(); return none;
        case 'captureTempo': return result('number', host.Transport.clampTempo(c.settings!.bpm));
        case 'captureTiming': return result('timing', {loop: c.loop ? {state: c.loop.state} : null});
        case 'captureLength': return result('number', Number(c.loop!.length));
        case 'captureBeat': return result('maybeNumber', c.loop!.beat ?? null);
        case 'capturePhase': return result('phase', {beat: Number(c.loop!.beat), length: Number(c.loop!.length)});
        case 'captureKeyInputs': return result('keyInputs', {root: c.settings!.root, scale: String(c.settings!.scale)});
        case 'keySignature': {
          const v = value as {root: number; mode: string | null};
          c.key = host.Session.keySignature(v.root, v.mode === null ? undefined : v.mode);
          return result('key', c.key && {root: c.key.root, mode: c.key.mode, name: c.key.name, sf: c.key.sf, mi: c.key.mi});
        }
        case 'scene': {
          c.scene = host.scene();
          return result('scene', {id: c.scene.id, name: c.scene.name, look: c.scene.look});
        }
        case 'presentation': {
          const settings = c.settings!, instruments = host.instruments.map(i => ({id: i.id, name: i.name}));
          c.scale = settings.scale;
          return result('presentation', {root: settings.root, scale: opaque(c.scale), snap: settings.scaleMode === 'scale', instrument: settings.instrument, instruments});
        }
        case 'loopInfo': c.infoLoop = host.looper(); return result('loop', c.infoLoop ? {layerCount: c.infoLoop.layerCount} : null);
        case 'loopInfoValues': return result('loop', {length: c.infoLoop!.length, layerCount: c.infoLoop!.layerCount});
        case 'release': return result('text', host.release());
        case 'publishSession': {
          const s = value as TakeSession;
          s.key = c.key!; s.scene = c.scene!; s.scale.scale = c.scale;
          // A negative/fractional root indexed the old root table as undefined.
          if (s.scale.root === null) s.scale.root = undefined as unknown as string;
          if (s.loop) s.loop = {beats: s.loop.beats, layers: s.loop.layers};
          session = s;
          return none;
        }
        case 'clearSession': session = null; return none;
        case 'loopForBeat': c.loop = host.looper(); return result('bool', !!c.loop);
        case 'currentGrid': return result('bool', !!session && !session.grid);
        case 'loopRecording': return result('bool', c.loop!.state === 'recording');
        case 'transportGrid': { const g = host.transport.grid(); return result('beatGrid', g ? {meter: g.meter} : null); }
        case 'captureGridTarget': c.target = session; return none;
        case 'settingsTempo': return result('number', host.settings().bpm);
        case 'clampTempo': return result('number', host.Transport.clampTempo(value as number));
        case 'setLoopGrid': c.target!.grid = value as SessionGrid; return none;
        case 'setFinishClock': {
          const clock = value as {rate: number; delay: number};
          c.finish!.sampleRate = clock.rate; c.finish!.busDelayFrames = clock.delay; return none;
        }
        case 'finishLoop': return result('bool', !c.finish!.loop);
        case 'finishGrid': {
          const g = c.finish!.grid;
          return result('grid', g && 'downbeat' in g ? {source: g.source, downbeat: g.downbeat, bar: g.bar} : null);
        }
        case 'setLoop': {
          const v = value as TakeSession['loop'];
          c.finish!.loop = v ? {beats: v.beats, layers: v.layers} : v; return none;
        }
        case 'setPreRoll': c.finish!.grid = value as TakeSession['grid']; return none;
        case 'nextHeld': return result('held', c.held!.next().value ?? null);
        default: throw new Error('Rust take journal returned an unknown host effect: ' + action.kind);
      }
    }
    function run(command: Wire, context: Context = {}): unknown {
      check();
      const request = core.note_take_log_request(id);
      if (!request) throw new Error('Rust take journal could not allocate its command.');
      let input: unknown = {command};
      try {
        for (;;) {
          check();
          const bytes = encoder.encode(JSON.stringify(input, encode));
          const pointer = core.note_take_log_input(request, bytes.length);
          new Uint8Array(core.memory.buffer, pointer, bytes.length).set(bytes);
          if (core.note_take_log_step(request) !== 1) throw new Error('Rust take journal could not decode its command or host reply.');
          const action = JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,
            core.note_take_log_output(request), core.note_take_log_output_len(request))), decode) as Action;
          if (action.kind === 'disposed') throw new Error('The Rust take journal has been disposed.');
          if (action.kind === 'typeError') throw new TypeError(action.value as string);
          if (action.kind === 'complete') {
            const out = action.value as {kind: string; value?: unknown};
            return out.value;
          }
          try { input = {reply: effect(action, context)}; }
          catch (error) {
            if (disposed || !core.note_take_log_failed(request)) throw error;
            session = null; input = {reply: none};
          }
        }
      } finally { core.note_take_log_request_free(request); }
    }
    function note(on: boolean, midi: number, velocity: number, owner?: string, at?: number): void {
      run({kind: 'note', on, midi, velocity, owner, at});
    }
    function control(cc: number, value: number): void { run({kind: 'control', cc, value}); }
    function keyUp(midi: number): void { run({kind: 'keyUp', midi}); }
    function bend(semitones: number): void { run({kind: 'bend', semitones}); }
    async function busDelay(rate: number): Promise<number> {
      check();
      if (delays[rate] != null) return delays[rate];
      try {
        const ctx = new host.OfflineContext!(1, Math.round(rate * .05), rate), b = ctx.createBuffer(1, 1, rate), src = ctx.createBufferSource();
        const comp = ctx.createDynamicsCompressor(), guard = host.outputGuard!(ctx);
        let at = 0;
        b.getChannelData(0)[0] = .3; src.buffer = b; comp.threshold.value = 0; comp.ratio.value = 1;
        src.connect(comp); comp.connect(guard); guard.connect(ctx.destination); src.start(0);
        const out = (await ctx.startRendering()).getChannelData(0);
        for (let i = 1; i < out.length; i++) if (Math.abs(out[i]) > Math.abs(out[at])) at = i;
        return delays[rate] = at;
      } catch (_) { return delays[rate] = Math.round(rate * .006) + 192; }
    }
    return {
      backend: 'rust',
      begin() { run({kind: 'begin'}); },
      abort() { run({kind: 'abort'}); session = null; },
      get open() { return !disposed && !!core.note_take_log_open(id); },
      closeHeld(held) { run({kind: 'closeHeld'}, {held: heldNotes(held)}); },
      end() {
        const out = run({kind: 'end'}) as {events: TakeEvent[]; bpm: number};
        const result = {events: out.events, session, bpm: out.bpm}; session = null; return result;
      },
      note, control, keyUp, bend,
      loopBeat(when, beat) { run({kind: 'loopBeat', when, beat}); },
      finish(events, pcm, value, delay) {
        const list = events.map(e => {
          const event: Wire = {at: e.at, src: e.src};
          for (const key of eventFields) if (e[key] !== undefined) event[key] = e[key];
          return event;
        });
        return run({kind: 'finish', events: list, pcm: {...pcm, delay}, hasSession: !!value}, {finish: value}) as FramedEvent[];
      },
      busDelay,
      get session() { return session; },
      destination: {
        name: 'take-log',
        voiceOn: e => note(true, e.midi, e.velocity, e.owner, (e.voice as {startAt?: number}).startAt),
        voiceOff: e => note(false, e.midi, 0, e.owner, e.at),
        bend: e => bend(e.semitones), keyUp: e => keyUp(e.midi), pedal: e => control(64, e.value),
      },
      dispose() { if (disposed) return; disposed = true; session = null; core.note_take_log_free(id); },
    };
  }
  return {backend: 'rust', create};
}
