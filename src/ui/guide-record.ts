/* The first-run guide's "Record a loop." step (first-run-guide.ts), as one transition over the looper's published
   phase (record/transport-phase.ts: the one place that reads the engine's state). A take that captures (a first take
   or an overdub on a song that has music) counts; while a pass runs (its count-in and the wait for a first note too)
   the step says "Play, then press ⌘R."; once more layers are kept than the step started with, it waits for play
   ("Now press play.", the desktop engine stops with the pass), and playing them completes it. */
import {capturing, inPass, phaseOf} from '../record/transport-phase.js';

/** The step's stage: waiting for a take (''), a pass under way, the take kept with the transport stopped. */
export type RecordStage = '' | 'recording' | 'kept';
export interface RecordStep { readonly saw: boolean; readonly stage: RecordStage; readonly done: boolean }
/** The looper's publication as the step reads it. */
export interface RecordSeen { state?: string; phase?: string; waiting?: boolean; countIn?: boolean; layers: number }

export function recordStep(saw: boolean, s: RecordSeen, layersAt: number): RecordStep {
  const p = phaseOf(s);
  if (inPass(p)) return {saw: saw || capturing(p), stage: 'recording', done: false};
  const kept = saw && s.layers > layersAt;
  if (kept && p === 'playing') return {saw, stage: 'kept', done: true};
  return {saw, stage: kept ? 'kept' : '', done: false};
}
