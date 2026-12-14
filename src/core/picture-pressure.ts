/* What the hosts tell the picture governor (src/core/scene-quality.ts reportPicturePressure): the audio's pressure and
   whether a take records, read from the host's snapshot (src/desktop/client.ts: the same seam on the desktop and the web
   host). src/app.ts feeds it every events-lane poll (about 40 a second); it reports only changes.

   - Web: health's `audioPressure.strain` (src/web/host.js): the worklet's relief (src/web/relief.js) says the audio is
     strained (the picture gives way first) or relieving (voices are shed too): strained for as long as it is.
   - Desktop: health's `audioPressure.overruns` and `audioPressure.lateNotes`, cumulative counts the native engine
     publishes (rust/native-audio device::AudioPressure, desktop protocol 40): the audio is strained for HOLD_MS after
     either count rises.
   - Both: the transport's phase (`audio.loop.state.phase`): recording or overdubbing is a take that records.

   Its state (the last counts and when they last rose) is its own; the pressure itself has one owner, scene-quality.ts. */
import {reportPicturePressure} from './scene-quality.js';
import type {AudioPressure, TakePhase, PicturePressure} from './scene-quality.js';
import type {HostAudioPressure} from '../desktop/protocol.js';

/** How long a rise in a cumulative counter (an overrun, a late note) keeps the audio strained. */
export const HOLD_MS = 1000;
/** The parts of the host snapshot this reads. */
export interface PressureSnapshot {
  audioPressure?: HostAudioPressure | null;
  audio?: {loop?: {state?: {phase?: string} | null} | null} | null;
}
export interface PicturePressureFeed {
  /** One snapshot at `now` (ms): reports the pressure when it changed. */
  accept(snapshot: PressureSnapshot, now: number): void;
  /** What it last reported. */
  readonly last: PicturePressure;
}
export function createPicturePressureFeed(report: (p: Partial<PicturePressure>) => void = reportPicturePressure): PicturePressureFeed {
  let overruns = -1, lateNotes = -1, roseAt = -Infinity;
  let last: PicturePressure = {audio: 'clear', take: 'idle'};
  return {
    accept(snapshot, now) {
      const p = snapshot.audioPressure || {};
      // A counter seen for the first time is a baseline, not a rise; one that goes down (an engine restart) is one too.
      for (const [value, seen] of [[p.overruns, overruns], [p.lateNotes, lateNotes]] as const) {
        if (typeof value === 'number' && seen >= 0 && value > seen) roseAt = now;
      }
      if (typeof p.overruns === 'number') overruns = p.overruns;
      if (typeof p.lateNotes === 'number') lateNotes = p.lateNotes;
      const strained = p.strain === 'strained' || p.strain === 'relieving';
      const audio: AudioPressure = strained || now - roseAt < HOLD_MS ? 'strained' : 'clear';
      const phase = snapshot.audio?.loop?.state?.phase;
      const take: TakePhase = phase === 'recording' || phase === 'overdubbing' ? 'recording' : 'idle';
      if (audio === last.audio && take === last.take) return;
      last = {audio, take};
      report(last);
    },
    get last() { return last; },
  };
}
