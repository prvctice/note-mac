/* Why a strip cannot be heard, from the mix alone: the master fader at the floor, its own fader at the floor, muted,
   or another strip soloed. Pure; unheard-notice.ts reads the live mix and says it. */
export type StripId = number | 'drums';
export interface StripMix { level: number; muted: boolean; soloed: boolean; /** It holds something to play. */ music?: boolean }
export interface Mix {
  master: number;
  /** The song's tracks, in order. */
  tracks: readonly StripMix[];
  drums: StripMix | null;
  /** A fader at or under this is off (dB). */
  floor: number;
}
export interface Unheard {
  cause: 'master' | 'level' | 'muted' | 'solo';
  strip: StripId;
  /** The soloed strips that silence it (cause 'solo'). */
  by: StripId[];
}
const stripsOf = (mix: Mix): [StripId, StripMix][] =>
  [...mix.tracks.map((s, t) => [t, s] as [StripId, StripMix]), ...(mix.drums ? [['drums', mix.drums] as [StripId, StripMix]] : [])];
const off = (level: number, floor: number) => !(level > floor);

/** Why `strip` cannot be heard, the first cause in the order to undo them; null when it can. */
export function unheard(mix: Mix, strip: StripId): Unheard | null {
  const own = strip === 'drums' ? mix.drums : mix.tracks[strip];
  if (!own) return null;
  const why = (cause: Unheard['cause'], by: StripId[] = []): Unheard => ({cause, strip, by});
  if (off(mix.master, mix.floor)) return why('master');
  if (off(own.level, mix.floor)) return why('level');
  if (own.muted) return why('muted');
  const soloed = stripsOf(mix).filter(([, s]) => s.soloed).map(([id]) => id);
  return soloed.length && !own.soloed ? why('solo', soloed) : null;
}

/** The song has something to play and none of it can be heard. */
export function songUnheard(mix: Mix): boolean {
  const playing = stripsOf(mix).filter(([, s]) => s.music);
  return playing.length > 0 && playing.every(([id]) => !!unheard(mix, id));
}
