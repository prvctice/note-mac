/* The song's automation as every picture of it reads it: a lane's points, and where a lane holds its control now. A lane
   runs 0 to 1 along its control's travel (rust/src/loop_format/lanes.rs), on the song's clock. Volume is a lane of its
   own kind: it is on top of the fader, which stays free; every other lane has its control, and the control shows it
   (the knob's dot) and lies still under the hand. */
import {playhead, snapshot} from '../desktop/client.js';

export type LanePoint = [number, number];
const NONE: LanePoint[] = [];
const kept = () => snapshot.audio?.loop?.document?.racks;
/** The points of the lane that moves `to` on `strip` (stripKey): 'volume', 'pan', 'reverb', 'lowCut', 'send<id>' or
    'fx:<unit>.<param>'. The same array until the song changes. */
export const lanePoints = (strip: string, to: string): LanePoint[] =>
  (to === 'volume' ? kept()?.volume?.[strip] : kept()?.lanes?.[strip + ':' + to]) ?? NONE;
/** The value of a lane at `beat`: straight between its points, held outside them; without points, `rest`. */
export function laneAt(points: readonly LanePoint[], beat: number, rest: number): number {
  const i = points.findIndex(([b]) => b > beat);
  if (i < 0) return points.at(-1)?.[1] ?? rest;
  if (!i) return points[0][1];
  const [a, g] = points[i - 1], [b, h] = points[i];
  return g + (h - g) * (beat - a) / (b - a);
}
/** Where a lane holds the control `to` of `strip` at the playhead, 0 to 1 along its travel; null: nothing holds it. */
export function laneNow(strip: string, to: string): number | null {
  const points = kept()?.lanes?.[strip + ':' + to];
  return points?.length ? laneAt(points, playhead.read(performance.now()), 0) : null;
}
/** What the lanes are and where they are read, to tell when a still picture of them is out of date. */
export const lanesMark = (): readonly unknown[] => { const lanes = kept()?.lanes; return lanes ? [lanes, playhead.read(performance.now())] : [null, null]; };

/** A low cut's travel: off at the very bottom, then 20 to 400 Hz by equal ratios (rust/dsp/src/mixer/lanes.rs). */
const CUT_OFF = .02;
export const cutAt = (u: number): number => u < CUT_OFF ? 0 : 20 * 20 ** ((u - CUT_OFF) / (1 - CUT_OFF));
export const cutPlace = (hz: number): number => hz < 20 ? 0 : CUT_OFF + (1 - CUT_OFF) * Math.log(Math.min(400, hz) / 20) / Math.log(20);
/** What a control says when it is pressed under its lane. */
export const FOLLOWS = ['Follows its automation in Tracks', 'Follows its automation', 'automated'];
