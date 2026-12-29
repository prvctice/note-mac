/* The note bus: the one path every note takes, from any input to everything that answers it.

   Inputs (src/input/*, the transport's playback, the instrument's noteOn/noteOff) call on(raw) / off(note); the bus runs each
   raw gesture through the one normalizer (note-normalizer.ts), keeps the held notes, and calls its destinations. It is
   synchronous: a note sounds, lights and is logged inside the call (never through the store's microtask batching).

   Sources and owners. A note's source says where it came from; its owner says whose voice it is:
     player sources  'keys' 'computer' 'midi' 'canvas' 'a11y' 'facade'  -> owner 'player'
     playback        'demo' (a score's playback; the app plays none)      -> owner 'demo'
                     'loop' with its track                                -> owner 'loop:<track>'
   Only the player's notes are pressed/released to destinations as player notes (the looper captures exactly these:
   on-screen keys, computer keys, MIDI, the canvas, keyboard activation of a key, and the instrument's noteOn — Pool's own pads
   and the test harnesses).

   The held notes (`held`): pitch -> HeldNote {voices: owner -> Voice, x, y, vel, …}. Every owner sounds its own voice,
   so one pitch from Track 1, Track 2 and the keys layers instead of cutting off; an owner striking a pitch it is
   sounding steals only its own voice. Across every owner at most maxVoices (32) voices are held; past it the oldest
   pitch is released. The light is per pitch: a strike re-lights it, except a playback strike under a pitch the player
   holds (the player's light stays put), and it goes out with the pitch's last voice. Destinations may keep their own
   fields on a HeldNote (Galaxy's colour and sustain timer, the lit key); scenes are handed the same object.

   on(note), in order:
     request   every note asked for (the welcome scenes stop), before the gate
     (gate)    ready() false: nothing else happens (a scene still loading, the recovery screen)
     press     the note, with its owner (the looper captures player notes)
     voiceOff  the owner's own voice at this pitch, if any (take log), then that voice is released
     (cap)     the oldest pitches are released (forced) until there is room
     voiceOn   the new voice: the transport's, built ahead, or voice() (take log)
     lightOff  the pitch's previous light, unless a playback strike joins a held player note (then stop here)
     lightOn   the light: galaxy, keys, expression, scenes, pool, readout, hint (subscription order)
   off(note): release (not when forced), voiceOff + release for each of the owner's voices (every owner's when forced),
   lightOff when the pitch's last voice has gone.
   Also: drag (the canvas's current) then bend (when the drag still holds its voice) then move; bend; keyUp (a finger
   lifted under the pedal); pedal; control (other MIDI controllers); pulse (audio-file energy: no pitch, voice, take,
   loop, key or readout; it lights for 180 ms).
   Setup hooks run in subscription order; teardown hooks (lightOff, pulseCut, pulseOff) in reverse, so a destination
   subscribed after another sees its notes come after it and go before it. A destination that throws stops the note
   (as the hard-wired calls did); nothing is caught here.

   A core file (import-only): main.js creates the app's bus (it owns the voices and the gate); the page modules after it
   reach it as the instrument's bus (release-ui.js's key activation). */
import type {NoteNormalizer, NoteOn, NoteSource, RawNoteOn, Voice} from './note-normalizer.js';

export type {NoteOn, NoteSource, RawNoteOn, Voice} from './note-normalizer.js';

export const PLAYER = 'player';
export const DEFAULT_MAX_VOICES = 32;
export const PULSE_MS = 180;

/** The owner of a source's voices: 'player', 'demo' or 'loop:<track>'. */
export function ownerOf(source: NoteSource, track?: number): string {
  if (source === 'demo') return 'demo';
  if (source === 'loop') return track == null ? 'loop' : 'loop:' + track;
  return PLAYER;
}
/** A playback owner, as audio-transport.js names them ('demo', 'loop:<track>'), as a source. */
export function playbackOf(owner: string): {source: 'demo'} | {source: 'loop'; track?: number} {
  const loop = /^loop(?::(\d+))?$/.exec(owner);
  if (loop) return loop[1] == null ? {source: 'loop'} : {source: 'loop', track: Number(loop[1])};
  if (owner === 'demo') return {source: 'demo'};
  throw new Error('Not a playback owner: ' + owner);
}

/** A held pitch. Destinations may add their own fields (see the top of this file). */
export interface HeldNote {
  voices: Map<string, Voice>;
  x: number;
  y: number;
  vel: number;
  [field: string]: unknown;
}
/** A held audio pulse (audio-file energy). */
export interface PulseNote {
  x: number;
  y: number;
  vel: number;
  timer?: ReturnType<typeof setTimeout>;
  [field: string]: unknown;
}

