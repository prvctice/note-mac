/* The instrument's case: black (the default), or one of seven colors chosen in Settings → Look.

   A case has two halves. Its materials (the body, a key, words, hairlines, lanes, the keyboard) are CSS tokens,
   styles/instrument-tokens.css [data-case=…], so a page wears them from its first paint. Its inks are here: what is lit
   or chosen on the case, the Add track key, the black screens' three inks and the tracks'. `casing`, `lane` and `text`
   stand in both, for the rules below; tests/case-colors.cjs holds the two together.

   A case is worn dark (black panels and a black Tracks band in the color) or light (the panels in its pale paper, the
   Tracks on the color itself). So an ink is read where it stands (palette.ts SurfaceName): on the case, on the Tracks
   band, on a panel, or on a black screen. In the black case the four are one.

   caseDeal() makes the deal a colored case wears, from those inks. */
import type {DealSpec, NoteDealApi, ResolvedDeal, Role, SurfaceReading} from './palette.js';

export type CaseId = 'black' | 'white' | 'yellow' | 'orange' | 'red' | 'pink' | 'blue' | 'green';
/** Black panels and tracks in the color (the default), or the panels in its pale paper. */
export type Shade = 'dark' | 'light';
/** A colored surface: its ground, a key's face, its wells and lanes, its words; what is lit or chosen on it, and the
    letters on that. */
export interface Ground { casing: string; face: string; lane: string; text: string; on: string; onText: string }
export interface CaseInks extends Ground {
  id: CaseId; name: string;
  /** The Add track key and its letters. */
  add: string; addText: string;
  /** The block behind a part's notes. */
  part: string;
  /** The black screens' inks: visual; sound and lit transport caps; tempo and key. */
  screens: readonly [string, string, string];
  /** Tracks 1 to 6 on the color, and on the black Tracks band of the dark shade. */
  tracks: readonly string[]; dark: readonly string[];
  /** The light shade's panels. */
  paper: Ground;
}
/** The black case's body, and every black surface's (instrument-tokens.css --note-casing). */
export const BLACK_CASING = '#0d0d0c';
/** In the order Settings → Look shows them. */
export const CASE_IDS: readonly CaseId[] = ['black', 'white', 'yellow', 'orange', 'red', 'pink', 'blue', 'green'];
export const CASE_NAMES: Readonly<Record<CaseId, string>> = {black: 'Black', white: 'White', yellow: 'Yellow', orange: 'Orange', red: 'Red', pink: 'Pink', blue: 'Blue', green: 'Green'};
export const isCase = (id: unknown): id is CaseId => typeof id === 'string' && (CASE_IDS as readonly string[]).includes(id);

// The poster inks the tracks take (palette.ts INK).
const hotpink = '#e85a9b', royal = '#2242c8', forest = '#1f5e46', violet = '#a561ff', crimson = '#b3283e', offblack = '#141414', magenta = '#b01e9b',
  plum = '#5a2c56', navy = '#17206b', cream = '#f2e9d8', sunny = '#f5e345', skyblue = '#8fc7e8', pink = '#f3b8df', teal = '#32d3b0', gold = '#e8a33d',
  orange = '#e9822d', white = '#ffffff';
// Only navy, plum and off-black of the poster inks read on orange: two of its tracks take the red and green cases' short keys.
const oxblood = '#5e0f1e', pine = '#0f3527';

