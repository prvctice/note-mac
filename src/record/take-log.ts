/* A take's MIDI log and its session (the DAW hand-off: note-session.js, note-zip.js, note-export.js).

   While a take records, every voice that starts and stops is logged with the audio-clock time it sounds at, and so
   are the player's bends, sustain pedal and finger lifts under the pedal (the note bus's 'take-log' destination).
   src is the kind of source: 'player' or 'loop'; a loop note also carries its track, and its note-on the
   instrument it sounded in (inst): the export writes one MIDI track per NOTE track, named and programmed for it.
   One open note per owner and pitch, so Track 1, Track 2 and the keys on one pitch stay apart.

   On stop the events move onto the PCM frame grid (finish): MIDI and WAV share one timeline. The session holds
   everything a DAW needs besides the notes (tempo, meter, key, scale, voice, scene, loop, release) and where
   bar 1 falls on the audio clock: a running loop's, else the first take's bar 1 (loopBeat). Import-only. */
import type {NoteDestination} from '../core/note-bus.js';
import type {Transport, NoteTransportApi as TransportModule} from '../audio/audio-transport.js';
import type {InstrumentRecord} from '../audio/audio-instruments.js';
import type {Looper} from './note-looper.js';
import type {KeySignature, NoteSessionApi} from './note-session.js';

export interface TakeEvent {
  at: number;
  src: string;
  on?: boolean; midi?: number; vel?: number; cc?: number; value?: number; bend?: number; keyUp?: boolean;
  track?: number; inst?: string;
}
/** An event on the take's PCM frame grid: f frames from the first captured sample, t in ms. */
export interface FramedEvent extends Omit<TakeEvent, 'at'> { t: number; f: number }
export interface SessionGrid { source: string; downbeat: number; bar: number }
export interface LoopInfo { beats: number; layers: number }
export interface TakeSession {
  bpm: number; meter: number; key: KeySignature | null;
  scale: {root: string; scale: unknown; snap: boolean};
  voice: {id: string; name: string};
  scene: {id: string; name: string; look: string | null};
  loop: LoopInfo | null;
  grid: SessionGrid | {source: string; preRollFrames: number} | null;
  release: string;
  sampleRate?: number;
  busDelayFrames?: number;
}
export interface TakeLogSettings { bpm: number; root?: number; scale?: unknown; scaleMode?: unknown; instrument: string }

export interface TakeLogHost {
  Transport: Pick<TransportModule, 'parse' | 'clampTempo'>;
  transport: Pick<Transport, 'grid'>;
  Session: Pick<NoteSessionApi, 'keySignature'>;
  instruments: readonly InstrumentRecord[];
  ctx(): BaseAudioContext | null;
  settings(): TakeLogSettings;
  instrumentFor(owner: string): string;
  looper(): Partial<Looper> | null | undefined;
  /** The scene on screen and its look, by name. */
  scene(): {id: string; name: string; look: string | null};
  release(): string;
  /** For the bus delay: an offline context renders an impulse through the same node types as every voice. */
  OfflineContext?: (new (channels: number, length: number, rate: number) => OfflineAudioContext) | undefined;
  outputGuard?(ctx: BaseAudioContext): AudioNode;
}
export interface TakeLog {
  readonly backend?: 'rust';
  /** A take starts: an empty log and the session as it is now (null if it cannot be read). */
  begin(): void;
  /** The take could not start. */
  abort(): void;
  /** The log is open (a take records). */
  readonly open: boolean;
  /** The take stops: the held voices' note-offs, logged now. */
  closeHeld(held: ReadonlyMap<number, {voices: ReadonlyMap<string, unknown>}>): void;
  /** Ends the log: its events, its session and the tempo it began at. */
  end(): {events: TakeEvent[]; session: TakeSession | null; bpm: number};
  note(on: boolean, midi: number, velocity: number, owner?: string, at?: number): void;
  control(cc: number, value: number): void;
  keyUp(midi: number): void;
  bend(semitones: number): void;
  /** A beat of the tracks: the first take's bar 1 is the grid of a take with none. */
  loopBeat(when: number, beat: number): void;
  /** Audio-clock seconds -> frames from the first captured sample, plus the session's sample grid. */
  finish(events: TakeEvent[], pcm: {rate: number; start: number}, session: TakeSession | null, delay: number): FramedEvent[];
  /** Frames every voice spends in the compressor's look-ahead and the output guard before the recorder tap. */
  busDelay(rate: number): Promise<number>;
  readonly session: TakeSession | null;
  /** The 'take-log' destination. */
  readonly destination: NoteDestination;
  /** Release native journal storage. Safe to call more than once. */
  dispose(): void;
}

export type TakeLogFactory = (host: TakeLogHost) => TakeLog;
let factory: TakeLogFactory | null = null, used = false;
export function installRustTakeLog(next: TakeLogFactory): void {
  if (used) throw new Error('Install the Rust take journal before the instrument starts.');
  factory = next;
}
export function createTakeLog(host: TakeLogHost): TakeLog {
  if (!factory) throw new Error('The Rust take journal is not initialized.');
  used = true;
  return factory(host);
}
