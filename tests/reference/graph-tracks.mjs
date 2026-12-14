// Frozen graph-only dependency from src/core/tracks.ts at 9f840bd.
/* The tracks: how many loop tracks the instrument has, and their names. The core owns the number; the looper
   (note-looper.js), its home (src/record/looper-host.ts), the mixer's channels (audio-engine.js's shape,
   src/audio/mixer.ts), each track's instrument (src/audio/instruments.ts), the take log and the MIDI/session export
   (note-session.js) work for any count. The interface (the Display, the Tracks band, the Mixer card) shows two.

   Track t (0-based) plays as owner 'loop:<t>' through mixer channel 'track<t>' and is called "Track <t+1>".
   Import-only. */
/** The instrument's loop tracks. */
export const TRACK_COUNT = 2;
/** The tracks the interface shows (the Tracks band's two lanes, the Mixer's two track strips): the first two. */
export const SHOWN_TRACKS = Math.min(2, TRACK_COUNT);
/** 0 … count-1. */
export function trackIds(count = TRACK_COUNT) {
    return Array.from({ length: count }, (_, t) => t);
}
/** A track's mixer channel. */
export function trackChannel(track) {
    return ('track' + track);
}
/** A track's name as the interface and the exports say it: "Track 1" for track 0. */
export function trackName(track) {
    return 'Track ' + (track + 1);
}
/** A whole track number below count. */
export function isTrack(track, count = TRACK_COUNT) {
    return Number.isInteger(track) && track >= 0 && track < count;
}
/** A count a factory was given: a whole number of at least 1 (anything else: TRACK_COUNT). */
export function trackCount(count) {
    return Number.isInteger(count) && count >= 1 ? count : TRACK_COUNT;
}