/** The colored cases. Black is not here: it wears the page's own deal (note-deal.ts). */
export const CASES: Readonly<Record<Exclude<CaseId, 'black'>, CaseInks>> = {
  white: {id: 'white', name: 'White', casing: '#f4f4f1', face: '#e4e4df', lane: '#ebebe7', text: '#141414', on: royal, onText: white, add: sunny, addText: royal, part: '#ffffff',
    screens: [white, hotpink, skyblue], tracks: [hotpink, royal, forest, violet, crimson, offblack],
    dark: [hotpink, skyblue, sunny, teal, violet, orange], paper: {casing: '#ffffff', face: '#ebebe7', lane: '#f4f4f1', text: '#141414', on: '#2242c8', onText: '#ffffff'}},
  yellow: {id: 'yellow', name: 'Yellow', casing: '#f5e345', face: '#e6d22b', lane: '#eed93a', text: '#141414', on: royal, onText: sunny, add: offblack, addText: sunny, part: '#fbf0a0',
    screens: [pink, sunny, skyblue], tracks: [magenta, royal, forest, crimson, offblack, plum],
    dark: [hotpink, skyblue, sunny, teal, violet, white], paper: {casing: '#fcf5b4', face: '#f3e78a', lane: '#f7eea0', text: '#141414', on: '#2242c8', onText: '#f5e345'}},
  orange: {id: 'orange', name: 'Orange', casing: '#e9822d', face: '#df7a25', lane: '#e07825', text: '#141414', on: navy, onText: cream, add: cream, addText: navy, part: '#f5b27a',
    screens: [skyblue, gold, white], tracks: [navy, cream, offblack, oxblood, pine, plum],
    dark: [orange, skyblue, cream, hotpink, teal, sunny], paper: {casing: '#fbdcbc', face: '#f5c598', lane: '#f7d0a9', text: '#141414', on: '#17206b', onText: '#f2e9d8'}},
  red: {id: 'red', name: 'Red', casing: '#b3283e', face: '#9c1d32', lane: '#a72238', text: '#f2e9d8', on: pink, onText: '#8e1a2e', add: sunny, addText: '#8e1a2e', part: '#8e1a2e',
    screens: [hotpink, sunny, pink], tracks: [sunny, skyblue, pink, teal, white, gold],
    dark: [sunny, skyblue, pink, teal, white, gold], paper: {casing: '#f8dcdc', face: '#efc3c5', lane: '#f3cfd1', text: '#3d0912', on: '#b3283e', onText: '#ffffff'}},
  pink: {id: 'pink', name: 'Pink', casing: '#f3b8df', face: '#e6a3cf', lane: '#ecadd6', text: '#141414', on: '#8e1a2e', onText: white, add: royal, addText: pink, part: '#fbdcef',
    screens: [white, pink, skyblue], tracks: [royal, crimson, forest, magenta, offblack, plum],
    dark: [pink, skyblue, sunny, teal, white, orange], paper: {casing: '#fdeaf6', face: '#f7d3ea', lane: '#fadff1', text: '#141414', on: '#8e1a2e', onText: '#ffffff'}},
  blue: {id: 'blue', name: 'Blue', casing: '#2242c8', face: '#1935ab', lane: '#1e3cba', text: '#ffffff', on: sunny, onText: royal, add: pink, addText: royal, part: '#17206b',
    screens: [skyblue, sunny, pink], tracks: [pink, skyblue, sunny, teal, orange, white],
    dark: [pink, skyblue, sunny, teal, orange, white], paper: {casing: '#dfe6fd', face: '#c6d1fa', lane: '#d2dbfb', text: '#10184f', on: '#2242c8', onText: '#ffffff'}},
  green: {id: 'green', name: 'Green', casing: '#1f5e46', face: '#174c38', lane: '#1b5540', text: '#f2e9d8', on: pink, onText: forest, add: gold, addText: offblack, part: '#0f3527',
    screens: [pink, gold, skyblue], tracks: [gold, skyblue, pink, teal, sunny, white],
    dark: [gold, skyblue, pink, teal, sunny, white], paper: {casing: '#dcebe0', face: '#c3dbca', lane: '#cfe3d5', text: '#0f3527', on: '#1f5e46', onText: '#f2e9d8'}},
};

type Palette = Pick<NoteDealApi, 'INK' | 'PANEL' | 'PAIRS' | 'contrast'>;
const rgb = (hex: string) => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
const mix = (a: string, b: string, t: number) => { const y = rgb(b); return '#' + rgb(a).map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, '0')).join(''); };
const distance = (a: string, b: string) => Math.hypot(...rgb(a).map((v, i) => v - rgb(b)[i]));
/** The ink, taken toward `to` only as far as it must to pass. */
function until(ink: string, to: string, passes: (hex: string) => boolean): string {
  for (let t = 0; t < 1; t += .04) { const hex = t ? mix(ink, to, t) : ink; if (passes(hex)) return hex; }
  return to;
}
/** The pale poster inks, deep enough for paper: a darker pink that is still pink, where a mix toward the words goes grey. */
const DEEP: Readonly<Record<string, string>> = {[pink]: '#cf3880', [hotpink]: '#cf3880', [skyblue]: '#2279b5', [sunny]: '#947000', [gold]: '#a86604', [orange]: '#c25610', [teal]: '#0b8570', [cream]: '#8c6a34', [violet]: '#8a3df0'};
/** An ink as it reads on a surface and its lanes at 3:1: itself, or its own hue darker (or lighter). `own`: the inks
    chosen for it by eye. */
