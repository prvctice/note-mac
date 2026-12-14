/* Galaxy's looks: the duelle poster inks, the colour modes a note's light is dealt from, the Depth/Range shaping, and
   the presets (Flow, Pop, Neon, Deep, …). Moved from main.js unchanged. A preset still applies through main.js
   (applyPreset), which owns the settings object; the panel and the scene shell read PRESETS from here. */

export interface RGB { r: number; g: number; b: number }
export interface HSV { h: number; s: number; v: number }
/** The settings a note's colour reads (settings.colorMode, colorRange, colorDepth, ground). */
export interface ColorSettings { colorMode?: string; colorRange: number; colorDepth: number; ground: string }

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

export function hexToRgb01(hex: string): RGB {
  const n = parseInt(hex.slice(1), 16);
  return {r: ((n >> 16) & 255) / 255, g: ((n >> 8) & 255) / 255, b: (n & 255) / 255};
}
export function rgb2hsv(c: RGB): HSV {
  const mx = Math.max(c.r, c.g, c.b), mn = Math.min(c.r, c.g, c.b), d = mx - mn;
  let h = 0;
  if (d > 0) {
    if (mx === c.r) h = ((c.g - c.b) / d) % 6;
    else if (mx === c.g) h = (c.b - c.r) / d + 2;
    else h = (c.r - c.g) / d + 4;
    h /= 6; if (h < 0) h += 1;
  }
  return {h, s: mx === 0 ? 0 : d / mx, v: mx};
}
export function hsv2rgb(h: number, s: number, v: number): RGB {
  const i = Math.floor(h * 6), f = h * 6 - i;
  const p = v * (1 - s), q = v * (1 - f * s), t = v * (1 - (1 - f) * s);
  switch (i % 6) {
    case 0: return {r: v, g: t, b: p};
    case 1: return {r: q, g: v, b: p};
    case 2: return {r: p, g: v, b: t};
    case 3: return {r: p, g: q, b: v};
    case 4: return {r: t, g: p, b: v};
    default: return {r: v, g: p, b: q};
  }
}

// ===== COLOR: the duelle poster inks =====
// From Tim's duelle project (soleil/src/palette.ts) — distilled from his
// reference posters. As LIGHT these are used at full chroma; pitch classes
// walk the wheel by fifths so harmonically close notes sit on neighboring
// inks. Octave shifts brightness of the light, never its purity.
export const INKS = ['#e44a1f', '#e9822d', '#e8a33d', '#f5e345', '#3e9b41', '#1f5e46',
  '#8fc7e8', '#2242c8', '#4457e0', '#8a4a86', '#b01e9b', '#b3283e'];
// Pool note light (Galaxy's simple Pool view): cool fluorescent whites, cyan, mint and pale yellow-green.
export const POOL_INKS = ['#D9F2EB', '#A9DDE5', '#BCEBD6', '#C8E7AC', '#ACD8E8', '#A4DCCB',
  '#E2F1EE', '#8DCDD9', '#C8EBDD', '#B5D99B', '#BBDDE7', '#91CFBA'];

export function noteBrightness(midi: number): number {
  const octave = Math.floor(midi / 12) - 1;
  return lerp(0.75, 1.25, clamp((octave - 3) / 2, 0, 1));
}

// ===== COLOR MODES =====
// 'spectrum' maps pitch->ink by fifths — but that strands reds/blues on keys a
// given piece never touches (Tim's note). Rotation modes instead DEAL the next
// ink from a curated list on every note-on, so a preset's whole color family
// shows up regardless of what's played. Re-striking a note draws a fresh ink —
// the color belongs to the moment, not the key.
export type ColorMode = {type: 'rotation'; inks: string[]} | {type: 'pitch'};
export const COLOR_MODES: Record<string, ColorMode> = {
  primary: {type: 'rotation', inks: ['#c91828', '#174acb', '#087237', '#e65c0a', '#079caf']},
  cobalt: {type: 'rotation', inks: ['#174acb', '#153783', '#c91828', '#e65c0a', '#cfaa68']},
  spectrum: {type: 'pitch'},
  neon: {type: 'rotation', inks: ['#e44a1f', '#2242c8', '#b01e9b', '#3e9b41', '#f5e345', '#8fc7e8']},
  tide: {type: 'rotation', inks: ['#2242c8', '#8fc7e8', '#1f5e46', '#3e9b41', '#4457e0', '#b01e9b']},
  ember: {type: 'rotation', inks: ['#e44a1f', '#e8a33d', '#b3283e', '#e9822d', '#f5e345']},
  bloom: {type: 'rotation', inks: ['#b01e9b', '#e85a9b', '#8fc7e8', '#f5e345', '#2242c8', '#3e9b41']},
  // terrain-scan readout, fully monochrome: three gray levels (painted as ink
  // on the Scan preset's paper; luminance sets coverage)
  scan: {type: 'rotation', inks: ['#ffffff', '#b4b4b4', '#6e6e6e']},
};

