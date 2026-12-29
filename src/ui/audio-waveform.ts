/* Audio-part waveform geometry for the Tracks lanes (note-timeline.ts). Pure: no DOM, no canvas, no host; node tests
   import it (tests/audio-waveform.mjs).

   A take's overview is a mono min/max per bucket, bucketsPerSecond buckets a second. A part (a region) plays the take
   from song beat `at` (where its first sample sits); its [start, end] is the part that sounds. For song beat b:
     seconds into the take = (b − at) · 60 / bpm,   bucket = floor(seconds · bucketsPerSecond).
   bpm being the tempo the part's beats are counted at: a part that follows the song counts at its take's own tempo at
   every song tempo (takeClock).
   waveformColumns() turns a part into one column per `step` CSS px across its visible, sounding span (clipped to the
   part, to the view and to the audio the take holds), each with the lowest and highest sample its buckets reach, so
   the lanes can fill one symmetric flat shape. */

/** A take's overview (the native AudioPeaks reply, or anything shaped like it). */
export interface WaveformPeaks {
  bucketsPerSecond: number;
  seconds: number;
  min: ArrayLike<number>;
  max: ArrayLike<number>;
}
/** A part: the song beats it sounds over, and the beat its take starts at. */
export interface WaveformPart { start: number; end: number; at: number }
/** The lane's time axis: x = origin + (beat − scroll) · pixelsPerBeat, drawn over [0, width). */
export interface WaveformView { scroll: number; pixelsPerBeat: number; origin: number; width: number }
/** A column: its left x, its width and the sample range it covers (−1…1). */
export interface WaveformColumn { x: number; w: number; min: number; max: number }

/** What a part and its take say about tempo (the native AudioClip and AudioTake). */
export interface PartTempo { at: number; tempo?: number | null }
export interface TakeTempo { tempo?: number | null; reach?: readonly [number, number] | null }
/** The tempo the part's beats are counted at while it follows the song's: what the part says (0: it keeps its own speed),
    else its take's own. Null: it does not follow. */
export function followTempo(clip: PartTempo, take: TakeTempo | null | undefined): number | null {
  const tempo = clip.tempo ?? take?.tempo ?? 0;
  return tempo > 0 ? tempo : null;
}
/** The tempo to read a part's take at from song beat `start` on, and the beat its first sample sits at then. A part that
    follows keeps its beats at any song tempo; one whose take cannot follow that far starts where it does and runs at the
    take's own speed, as one that keeps its speed does. */
export function takeClock(clip: PartTempo, start: number, take: TakeTempo | null | undefined, song: number): {bpm: number; at: number} {
  const tempo = followTempo(clip, take), faster = tempo ? song / tempo : 1, reach = take?.reach;
  if (!tempo) return {bpm: song, at: clip.at};
  if (!reach || faster >= reach[0] && faster <= reach[1]) return {bpm: tempo, at: clip.at};
  return {bpm: song, at: start - (start - clip.at) * faster};
}

/** Seconds into the take at song beat `beat`. */
export const takeSeconds = (beat: number, at: number, bpm: number): number => (beat - at) * 60 / bpm;
/** The bucket holding `seconds` into the take. */
export const bucketAt = (seconds: number, bucketsPerSecond: number): number => Math.floor(seconds * bucketsPerSecond);
/** The song beat where the take's audio ends (its last sample). */
export const takeEnd = (at: number, seconds: number, bpm: number): number => at + seconds * bpm / 60;

const finite = (v: number) => Number.isFinite(v);
const sample = (v: number) => v < -1 ? -1 : v > 1 ? 1 : v;

