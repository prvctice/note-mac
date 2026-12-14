/* NOTE's transport: the one home of the audio-clock scheduling constants, the tempo range, and the host
   queue that the loop (note-looper.js) and the metronome (metronome.js) schedule through
   ("a tale of two clocks": timers wake early, every event carries its exact audio time).

   NoteTransport.timing      LOOKAHEAD, TICK_MS, LEAD, PREBUILD, STALE, START, CLICK_AHEAD (below)
   NoteTransport.clampTempo(bpm), TEMPO {min, max}
   NoteTransport.queue({clock})  time-ordered host queue
   NoteTransport.create({clock, ready, voice, start, stop, grid, tempo}) -> transport
     noteOn(owner, midi, vel, at)   builds the voice now if `at` is far enough ahead (voice(owner, midi, vel, at)),
                                    then runs start(owner, midi, vel, voice, at) when the clock gets there; a built
                                    voice that start() does not adopt (returns false) is stopped
     noteOff(owner, midi, at)       runs stop(owner, midi, at) at its time
     schedule(owner, at, run, drop) any callback on the clock; cancel(owner, now) runs what is due and drops the rest
     canceller(owner)               now => cancel(owner, now), the shape the looper takes
     grid()                         a score's beat grid {start, bpm, meter} (none in the app: null); tempo() the clamped tempo
   Owners: 'player', 'demo', 'metronome', and per track 'loop:0', 'loop:1' (owner(kind, track)). An owner is a scope
   for what it names and everything under it: cancel('loop') drops both tracks, cancel('loop:1') only Track 2.
     NoteTransport.owner(kind, track) -> 'kind:track' ('kind' when track is null)
     NoteTransport.parse(owner)       -> {kind, track} (track null when the owner has none)
     NoteTransport.owns(scope, owner) -> true when owner is scope or under it

   An ES module: everything that schedules on the audio clock imports it. */

/** A timer handle: whatever the setTimer a queue was given returns (setTimeout's by default). */
export type TimerId = ReturnType<typeof setTimeout>;
/** A score's beat grid: its first beat on the audio clock, tempo and beats per bar. */
export interface BeatGrid { start: number; bpm: number; meter: number }
/** A voice built ahead of its start: start() adopts it, or it is stopped. */
export interface BuiltVoice { stop(): void }

export interface TransportTiming { LOOKAHEAD: number; TICK_MS: number; LEAD: number; PREBUILD: number; STALE: number; START: number; CLICK_AHEAD: number }
let timing: Readonly<TransportTiming>;
/** The tempo range: plain numbers, the Rust transport's TEMPO_MIN and TEMPO_MAX, set when it is installed. (Not read by
    clamping ±Infinity on each read: WebKit's JavaScriptCore, the desktop app's web view, hands an infinite argument to a
    WebAssembly export from a module's getter as something below the range, so the old getters read 40 for both.) */
export interface TempoRange { readonly min: number; readonly max: number }
let TEMPO: TempoRange = Object.freeze({min: NaN, max: NaN});
const clampTempo = (bpm: number): number => requiredBackend().clampTempo(bpm);
const owner = (kind: string, track?: number | null): string => track == null ? kind : kind + ':' + track;
function parse(name: string): {kind: string; track: number | null} {
  const i = String(name).indexOf(':');
  return i < 0 ? {kind:String(name), track:null} : {kind:name.slice(0, i), track:Number(name.slice(i + 1))};
}
const owns = (scope: string, name: unknown): boolean => name === scope || (typeof name === 'string' && name.startsWith(scope + ':'));

export interface QueueOptions {
  clock(): number;
  setTimer?(run: () => void, ms: number): TimerId;
  clearTimer?(id: TimerId | null): void;
}
export interface Queue {
  add(when: number, owner: string, run: () => void, drop?: () => void): void;
  cancel(owner: string, now?: number): void;
  readonly size: number;
  readonly backend?: 'rust';
  dispose?(): void;
}
export interface TransportOptions<V extends BuiltVoice> extends QueueOptions {
  ready?(): void;
  voice(owner: string, midi: number, velocity: number, at: number): V;
  start(owner: string, midi: number, velocity: number, voice: V | null, at?: number): boolean | void;
  stop(owner: string, midi: number, at?: number): void;
  grid?(): BeatGrid | null | undefined;
  tempo?(): number;
}
export interface Transport {
  noteOn(owner: string, midi: number, velocity: number, at?: number): void;
  noteOff(owner: string, midi: number, at?: number): void;
  cancel(owner: string, now?: number): void;
  schedule(owner: string, at: number, run: () => void, drop?: () => void): void;
  canceller(owner: string): (now?: number) => void;
  grid(): BeatGrid | null;
  tempo(): number;
  readonly timing: typeof timing;
  readonly size: number;
  readonly backend?: 'rust';
  dispose?(): void;
}
export interface TransportBackend {
  readonly timing: Readonly<TransportTiming>;
  readonly tempo: TempoRange;
  clampTempo(bpm: number): number;
  queue(options: QueueOptions): Queue;
  create<V extends BuiltVoice>(options: TransportOptions<V>): Transport;
}
let backend: TransportBackend | null = null, started = false;
/** Installed by the Rust entry before any app transport or queue is created. */
export function installRustTransport(next: TransportBackend): void {
  if (started) throw new Error('The Rust transport must load before the instrument starts.');
  if (!(Number.isFinite(next.tempo?.min) && Number.isFinite(next.tempo?.max) && next.tempo.min < next.tempo.max)) throw new Error('The Rust transport has no tempo range.');
  backend = next; timing = next.timing; TEMPO = Object.freeze({min: next.tempo.min, max: next.tempo.max});
}
function requiredBackend(): TransportBackend {
  if (!backend) throw new Error('The Rust transport is not initialized.');
  return backend;
}
// Stable functions: a queue made while a module evaluates keeps this identity.
function queue(options: QueueOptions): Queue { const core = requiredBackend(); started = true; return core.queue(options); }
function create<V extends BuiltVoice>(options: TransportOptions<V>): Transport {
  const core = requiredBackend(); started = true; return core.create(options);
}
const NoteTransport = {get timing() { return requiredBackend().timing; }, get TEMPO() { requiredBackend(); return TEMPO; }, clampTempo, queue, create, owner, parse, owns};
export type NoteTransportApi = typeof NoteTransport;

export {timing, TEMPO, clampTempo, queue, create, owner, parse, owns, NoteTransport};
