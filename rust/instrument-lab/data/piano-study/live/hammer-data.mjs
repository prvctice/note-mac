// LIVE.md pass 6: the recordings' string partials and the tables' strings.
//
// hammer-partials-16.json (harm.mjs rec16, rounded): per sampled key and
// every one of the reference's 16 layers, each partial's energy 20-150 ms
// after the strike, the energy midway between partials, and the same bins'
// floor in the file's tail: [n, hz, y, between, floor] dB.
// (hammer-partials.json is the same for the four layers 3/7/11/15 of pass 5.)
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
export const TABLES = JSON.parse(fs.readFileSync(here + '../../../../instrument/tables/note-grand.json'));
export const HP = JSON.parse(fs.readFileSync(here + 'hammer-partials-16.json'));
export const LAYERS = [...Array(16)].map((_, i) => i + 1);
// held-out layers: never fitted; their takes get a speed from their own
// partials under 1 kHz only, and every partial above is a prediction.
export const HELD_LAYERS = [2, 6, 10, 14];
export const SAMPLED = Object.keys(HP).map(Number).filter(k => k < 108); // C8 is 94 cents sharp: out
export const held = k => k % 12 === 3; // the Eb keys are never fitted
export const keyOf = midi => TABLES.keys.find(k => k.midi === midi);
// A take reads partial n when
// - it stands 6 dB over the energy between the partials (below 80 Hz
//   spacing the window cannot resolve that, and only the floor reads);
// - 10 dB over the floor (the file's tail).
// Soft takes also carry, at the partials' frequencies, a level that does
// not grow with the strike (A3 partials 26-36 sit at -35 to -45 dB from
// layer 1 to 7; C6 partial 5 at -25 to -18 from layer 1 to 8, while its
// fundamental grows 11 dB): not the hammer's string sound, which grows
// faster the higher the partial. The fit carries it as an explicit term
// (hammer-fit.mjs, score: a level per partial, the same in every take).
export const BETWEEN_DB = 6, FLOOR_DB = 10;
export function partialsOf(midi) {
  const D = HP[midi], rows = D[16];
  const out = [];
  for (let i = 0; i < rows.length; i++) {
    const r = LAYERS.map(l => D[l][i]);
    // pass 7: the 'between' bins are clean of the partial's own skirt (the
    // 130 ms Hann's main lobe, +-15 Hz) where the LOCAL spacing is 75 Hz or
    // more; a bass key's high partials are spread that far by inharmonicity,
    // so the test applies there too (pass 6 skipped it for the whole key and
    // let the attack's noise through: the bass's 'flat' readings).
    const sp = i + 1 < rows.length ? rows[i + 1][1] - rows[i][1] : rows[i][1] - rows[i - 1][1];
    const resolved = sp >= 75;
    out.push({
      n: r[0][0], hz: r[0][1],
      y: r.map(x => x[2]),
      ok: r.map(x => (resolved ? x[2] - x[3] >= BETWEEN_DB : true) && x[2] - x[4] >= FLOOR_DB),
    });
  }
  return out;
}