// Depth pulls every ink from poster-poppy toward deep rich pigment (more
// saturation, less blare); Range narrows how much of the palette is in play —
// low Range = a tight tonal family instead of the full spectrum.
export function shapeInk(hsv: HSV, colorDepth: number): HSV {
  const d = clamp(colorDepth, 0, 1);
  return {
    h: hsv.h,
    s: clamp(hsv.s * (1 + d * 0.4), 0, 1),
    v: clamp(hsv.v * (1 - d * 0.45), 0.08, 1),
  };
}

export interface NoteColor { hsv: HSV; rgb: RGB }
/** The ink dealer: one per Galaxy (rotation modes deal the next ink on every note, across every scene). */
export function createInkDealer(settings: () => ColorSettings): (midi: number) => NoteColor {
  let noteDealCounter = 0;
  return function noteColorFor(midi: number): NoteColor {
    const s = settings();
    const mode = COLOR_MODES[s.colorMode as string] || COLOR_MODES.spectrum;
    const range = clamp(s.colorRange, 0.15, 1);
    let hex: string;
    if (mode.type === 'pitch') {
      const pc = ((midi % 12) + 12) % 12;
      // Range compresses the fifths-walk: at 1 every pitch class has its own ink,
      // lower values fold distant pitch classes onto nearby inks.
      let idx = (pc * 7) % 12;
      idx = Math.round(idx * range) % 12;
      hex = (s.ground === 'pool' ? POOL_INKS : INKS)[idx];
    } else {
      const count = Math.max(2, Math.round(mode.inks.length * range));
      hex = mode.inks[noteDealCounter++ % count];
    }
    const shaped = shapeInk(rgb2hsv(hexToRgb01(hex)), s.colorDepth);
    return {hsv: shaped, rgb: hsv2rgb(shaped.h, shaped.s, shaped.v)};
  };
}

