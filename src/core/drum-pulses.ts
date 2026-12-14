/* Drum hits on the scenes. The native host lights every drum hit briefly (an events-lane lightOn/lightOff with owner
   'drums', midi = the pad's General MIDI note, its own light id: rust/native-audio/src/control/drum_host.rs); that one
   path reaches the scenes here as a pulse (the note bus's pulseOn / pulseCut / pulseOff, as audio energy does), never
   as a note: a kick on 36 must not light the piano's C2 or end a held C2's light.

   Not spam: a pad pulses at most once per PAD_GAP_MS (a ratchet's or a fast hat's later hits only keep its light), at
   most MAX_PER_SECOND pulses start in any second across the kit, and a pad's new pulse replaces its old one (pulseCut).
   Pulse ids are the pad plus 0.25: never an integer (a note) nor x.5 (the audio pulses' bands). */
import type {PulseEvent, PulseNote} from './note-bus.js';

export const DRUM_OWNER = 'drums';
export const PAD_GAP_MS = 70;
export const MAX_PER_SECOND = 12;
/** A drum light: a lightOn the native side sent for a hit. */
export interface DrumLight { readonly light: number; readonly midi: number; readonly velocity: number }
export interface DrumPulseHost {
  pulseOn(pulse: PulseNote, event: PulseEvent): void;
  pulseCut(id: number): void;
  pulseOff(id: number): void;
  now(): number;
}
export interface DrumPulses {
  on(light: DrumLight): void;
  off(light: number): void;
  clear(): void;
  /** Pulses showing now, by id. */
  readonly active: ReadonlyMap<number, PulseNote>;
}
/** The pads' order across the opening: kick to perc, left to right (drum_machine.rs PADS). */
const PADS = [36, 37, 38, 39, 42, 46, 41, 45, 48, 49, 51, 56];
export const pulseId = (pad: number): number => pad + 0.25;

export function createDrumPulses(host: DrumPulseHost): DrumPulses {
  const active = new Map<number, PulseNote>(), lights = new Map<number, number>(), last = new Map<number, number>();
  const started: number[] = [];
  return {
    active,
    on({light, midi, velocity}) {
      const t = host.now(), id = pulseId(midi);
      if (t - (last.get(midi) ?? -Infinity) < PAD_GAP_MS) return;
      while (started.length && t - started[0] >= 1000) started.shift();
      if (started.length >= MAX_PER_SECOND) return;
      started.push(t); last.set(midi, t);
      if (active.has(id)) { host.pulseCut(id); active.delete(id); }
      for (const [l, owner] of lights) if (owner === id) lights.delete(l);
      const at = PADS.indexOf(midi), x = at >= 0 ? 0.12 + 0.76 * at / (PADS.length - 1) : 0.5, v = Math.max(0, Math.min(1, velocity));
      const pulse: PulseNote = {x, y: 0.25 + 0.5 * v, vel: v};
      active.set(id, pulse); lights.set(light, id);
      host.pulseOn(pulse, {source: 'external', band: at, energy: v, x, y: pulse.y, id, velocity: v});
    },
    off(light) {
      const id = lights.get(light); if (id == null) return;
      lights.delete(light);
      if (active.delete(id)) host.pulseOff(id);
    },
    clear() { for (const id of [...active.keys()]) host.pulseOff(id); active.clear(); lights.clear(); },
  };
}
