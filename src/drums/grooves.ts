// Ordinary editable hits, with no runtime randomizer. Playback, Undo, MIDI and the bounce all see the same steps.
import type {DrumPattern, DrumStep} from '../platform/protocol.generated.js';
import {laneLength} from './drum-model.js';

interface Groove {
  name: string;
  swing: number;
  // Voice, then alternating zero-based step and velocity percentage. Negative timing is an early hit.
  parts: [voice: number, nudge: number, ...pairs: number[]][];
}
export const GROOVES: Groove[] = [
  {name: 'Pocket', swing: 56, parts: [
    [0, 0, 0, 91, 6, 74, 8, 85, 11, 64],
    [2, 4, 4, 88, 7, 33, 12, 92, 15, 28],
    [4, -2, 0, 73, 2, 47, 4, 65, 6, 43, 8, 71, 10, 48, 12, 61],
    [5, 0, 14, 52],
  ]},
  {name: 'Four on the floor', swing: 50, parts: [
    [0, 0, 0, 89, 4, 83, 8, 87, 12, 82],
    [3, 2, 4, 83, 12, 87],
    [4, 0, 0, 48, 3, 33, 4, 43, 7, 30, 8, 46, 11, 32, 12, 40, 15, 35],
    [5, 0, 2, 63, 6, 56, 10, 65, 14, 58],
  ]},
  {name: 'Half time', swing: 53, parts: [
    [0, 0, 0, 92, 3, 60, 6, 82, 12, 75, 14, 66],
    [2, 5, 5, 29, 8, 94, 13, 35],
    [4, 0, 0, 70, 2, 46, 4, 60, 6, 42, 8, 66, 10, 49, 12, 56, 13, 31, 14, 48, 15, 37],
  ]},
  {name: 'Shuffle', swing: 66, parts: [
    [0, 0, 0, 91, 7, 62, 8, 87, 10, 72],
    [2, 2, 3, 36, 4, 83, 9, 31, 12, 90],
    [4, 0, 0, 65, 1, 39, 2, 51, 4, 63, 5, 40, 6, 47, 8, 72, 9, 46, 10, 52, 12, 60, 13, 34, 14, 52],
    [11, 1, 3, 41, 7, 50, 11, 42, 15, 56],
  ]},
];

/** The groove on an empty pattern, a bar of `bar` steps at a time: a short bar takes its start, a long one goes round
    into it again. */
export function startGroove(p: DrumPattern, groove: Groove, bar = 16): DrumPattern | null {
  if (p.lanes.some(l => l.steps?.length)) return null;
  const lanes = p.lanes.map(l => ({...l}));
  for (const [voice, nudge, ...pairs] of groove.parts) {
    const steps: DrumStep[] = [], length = laneLength(p, voice);
    for (let start = 0; start < length; start += bar) for (let offset = 0; offset < bar; offset += 16) {
      for (let i = 0; i < pairs.length; i += 2) {
        const at = start + offset + pairs[i];
        if (offset + pairs[i] < bar && at < length) steps.push({at, velocity: pairs[i + 1] / 100, ...(nudge && at > 0 ? {nudge} : {})});
      }
    }
    if (steps.length) lanes[voice] = {...lanes[voice], steps};
  }
  return {...p, lanes, swing: p.swing === 50 ? groove.swing : p.swing};
}

export type Shape = 'alternate' | 'rise' | 'fall' | 'even' | 'ghost' | 'accent';
/** Shape just the selected hits, keeping locks, flams, chance, nudges and hidden steps. The peak is
    the loudest selected hit so applying a contour twice cannot keep turning down a part. */
export function shapeHits(steps: DrumStep[], indices: number[], shape: Shape): DrumStep[] {
  const hit = new Set(indices), chosen = steps.filter(s => hit.has(s.at));
  const peak = Math.max(0, ...chosen.map(s => s.velocity));
  let i = 0;
  return steps.map(s => {
    if (!hit.has(s.at)) return s;
    const n = i++, t = n / Math.max(1, chosen.length - 1);
    const velocity = shape === 'ghost' ? .36 : shape === 'accent' ? .96 : shape === 'even' ? .8 :
      chosen.length < 2 ? s.velocity : peak * (shape === 'alternate' ? (n % 2 ? .62 : 1) :
        .42 + .58 * (shape === 'rise' ? t : 1 - t));
    return {...s, velocity: Math.round(velocity * 1000) / 1000};
  });
}
