/* Browser host for the Rust note bus. Rust owns note/owner state, strike order, caps, subscription snapshots,
   lifecycle ordering and pulse lifetime decisions. This file holds browser Voice objects, timers and scene
   objects, and performs one requested action before resuming Rust. Every call may synchronously reenter. */
import type {NoteBus, NoteBusOptions, NoteDestination, HeldNote, PulseNote, NoteOn, RawNoteOn, Voice,
  NoteSource, NoteOff, DragEvent, BendEvent, PulseInput, KeyUpEvent, PedalEvent, ControlEvent} from './note-bus.js';

export interface RustNoteBusCore {
  note_bus_version(): number;
  note_bus_new(max: number): number;
  note_bus_free(bus: number): void;
  note_bus_subscribe(bus: number, id: number): void;
  note_bus_unsubscribe(bus: number, id: number): number;
  note_bus_count(bus: number): number;
  note_bus_voice(bus: number, midi: number, owner: number): number;
  note_bus_on(bus: number, source: number, track: number, midi: number, velocity: number, x: number, y: number, voice: number): number;
  note_bus_off(bus: number, source: number, track: number, midi: number, at: number): number;
  note_bus_release_all(bus: number, keep: number): number;
  note_bus_drag(bus: number, midi: number, x: number, y: number, voice: number, bend: number): number;
  note_bus_bend(bus: number, semitones: number): number;
  note_bus_signal(bus: number, hook: number): number;
  note_bus_pulse(bus: number, band: number, energy: number, x: number, y: number): number;
  note_bus_expire(bus: number, id: number): number;
  note_bus_clear_pulses(bus: number): number;
  note_bus_step(op: number, first: number, second: number): number;
  note_bus_action(op: number, field: number): number;
  note_bus_drop_operation(op: number): void;
}
const EXPORTS: readonly (keyof RustNoteBusCore)[] = ['note_bus_version', 'note_bus_new', 'note_bus_free', 'note_bus_subscribe',
  'note_bus_unsubscribe', 'note_bus_count', 'note_bus_voice', 'note_bus_on', 'note_bus_off', 'note_bus_release_all',
  'note_bus_drag', 'note_bus_bend', 'note_bus_signal', 'note_bus_pulse', 'note_bus_expire',
  'note_bus_clear_pulses', 'note_bus_step', 'note_bus_action', 'note_bus_drop_operation'];
export function readRustNoteBus(exports: WebAssembly.Exports): RustNoteBusCore {
  for (const key of EXPORTS) if (typeof exports[key] !== 'function') throw new Error('Rust note bus is missing ' + key);
  const core = exports as unknown as RustNoteBusCore;
  if (core.note_bus_version() !== 1) throw new Error('Rust note bus ABI is unsupported; rebuild the website.');
  return core;
}
const SOURCES: Readonly<Record<NoteSource, number>> = {keys: 0, computer: 1, midi: 2, canvas: 3, a11y: 4, facade: 5, demo: 6, loop: 7};
// These are wire names only; Rust decides which owner receives a gesture.
const ownerName = (id: number): string => id === 0 ? 'player' : id === 1 ? 'demo' : id === 2 ? 'loop' : 'loop:' + (id - 3);
function ownerId(name: string): number | null {
  if (name === 'player') return 0;
  if (name === 'demo') return 1;
  if (name === 'loop') return 2;
  const m = /^loop:(0|[1-9]\d*)$/.exec(name);
  return m ? Number(m[1]) + 3 : null;
}
const HOOKS = ['', 'request', 'press', 'release', 'voiceOn', 'voiceOff', 'lightOn', 'lightOff', 'drag', 'bend', 'move',
  'keyUp', 'pedal', 'control', 'pulseOn', 'pulseCut', 'pulseOff'] as const;
type Input = {note?: NoteOn; source?: NoteSource; event?: DragEvent | BendEvent | KeyUpEvent | PedalEvent | ControlEvent; pulse?: PulseInput; iterator?: Iterator<number>};
interface Frame { voices: Set<number>; groups: Set<number>; lights: Set<number>; pulses: Set<number>; destinations: Set<number> }
export interface RustNoteBus extends NoteBus { readonly backend: 'rust'; dispose(): void }

