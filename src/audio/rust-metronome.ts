/* Browser effects for Rust's metronome cursor. Browser timers only wake it;
   the shared core owns its beat, phase, free-running mode and accent decisions. */
import type {BeatGrid, TimerId} from './audio-transport.js';
import {NoteTransport} from './audio-transport.js';
import type {Click, Metronome, MetronomeBackend, MetronomeOptions} from './metronome.js';
import {click} from './metronome.js';

export interface RustMetronomeCore {
  note_metronome_version(): number;
  note_metronome_new(): number;
  note_metronome_free(handle: number): void;
  note_metronome_running(handle: number): number;
  note_metronome_is_free(handle: number): number;
  note_metronome_next(handle: number): number;
  note_metronome_beat(handle: number): number;
  note_metronome_requested(grid: number, free: number): number;
  note_metronome_mode(handle: number, grid: number): void;
  note_metronome_position(handle: number, now: number, grid: number, start: number, bpm: number): void;
  note_metronome_set_running(handle: number, running: number): void;
  note_metronome_stop(handle: number): void;
  note_metronome_due(handle: number, until: number): number;
  note_metronome_horizon(now: number, ahead: number): number;
  note_metronome_accent(beat: number, meter: number, grid: number): number;
  note_metronome_advance(handle: number, next: number, bpm: number): void;
}
const EXPORTS: readonly (keyof RustMetronomeCore)[] = ['note_metronome_version', 'note_metronome_new', 'note_metronome_free',
  'note_metronome_running', 'note_metronome_is_free', 'note_metronome_next', 'note_metronome_beat', 'note_metronome_requested',
  'note_metronome_mode', 'note_metronome_position', 'note_metronome_set_running', 'note_metronome_stop',
  'note_metronome_due', 'note_metronome_horizon', 'note_metronome_accent', 'note_metronome_advance'];
export function readRustMetronomeCore(exports: WebAssembly.Exports): RustMetronomeCore {
  for (const name of EXPORTS) if (typeof exports[name] !== 'function') throw new Error('Rust metronome is missing ' + name);
  const core = exports as unknown as RustMetronomeCore;
  if (core.note_metronome_version() !== 1) throw new Error('Rust metronome has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustMetronome extends Metronome { readonly backend: 'rust'; dispose(): void }
export interface RustMetronomeBackend extends MetronomeBackend { create(options: MetronomeOptions): RustMetronome }

export function createRustMetronomeBackend(exports: WebAssembly.Exports): RustMetronomeBackend {
  const core = readRustMetronomeCore(exports);
  function create({ctx, destination, transport, onTick, yields = () => false, meter = () => 4,
    horizon = NoteTransport.timing.CLICK_AHEAD, interval = NoteTransport.timing.TICK_MS,
    setTimer = setInterval, clearTimer = clearInterval}: MetronomeOptions): RustMetronome {
    const handle = core.note_metronome_new(), timers = new Set<TimerId>();
    let timer: TimerId | null = null, clicks: Click[] = [], disposed = false, disposing = false;
    const check = (): void => { if (disposed) throw new Error('The Rust metronome has been disposed.'); };
    function silence(c: Click): void {
      c.gain.disconnect();
      try { c.oscillator.stop(); } catch (error) { /* An already-ended Web Audio source cannot be stopped again. */ }
      clicks = clicks.filter(item => item !== c);
    }
    function at(t: number, accent: boolean, owner: string): void {
      check();
      if (!ctx() || disposed) return;
      const context = ctx()!;
      if (disposed) return;
      const target = destination()!;
      if (disposed) return;
      const c = click(context, target, t, accent); clicks.push(c);
      c.oscillator.onended = () => { c.oscillator.disconnect(); c.gain.disconnect(); clicks = clicks.filter(item => item !== c); };
      transport.schedule(owner, t, () => { if (!disposed && onTick) onTick({accent, at: t}); }, () => silence(c));
    }
    function tick(grid: BeatGrid | null): void {
      if (disposed) return;
      const context = ctx()!;
      if (disposed) return;
      const until = core.note_metronome_horizon(context.currentTime, horizon);
      while (!disposed && core.note_metronome_due(handle, until)) {
        const yielded = yields();
        if (disposed) return;
        if (!yielded) {
          // Capture event fields before host callbacks. meter(), at() and tempo()
          // may reenter; advancing only afterward preserves observable ordering.
          const next = core.note_metronome_next(handle), beat = core.note_metronome_beat(handle);
          const beatsPerBar = grid ? grid.meter : meter();
          if (disposed) return;
          const accent = !!core.note_metronome_accent(beat, beatsPerBar, Number(!!grid));
          at(next, accent, 'metronome');
        }
        if (disposed) return;
        const next = core.note_metronome_next(handle);
        const bpm = grid ? grid.bpm : transport.tempo();
        if (disposed) return;
        core.note_metronome_advance(handle, next, bpm);
      }
    }
    function start(options?: {free?: boolean}): void {
      check();
      const grid = transport.grid();
      // Check running before ctx(): a supplied device callback can itself start
      // the clock. The outer start must retain that original decision.
      if (disposed || core.note_metronome_running(handle) || !ctx() || disposed) return;
      const requested = grid ? 0 : Number(!!options?.free);
      if (disposed || !core.note_metronome_requested(Number(!!grid), requested)) return;
      core.note_metronome_mode(handle, Number(!!grid));
      const now = ctx()!.currentTime, start = grid ? grid.start : 0, bpm = grid ? grid.bpm : 0;
      if (disposed) return;
      core.note_metronome_position(handle, now, Number(!!grid), start, bpm);
      const created = setTimer(() => tick(grid), interval);
      if (disposed) { clearTimer(created); return; }
      timer = created;
      timers.add(timer);
      core.note_metronome_set_running(handle, Number(timer !== null));
    }
    function stop(): void {
      check();
      if (timer !== null) { clearTimer(timer); timers.delete(timer); timer = null; }
      if (disposed) return;
      core.note_metronome_stop(handle);
      transport.cancel('metronome');
    }
    function quiet(): void { stop(); clicks.slice().forEach(silence); }
    return {
      backend: 'rust', start, stop, quiet, at,
      get running() { return !disposed && !!core.note_metronome_running(handle); },
      get free() { return !disposed && !!core.note_metronome_is_free(handle); },
      get next() { return disposed ? 0 : core.note_metronome_next(handle); },
      get beat() { return disposed ? 0 : core.note_metronome_beat(handle); },
      get pending() { return clicks.length; },
      dispose() {
        if (disposed || disposing) return;
        disposing = true;
        let failed = false, firstError: unknown;
        const attempt = (fn: () => void): void => { try { fn(); } catch (error) { if (!failed) { failed = true; firstError = error; } } };
        try {
          // Drop pending transport callbacks, stop every wake-up, and release
          // opaque audio nodes even if a host cleanup operation throws.
          attempt(() => transport.cancel('metronome'));
          for (const id of timers) attempt(() => clearTimer(id));
          for (const c of clicks.slice()) {
            attempt(() => c.gain.disconnect());
            try { c.oscillator.stop(); } catch (error) { /* Already ended. */ }
          }
        } finally {
          disposed = true; disposing = false; timer = null; timers.clear(); clicks = [];
          core.note_metronome_free(handle);
        }
        if (failed) throw firstError;
      },
    };
  }
  return {create};
}
