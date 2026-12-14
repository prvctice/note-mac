/* The tracks: how many loop tracks the instrument has, and their names. The core owns the number; the looper
   (note-looper.js), its home (src/record/looper-host.ts), the mixer's channels (audio-engine.js's shape,
   src/audio/mixer.ts), each track's instrument (src/audio/instruments.ts), the take log and the MIDI/session export
   (note-session.js) and interface derive their count from here.

   Two counts. ENGINE_TRACKS is the Rust engine's capacity (rust/src/config.rs TRACK_COUNT, generated): every per-track
   array the engine's ABIs and the desktop's native state carry is that long, and a desktop song uses 1 up to that many
   of them (its looper state's `tracksInUse`). TRACK_COUNT is the tracks the website's instrument has and the interface
   shows (rust/src/config.rs LEGACY_TRACKS): two, as every song had before songs chose their count.

   Track t (0-based) plays as owner 'loop:<t>' through mixer channel 'track<t>' and is called "Track <t+1>".

   What the interface shows (the one rule every view reads: the Tracks band's lanes and headers, the Mixer's strips, the
   Library's song shape, the popped-out windows through their bridges): tracksVary(looper) says whether the host lets a
   song choose its count (the desktop: its looper holds more than TRACK_COUNT and adds and removes them), and
   tracksShown(looper) is that count (the song's tracksInUse, 1 … ENGINE_TRACKS), else TRACK_COUNT (the website: two,
   always). tracksRoom(looper) is how many a view builds once (the most it can show). Import-only. */

import {ENGINE_TRACK_COUNT} from '../platform/protocol.generated.js';

/** The engine's tracks (its capacity), generated from the shared Rust engine configuration. */
export const ENGINE_TRACKS: number = ENGINE_TRACK_COUNT;
/** The website instrument's loop tracks (its looper, mixer and exports): two. */
export const TRACK_COUNT = 2;
/** The tracks the website's Tracks band and Mixer show, and a desktop song's before its looper has said: two. */
export const SHOWN_TRACKS = TRACK_COUNT;

/** A looper as the interface asks it how many tracks to show (src/record/note-looper.ts Looper's own members). */
export interface TrackCountSource {
  readonly tracks?: number;
  readonly tracksInUse?: number;
  addTrack?(): unknown;
}
/** Whether a song chooses its own number of tracks (the desktop's looper holds more than the website's two and adds and
    removes them); never on the website. */
export function tracksVary(looper: TrackCountSource | null | undefined): boolean {
  return !!looper && typeof looper.addTrack === 'function' && Number.isInteger(looper.tracks) && (looper.tracks as number) > TRACK_COUNT;
}
/** How many tracks the interface builds once: the looper's capacity where songs choose their count, else TRACK_COUNT. */
export function tracksRoom(looper: TrackCountSource | null | undefined): number {
  return tracksVary(looper) ? Math.min(ENGINE_TRACKS, looper!.tracks as number) : TRACK_COUNT;
}
/** How many tracks the interface shows now: the song's own (tracksInUse, 1 … tracksRoom) where songs choose it, else
    TRACK_COUNT. */
export function tracksShown(looper: TrackCountSource | null | undefined): number {
  if (!tracksVary(looper)) return TRACK_COUNT;
  const n = looper!.tracksInUse, room = tracksRoom(looper);
  return Number.isInteger(n) ? Math.max(1, Math.min(room, n as number)) : Math.min(room, TRACK_COUNT);
}

/** A track's mixer channel: 'track0', 'track1', … */
export type TrackChannel = `track${number}`;

/** 0 … count-1. */
export function trackIds(count: number = TRACK_COUNT): number[] {
  return Array.from({length: count}, (_, t) => t);
}
/** A track's mixer channel. */
export function trackChannel(track: number): TrackChannel {
  return ('track' + track) as TrackChannel;
}
/** A track's name as the interface and the exports say it: "Track 1" for track 0. */
export function trackName(track: number): string {
  return 'Track ' + (track + 1);
}
/** The longest track name a player may give (rust/src/loop_format.rs TRACK_NAME_MAX). */
export const TRACK_NAME_MAX = 24;
/** A looper as the interface asks it for a track's own name (the desktop's: its published track info). */
export interface TrackNameSource { trackInfo?(): readonly ({name?: string | null} | null | undefined)[] | null | undefined }
/** A track's name as every view says it: its own (a desktop song's, given by the player) or its default, "Track 1". The
    one rule the header, the Mixer, the menus, the toasts and the record words read. */
export function trackLabel(looper: TrackNameSource | null | undefined, track: number): string {
  let own: unknown = null;
  try { own = looper?.trackInfo?.()?.[track]?.name; } catch (_) { own = null; }
  return typeof own === 'string' && own.trim() ? own : trackName(track);
}
/** A typed name as the engine keeps it (loop_format.rs track_name): control characters out, spaces folded, trimmed, at
    most TRACK_NAME_MAX characters; '' or the track's own default ("Track 2" typed on Track 2) is null, the default. */
export function cleanTrackName(text: string, track: number): string | null {
  const folded = String(text).replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').split(/\s+/).filter(Boolean).join(' ');
  const name = [...folded].slice(0, TRACK_NAME_MAX).join('').trimEnd();
  return !name || name === trackName(track) ? null : name;
}
/** A whole track number below count. */
export function isTrack(track: unknown, count: number = TRACK_COUNT): track is number {
  return Number.isInteger(track) && (track as number) >= 0 && (track as number) < count;
}
/** A count a factory was given: a whole number of at least 1 (anything else: TRACK_COUNT). */
export function trackCount(count: unknown): number {
  return Number.isInteger(count) && (count as number) >= 1 ? count as number : TRACK_COUNT;
}
