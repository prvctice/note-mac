/* The drawn playhead: where the song is at the speakers, on any frame. The engine says where the playhead was at a
   renderer time and how fast it moves (the state lane's transport: position, at, rate), and which renderer time is
   being heard (the events lane's clock.heard). Between those the page's own clock carries it.

   Only pictures read this. Anything that changes the song (an edit, a paste, a split, a recording) uses the engine's
   exact position. */

export interface PlayheadAnchor {
  /** The engine's position (beats) at renderer second `at`, moving `rate` beats a second; rate 0: at rest there. */
  position: number; at: number; rate: number;
  /** The cycle the position wraps in (`len` 0: none) and where a song without a loop ends. */
  lo: number; len: number; end: number;
}
export interface Playhead {
  /** A clock reading: renderer seconds `heard`, read somewhere between page times `sent` and `received` (ms). */
  clock(heard: number, sent: number, received: number): void;
  anchor(next: PlayheadAnchor | null): void;
  read(now: number): number;
  /** The playhead is travelling: a picture of it changes from frame to frame. */
  readonly moving: boolean;
}

/** Readings are held this long (ms): the one with the quickest round trip is the truest. */
const WINDOW_MS = 1500;
/** A clock off by more than this (s), past what its round trip explains, is another clock (a stall, a device change). */
const CLOCK_JUMP = .1;
/** How fast the clock in use closes on the readings: a tenth of real time, never visible as a step. */
const SLEW = .1;
/** Without a fresh reading the playhead runs on this far (s) and then waits. */
const AHEAD = .25;
/** An anchor this far (s of music) from where the last one led is a seek. */
const SEEK = .06;
/** A correction smaller than this (s of music) is worked off at SLEW of the song's speed, never as a step or a move
    backwards; larger is shown at once. */
const HOLD = .25;

export function createPlayhead(): Playhead {
  let at: PlayheadAnchor | null = null;
  // The last value drawn, unwrapped in the current anchor's terms (null: take the next as it comes), the heard time it
  // was drawn for, and whether it is standing at a resting position until the sound gets there.
  let shown: number | null = null, shownAt = 0, holding = false;
  // `doubt`: half the round trip, the most a reading can be out by (s).
  let readings: {offset: number; doubt: number; now: number}[] = [], last: {heard: number; now: number} | null = null;
  let used: number | null = null, usedAt = 0, strays = 0;
  const truest = () => readings.reduce((best, r) => r.doubt <= best.doubt ? r : best);

  function clock(heard: number, sent: number, received: number): void {
    if (!Number.isFinite(heard) || !(received >= sent)) return;
    const now = (sent + received) / 2, offset = heard - now / 1000, doubt = (received - sent) / 2000;
    readings = readings.filter(r => now - r.now < WINDOW_MS);
    if (readings.length && Math.abs(offset - truest().offset) > CLOCK_JUMP + doubt) {
      // One reading far from the rest is ignored; a second says the clock really is there.
      if (++strays < 2) return;
      readings = [];
    }
    strays = 0;
    readings.push({offset, doubt, now});
    last = {heard, now};
  }
  /** The renderer seconds heard at `now`. */
  function heardAt(now: number): number | null {
    if (!last) return null;
    const target = truest().offset;
    if (used === null || Math.abs(target - used) > CLOCK_JUMP) used = target;
    else {
      const step = SLEW * Math.max(0, now - usedAt) / 1000;
      used += Math.max(-step, Math.min(step, target - used));
    }
    usedAt = now;
    return Math.min(used + now / 1000, last.heard + AHEAD);
  }
  function anchor(next: PlayheadAnchor | null): void {
    const was = at;
    if (was && next && was.position === next.position && was.at === next.at && was.rate === next.rate
      && was.lo === next.lo && was.len === next.len && was.end === next.end) return;
    at = next;
    if (!next || !(next.rate > 0)) { shown = null; return; }
    if (!was) { shown = null; return; }
    if (!(was.rate > 0)) {
      // Starting from rest: hold where it stood until the sound gets there. Anywhere else is a jump.
      let from = was.position;
      let to = next.position;
      if (next.len > 0) to += Math.round((from - to) / next.len) * next.len;
      from += next.position - to;
      shown = to >= was.position - SEEK * next.rate && to <= was.position + 2 * HOLD * next.rate ? from : null;
      holding = shown !== null;
      shownAt = 0;
      return;
    }
    // Where the last anchor led, against where this one says: a turn of the cycle is the same place.
    const led = was.position + (next.at - was.at) * was.rate;
    const turns = next.len > 0 ? Math.round((led - next.position) / next.len) * next.len : 0;
    const off = Math.abs(next.position + turns - led);
    // A new tempo moved it somewhere between the two reads.
    const slack = SEEK * next.rate + Math.abs(next.rate - was.rate) * Math.abs(next.at - was.at);
    if (off > slack) shown = null;
    else if (shown !== null) shown -= turns;
  }
  function read(now: number): number {
    if (!at) return 0;
    const heard = at.rate > 0 ? heardAt(now) : null;
    if (heard === null) return at.position;
    const target = at.position + (heard - at.at) * at.rate;
    let beat = target;
    if (shown === null) {
      // Just after a seek to the cycle's start the sound has not reached it: stand there, not at the cycle's end.
      if (at.len > 0 && target < at.lo && at.position >= at.lo) beat = at.lo;
      holding = beat > target;
    } else if (holding) {
      if (target < shown && shown - target < HOLD * at.rate) beat = shown;
      else holding = false;
    } else {
      // Carry on from the last frame at the song's speed, and lean toward what the engine now says.
      const dt = Math.max(0, heard - shownAt), ideal = shown + dt * at.rate, error = target - ideal;
      if (Math.abs(error) < HOLD * at.rate) beat = ideal + Math.max(-SLEW * dt * at.rate, Math.min(SLEW * dt * at.rate, error));
    }
    shownAt = heard;
    beat = Math.min(beat, at.end);
    shown = beat;
    if (at.len > 0 && (beat >= at.lo + at.len || beat < at.lo)) return at.lo + ((beat - at.lo) % at.len + at.len) % at.len;
    return Math.max(0, beat);
  }
  return {clock, anchor, read, get moving() { return !!at && at.rate > 0; }};
}