/** The columns of a part's waveform (see the header); [] when nothing of it is visible or there are no peaks. */
export function waveformColumns(peaks: WaveformPeaks | null | undefined, part: WaveformPart, bpm: number, view: WaveformView, step = 1): WaveformColumn[] {
  const out: WaveformColumn[] = [];
  if (!peaks || !(bpm > 0) || !(view.pixelsPerBeat > 0) || !(step > 0)) return out;
  const bps = peaks.bucketsPerSecond, count = Math.min(peaks.min.length, peaks.max.length);
  if (!(bps > 0) || !count || ![part.start, part.end, part.at, view.scroll, view.origin, view.width].every(finite)) return out;
  // The beats that sound and hold audio: the part, from the take's first sample to the last bucket it has.
  const audioEnd = part.at + count / bps * bpm / 60;
  const b0 = Math.max(part.start, part.at), b1 = Math.min(part.end, audioEnd);
  if (!(b1 > b0)) return out;
  const xOf = (b: number) => view.origin + (b - view.scroll) * view.pixelsPerBeat;
  const beatOf = (x: number) => view.scroll + (x - view.origin) / view.pixelsPerBeat;
  const x0 = Math.max(0, xOf(b0)), x1 = Math.min(view.width, xOf(b1));
  if (!(x1 > x0)) return out;
  for (let x = x0; x < x1 - 1e-9; x += step) {
    const right = Math.min(x1, x + step);
    const s0 = takeSeconds(beatOf(x), part.at, bpm), s1 = takeSeconds(beatOf(right), part.at, bpm);
    // A hair of tolerance: beat arithmetic must not tip a column's edge into its neighbour's bucket.
    let i0 = Math.floor(s0 * bps + 1e-7), i1 = Math.max(i0, Math.ceil(s1 * bps - 1e-7) - 1);
    i0 = Math.max(0, i0); i1 = Math.min(count - 1, i1);
    if (i1 < i0) continue;
    let lo = Infinity, hi = -Infinity;
    for (let i = i0; i <= i1; i++) {
      const a = +peaks.min[i], b = +peaks.max[i];
      if (finite(a) && a < lo) lo = a;
      if (finite(b) && b > hi) hi = b;
    }
    if (lo === Infinity || hi === -Infinity) continue;
    lo = sample(lo); hi = sample(hi);
    out.push({x, w: right - x, min: Math.min(lo, hi), max: Math.max(lo, hi)});
  }
  return out;
}

/** A part's volume and fades (AudioClip): each fade `[start, end]` in beats from `at`. */
export interface PartShape extends PartTempo { gain?: number; fadeIn?: readonly number[]; fadeOut?: readonly number[] }
/** A part as it sounds along the song: its level, and each fade's `[start, end]` in song beats. */
export interface Envelope { gain: number; head: readonly [number, number] | null; tail: readonly [number, number] | null }
/** The fades' lengths in beats, from the start and back from the end of a part on `start`–`end`. */
export function fadeLengths(clip: PartShape, start: number, end: number): [number, number] {
  const room = Math.max(0, end - start), within = (v: number) => Math.min(room, Math.max(0, v));
  return [clip.fadeIn ? within(clip.at + clip.fadeIn[1] - start) : 0, clip.fadeOut ? within(end - clip.at - clip.fadeOut[0]) : 0];
}
/** The part's envelope. A live loop's part fades in once and fades out at its last repeat's end, `repeated` beats
    after its own. */
export function envelopeOf(clip: PartShape, repeated = 0): Envelope {
  const span = (r: readonly number[] | undefined, by: number): [number, number] | null => r ? [clip.at + r[0] + by, clip.at + r[1] + by] : null;
  return {gain: 10 ** ((clip.gain || 0) / 20), head: span(clip.fadeIn, 0), tail: span(clip.fadeOut, repeated)};
}
/** A fade's gentle curve: 0–1 across it, the engine's quarter sine. */
export const fadeCurve = (t: number) => Math.sin(Math.min(1, Math.max(0, t)) * Math.PI / 2);
export function envelopeAt({gain, head, tail}: Envelope, beat: number): number {
  return gain * (head ? fadeCurve((beat - head[0]) / (head[1] - head[0])) : 1) * (tail ? fadeCurve((tail[1] - beat) / (tail[1] - tail[0])) : 1);
}
