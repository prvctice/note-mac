import {NoteDeal as model} from './model.js';
import {mulberry32} from '../../scenes/gl/random.js';

export const colors = Object.freeze({...model.INK});
export const palettes = Object.freeze(model.DEALS.map(d => d.id));

function hex(color) {
  if (typeof color !== 'string') throw new TypeError('Expected an ink name or #rrggbb');
  if (Object.hasOwn(colors, color)) return colors[color];
  if (/^#[a-f\d]{6}$/i.test(color)) return color.toLowerCase();
  throw new RangeError('Unknown color ' + color);
}

export function contrast(a, b) {
  return model.contrast(hex(a), hex(b));
}

// Try the poster's curated combinations first, then neutral text.
export function foreground(background, minimum = 4.5) {
  if (!Number.isFinite(minimum) || minimum < 1 || minimum > 21) throw new RangeError('Expected a ratio from 1 to 21');
  const bg = hex(background);
  const ink = Object.keys(colors).find(key => colors[key] === bg);
  const choices = [...(model.PAIRS[ink] ?? []), 'offblack', 'white', '#000000'];
  const match = choices.find(c => contrast(c, bg) >= minimum);
  if (!match) throw new RangeError('No text color meets that contrast');
  return hex(match);
}

function resolve(spec) {
  const {id, tracks, ...roles} = spec;
  return {
    id,
    ink(role) {
      if (!Object.hasOwn(roles, role)) throw new RangeError('Unknown role ' + role);
      return colors[roles[role]];
    },
    roles: Object.fromEntries(Object.entries(roles).map(([k, v]) => [k, colors[v]])),
    tracks: tracks.map(([a, b]) => ({name: a, bg: colors[a], fg: colors[b]}))
  };
}

export function palette(id = palettes[0]) {
  const spec = model.DEALS.find(d => d.id === id);
  if (!spec) throw new RangeError('Unknown palette ' + id);
  return resolve(spec);
}

// Deal from the same print pairs and validate the mix against NOTE's own
// readability, track separation and role constraints before returning it.
export function generatePalette(seed = Math.floor(Math.random() * 2 ** 32)) {
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw new RangeError('Expected a uint32 seed');
  const rng = mulberry32(seed);
  const choices = [...new Set(model.DEALS.flatMap(d => d.tracks.map(([bg]) => bg)))];
  const base = rng.pick(model.DEALS);
  for (let attempt = 0; attempt < 128; attempt++) {
    const pool = [...choices];
    const tracks = base.tracks.map(() => {
      const [bg] = pool.splice(rng.int(0, pool.length - 1), 1);
      const fg = rng.pick(model.PAIRS[bg].filter(name => contrast(bg, name) >= 4.5));
      return [bg, fg];
    });
    const spec = {...base, id: 'mix-' + seed, tracks};
    if (model.holds(spec).length === 0) return resolve(spec);
  }
  return resolve({...base, id: 'mix-' + seed});
}
