/* Web host for the portable Rust transport. Rust owns queue order, scoped cancellation, timing policy and tempo.
   The host holds only callbacks, browser timers and opaque Web Audio voices. No borrow spans a host callback. */
import type {BuiltVoice, Queue, QueueOptions, TimerId, Transport, TransportBackend, TransportOptions, TransportTiming} from './audio-transport.js';

export interface RustTransportCore {
  note_transport_version(): number;
  note_transport_timing(index: number): number;
  note_transport_clamp_tempo(bpm: number): number;
  note_transport_prebuild(now: number, at: number, present: number): number;
  note_transport_stop_built(built: number, accepted: number): number;
  note_transport_delay(when: number, now: number): number;
  note_transport_is_due(when: number, now: number): number;
  note_transport_new(): number;
  note_transport_free(handle: number): void;
  note_transport_owner_new(handle: number): number;
  note_transport_owner_push(handle: number, owner: number, unit: number): void;
  note_transport_add(handle: number, id: number, when: number, owner: number): void;
  note_transport_pop_due(handle: number, until: number): number;
  note_transport_cancel_begin(handle: number, owner: number): number;
  note_transport_cancel_next(handle: number, token: number): number;
  note_transport_cancel_abort(handle: number, token: number): void;
  note_transport_size(handle: number): number;
  note_transport_contains(handle: number, id: number): number;
}
const EXPORTS: readonly (keyof RustTransportCore)[] = ['note_transport_version', 'note_transport_timing',
  'note_transport_clamp_tempo', 'note_transport_prebuild', 'note_transport_stop_built', 'note_transport_delay', 'note_transport_is_due',
  'note_transport_new', 'note_transport_free', 'note_transport_owner_new', 'note_transport_owner_push',
  'note_transport_add', 'note_transport_pop_due', 'note_transport_cancel_begin', 'note_transport_cancel_next', 'note_transport_cancel_abort',
  'note_transport_size', 'note_transport_contains'];
