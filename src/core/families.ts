/** The stock instruments in the Sound list's families, each in its order there. */
export const FAMILIES: Readonly<Record<string, readonly string[]>> = {
  Pianos: ['note-overtone', 'note-piano', 'note-organ'],
  Electric: ['note-phase-77', 'note-electric-piano', 'note-reed-71', 'note-clav'],
  Synth: ['note-synth', 'note-star-saw', 'note-parlor-poly', 'note-waves'],
  Strings: ['note-strings', 'note-bass', 'note-pocket-bass'],
  Percussion: ['note-bells'],
};
const stock = Object.values(FAMILIES).flat();
/** Instruments from the top of the Sound list to its end: the families, any stock instrument without one, the player's
    own (Custom), then Builder's. */
export function inListOrder<T extends {id: string; bundled: boolean; origin?: string | null}>(list: readonly T[]): T[] {
  const place = (e: T) => !e.bundled ? stock.length + (e.origin === 'builder' ? 2 : 1) : stock.includes(e.id) ? stock.indexOf(e.id) : stock.length;
  return [...list].sort((a, b) => place(a) - place(b));
}