export function onGround(p: Palette, c: Ground, ink: string, own: readonly string[] = [], deep: Readonly<Record<string, string>> = {}): string {
  if (own.includes(ink.toLowerCase())) return ink;
  const reads = (hex: string) => p.contrast(hex, c.casing) >= 3 && p.contrast(hex, c.lane) >= 3;
  // White is no hue: where it does not read, the case's word color stands for it.
  return ink === white && !reads(ink) ? c.text : until(reads(ink) ? ink : deep[ink.toLowerCase()] ?? ink, c.text, reads);
}
/** An ink for words on a surface, a key's face or a lane, at 4.5:1. */
const wordOn = (p: Palette, c: Ground, ink: string): string => until(ink, c.text, hex => [c.casing, c.face, c.lane].every(ground => p.contrast(hex, ground) >= 4.5));
/** An ink as it reads on a black screen at 4.5:1. */
export const onScreen = (p: Palette, ink: string): string => until(ink, '#ffffff', hex => p.contrast(hex, p.PANEL) >= 4.5);
/** The block behind a track's notes: the case's, or its lit ink where the notes would not read on that, or its lane taken
    away from them. */
export function partFor(p: Palette, c: CaseInks, ink: string): string {
  if (p.contrast(ink, c.part) >= 3) return c.part;
  if (p.contrast(ink, c.on) >= 4.5) return c.on;
  return until(c.lane, p.contrast(ink, offblack) > p.contrast(ink, white) ? offblack : white, hex => p.contrast(ink, hex) >= 4.5);
}
/** What is drawn over a part (a letter beside a note, the loop grip, a selection ring): the one that reads on its strip. */
const markOn = (p: Palette, block: string): string => p.contrast(offblack, block) >= p.contrast(white, block) ? offblack : white;
/** A sounding note: the plainest ink that reads on the part and is plainly not the note's own. */
export function popFor(p: Palette, c: CaseInks, ink: string, part: string): string {
  const apart = (hex: string) => p.contrast(hex, part) >= 3 && distance(hex, ink) >= 110;
  return [markOn(p, part), c.on, royal, crimson, sunny].find(apart) ?? markOn(p, part);
}
/** The letters on a solid block. */
export function lettersOn(p: Palette, block: string): string {
  const name = Object.keys(p.INK).find(n => p.INK[n] === block.toLowerCase());
  const curated = (name && p.PAIRS[name] || []).find(n => p.contrast(p.INK[n], block) >= 4.5);
  return curated ? p.INK[curated] : p.contrast(offblack, block) >= p.contrast(white, block) ? offblack : white;
}

export function caseDeal(p: Palette, id: Exclude<CaseId, 'black'>, shade: Shade = 'dark'): ResolvedDeal {
  const c = CASES[id], [visual, sound, tempo] = c.screens;
  const inks: Record<Role, string> = {labels: white, visual, sound, time: white, tempo, metronome: sound, loop: sound, flip: visual, on: sound};
  const name = (hex: string) => Object.keys(p.INK).find(n => p.INK[n] === hex) || hex;
  // Asked in every paint: each ink is worked out once.
  const once = (work: (ink: string) => string) => { const known = new Map<string, string>(); return (ink: string) => { let own = known.get(ink); if (own === undefined) known.set(ink, own = work(ink)); return own; }; };
  const reading = (ink: (hex: string) => string, word: (hex: string) => string): SurfaceReading => ({ink,
    block: (hex, pair) => { const own = ink(hex); return {ink: own, pair: p.contrast(pair, own) >= 4.5 ? pair : lettersOn(p, own), word: word(own)}; }});
  const ground = (g: Ground, own?: readonly string[], deep?: typeof DEEP): SurfaceReading => reading(once(ink => onGround(p, g, ink, own, deep)), once(ink => wordOn(p, g, ink)));
  const screen = reading(once(ink => onScreen(p, ink)), ink => ink), body = ground(c, c.tracks), light = shade === 'light';
  return {id, case: c, band: light ? c : null, panel: light ? c.paper : null, roles: {id, tracks: [], ...Object.fromEntries(Object.entries(inks).map(([r, hex]) => [r, name(hex)]))} as unknown as DealSpec,
    ink: role => inks[role],
    on: {case: body, band: light ? body : screen, panel: light ? ground(c.paper, [], DEEP) : screen, screen},
    // On the black band a track is drawn as in the black case: its ink, and tints of it.
    tracks: (light ? c.tracks : c.dark).map(bg => { const fg = lettersOn(p, bg), own = {bg, fg, name: name(bg) + '/' + name(fg)}; if (!light) return own;
      const part = partFor(p, c, bg); return {...own, screen: onScreen(p, bg), part, mark: markOn(p, mix(part, bg, .3)), pop: popFor(p, c, bg, part)}; })};
}