export function readRustTransportCore(exports: WebAssembly.Exports): RustTransportCore {
  for (const name of EXPORTS) if (typeof exports[name] !== 'function') throw new Error('Rust transport is missing ' + name);
  const core = exports as unknown as RustTransportCore;
  if (core.note_transport_version() !== 1) throw new Error('Rust transport has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustQueue extends Queue { readonly backend: 'rust'; dispose(): void }
export interface RustTransport extends Transport { readonly backend: 'rust'; dispose(): void }
export interface RustTransportBackend extends TransportBackend {
  queue(options: QueueOptions): RustQueue;
  create<V extends BuiltVoice>(options: TransportOptions<V>): RustTransport;
}
interface Callback { run(): void; drop(): void; timer: TimerId | null }

export function createRustTransportBackend(exports: WebAssembly.Exports): RustTransportBackend {
  const core = readRustTransportCore(exports);
  const names: readonly (keyof TransportTiming)[] = ['LOOKAHEAD', 'TICK_MS', 'LEAD', 'PREBUILD', 'STALE', 'START', 'CLICK_AHEAD'];
  const timing = Object.freeze(Object.fromEntries(names.map((name, i) => [name, core.note_transport_timing(i)]))) as Readonly<TransportTiming>;
  // The tempo range, read once as plain numbers (Rust's TEMPO_MIN and TEMPO_MAX: the clamp of the largest finite values;
  // never ±Infinity, which JavaScriptCore can hand a WebAssembly export as something else: audio-transport.ts).
  const tempo = Object.freeze({min: core.note_transport_clamp_tempo(-Number.MAX_VALUE), max: core.note_transport_clamp_tempo(Number.MAX_VALUE)});

  function queue({clock, setTimer = setTimeout, clearTimer = clearTimeout as (id: TimerId | null) => void}: QueueOptions): RustQueue {
    const handle = core.note_transport_new(), owners = new Map<string, number>(), callbacks = new Map<number, Callback>();
    const timers = new Set<TimerId>();
    let nextId = 0, disposed = false;
    function ownerId(name: string): number {
      let id = owners.get(name);
      if (id === undefined) {
        id = core.note_transport_owner_new(handle);
        for (let i = 0; i < name.length; i++) core.note_transport_owner_push(handle, id, name.charCodeAt(i));
        owners.set(name, id);
      }
      return id;
    }
    function check(): void { if (disposed) throw new Error('The Rust transport has been disposed.'); }
    function clear(item: Callback): void { clearTimer(item.timer); if (item.timer !== null) timers.delete(item.timer); }
    function call(id: number, method: 'run' | 'drop'): void {
      const item = callbacks.get(id);
      if (!item) throw new Error('Rust transport returned an unknown callback: ' + id);
      clear(item);
      try { item[method](); } catch (error) { console.error(error); }
    }
    function sweep(): void {
      for (const id of callbacks.keys()) if (!core.note_transport_contains(handle, id)) callbacks.delete(id);
    }
    function due(until: number): void {
      try { for (;;) { const id = core.note_transport_pop_due(handle, until); if (!id) break; call(id, 'run'); } }
      finally { sweep(); }
    }
    return {
      backend: 'rust',
      add(when, owner, run, drop = () => {}) {
        check();
        const id = ++nextId;
        if (id > 0xffffffff) throw new Error('Rust transport event IDs exhausted.');
        const item: Callback = {run, drop, timer: null}; callbacks.set(id, item);
        // Insertion precedes the clock read, as in the production queue; a supplied clock can reenter it.
        core.note_transport_add(handle, id, when, ownerId(owner));
        const now = clock();
        if (core.note_transport_is_due(when, now)) { due(now); return; }
        item.timer = setTimer(() => {
          if (item.timer !== null) timers.delete(item.timer);
          if (!disposed) due(when);
        }, core.note_transport_delay(when, now));
        timers.add(item.timer);
      },
      cancel(owner, now = clock()) {
        check(); due(now);
        const token = core.note_transport_cancel_begin(handle, ownerId(owner));
        let complete = false;
        try { for (;;) {
          const id = core.note_transport_cancel_next(handle, token);
          if (!id) { complete = true; break; }
          call(id, 'drop');
        } } finally { if (!complete) core.note_transport_cancel_abort(handle, token); sweep(); }
      },
      get size() { return disposed ? 0 : core.note_transport_size(handle); },
      dispose() {
        if (disposed) return;
        disposed = true;
        let clearFailed = false, clearError: unknown;
        try {
          for (const timer of timers) {
            try { clearTimer(timer); } catch (error) { if (!clearFailed) { clearFailed = true; clearError = error; } }
          }
          for (const [id, item] of callbacks) if (core.note_transport_contains(handle, id)) {
            try { item.drop(); } catch (error) { console.error(error); }
          }
        } finally {
          timers.clear(); callbacks.clear(); owners.clear(); core.note_transport_free(handle);
        }
        if (clearFailed) throw clearError;
      },
    };
  }
  function create<V extends BuiltVoice>({clock, ready = () => {}, voice, start, stop, grid = () => null,
    tempo = () => 100, setTimer, clearTimer}: TransportOptions<V>): RustTransport {
    const q = queue({clock, setTimer, clearTimer});
    let disposed = false;
    return {
      backend: 'rust',
      noteOn(owner, midi, velocity, at) {
        if (disposed) throw new Error('The Rust transport has been disposed.');
        ready();
        const built = core.note_transport_prebuild(clock(), at ?? 0, Number(at !== undefined)) ? voice(owner, midi, velocity, at as number) : null;
        q.add(at || 0, owner, () => {
          const accepted = start(owner, midi, velocity, built, at) !== false;
          if (core.note_transport_stop_built(Number(!!built), Number(accepted))) built!.stop();
        }, () => { if (core.note_transport_stop_built(Number(!!built), 0)) built!.stop(); });
      },
      noteOff(owner, midi, at) { q.add(at || 0, owner, () => stop(owner, midi, at)); },
      schedule: (owner, at, run, drop) => q.add(at, owner, run, drop),
      cancel: (owner, now) => q.cancel(owner, now),
      canceller: owner => now => q.cancel(owner, now),
      grid: () => grid() || null,
      tempo: () => core.note_transport_clamp_tempo(tempo()),
      timing,
      get size() { return q.size; },
      dispose() { disposed = true; q.dispose(); },
    };
  }
  return {queue, create, timing, tempo, clampTempo: bpm => core.note_transport_clamp_tempo(bpm)};
}
