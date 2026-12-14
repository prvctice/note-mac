/* Recording a take: MediaRecorder over the scene's canvas (Film + sound, 'video') or sound alone ('audio'), with a
   parallel lossless PCM tap on the audio thread (pcm-recorder.js) for the WAV and the DAW exports. Both record
   preMaster (before mute and volume) and the recording input. Stopping saves the take (NoteTake, NoteLibrary
   through the shelf, src/record/takes.ts); the take's state goes out as session.recording and the note-recording
   event. The instrument's one record is the Display's ● (transport-ui.ts, through the record menu: design-system.ts).

   Recording integrity (docs/recording-integrity-fix.md):
   - Film is copied, right after each render (WebGL drawing buffers are not preserved), onto a separate canvas of one
     fixed size for the whole take (the starting scene resolution, rounded to even), fitted without distortion:
     H.264/MP4 encoders can silently corrupt frames when the captured canvas changes size. A film-cadence scene
     (Night Passage, sceneHost.capture) copies each exposure once and requests one encoded frame for it.
   - A take is bounded in memory (RECORD_MAX_BYTES, and the shelf's SHELF_MAX_BYTES), and five minutes are reserved
     before it starts, so a nearly full shelf never silently makes a short clip. Reaching the limit finishes the take.
   - The scene changing ends a film take; the page going to the background, graphics lost or the audio interrupted
     stop the take (each with its notice). A PCM tap that does not answer within 1.5 s of stop is finished anyway.
   Import-only (main.ts creates it). */
import type {Emit, SessionStore, Timers} from '../core/host.js';
import type {Take, TakeShelf} from './takes.js';
import type {Stamp} from './note-take.js';
import type {TakeLog} from './take-log.js';

/* Bound retained PCM and media without silently deleting anybody's takes. Browsers can substantially exceed the
   requested 12 Mbps video bitrate: allow five-minute films at the observed ~24 Mbps without changing quality. */
export let RECORD_MAX_BYTES: number, SHELF_MAX_BYTES: number;
// Browser encoder capability metadata; recording policy is owned by Rust.
export const FILM_MIMES = ['video/mp4;codecs=avc1.640028,mp4a.40.2', 'video/mp4', 'video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm'];
export const SOUND_MIMES = ['audio/mp4;codecs=mp4a.40.2', 'audio/mp4', 'audio/webm;codecs=opus', 'audio/webm'];
export type RecordMode = 'video' | 'audio';
export type RecordingState = 'idle' | 'starting' | 'recording' | 'stopping';
export function requiredBytes(mode: RecordMode, rate: number): number { return backend().requiredBytes(mode,rate); }

/** The take's MediaRecorder (the DOM's), as used here. */
export type MediaRecorderLike = Pick<MediaRecorder, 'state' | 'mimeType' | 'start' | 'stop' | 'ondataavailable' | 'onerror' | 'onstop'>;
interface MediaRecorderClass {
  new (stream: MediaStream, options: MediaRecorderOptions): MediaRecorderLike;
  isTypeSupported(type: string): boolean;
}
export interface PCMChunk { started?: number; l?: Float32Array; r?: Float32Array; done?: boolean }
/** The PCM tap's worklet node. */
export type WorkletNodeLike = AudioWorkletNode;
export interface Surface { width: number; height: number }
export interface CaptureCanvas extends Surface { captureStream?(fps?: number): MediaStream; getContext(kind: '2d', options: {alpha: boolean}): CanvasRenderingContext2D | null }
export interface PCMResult { l: Float32Array[]; r: Float32Array[]; rate: number }

export interface RecorderHost {
  window: {
    MediaRecorder?: MediaRecorderClass;
    HTMLCanvasElement?: {prototype: {captureStream?: unknown}};
    AudioWorkletNode?: new (ctx: BaseAudioContext, name: string, options: AudioWorkletNodeOptions) => WorkletNodeLike;
  };
  document: {
    getElementById(id: string): unknown;
    createElement(tag: 'canvas'): unknown;
    addEventListener(type: string, fn: () => void, capture?: boolean): void;
    removeEventListener?(type: string, fn: () => void, capture?: boolean): void;
    readonly hidden: boolean;
  };
  audio: {
    ctx: BaseAudioContext | null;
    readonly preMaster: AudioNode | undefined;
    readonly recordingInput: AudioNode | undefined;
    ensure(): void;
    status(text: string): void;
  };
  /** The scene host: the canvas of the scene drawing, and a film-cadence scene's capture. */
  scenes: {
    capture(): {canvas: unknown; cadence: string; frame(): unknown} | null | undefined;
  };
  /** Galaxy's canvas (#light-canvas). */
  lightCanvas: unknown;
  /** The scene on screen (its world id). */
  world(): string;
  /** The recovery screen is up. */
  interrupted(): boolean;
  /** Held notes (for the log's final note-offs). */
  held(): ReadonlyMap<number, {voices: ReadonlyMap<string, unknown>}>;
  log: TakeLog;
  shelf: TakeShelf;
  /** The recordings open after a take (src/ui/takes-shelf.ts). */
  showTakes(): void;
  takeId(): string;
  stamp(): Stamp;
  store: SessionStore;
  emit: Emit;
  /** The PCM recorder worklet's URL. */
  worklet: string;
  timers?: Timers;
  now?(): number;
}
export interface Recorder {
  readonly backend?: 'rust';
  /** Terminal owner teardown; independent of saving a normal stop. */
  dispose(): void;
  /** Starts a take: film + sound ('video') or sound only ('audio'). */
  start(mode: RecordMode): Promise<void>;
  /** Stops a take that records (a notice replaces the take's closing status). */
  stop(notice?: string): void;
  readonly state: RecordingState;
  /** A take is starting or recording (or finishing). */
  readonly active: boolean;
  /** This browser can film a canvas into a video recording; otherwise takes are sound only. */
  filmSupported(): boolean;
  /** The canvas a film take records now: the active scene's, the shared Pool's, else Galaxy's. */
  activeCanvas(): unknown;
  /** A renderer finished a frame on `source`: copy it into the take's fixed surface. */
  captureFrame(source: unknown): void;
  /** A film take holds its surface: only then can captureFrame copy anything (the main loop asks for the active canvas,
      a scene-host query, only then). */
  readonly filming: boolean;
  /** Each frame: a film take ends when the scene on screen changes renderer. */
  checkScene(): void;
  /** The audio context exists: load the PCM recorder's worklet on it. */
  contextCreated(ctx: BaseAudioContext): void;
  /** The take's status line (#record-status and the instrument's). */
  status(text: string): void;
  /** Bytes a take may still use: its own cap, or what is left of the shelf's. */
  budget(): number;
  /** Counts bytes a take has captured; at the budget the take finishes. */
  track(bytes: number): void;
}

export interface RecorderBackend {
  readonly recordMaxBytes: number;
  readonly shelfMaxBytes: number;
  create(host: RecorderHost): Recorder;
  requiredBytes(mode: RecordMode, rate: number): number;
}
let installed: RecorderBackend | undefined, used = false;
function backend(): RecorderBackend {
  if (!installed) throw new Error('Rust recorder is not installed. Load the application core before recording.');
  used = true; return installed;
}
export function installRustRecorder(value: RecorderBackend): void {
  if (used) throw new Error('Rust recorder cannot be replaced after use.');
  installed = value; RECORD_MAX_BYTES = value.recordMaxBytes; SHELF_MAX_BYTES = value.shelfMaxBytes;
}
export function createRecorder(host: RecorderHost): Recorder { return backend().create(host); }