export interface NoteOff {
  readonly source: NoteSource;
  readonly midi: number;
  readonly track?: number;
  /** The audio-clock time the release sounds at (playback); the take log keeps it. */
  readonly at?: number;
}
export interface PlayedNote extends NoteOn { readonly owner: string; readonly player: boolean }
export interface ReleasedNote { readonly midi: number; readonly owner: string; readonly player: boolean; readonly source?: NoteSource }
export interface VoiceEvent {
  readonly midi: number;
  readonly owner: string;
  readonly voice: Voice;
  /** The strike's velocity (voiceOn); 0 for a release. */
  readonly velocity: number;
  readonly at?: number;
}
export interface LightEvent {
  /** Native audio-clock publication time when supplied by a platform adapter. */
  readonly at?: number;
  readonly midi: number;
  readonly velocity: number;
  readonly x: number;
  readonly y: number;
  /** The input placed the note (the canvas), rather than the pitch's own position. */
  readonly positioned: boolean;
  readonly owner: string;
  readonly source: NoteSource;
}
export interface DragEvent {
  readonly source: NoteSource;
  readonly midi: number;
  readonly x: number;
  readonly y: number;
  readonly dx: number;
  readonly dy: number;
  /** The voice the drag started; the drag bends and moves the note only while that voice still sounds it. */
  readonly voice?: Voice | null;
  /** Semitones of bend the drag asks for. */
  readonly bend: number;
}
export interface BendEvent { readonly source: NoteSource; readonly semitones: number; readonly midis?: Iterable<number> }
export interface KeyUpEvent { readonly source: NoteSource; readonly midi: number }
export interface PedalEvent { readonly source: NoteSource; readonly value: number }
export interface ControlEvent { readonly source: NoteSource; readonly type: 'cc' | 'program'; readonly number: number; readonly value: number; readonly channel: number }
export interface PulseInput { readonly source: 'external'; readonly band: number; readonly energy: number; readonly x: number; readonly y: number }
export interface PulseEvent extends PulseInput { readonly id: number; readonly velocity: number }

/** What a destination can answer; every hook is optional. */
export interface NoteDestination {
  readonly name: string;
  request?(note: NoteOn): void;
  press?(note: PlayedNote): void;
  release?(note: ReleasedNote): void;
  voiceOn?(event: VoiceEvent): void;
  voiceOff?(event: VoiceEvent): void;
  lightOn?(note: HeldNote, event: LightEvent): void;
  lightOff?(note: HeldNote, midi: number, at?: number): void;
  drag?(event: DragEvent): void;
  bend?(event: BendEvent): void;
  move?(midi: number, x: number, y: number, at?: number): void;
  keyUp?(event: KeyUpEvent): void;
  pedal?(event: PedalEvent): void;
  control?(event: ControlEvent): void;
  pulseOn?(pulse: PulseNote, event: PulseEvent): void;
  /** A pulse replaced by a newer one at the same id before it ended. */
  pulseCut?(id: number): void;
  pulseOff?(id: number): void;
}

export interface Timers {
  setTimeout(fn: () => void, ms: number): ReturnType<typeof setTimeout>;
  clearTimeout(id: ReturnType<typeof setTimeout> | undefined): void;
}
export interface NoteBusOptions {
  normalizer: NoteNormalizer;
  /** Builds the voice a note sounds (the audio engine, through main.js's createVoice). */
  voice(note: {midi: number; velocity: number; owner: string}): Voice;
  /** False while notes cannot play. */
  ready(): boolean;
  /** False while audio pulses cannot show (default: always ready). */
  pulseReady?(): boolean;
  maxVoices?: number;
  timers?: Timers;
}

export interface NoteBus {
  /** Backend identity for test-only diagnostics; absent on the reference implementation. */
  readonly backend?: 'rust';
  readonly normalizer: NoteNormalizer;
  /** pitch -> its held note, in strike order (the same Map for the page's life). */
  readonly held: Map<number, HeldNote>;
  /** pulse id -> its held pulse. */
  readonly pulses: Map<number, PulseNote>;
  /** The raw gesture as the note it plays (the one normalizer). */
  normalize(raw: RawNoteOn): NoteOn;
  /** Plays a gesture (or a note normalize() made); returns the note, also when the gate kept it silent. */
  on(input: RawNoteOn | NoteOn): NoteOn;
  /** Releases the source owner's voice at this pitch. */
  off(note: NoteOff): void;
  /** Every held pitch: keepPlayback releases only the player's voices (as player releases), else every voice. */
  releaseAll(keepPlayback: boolean): void;
  /** Desktop app only: let go the notes this window itself holds (its computer keys and pointers), leaving MIDI. */
  releaseOwn?(): void;
  /** The voice an owner sounds at a pitch. */
  voiceAt(midi: number, owner?: string): Voice | undefined;
  /** Held voices across every owner. */
  heldVoices(): number;
  drag(event: DragEvent): void;
  /** Bends the player's voices at these pitches, and tells the destinations. */
  bend(event: BendEvent): void;
  keyUp(event: KeyUpEvent): void;
  pedal(event: PedalEvent): void;
  control(event: ControlEvent): void;
  pulse(input: PulseInput): void;
  clearPulses(): void;
  /** Adds a destination after the others; returns its unsubscribe. */
  subscribe(destination: NoteDestination): () => void;
}

/** The browser contract is stable; its only runtime implementation is the installed Rust core. */
export type NoteBusFactory = (options: NoteBusOptions) => NoteBus;
let factory: NoteBusFactory | null = null, started = false;
export function installRustNoteBus(create: NoteBusFactory): void {
  if (started) throw new Error('The Rust note bus must load before the instrument starts.');
  factory = create;
}
export function createNoteBus(options: NoteBusOptions): NoteBus {
  if (!factory) throw new Error('The Rust note bus is not initialized.');
  started = true;
  return factory(options);
}
