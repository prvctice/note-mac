/* The one note normalizer: every input's raw gesture becomes the note it plays. It owns, for every source:

   - the playable range: the on-screen keyboard spans keyLow..keyHigh (set by the keyboard build from the octave and
     the screen width); the canvas reaches an octave higher (CANVAS_HEADROOM), so there is somewhere to go past the top
     key. pitchLow()/pitchHigh() are that range as sounded.
   - transposition (`transpose`): live inputs start from C fingerings and are moved to the key's root (settings.root),
     clamped to MIDI 0..127. The octave is already in the fingering (the keyboard's keys carry it; the computer keys
     count up from keyLow); a MIDI keyboard brings its own octave.
   - "In key" (`quantize`): with settings.scaleMode 'scale', a transposed pitch snaps to the nearest pitch of the scale
     (up first, then down, up to a tritone).
   - position (`position`): where a note blooms. A note sits above the on-screen key that shows its pitch; a pitch off
     the visible keyboard (or a hidden keyboard) is placed by reconstructing the keyboard's white/black spacing; y is a
     stable hash of the pitch. The canvas brings its own point.
   - velocity per source: on-screen keys by how far down the key the touch lands, the canvas by height, MIDI v/127,
     computer keys and keyboard activation (a11y) 0.7, the test facade its own or 0.7, playback its own.

   Which pitch each source sounds, and where it is placed (plan fix 1: a MIDI note is placed on the key it sounds):

     source     sounds                         placed at (x)                       y
     keys       quantize(key)                  the touched key: transpose(key)     hash
     computer   quantize(keyLow + offset)      the key it maps to                  hash
     midi       quantize(note)                 the key sounding it: quantize(note) hash
     canvas     canvasPitch(x)                 the touch                           the touch
     a11y       quantize(key)                  (default) the key sounding it       hash
     facade     midi as given                  (default)                           hash
     demo/loop  midi as given                  (default)                           hash

   With "In key" off the two pitches of the keys/computer rows are the same key. With it on, an on-screen key that is
   out of the scale still blooms above itself (your finger is there) while the scale pitch it snaps to lights; a MIDI
   note has no key under a finger, so it blooms over the key that lights.

   A core file (import-only): main.js builds the app's normalizer and hands it to the note bus (note-bus.ts). */

/** Notes the player plays: the looper records these (and only these) into the armed track. */
export type PlayerSource = 'keys' | 'computer' | 'midi' | 'canvas' | 'a11y' | 'facade';
/** Notes a playback owner plays: the loop tracks ('demo': a score's playback, which the app does not have). */
export type PlaybackSource = 'demo' | 'loop';
export type NoteSource = PlayerSource | PlaybackSource;
export const PLAYER_SOURCES = ['keys', 'computer', 'midi', 'canvas', 'a11y', 'facade'] as const satisfies readonly PlayerSource[];
export function isPlayerSource(source: NoteSource): source is PlayerSource {
  return (PLAYER_SOURCES as readonly string[]).indexOf(source) !== -1;
}

/** Scale steps above the root, by settings.scale. */
export const SCALES: Readonly<Record<string, readonly number[]>> = {
  minorPentatonic: [0, 3, 5, 7, 10],
  majorPentatonic: [0, 2, 4, 7, 9],
  naturalMinor: [0, 2, 3, 5, 7, 8, 10],
  major: [0, 2, 4, 5, 7, 9, 11],
  chromatic: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
};
export const WHITE_PCS: readonly number[] = [0, 2, 4, 5, 7, 9, 11];
/** How far the canvas reaches past the keyboard's top key. */
export const CANVAS_HEADROOM = 12;

/** A sounding voice, as the audio engine builds it. */
export interface Voice {
  release(): void;
  readonly startAt?: number;
  setPitchBend?(semitones: number): void;
}

/** A gesture as an input sees it, before it is a note. */
export type RawNoteOn =
  /** An on-screen key: its fingering (data-midi: C-based, octave included) and how far down the key the touch is (0..1). */
  | {source: 'keys'; key: number; touch: number}
  /** A computer key: semitones above the keyboard's lowest key (KEYMAP). */
  | {source: 'computer'; offset: number}
  /** A MIDI note-on: the incoming note number and velocity (1..127). */
  | {source: 'midi'; note: number; velocity: number}
  /** The canvas: the touch in canvas units (0..1, y up). */
  | {source: 'canvas'; x: number; y: number}
  /** Enter or Space on a focused on-screen key: its fingering. */
  | {source: 'a11y'; key: number}
  /** The instrument's noteOn: a pitch as given (Pool's pads, the test harnesses), velocity 0.7 unless given. */
  | {source: 'facade'; midi: number; velocity?: number | null}
  /** Playback: the pitch and velocity as scheduled, and the voice when it was built ahead (audio-transport.js). */
  | {source: 'demo'; midi: number; velocity: number; voice?: Voice | null}
  | {source: 'loop'; track?: number; midi: number; velocity: number; voice?: Voice | null};

/** A note: the pitch it sounds, its velocity (0..1) and, when the input has one, where it lands. */
export interface NoteOn {
  readonly source: NoteSource;
  readonly midi: number;
  readonly velocity: number;
  /** Canvas units (0..1); a note without x (or y) takes the pitch's own position. */
  readonly x?: number;
  readonly y?: number;
  /** The loop track (source 'loop'). */
  readonly track?: number;
  /** A voice built ahead by the transport. */
  readonly voice?: Voice | null;
}

/** The settings the pitch rules read (main.js's live settings object). */
export interface PitchSettings { root?: number; scale?: string; scaleMode?: string }
export interface KeyBounds { readonly left: number; readonly width: number }
export interface NormalizerHost {
  settings(): PitchSettings;
  /** The bounds of the on-screen key showing this pitch, or nothing when no key shows it. */
  keyBounds(pitch: number): KeyBounds | null | undefined;
  /** The viewport's width in CSS px (window.innerWidth). */
  viewportWidth(): number;
  /** The instrument UI's keyboard (28 px side margins) rather than the legacy panel's (50 px). */
  compact(): boolean;
}

export interface NoteNormalizer {
  /** The on-screen keyboard's fingerings, lowest and highest key (data-midi). */
  readonly keyLow: number;
  readonly keyHigh: number;
  setKeys(low: number, high: number): void;
  /** The playable range as sounded: the keyboard's lowest key up to an octave past its highest. */
  pitchLow(): number;
  pitchHigh(): number;
  transpose(m: number): number;
  quantize(m: number): number;
  /** Recomputes the scale's pitch classes and the canvas's pitches from the settings and the range. */
  rebuild(): void;
  /** The scale's pitch classes (root applied). */
  readonly scalePcs: readonly number[];
  /** The canvas's pitches, low to high: the range, In key or every semitone. */
  readonly canvasNotes: readonly number[];
  /** The canvas pitch under x (0..1). */
  canvasPitch(x: number): number;
  position(midi: number): {x: number; y: number};
  normalize(raw: RawNoteOn): NoteOn;
}

/** Installed once by the Rust entry before the application starts. */
export type NormalizerFactory = (host: NormalizerHost) => NoteNormalizer;
let factory: NormalizerFactory | null = null, started = false;
export function installRustNormalizer(create: NormalizerFactory): void {
  if (started) throw new Error('The Rust note core must load before the instrument starts.');
  factory = create;
}
export function createNoteNormalizer(host: NormalizerHost): NoteNormalizer {
  if (!factory) throw new Error('The Rust pitch system is not initialized.');
  started = true;
  return factory(host);
}
