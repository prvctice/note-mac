/* The click, a DAW's: it sounds only while a transport runs, on that transport's grid, scheduled on the audio
   clock (sample-accurate) through the transport's look-ahead. Two transports drive it:
     the tracks (note-looper.js): the looper hands over every whole beat with its time and accent (its click
       option), on the same look-ahead as its notes; at(t, accent, 'loop') sounds it, and the looper's cancel
       ('loop' scope) drops whatever has not sounded on stop, locate or undo.
     a score's grid (transport.grid(); the app sets none): start() follows it (phase, tempo, meter) with its own
       look-ahead scheduler (TICK_MS wake-ups, CLICK_AHEAD horizon). While yields() is true (the tracks run and
       own the click) it keeps counting but stays silent, so the two never double.
   With no transport, start({free: true}) runs the same scheduler free: a click every beat at the current tempo
   (transport.tempo(), read beat by beat, so a tempo change applies live), accent every meter() beats. A transport
   taking over stops it (stop(): its clicks not yet sounded are dropped, so nothing doubles).
   An accented blip on each downbeat, quiet ticks between. The click bus feeds monitoring only, never a take.
   onTick({accent, at}) runs as each click sounds (through the transport's queue), for a light.

   NoteMetronome.create({ctx, destination, transport, onTick, yields, meter, horizon, interval}) ->
     {start, stop, quiet, at, running, free, next, beat, pending}
     ctx(), destination()  the audio context and the click bus, read when needed (they may not exist yet)
     stop()   stops the grid or free scheduler and silences its clicks not yet sounded (the tracks' play on)
     quiet()  silences every click not yet sounded, both transports' (the click turned off)
   NoteMetronome.click(ctx, destination, t, accent) -> {oscillator, gain}   one click

   An ES module (src/audio/click.ts's host imports it). */
import type {Transport as Clock, TimerId} from './audio-transport.js';


/** One click's nodes. */
export interface Click { oscillator: OscillatorNode; gain: GainNode }
export interface MetronomeOptions {
  ctx(): BaseAudioContext | null | undefined;
  destination(): AudioNode | null | undefined;
  /** The transport the clicks are scheduled on (schedule, cancel, grid, tempo). */
  transport: Pick<Clock, 'schedule' | 'cancel' | 'grid' | 'tempo'>;
  onTick?(tick: {accent: boolean; at: number}): void;
  yields?(): boolean;
  meter?(): number;
  horizon?: number;
  interval?: number;
  setTimer?(run: () => void, ms: number): TimerId;
  clearTimer?(id: TimerId): void;
}
export interface Metronome {
  start(options?: {free?: boolean}): void;
  stop(): void;
  quiet(): void;
  at(t: number, accent: boolean, owner: string): void;
  readonly running: boolean;
  readonly free: boolean;
  readonly next: number;
  readonly beat: number;
  readonly pending: number;
  readonly backend?: 'rust';
  dispose?(): void;
}

function click(ctx: BaseAudioContext, destination: AudioNode, t: number, accent: boolean): Click {
  var o = ctx.createOscillator();
  o.type = 'sine';
  o.frequency.value = accent ? 1180 : 840;
  var g = ctx.createGain();
  g.gain.setValueAtTime(0.0001, t);
  // rust/dsp/src/click.rs's BEAT_PEAK and ACCENT_PEAK: -6 and -3 dBFS at the output at the default volume.
  g.gain.exponentialRampToValueAtTime(accent ? 1.67 : 1.18, t + 0.002);
  g.gain.exponentialRampToValueAtTime(0.0001, t + 0.045);
  o.connect(g); g.connect(destination);
  o.start(t); o.stop(t + 0.06);
  return {oscillator:o, gain:g};
}
export interface MetronomeBackend { create(options: MetronomeOptions): Metronome }
let backend: MetronomeBackend | null = null, started = false;
export function installRustMetronome(value: MetronomeBackend): void {
  if (started) throw new Error('The Rust metronome must load before the instrument starts.');
  backend = value;
}
// Keep imported factory identities stable when the Rust entry installs before app startup.
function create(options: MetronomeOptions): Metronome {
  if (!backend) throw new Error('The Rust metronome is not initialized.');
  started = true;
  return backend.create(options);
}
const NoteMetronome = {create, click};
export type NoteMetronomeApi = typeof NoteMetronome;

export {create, click, NoteMetronome};
