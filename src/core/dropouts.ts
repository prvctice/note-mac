/* When the sound really breaks up, and when a take has a gap. Pure: src/ui/dropout-notice.ts feeds it the desktop
   snapshot on every events poll and says what it reports.

   A dropout is a rise in health's `audioPressure.overruns` (the output missed a deadline: a click or a silent block).
   Rises in one second are one dropout: a single hiccup can count several times. One is nothing the player can act on;
   REPEATS of them within WINDOW_MS raise the notice, which then stays until CLEAR_MS passed without any, so it never
   flickers. Launch, opening a song and changing the output drop a buffer or two by themselves: nothing counts for
   GRACE_MS after them, and a changed output starts clean: what broke up before it says nothing about it.

   A take that records while the notice is up may have a gap; so may an audio take whose input missed a deadline (that
   hole is in the recording itself, so one is enough). Said once, when the take ends. */

export const DROPOUT_APART_MS = 1000, REPEATS = 3, WINDOW_MS = 10_000, CLEAR_MS = 15_000, GRACE_MS = 3000;

export interface DropoutSnapshot {
  audioPressure?: {overruns?: number; inputOverruns?: number} | null;
  audio?: {loop?: {state?: {phase?: string} | null} | null} | null;
  audioTracks?: {recording?: unknown} | null;
  songs?: {opening?: unknown} | null;
  output?: {deviceId?: string | null; name?: string; sampleRate?: number; buffer?: number; available?: boolean;
    changing?: boolean; bufferRequested?: number | null} | null;
}
export interface DropoutReport {
  /** The notice: what would help, or null while the sound is fine. */
  breaking: 'buffer' | 'apps' | null;
  /** A take just ended that may have a gap (true on that one report). */
  gap: boolean;
}

export function createDropoutWatch(largestBuffer: number) {
  let overruns = -1, inputs = -1, quietUntil = -Infinity, device = '';
  let dropouts: number[] = [], last = -Infinity, up = false, recording = false, dropped = false, holed = false;
  return {
    accept(s: DropoutSnapshot, now: number): DropoutReport {
      const o = s.output;
      // The first snapshot is the launch.
      const key = JSON.stringify([o?.deviceId, o?.name, o?.sampleRate, o?.buffer, o?.available]);
      if (key !== device) { dropouts = []; up = false; }
      if (key !== device || o?.changing || s.songs?.opening) { device = key; quietUntil = now + GRACE_MS; }
      const rose = (value: number | undefined, seen: number) => typeof value === 'number' && seen >= 0 && value > seen;
      const p = s.audioPressure;
      const out = rose(p?.overruns, overruns), into = rose(p?.inputOverruns, inputs);
      // A first count, or one that went down (an engine restart), is only a baseline.
      if (typeof p?.overruns === 'number') overruns = p.overruns;
      if (typeof p?.inputOverruns === 'number') inputs = p.inputOverruns;

      const phase = s.audio?.loop?.state?.phase;
      const taking = phase === 'recording' || phase === 'overdubbing';
      if (taking && !recording) { dropped = holed = false; }

      if (now >= quietUntil) {
        if (out) {
          last = now;
          if (now - (dropouts.at(-1) ?? -Infinity) >= DROPOUT_APART_MS) dropouts.push(now);
          if (taking) dropped = true;
        }
        dropouts = dropouts.filter(at => now - at < WINDOW_MS);
        if (dropouts.length >= REPEATS) up = true;
        if (taking && into && s.audioTracks?.recording != null) holed = true;
      }
      if (up && now - last >= CLEAR_MS) { up = false; dropouts = []; }
      if (taking && up && dropped) holed = true;

      const gap = recording && !taking && holed;
      recording = taking;
      const larger = (o?.buffer ?? largestBuffer) < largestBuffer && o?.bufferRequested !== null;
      return {breaking: up ? (larger ? 'buffer' : 'apps') : null, gap};
    },
  };
}
