/* The song's time signature as the page reads it (rust/src/signature.rs says what each means to the engine). One
   source for the whole window: the tracks band binds it to the looper (a popped-out window, to what it is served),
   and everything that counts bars reads it here. A beat is a quarter note. */
export const SIGNATURES = ['2/4', '3/4', '4/4', '5/4', '6/4', '7/4', '6/8', '7/8', '9/8', '12/8'] as const;
export type Signature = typeof SIGNATURES[number];
export interface SongMeterSource { readonly meter?: string; setMeter?(signature: Signature): void }

const parts = (signature?: string | null): [number, number] => {
  const [over, under] = (signature || '4/4').split('/').map(Number);
  return over > 0 && under > 0 ? [over, under] : [4, 4];
};
/** A bar in beats (7/8: 3.5). */
export const barBeats = (signature?: string | null): number => { const [over, under] = parts(signature); return over * 4 / under; };
/** The beats between two clicks: the written note value. */
export const clickBeats = (signature?: string | null): number => 4 / parts(signature)[1];
/** The beats of one felt beat, where the grid draws its beat lines: a dotted quarter in 6/8, 9/8 and 12/8, an eighth
    in 7/8. */
export const feltBeats = (signature?: string | null): number => { const [over, under] = parts(signature); return under === 8 && over % 3 === 0 ? 1.5 : 4 / under; };

let source: SongMeterSource = {};
export const songMeter = {
  bind(next: SongMeterSource): void { source = next; },
  value: (): Signature => (SIGNATURES as readonly string[]).includes(source.meter || '') ? source.meter as Signature : '4/4',
  beats: (): number => barBeats(songMeter.value()),
  /** It can be chosen here. */
  settable: (): boolean => !!source.setMeter,
  set(signature: Signature): void { source.setMeter?.(signature); },
};
