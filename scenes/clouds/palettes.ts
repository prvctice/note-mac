/* Cumulus colour.

   Rest colour is baked per dot in clouds.ts (a continuous cream → pink → lilac → blue-violet ramp from the cloud's own
   light). What lives here is the light a note switches on inside a cloud: ten saturated hues, chosen "kind of
   randomly" by a hash of the note count, never one of the previous few. */

export type RGB = readonly [number, number, number];
export interface Hue { readonly name: string; readonly rgb: RGB }

function rgb(hex: string): RGB {
  const n = parseInt(hex.slice(1), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}
const hue = (name: string, hex: string): Hue => ({name, rgb: rgb(hex)});

export const HUES: readonly Hue[] = [
  hue('acid yellow', '#e8ff00'),
  hue('orange', '#ff7a00'),
  hue('coral red', '#ff3a26'),
  hue('hot pink', '#ff1f8e'),
  hue('magenta', '#f010e0'),
  hue('purple', '#8a24ff'),
  hue('electric blue', '#1f4dff'),
  hue('cyan', '#00d8ff'),
  hue('teal', '#00e0a8'),
  hue('acid green', '#62ff12')
];
/** The snare's flash. */
export const WHITE_HOT: RGB = [1, 0.97, 0.92];
