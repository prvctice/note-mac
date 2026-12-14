/* The takes shelf: every take this page knows (newest first), whether in memory only or saved in this browser
   (NoteLibrary, IndexedDB). A save is confirmed only after its transaction commits; then the take's media and PCM are
   released from memory and load on demand (content), just as after a reload, so saved takes do not accumulate
   gigabytes. A failed save keeps the payloads and offers Retry. A take not saved and not downloaded makes leaving
   the page ask first (as does a take recording).

   Also the Library's batch operations (the instrument's takes: save several as one file or zip, delete several with one
   confirmation, in one transaction). No DOM: the rows are src/ui/takes-shelf.ts. Import-only. */
import type {Emit} from '../core/host.js';
import type {FramedEvent, TakeSession} from './take-log.js';
import type {Take as NoteTakeModel} from './note-take.js';
import type {NoteLibraryApi} from './note-library.js';
import type {NoteBatchApi} from './note-library-batch.js';
import type {TakeContent} from './note-export.js';
import type {ShareNavigator} from './note-share.js';

export type {TakeContent};

export interface PCM { l: Float32Array[]; r: Float32Array[]; rate: number }
export interface PCMStats { frames: number; rate: number; seconds: number; peak: number; rms: number }
/** A take on the shelf: note-take.js's take (its fields, media and PCM) as recorded or listed, with the shelf's own state. */
export interface Take extends NoteTakeModel {
  id: string;
  duration: number;
  downloaded: boolean;
  wavBlob?: Blob | null;
  midiEvents?: FramedEvent[];
  session?: TakeSession | null;
  pcmStats?: PCMStats;
  persistent?: boolean;
  saving?: boolean;
  saveError?: boolean;
  deleting?: boolean;
}
/** The local library (note-library.js) and the Library's batch (note-library-batch.js), as the shelf uses them. */
export type Library = Pick<NoteLibraryApi, 'saveTake' | 'updateTake' | 'getTake' | 'listTakes' | 'deleteTakes'>;
export type Batch = Pick<NoteBatchApi, 'save' | 'deleteText'>;

export interface TakeShelfHost {
  /** The local library (note-library.js), when this browser has one. */
  library(): Library | undefined;
  Batch: Batch;
  window: {addEventListener(type: string, fn: (e: BeforeUnloadEvent) => void): void; removeEventListener(type: string, fn: (e: BeforeUnloadEvent) => void): void; confirm(text: string): boolean};
  navigator: ShareNavigator;
  /** A take is starting or recording. */
  recording(): boolean;
  /** The rows (src/ui/takes-shelf.ts). */
  render(): void;
  /** Stops whatever is playing from these takes (the film player included). */
  stopPlayback(ids: Set<string>): void;
  download(blob: Blob, name: string): void;
  status(text: string): void;
  release(): string;
  emit: Emit;
}
export interface TakeShelf {
  readonly backend?: 'rust';
  /** Terminal controller cleanup; does not discard take payloads or cancel committed storage. */
  dispose?(): void;
  /** Newest first. */
  readonly takes: Take[];
  /** Redraws the rows. */
  render(): void;
  /** Bytes the shelf holds in memory (media, WAV, PCM). */
  bytes(): number;
  /** Saves a take; releases its payloads once the save commits. */
  persist(take: Take): Promise<void>;
  /** A kept copy outside the browser: no leave warning, no delete confirmation, and the stored record remembers it. */
  markDownloaded(take: Take): void;
  /** The take's media and PCM, from memory or from storage. */
  content(take: Take): Promise<TakeContent>;
  /** Several takes at once (refused while recording or while one is still saving); a failure changes nothing. */
  deleteTakes(list: Take[]): Promise<void>;
  /** Leaving the page asks first while a take records or one is neither saved nor downloaded. */
  syncWarning(): void;
  /** The newest take's audio statistics. */
  lastStats(): PCMStats | null;
  /** The Library's batch API (the instrument's takes, src/core/instrument.ts). */
  readonly api: {
    save(ids: string[], progress?: (index: number, total: number) => void): Promise<{count: number; name: string} | null>;
    remove(ids: string[]): Promise<number>;
  };
}

export interface TakeShelfBackend {
  readonly backend: 'rust';
  pcmStats(pcm: PCM): PCMStats;
  takeBytes(take: Take): number;
  create(host: TakeShelfHost): TakeShelf;
}
let backend: TakeShelfBackend | undefined, used = false;
export function installRustTakeShelf(next: TakeShelfBackend): void {
  if (used) throw new Error('The Rust take shelf is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust take shelf is required.');
  backend = next;
}
function required(): TakeShelfBackend {
  if (!backend) throw new Error('The Rust take shelf has not been initialized.');
  used = true; return backend;
}
export function takeShelfBackend(): 'rust' { return required().backend; }
export function pcmStats(pcm: PCM): PCMStats { return required().pcmStats(pcm); }
export function takeBytes(take: Take): number { return required().takeBytes(take); }
export function createTakeShelf(host: TakeShelfHost): TakeShelf { return required().create(host); }
