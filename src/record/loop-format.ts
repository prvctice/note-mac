/* Browser types and stable entry points for Rust's stored-loop schema. sanitize() checks v1/v2 input and returns
   a clean v2 loop; tidy() normalizes take groups. The looper and autosave use the same installed implementation.
   The former TypeScript algorithms are frozen under tests/reference, never imported by the application. */

import type {AudioClip, SongSound} from '../platform/protocol.generated.js';

/** A committed note: its id, where it starts and lasts (beats), pitch and velocity; raw, its played beat on a quantized track. */
export interface LoopNote { id: number; beat: number; duration: number; midi: number; velocity: number; raw?: number }
/** A layer (a region): its track and notes; a take of a cycle recording also its group, take number and whether it is active.
    audio: the take an audio part plays (desktop loops, version 3 only: it has no notes and always a span). */
export interface Layer { track: number; notes: LoopNote[]; group?: number; take?: number; active?: boolean; span?: [number,number]; audio?: AudioClip }
/** A span of song beats (the cycle, a region's bars). */
export interface Cycle { start: number; end: number }
/** A clean loop: what snapshot() saves and sanitize() returns. The website's own loops are always version 2 (sanitize
    returns v2); version 3 comes only from the desktop engine's snapshot (audio parts, kinds: each track's MIDI or audio;
    sound: the song's sound fields, each track's attitude and environment and the song's environment, absent when
    nothing is chosen). Version 4 (desktop) adds the song's drum machine (`drums`, protocol.generated's DrumMachine); 5,
    a drum pad playing its own sound; 6, more than two tracks (`tracks`); 7, the Mixer strips' racks (`racks`,
    protocol.generated's SongRacks). */
export interface LoopData {
  version: 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10; length: number; cycle?: number[]; layers: Layer[];
  muted: boolean[]; soloed: boolean[]; quantize: number[]; quantizeStrength?: number[]; instruments: (string | null)[]; kinds?: ('midi' | 'audio')[];
  sound?: SongSound;
  /** How many tracks the song uses (a desktop song; absent: two, or as many as its parts reach). More than two make
      it version 6. */
  tracks?: number;
  /** The Mixer strips' racks (desktop, version 7; absent while no strip has an effect). */
  racks?: import('../platform/protocol.generated.js').SongRacks;
  /** The song's end (length) was set by hand: exports end there, not with the music (absent unless true; not a
      version change, older builds ignore it). */
  endSet?: boolean;
}
export interface StoredNote { id?: number; beat: number; duration: number; midi: number; velocity: number; raw?: number }
export interface StoredLayer { track?: number; notes?: (StoredNote | null)[]; group?: number; take?: number; active?: boolean; span?: number[] }
/** A loop as read back (storage, a file): the shape a good one has; sanitize() checks every field. Version 1's layers
    are bare note arrays. */
export interface StoredLoop {
  version?: number; length?: number; layers?: (StoredLayer | (StoredNote | null)[] | null)[]; cycle?: number[];
  muted?: boolean[]; soloed?: boolean[]; quantize?: number[]; instruments?: (string | null)[];
}
/** Most beats and notes a loop may hold, and most repeats a live loop plays after its part (loop_format.rs MAX_BEATS,
    MAX_NOTES, MAX_REPEATS). */
export const LIMITS={beats:4096,notes:65536,repeats:256};
/** The quantize divisions (beats; 0 is off). */
export const GRID=[0,1,.5,.25];
/** One value per track. */
export const perTrack=<V,>(n: number,fn: (t: number)=>V): V[]=>Array.from({length:n},(_,t)=>fn(t));
/** Stable entry points: the Rust entry installs its implementation before any loop is constructed or loaded. */
export interface LoopFormatBackend {
  readonly backend?: 'rust';
  /** audio: read version 3 too (audio parts and track kinds), as a host with audio tracks does. */
  sanitize(data: StoredLoop | null | undefined, tracks?: number, audio?: boolean): LoopData | null;
  tidy(layers: Layer[], skip: number): void;
}
let backend: LoopFormatBackend | null = null, used = false;
export function installRustLoopFormat(next: LoopFormatBackend): void {
  if (used) throw new Error('Install the Rust loop format before the instrument starts.');
  backend = next;
}
export function sanitize(data: StoredLoop | null | undefined, tracks?: number, audio?: boolean): LoopData | null {
  if (!backend) throw new Error('The Rust loop format is not initialized.');
  used = true;
  return backend.sanitize(data, tracks, audio);
}
export function tidy(layers: Layer[], skip: number): void {
  if (!backend) throw new Error('The Rust loop format is not initialized.');
  used = true;
  backend.tidy(layers, skip);
}
