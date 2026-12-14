/* Stable DAW handoff API. Rust owns note routing, the MIDI encoder and the
   existing session.json/README schema; the browser retains media and storage. */
import type {Take} from './note-take.js';
import type {ZipEntry} from './note-zip.js';

/** One entry of a take's MIDI log (src/record/take-log.ts writes them; older takes carry only t, on, midi, vel). */
export interface LogEvent {
  /** The PCM frame it happened at (older takes: t, in ms). */
  f?: number; t?: number;
  on?: boolean; midi?: number; vel?: number;
  /** Its source ('player', 'demo', 'loop'), and a loop note's track and instrument id. */
  src?: string; track?: number; inst?: string;
  keyUp?: boolean; cc?: number; value?: number; bend?: number;
}
export interface KeySignature { root: number; mode: string; name: string; sf: number; mi: number }
export interface Voice { id: string; name: string; program?: number | null }
/** The take's session (src/record/take-log.ts): what the DAW hand-off says beside the notes. */
export interface SessionInfo {
  sampleRate?: number;
  bpm?: number;
  meter?: number;
  key?: KeySignature | null;
  scale?: unknown;
  grid?: {preRollFrames?: number; source?: string} | null;
  voice?: Voice | null;
  scene?: unknown;
  loop?: unknown;
  release?: string | null;
  busDelayFrames?: number | null;
}
export type TrackEvent =
  | {f: number; type: 'on'; midi: number; vel: number; end: number | null}
  | {f: number; type: 'cc'; cc: number; value: number}
  | {f: number; type: 'bend'; bend: number}
  | {f: number; type: 'program'; program: number};
/** One MIDI track: a source's notes and controllers on the PCM frame clock. */
export interface MidiTrack { src: string; name: string; channel: number; events: TrackEvent[]; instrument?: string; program?: number }
export interface MidiOptions {
  bpm?: number; meter?: number; key?: KeySignature | null; name?: string; rate?: number;
  /** Frames of pre-roll; end: the last frame. */
  offset?: number; end?: number;
  tracks?: MidiTrack[]; format?: number; ppq?: number;
}
/** The take fields the hand-off reads. */
export type SessionTake = Pick<Take, 'midiEvents' | 'bpm' | 'id' | 'createdAt' | 'mode'>;
export interface SessionFiles { base: string; mix: string; midi: string }
/** The existing DAW handoff manifest. This is not a reloadable app project. */
export interface Manifest {
  format: string; version: number; app: {name: string; release: string | null};
  take: {name: string; id: string | null; recorded: string; mode: string; seconds: number; takeSeconds: number;
    sampleRate: number; frames: number; preRollFrames: number; preRollSeconds: number};
  tempo: {bpm: number; meter: number[]; grid: SessionInfo['grid'] | null};
  key: {root: string; mode: string; name: string} | null;
  scale: unknown; voice: Voice | null; scene: unknown; loop: unknown;
  files: {mix: string; midi: string; readme: string};
  midi: {format: number; ppq: number; busDelayFrames: number | null;
    tracks: {name: string; channel: number; notes: number; instrument?: string}[]};
}
export interface TrackOptions {rate?: number; end?: number | null; tracks?: number}
export interface MidiFileOptions {rate?: number; frames?: number; offset?: number; name?: string; format?: number; tracks?: number; trackList?: MidiTrack[]}
export interface ManifestOptions {take: SessionTake; session?: SessionInfo; rate: number; frames: number; offset?: number; files: SessionFiles; trackList?: MidiTrack[]; release?: string | null}
export interface PackOptions {take: SessionTake; session: SessionInfo; rate: number; frames: number; offset?: number; wav: ZipEntry['data']; base: string; release?: string | null; format?: number; tracks?: number}
export interface SessionPack {manifest: Manifest; midi: Uint8Array<ArrayBuffer>; entries: ZipEntry[]}
export interface SessionBackend {
  readonly backend?: 'rust';
  keySignature(root: number, mode: string | undefined): KeySignature | null;
  tracks(events: LogEvent[] | null | undefined, options?: TrackOptions): MidiTrack[];
  takeTracks(take: SessionTake, session: SessionInfo | null | undefined, rate: number, frames?: number, count?: number): MidiTrack[];
  midi(options?: MidiOptions): Uint8Array<ArrayBuffer>;
  midiFile(take: SessionTake, session: SessionInfo | null | undefined, options?: MidiFileOptions): Uint8Array<ArrayBuffer>;
  manifest(options: ManifestOptions): Manifest;
  readme(manifest: Manifest): string;
  pack(options: PackOptions): SessionPack;
}
export const PPQ = 960;
let backend: SessionBackend | null = null, used = false;
export function installRustSession(next: SessionBackend): void {
  if (used) throw new Error('Install the Rust session exporter before the instrument starts.');
  backend = next;
}
function required(): SessionBackend {
  if (!backend) throw new Error('The Rust session exporter is not initialized.');
  used = true;
  return backend;
}
export const keySignature: SessionBackend['keySignature'] = (...args) => required().keySignature(...args);
export const tracks: SessionBackend['tracks'] = (...args) => required().tracks(...args);
export const takeTracks: SessionBackend['takeTracks'] = (...args) => required().takeTracks(...args);
export const midi: SessionBackend['midi'] = (...args) => required().midi(...args);
export const midiFile: SessionBackend['midiFile'] = (...args) => required().midiFile(...args);
export const manifest: SessionBackend['manifest'] = (...args) => required().manifest(...args);
export const readme: SessionBackend['readme'] = (...args) => required().readme(...args);
export const pack: SessionBackend['pack'] = (...args) => required().pack(...args);
export const NoteSession = {PPQ, keySignature, tracks, takeTracks, midi, midiFile, manifest, readme, pack};
export type NoteSessionApi = typeof NoteSession;