export function createRustNoteBus(options: NoteBusOptions, core: RustNoteBusCore): RustNoteBus {
  const {normalizer} = options;
  const timers = options.timers || {setTimeout: (fn: () => void, ms: number) => setTimeout(fn, ms), clearTimeout: (id: ReturnType<typeof setTimeout> | undefined) => clearTimeout(id)};
  const handle = core.note_bus_new(options.maxVoices ?? 32);
  const held = new Map<number, HeldNote>(), pulses = new Map<number, PulseNote>();
  const voices = new Map<number, Voice>(), voiceIds = new WeakMap<Voice, number>();
  const groups = new Map<number, Map<string, Voice>>(), groupIds = new WeakMap<Map<string, Voice>, number>();
  const lights = new Map<number, HeldNote>(), lightIds = new WeakMap<HeldNote, number>();
  const pulseObjects = new Map<number, PulseNote>(), pulseIds = new WeakMap<PulseNote, number>();
  const destinations = new Map<number, NoteDestination>(), destinationIds = new WeakMap<NoteDestination, number>();
  const subscriptions = new Map<number, number>(), frames = new Set<Frame>(), normalized = new WeakSet<NoteOn>();
  let serial = 0, disposed = false;

  function register(voice: Voice): number {
    let id = voiceIds.get(voice);
    if (!id) { id = ++serial; voiceIds.set(voice, id); }
    voices.set(id, voice);
    return id;
  }
  function cleanup(): void {
    const keep: Frame = {voices: new Set(), groups: new Set(), lights: new Set(), pulses: new Set(), destinations: new Set()};
    for (const f of frames) for (const key of Object.keys(keep) as (keyof Frame)[]) for (const id of f[key]) keep[key].add(id);
    for (const note of held.values()) { keep.lights.add(lightIds.get(note)!); keep.groups.add(groupIds.get(note.voices)!); }
    for (const pulse of pulses.values()) keep.pulses.add(pulseIds.get(pulse)!);
    for (const [id, count] of subscriptions) if (count) keep.destinations.add(id);
    for (const id of keep.groups) for (const voice of groups.get(id)?.values() || []) keep.voices.add(voiceIds.get(voice)!);
    for (const [key, map] of [['voices', voices], ['groups', groups], ['lights', lights], ['pulses', pulseObjects], ['destinations', destinations]] as const) {
      for (const id of map.keys()) if (!keep[key].has(id)) map.delete(id);
    }
  }
  function check(): void { if (disposed) throw new Error('Rust note bus is disposed.'); }
  function dispatch(op: number, input: Input = {}): void {
    check();
    if (!op) throw new Error('Rust note bus could not start an operation.');
    // Keep references captured by an outer continuation alive across nested callbacks.
    const frame: Frame = {voices: new Set(voices.keys()), groups: new Set(groups.keys()), lights: new Set(lights.keys()),
      pulses: new Set(pulseObjects.keys()), destinations: new Set(destinations.keys())};
    frames.add(frame);
    const field = (i: number): number => core.note_bus_action(op, i);
    const emissions = new Map<number, unknown[]>();
    const voice = (id: number): Voice => { frame.voices.add(id); const v = voices.get(id); if (!v) throw new Error('Missing browser voice ' + id); return v; };
    const group = (id: number): Map<string, Voice> => {
      frame.groups.add(id); let g = groups.get(id);
      if (!g) { g = new Map(); groups.set(id, g); groupIds.set(g, id); }
      return g;
    };
    let first = 0, second = 0, iteratorDone = !input.iterator, iteratorFailed = false, throwing = false;
    try {
      for (;;) {
        const code = core.note_bus_step(op, first, second); first = 0; second = 0;
        if (!code) break;
        switch (code) {
          case 1: {
            const hook = field(1), destination = destinations.get(field(2));
            const name = HOOKS[hook];
            const fn = destination && name ? destination[name] as ((...args: unknown[]) => void) | undefined : undefined;
            if (!fn) break;
            let args = emissions.get(field(9));
            if (!args) switch (hook) {
              case 1: args = [input.note]; break;
              case 2: args = [{...input.note!, owner: ownerName(field(3)), player: field(3) === 0}]; break;
              case 3: args = [{midi: field(3), owner: ownerName(field(4)), player: field(4) === 0, source: input.source}]; break;
              case 4: case 5: {
                const e = {midi: field(3), owner: ownerName(field(4)), voice: voice(field(5)), velocity: field(6)};
                args = [hook === 5 && field(8) === 1 ? {...e, at: Number.isNaN(field(7)) ? undefined : field(7)} : e]; break;
              }
              case 6: {
                const lit = lights.get(field(3))!; frame.lights.add(field(3));
                args = [lit, {midi: input.note!.midi, velocity: lit.vel, x: lit.x, y: lit.y, positioned: !!field(5), owner: ownerName(field(4)), source: input.note!.source}]; break;
              }
              case 7: frame.lights.add(field(3)); args = [lights.get(field(3)), field(4)]; break;
              case 8: case 11: case 12: case 13: args = [input.event]; break;
              case 9: args = [{source: input.event!.source, semitones: field(3)}]; break;
              case 10: args = [field(3), field(4), field(5)]; break;
              case 14: frame.pulses.add(field(3)); args = [pulseObjects.get(field(3)), {...input.pulse!, id: field(4), velocity: field(5)}]; break;
              default: args = [field(3)];
            }
            emissions.set(field(9), args!);
            fn.apply(destination, args!); break;
          }
          case 2: first = Number(options.ready()); break;
          case 3: first = register(options.voice({midi: field(1), owner: ownerName(field(2)), velocity: field(3)})); frame.voices.add(first); break;
          case 4: voice(field(1)).release(); break;
          case 5: group(field(1)).set(ownerName(field(2)), voice(field(3))); break;
          case 6: group(field(1)).delete(ownerName(field(2))); break;
          case 7: {
            const id = field(1), lit: HeldNote = {voices: group(field(2)), x: field(4), y: field(5), vel: field(6)};
            lights.set(id, lit); lightIds.set(lit, id); frame.lights.add(id); held.set(field(3), lit); break;
          }
          case 8: held.delete(field(1)); break;
          case 9: { const pos = normalizer.position(field(1)); first = pos.x; second = pos.y; break; }
          case 10: { const lit = held.get(field(1)); if (lit) { lit.x = field(2); lit.y = field(3); } break; }
          case 11: voice(field(1)).setPitchBend?.(field(2)); break;
          case 12: first = Number(options.pulseReady ? options.pulseReady() : true); break;
          case 13: timers.clearTimeout(pulseObjects.get(field(1))?.timer); break;
          case 14: {
            const token = field(1), p: PulseNote = {x: field(3), y: field(4), vel: field(5)};
            pulseObjects.set(token, p); pulseIds.set(p, token); frame.pulses.add(token); pulses.set(field(2), p); break;
          }
          case 15: {
            const p = pulseObjects.get(field(1))!, id = field(2);
            p.timer = timers.setTimeout(() => dispatch(core.note_bus_expire(handle, id)), field(3)); break;
          }
          case 16: pulses.delete(field(1)); break;
          case 17: pulses.clear(); break;
          case 18: {
            let next: IteratorResult<number> | undefined;
            try { next = input.iterator?.next(); } catch (error) { iteratorFailed = true; throw error; }
            iteratorDone = !next || !!next.done;
            first = Number(!iteratorDone); second = iteratorDone ? 0 : next!.value; break;
          }
          default: throw new Error('Unknown Rust note bus action ' + code);
        }
      }
    } catch (error) { throwing = true; throw error; }
    finally {
      core.note_bus_drop_operation(op); frames.delete(frame); cleanup();
      if (!iteratorDone && !iteratorFailed) { try { input.iterator?.return?.(); } catch (error) { if (!throwing) throw error; } }
    }
  }
  function normalize(raw: RawNoteOn): NoteOn { const note = normalizer.normalize(raw); normalized.add(note); return note; }
  const bus: RustNoteBus = {
    backend: 'rust', normalizer, held, pulses, normalize,
    on(input) {
      check();
      const note = normalized.has(input as NoteOn) ? input as NoteOn : normalize(input as RawNoteOn);
      const prebuilt = note.voice ? register(note.voice) : 0;
      dispatch(core.note_bus_on(handle, SOURCES[note.source], note.track ?? NaN, note.midi, note.velocity, note.x ?? NaN, note.y ?? NaN, prebuilt), {note});
      return note;
    },
    off(note: NoteOff) { check(); dispatch(core.note_bus_off(handle, SOURCES[note.source], note.track ?? NaN, note.midi, note.at ?? NaN), {source: note.source}); },
    releaseAll(keepPlayback) { check(); dispatch(core.note_bus_release_all(handle, Number(keepPlayback))); },
    voiceAt(midi, owner = 'player') { check(); const id = ownerId(owner); return id === null ? undefined : voices.get(core.note_bus_voice(handle, midi, id)); },
    heldVoices() { check(); return core.note_bus_count(handle); },
    drag(event) { check(); dispatch(core.note_bus_drag(handle, event.midi, event.x, event.y, event.voice ? register(event.voice) : 0, event.bend), {event}); },
    bend(event) {
      check(); const iterator = event.midis?.[Symbol.iterator]();
      dispatch(core.note_bus_bend(handle, event.semitones), {event, iterator});
    },
    keyUp(event) { check(); dispatch(core.note_bus_signal(handle, 11), {event}); },
    pedal(event) { check(); dispatch(core.note_bus_signal(handle, 12), {event}); },
    control(event) { check(); dispatch(core.note_bus_signal(handle, 13), {event}); },
    pulse(input) { check(); dispatch(core.note_bus_pulse(handle, input.band, input.energy, input.x, input.y), {pulse: input}); },
    clearPulses() { check(); dispatch(core.note_bus_clear_pulses(handle)); },
    subscribe(destination) {
      check(); let id = destinationIds.get(destination);
      if (!id) { id = ++serial; destinationIds.set(destination, id); }
      const key = id; destinations.set(key, destination); subscriptions.set(key, (subscriptions.get(key) || 0) + 1);
      for (const frame of frames) frame.destinations.add(key);
      core.note_bus_subscribe(handle, key);
      return () => { if (disposed) return; if (core.note_bus_unsubscribe(handle, key)) subscriptions.set(key, (subscriptions.get(key) || 1) - 1); cleanup(); };
    },
    dispose() {
      if (disposed) return;
      try { bus.releaseAll(false); bus.clearPulses(); }
      finally {
        try { for (const pulse of pulses.values()) timers.clearTimeout(pulse.timer); }
        finally { core.note_bus_free(handle); disposed = true; held.clear(); pulses.clear(); voices.clear(); groups.clear(); lights.clear(); pulseObjects.clear(); destinations.clear(); subscriptions.clear(); }
      }
    },
  };
  return bus;
}
