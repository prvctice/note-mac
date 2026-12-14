/* The channel mixer's state and API: a strip per track (Track 1, Track 2, …) and Master (audio-engine.js builds the
   strips and has their shape: the engine's mixer, for its track count). settings.mixer is the one source (saved with the settings, so setups carry it); this
   is its one writer.
     mixer.get(channel)          -> {level, pan, low, mid, high} ('master': no pan); dB, pan -1..1
     mixer.set(channel, patch)   clamps, saves, glides the strip (~20 ms) -> the values now
     mixer.reset(channel?)       flat (one strip, or all)
     mixer.meter(channel)        -> {peak, rms} dBFS of the strip's output right now (read on demand)
     mixer.channels              ['track0', 'track1', …, 'master'] (a strip per track: the engine's shape)
   Every change is announced as a 'note-mixer' event {channel, values}; publish() announces strips as they are (a
   setup that opens sends every strip). Import-only (main.js creates it; the instrument's mixer is this object). */
import {trackChannel} from '../core/tracks.js';
import type {Emit} from '../core/host.js';
import type {AudioEngine, MixerShape, MixerValues as MixerSettings, StripValues as MixerValues} from './audio-engine.js';

export interface MixerHost {
  shape: MixerShape;
  engine: Pick<AudioEngine, 'setMixer' | 'meter'>;
  settings(): {mixer?: MixerSettings | unknown};
  save(): void;
  emit: Emit;
}
export interface Mixer {
  readonly backend?: 'rust';
  readonly channels: readonly string[];
  get(channel: string): MixerValues;
  set(channel: string, patch: Partial<MixerValues> | Record<string, unknown>): MixerValues;
  reset(channel?: string): void;
  meter(channel: string): {peak: number; rms: number};
  /** Announces one strip, or every strip, as it is. */
  publish(channel?: string): void;
}

export type MixerFactory = (host: MixerHost) => Mixer;
let factory: MixerFactory | undefined, used = false;
export function armedTrackLevel(mixer: Mixer, armed: () => number) {
  const channel = () => trackChannel(Math.max(0, armed()));
  return {
    trackLevel() {
      const id = channel();
      return {channel: id, db: mixer.get(id).level};
    },
    setTrackLevel(id: string, db: number) {
      // A floating window can still have a pending turn when the player changes tracks.
      if (id === channel() && Number.isFinite(db)) mixer.set(id, {level: db});
    },
  };
}

export function installRustMixer(next: MixerFactory): void {
  if (used) throw new Error('Rust mixer is already in use.');
  factory = next;
}
export function createMixer(host: MixerHost): Mixer {
  if (!factory) throw new Error('Rust mixer has not been initialized.');
  used = true;
  return factory(host);
}
