/* The click (metronome.js), a DAW's, and the tempo it keeps. settings.metronomeOn (saved; every session opens with it
   off) enables it; whether it sounds is the transports' and the free clock's (runtime). Three states (state()):
     off       silent, the glyph dim.
     sounding  heard: on a running transport's grid (the tracks hand over their beats: loopClick), or, with nothing
               running, free at the current tempo (accent every bar).
     armed     enabled, nothing running and no free click: lit and still. ■ leaves it here; ▶ or ● brings the click
               back on the tracks' grid (an empty looper counts in a bar).
   A tap: off -> sounding (free unless a transport runs), sounding -> off, armed -> sounding free. A transport starting
   takes over from the free click at its first beat (the free one's clicks not yet sounded are dropped: no double, no
   gap). The click bus feeds monitoring only, never a take. The light (#metro-led) blinks with each click.

   The tempo: settings.bpm; tap tempo averages the last taps; the Display and
   the BPM chip show it (showTempo). Import-only (main.js creates it). */
import type {SessionStore, Timers} from '../core/host.js';
import type {TimerId, Transport, NoteTransportApi as TransportModule} from './audio-transport.js';
import type {Metronome, NoteMetronomeApi as MetronomeModule} from './metronome.js';
import type {Looper} from '../record/note-looper.js';

export type ClickState = 'off' | 'armed' | 'sounding';
/** A tap more than this long after the last starts a new tap tempo. */
export const TAP_RESET_MS = 2500;
/** Percent of the original monitor click, matching the Rust music settings default. */
export const DEFAULT_METRONOME_VOLUME = 25;

export interface ClickSettings { metronomeOn?: unknown; metronomeVolume?: number; bpm: number; countIn?: unknown }
export interface Classy { classList: {add(name: string): void; remove(name: string): void; toggle(name: string, on?: boolean): unknown} }
export interface Button extends Classy { setAttribute(name: string, value: string): void }

export interface ClickHost {
  Metronome: MetronomeModule;
  Transport: Pick<TransportModule, 'timing' | 'clampTempo'>;
  transport: Transport;
  ctx(): BaseAudioContext | null;
  /** The click bus (the engine's, monitoring only). */
  clickBus(): GainNode | undefined;
  looper(): Pick<Looper, 'beat'> | null | undefined;
  settings(): ClickSettings;
  save(): void;
  ensureAudio(): void;
  document: {getElementById(id: string): unknown};
  store: SessionStore;
  /** The readout's tempo. */
  showBpm(bpm: number): void;
  /** Each beat the tracks run through, before it may click (a take takes its bar 1 here). */
  loopBeat(when: number, beat: number): void;
  timers?: Timers;
  /** The free click's scheduler wake-ups (metronome.js's setTimer/clearTimer; default setInterval). */
  interval?: {set(fn: () => void, ms: number): TimerId; clear(id: TimerId): void};
  now?(): number;
}
export interface LoopTiming {
  click(when: number, accent: boolean, beat: number, count?: boolean): void;
  countIn(): number;
  cancel(now?: number): void;
  lookahead: number;
  lead: number;
  interval: number;
  meter(): number;
}
export interface Click {
  readonly backend?: 'rust';
  dispose?(): void;
  readonly metronome: Metronome;
  /** A beat of the tracks at audio time `when` (beat: its place in the loop). Sounded while the click is enabled;
      count: a count-in click, sounded whether the click is enabled or not. */
  loopClick(when: number, accent: boolean, beat: number, count?: boolean): void;
  /** The beat the click stands on while it sounds (the Display's metronome swings on it); null while it is silent. */
  beat(): number | null;
  state(): ClickState;
  /** Enabled: armed until a transport runs (no free click). */
  start(): void;
  stop(): void;
  tap(): void;
  set(on: boolean): void;
  /** #metro-toggle and #rail-metronome, and the session's metronomeOn. */
  sync(): void;
  /** The audio graph was just built: an enabled click starts. */
  started(): void;
  showTempo(): void;
  tapTempo(): void;
  setTempo(bpm: number): void;
  /** A tempo the player is choosing (a drag on the figure): shown at once, saved on release (the host's save). */
  requestTempo(bpm: number): void;
  /** The tempo every surface shows (the website: settings.bpm; the desktop: the engine's, or a request it has not
      answered yet). */
  tempo(): number;
  /** The count-in's one owner (bars): settings.countIn on the website, the engine's on the desktop. onChange (the
      desktop's): the shown value changed, a request included (settings.countIn, its saved cache, follows the engine
      only; the website's settings.countIn is the value, and its store notification says so). */
  readonly countIn: {value(): number; set(bars: number): void; onChange?(fn: () => void): () => void};
  /** Monitor click and count-in volume, independent of the song. */
  readonly volume: {value(): number; set(percent: number): void; onChange?(fn: () => void): () => void};
  /** What the looper schedules its clicks and count-in with (the instrument's loopTiming). */
  loopTiming(): LoopTiming;
}

export interface ClickBackend { readonly backend: 'rust'; create(host: ClickHost): Click; nextCountIn(bars: number): number; validCountIn(bars: number): boolean }
let backend: ClickBackend | null = null, started = false;
export function installRustClickController(value: ClickBackend): void {
  if (started) throw new Error('The Rust click controller must load before the instrument starts.');
  if (!value || value.backend !== 'rust' || typeof value.create !== 'function' || typeof value.nextCountIn !== 'function' || typeof value.validCountIn !== 'function') throw new Error('A Rust click controller is required.');
  backend = value;
}
export function clickControllerBackend(): 'rust' {
  if (!backend) throw new Error('The Rust click controller is not initialized.');
  return backend.backend;
}
export function nextCountIn(bars: number): number {
  if (!backend) throw new Error('The Rust click controller is not initialized.');
  return backend.nextCountIn(bars);
}
export function validCountIn(bars: number): boolean {
  if (!backend) throw new Error('The Rust click controller is not initialized.');
  return backend.validCountIn(bars);
}
export function createClick(host: ClickHost): Click {
  if (!backend) throw new Error('The Rust click controller is not initialized.');
  started = true;
  return backend.create(host);
}