// ===== PRESETS =====
// A preset is a starting point (color x intensity x shape x ground); every
// slider stays live afterward — tweaking never deselects your instrument.
// Each preset argues for a different edge of the instrument. Flow and Pop are
// Tim's; the rest push one limit hard: strobe, abyss, fire, lens, void, storm,
// riso-on-paper. Presets set everything a look depends on — color depth and
// range, print, weather, ground — not just the light sliders.
export interface Preset {
  readonly id: string;
  readonly name: string;
  readonly colorMode: string;
  readonly ground: string;
  readonly values: Readonly<Record<string, number | string | boolean>>;
}
export const PRESETS: readonly Preset[] = [
  { id: 'filament', name: 'Filament', colorMode: 'cobalt', ground: 'dark', values: { exposure: 1.9, trails: .64, size: 1.65, drift: .18, grain: .035, cloud: .8, print: .03, colorDepth: .58, colorRange: 1, weather: 'still', weatherIntensity: 0, trace: .62 } },
  { id: 'flow',  name: 'Flow',  colorMode: 'primary', ground: 'dark',  values: { exposure: 2.6, trails: 0.42, size: 2.0,  drift: 0.1,  grain: 0.06, cloud: 2.0,  print: 0.07, colorDepth: 0.4,  colorRange: 1.0,  weather: 'auto',    weatherIntensity: 0.5, trace: 0.2, instrument: 'lofi' } },
  { id: 'pop',  name: 'Pop',  colorMode: 'spectrum', ground: 'dark',  values: { exposure: 2.6, trails: 0.42, size: 2.0,  drift: 0.1,  grain: 0.06, cloud: 2.0,  print: 0.07, colorDepth: 0.4,  colorRange: 1.0,  weather: 'auto',    weatherIntensity: 0.5, trace: 0.2, instrument: 'lofi' } },
  // Strobe: short exposure, fast water, crisp neon that snaps and vanishes
  { id: 'neon',  name: 'Neon',  colorMode: 'neon',     ground: 'dark',  values: { exposure: 3.1, trails: 0.22, size: 1.1,  drift: 0.7,  grain: 0.03, cloud: 1.4,  print: 0.0,  colorDepth: 0.0,  colorRange: 1.0,  weather: 'still',   weatherIntensity: 0.3 } },
  // Abyss: near-endless exposure, one inky blue family, rain lensing through it
  { id: 'deep',  name: 'Deep',  colorMode: 'tide',     ground: 'dark',  values: { exposure: 1.4, trails: 1.0,  size: 2.2,  drift: 0.06, grain: 0.08, cloud: 0.5,  print: 0.05, colorDepth: 0.85, colorRange: 0.35, weather: 'rain',    weatherIntensity: 0.8 } },
  // Fire: turbulent water, hot inks, thick embers
  { id: 'ember', name: 'Ember', colorMode: 'ember',    ground: 'dark',  values: { exposure: 2.8, trails: 0.55, size: 1.4,  drift: 0.55, grain: 0.06, cloud: 1.25, print: 0.05, colorDepth: 0.6,  colorRange: 0.7,  weather: 'breeze',  weatherIntensity: 0.9 } },
  // Lens: the water ground with drizzle — every note and drop bends the light
  { id: 'glass', name: 'Glass', colorMode: 'spectrum', ground: 'water', values: { exposure: 2.2, trails: 0.85, size: 1.8,  drift: 0.15, grain: 0.03, cloud: 1.0,  print: 0.0,  colorDepth: 0.3,  colorRange: 1.0,  weather: 'drizzle', weatherIntensity: 1.0 } },
  // Void: almost nothing — sparse motes, one deep tone, black, endless trails
  { id: 'void',  name: 'Void',  colorMode: 'tide',     ground: 'dark',  values: { exposure: 1.1, trails: 0.97, size: 2.4,  drift: 0.0,  grain: 0.0,  cloud: 0.28, print: 0.0,  colorDepth: 1.0,  colorRange: 0.18, weather: 'still',   weatherIntensity: 0.0 } },
  // Storm: the water thrown around, rain at full, everything in motion
  { id: 'storm', name: 'Storm', colorMode: 'neon',     ground: 'dark',  values: { exposure: 2.3, trails: 0.6,  size: 1.6,  drift: 1.7,  grain: 0.05, cloud: 1.3,  print: 0.0,  colorDepth: 0.25, colorRange: 1.0,  weather: 'rain',    weatherIntensity: 1.0 } },
  // Riso: daylight paper with the print pass turned up — real screenprint ink
  { id: 'paper', name: 'Riso',  colorMode: 'bloom',    ground: 'light', values: { exposure: 1.9, trails: 0.8,  size: 1.9,  drift: 0.16, grain: 0.02, cloud: 0.7,  print: 0.6,  colorDepth: 0.45, colorRange: 1.0,  weather: 'mist',    weatherIntensity: 0.6 } },
  // Scan: Death Stranding terrain readout — milky monochrome swirls on
  // off-white, motes as scanner glyphs, fully monochrome
  { id: 'scan',  name: 'Scan',  colorMode: 'scan',     ground: 'light', values: { exposure: 2.2, trails: 0.82, size: 1.6,  drift: 0.22, grain: 0.0,  cloud: 1.1,  print: 0.0,  colorDepth: 0.0,  colorRange: 1.0,  weather: 'still',   weatherIntensity: 0.0, mono: true, glyph: true, trace: 0.3 } },
  // Trip: the motes leave light tracers that ride the water
  { id: 'trip',  name: 'Trip',  colorMode: 'bloom',    ground: 'dark',  values: { exposure: 2.3, trails: 0.8,  size: 1.8,  drift: 0.35, grain: 0.04, cloud: 1.1,  print: 0.0,  colorDepth: 0.2,  colorRange: 1.0,  weather: 'breeze',  weatherIntensity: 0.6, trace: 0.85 } },
  // Felt: the lo-fi moody piano, with its own room — the first preset that
  // carries a voice as well as a look: felt piano, deep reverb, dark blue
  // family, drizzle, slow persistence
  { id: 'felt',  name: 'Felt',  colorMode: 'tide',     ground: 'dark',  values: { exposure: 1.6, trails: 0.9,  size: 2.0,  drift: 0.12, grain: 0.08, cloud: 0.6,  print: 0.12, colorDepth: 0.7,  colorRange: 0.5,  weather: 'drizzle', weatherIntensity: 0.5, trace: 0.25, instrument: 'lofi', reverb: 0.52, brightness: 6200, releaseMs: 900, attackMs: 8 } },
];
