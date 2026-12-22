/* The instrument selection and each loop track's instrument.

   selectInstrument is the one writer of the selection (settings.instrument: what live play and recording
   play) and of the armed track's instrument, which are always the same. A track without an instrument of its
   own plays the selection, so before the selection changes such a track keeps the outgoing one: choosing a sound for
   the armed track never changes what another track plays. The outgoing instrument's sound settings (attack, release,
   brightness, reverb) are stashed in settings.instrumentSounds, and the incoming one's come back from there (else its
   first-selection defaults). The selection follows the armed track (followArmedTrack, on every looper publish).

   Every voice record (name, description, controls, samples) is in audio-instruments.js. Import-only. */
import type {AudioEngine} from './audio-engine.js';
import type {NoteInstrumentsApi as InstrumentsModule} from './audio-instruments.js';
import type {NoteTransportApi as TransportModule} from './audio-transport.js';
import type {Looper} from '../record/note-looper.js';

/** The sound settings each instrument keeps of its own. */
export const SOUND_KEYS = ['attackMs', 'releaseMs', 'brightness', 'reverb'] as const;
export type SoundKey = typeof SOUND_KEYS[number];

export interface InstrumentSettings {
  instrument: string;
  attackMs: number;
  root?: number;
  instrumentSounds?: Record<string, Partial<Record<SoundKey, unknown>>>;
  [key: string]: unknown;
}
export interface InstrumentsHost {
  Instruments: InstrumentsModule;
  Transport: Pick<TransportModule, 'parse'>;
  /** How many loop tracks (default src/core/tracks.ts TRACK_COUNT). */
  tracks?: number;
  engine: Pick<AudioEngine, 'selectInstrument' | 'prepare'>;
  settings(): InstrumentSettings;
  /** The app's defaults (main.js DEFAULTS): a first selection's sound when its record has none of its own. */
  defaults: Readonly<Record<string, unknown>>;
  looper(): Partial<Looper> | null | undefined;
  /** Releases the player's held notes (keeps playback). */
  releasePlayer(): void;
  /** The readout's instrument name. */
  sound(name: string): void;
  save(): void;
  refreshControls(): void;
  /** Tell the Mixer its strips changed from outside it (an Undo, a song's own mix). */
  publishMixer?(): void;
  ensureAudio(): void;
  status(text: string): void;
  /** The playable range as sounded. */
  range(): {low: number; high: number};
}
export interface InstrumentSelection {
  readonly backend?: 'rust';
  /** Selects `id` live and on the armed track; resolves false when its samples could not load. */
  select(id: string): Promise<boolean>;
  /** What track t plays: its own instrument, else the selection. */
  trackInstrument(track: number): string;
  /** Sets track t's instrument (the armed track's through select); false for an unknown id or a looper without tracks. */
  setTrackInstrument(track: number, id: string): Promise<boolean>;
  /** The armed track's own instrument, or null. */
  armedInstrument(): string | null;
  /** Before the selection changes: a track other than the armed one with none of its own keeps `outgoing`. */
  keepTrackInstruments(outgoing: string): void;
  /** The instrument a voice of `owner` plays: a loop track's ('loop:t'), else the selection (live play). */
  instrumentFor(owner: string): string;
  /** Every instrument that can sound now (the selection, then each track's): the engine loads the piano samples when any needs them. */
  instrumentsInUse(): string[];
  /** The selected instrument needs the piano samples. */
  usesPianoSamples(): boolean;
  /** The selection follows the armed track (once per microtask, after the looper's publish has finished, since
      selecting releases the player's held notes). */
  followArmedTrack(): void;
}

/** Browser composition installs the shared Rust controller before the app boots. */
export type InstrumentSelectionFactory = (host: InstrumentsHost) => InstrumentSelection;
let factory: InstrumentSelectionFactory | undefined, used = false;
export function installRustInstruments(next: InstrumentSelectionFactory): void {
  if (used) throw new Error('Rust instrument selection is already in use.');
  factory = next;
}
export function createInstrumentSelection(host: InstrumentsHost): InstrumentSelection {
  if (!factory) throw new Error('Rust instrument selection has not been initialized.');
  used = true;
  return factory(host);
}
