/* Cumulus looks, sheet 2: three of the first sheet's compositions printed in NOTE's poster inks on a flat ink ground.

   looks.html?look=S|C|D&ink=1|2|3&notes=0|1&width=2880&height=1620&dpr=2&save=ink-S1a
     S inside the sheets (first sheet's look 3) · C ceiling (look 5) · D deck and towers (look 2)
     ink  the colourway (below); notes 0 silent, 1 with two or three notes sounding
   looks.html?inksheet=1 composes the nine sounding stills into artifacts/clouds/stills/ink-sheet.png.

   Every dot is exactly one flat ink. A cloud's form comes from which ink a dot gets (its two or three inks mixed dot by
   dot by the light, like a stipple or a riso print) and from how many dots there are; depth from dot size, overlap,
   layers in different inks, and far bodies thinning out. No grain, glow, fog, dimming or alpha. A note swaps the dots
   around a point deep in its cloud to a core ink and a ring ink in hard steps (looks-build.ts finishInk).

   Inks are NOTE's poster inks, copied from src/ui/note-deal.ts INK (La Duelle's palette); each colourway keeps to the
   curated PAIRS there: cloud and note inks come from the ground's pair list, or pair with the cloud's main ink. */
import {mulberry32, type Random} from '../gl/random.js';
import type {RGB} from './palettes.js';
import {Body, Dots, billow, camera, fbm, finishInk, heap, lightAt, norm, sampleBody, type Camera, type InkNote, type InkRecord, type Puff, type V3} from './looks-build.js';

/** NOTE's poster inks (src/ui/note-deal.ts INK). */
export const INK = {
  vermilion: '#e44a1f', orange: '#e9822d', magenta: '#b01e9b', crimson: '#b3283e', hotpink: '#e85a9b', pink: '#f3b8df',
  gold: '#e8a33d', sunny: '#f5e345', grass: '#3e9b41', forest: '#1f5e46', royal: '#2242c8', navy: '#17206b',
  skyblue: '#8fc7e8', plum: '#5a2c56', chocolate: '#4a2c17', olive: '#8a8a2f', cream: '#f2e9d8', offblack: '#141414', white: '#ffffff'
} as const;
export type InkName = keyof typeof INK;
const rgb = (name: InkName): RGB => { const n = parseInt(INK[name].slice(1), 16); return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255]; };
const inks = (names: InkName[]): RGB[] => names.map(rgb);

/** A colourway: the ground, each body's inks (shadow to light), and each note's [core, ring]. */
export interface Colourway { ground: InkName; bodies: InkName[][]; notes: [InkName, InkName][] }

export const COLOURWAYS: Record<'S' | 'C' | 'D', Colourway[]> = {
  S: [
    // Skyblue: a navy-and-royal near sheet, royal-and-white behind it, white sheets far.
    {ground: 'skyblue', bodies: [['navy', 'royal'], ['royal', 'white'], ['white'], ['white']], notes: [['vermilion', 'crimson'], ['crimson', 'vermilion']]},
    // Pink: crimson and white sheets, white far, a thin crimson floor; notes in royal and forest.
    {ground: 'pink', bodies: [['crimson', 'white'], ['crimson', 'white'], ['white'], ['crimson']], notes: [['royal', 'sunny'], ['forest', 'royal']]},
    // Plum (night): pink and cream near, skyblue and cream behind, cream far, a thin pink floor.
    {ground: 'plum', bodies: [['pink', 'cream'], ['skyblue', 'cream'], ['cream'], ['pink']], notes: [['gold', 'sunny'], ['sunny', 'gold']]}
  ],
  C: [
    // Cream: a royal ceiling, its lit faces skyblue.
    {ground: 'cream', bodies: [['royal', 'skyblue']], notes: [['vermilion', 'crimson'], ['crimson', 'vermilion'], ['forest', 'vermilion']]},
    // Royal: a skyblue ceiling, its lit faces white.
    {ground: 'royal', bodies: [['skyblue', 'white']], notes: [['vermilion', 'sunny'], ['sunny', 'vermilion'], ['crimson', 'pink']]},
    // Vermilion: a pink ceiling, its lit faces cream.
    {ground: 'vermilion', bodies: [['pink', 'cream']], notes: [['sunny', 'royal'], ['royal', 'sunny'], ['crimson', 'sunny']]}
  ],
  D: [
    // Skyblue: a white deck and towers shaded royal.
    {ground: 'skyblue', bodies: [['royal', 'white'], ['royal', 'white'], ['royal', 'white'], ['royal', 'white']], notes: [['crimson', 'vermilion'], ['vermilion', 'crimson']]},
    // Grass: a cream deck shaded forest, pink and cream towers shaded crimson.
    {ground: 'grass', bodies: [['forest', 'cream'], ['crimson', 'pink', 'cream'], ['crimson', 'pink', 'cream'], ['pink', 'cream']], notes: [['sunny', 'royal'], ['royal', 'sunny'], ['gold', 'sunny']]},
    // Navy (night): a skyblue deck shaded royal, gold and cream towers.
    {ground: 'navy', bodies: [['royal', 'skyblue'], ['gold', 'cream'], ['gold', 'cream'], ['gold', 'cream']], notes: [['sunny', 'skyblue'], ['pink', 'gold'], ['white', 'sunny']]}
  ]
};

export interface InkLook { name: string; cam: Camera; bodies: Body[]; notes: InkNote[]; ground: RGB }
type NoteAim = {body: number; aim: V3; depth: number; r: number; push: number; front?: number};

/* ---- S: inside the sheets (geometry as the first sheet's look 3) ---- */
function insideSheets(rand: Random, cw: Colourway): {cam: Camera; bodies: Body[]; aims: NoteAim[]} {
  const cam = camera([0, 0, 0], [0.05, -0.02, -1], 55);
  const tx = Math.tan(cam.fovY / 2) * cam.aspect, ty = Math.tan(cam.fovY / 2);
  // Depth by dot size: the near sheet's lattice is coarser on screen, the far ones finer.
  const PITCH = [8, 6.5, 5.2, 4.6];
  const layer = (i: number, seed: number, D: number, shell: number, spots: [number, number, number][]): Body => {
    const b = new Body({seed, inks: inks(cw.bodies[i]), sun: norm([0.35, 0.75, 0.55]), pitchPx: PITCH[i], fill: 0.8, contrast: 2.4, toneScale: D * 0.35,
      tilt: [rand.range(-0.25, 0.25), rand.range(-0.25, 0.25), rand.range(-1.5, 1.5)],
      rules: {shell, inner: 0.08, halo: 0.02, innerDepth: 2.2, patchScale: D * 0.06, patchAmt: 0.85, strays: 0, frontOnly: true}, inkBand: 0.45, noiseAmp: D * 0.008, noiseScale: D * 0.03});
    for (const [u, v, k] of spots) {
      const w = D * tx * k;
      b.puffs.push(...heap(rand, {x: u * D * tx, y: v * D * ty, z: -D - w * 0.2, w, h: w * 0.45, d: w * 0.5, flat: false, gens: 3, kids: 4, up: 0.35, minR: w / 60}));
    }
    return b;
  };
  const bodies = [
    layer(0, 31, 26, 0.34, [[-0.75, 0.55, 1.1], [-0.2, 0.1, 0.9], [0.25, -0.55, 0.85]]),
    layer(1, 32, 48, 0.44, [[-0.5, -0.25, 1.1], [0.35, 0.2, 1.1], [0.95, -0.4, 0.8]]),
    layer(2, 33, 80, 0.42, [[0.55, 0.55, 1.2], [-0.3, 0.75, 0.8], [1.0, 0.0, 0.7]]),
    layer(3, 34, 125, 0.4, [[0.1, -0.7, 1.3], [-0.8, -0.1, 0.9]])
  ];
  bodies[2].thin = [70, 110, 0.75];
  bodies[3].thin = [100, 160, 0.45];
  const aims: NoteAim[] = [
    {body: 1, aim: [-0.45 * 48 * tx, -0.2 * 48 * ty, -48], depth: 2, r: 12, push: 0.14, front: 0.7},
    {body: 2, aim: [0.5 * 80 * tx, 0.5 * 80 * ty, -80], depth: 3, r: 16, push: 0.12, front: 0.7}
  ];
  return {cam, bodies, aims};
}

/* ---- C: ceiling (geometry as look 5) ---- */
function ceiling(rand: Random, cw: Colourway): {cam: Camera; bodies: Body[]; aims: NoteAim[]} {
  const up = 22 * Math.PI / 180;
  const cam = camera([0, 0, 0], [0, Math.tan(up) * 100, -100], 58);
  const body = new Body({seed: 51, inks: inks(cw.bodies[0]), sun: norm([0.25, -0.55, 0.8]), pitchPx: 6.5, bias: 0.1, contrast: 3.5, inkBand: 0.3, toneScale: 110, tilt: [0.15, -0.2, 0.6],
    rules: {shell: 0.27, inner: 0.04, halo: 0.02, innerDepth: 2.0, patchScale: 6, patchAmt: 0.85, strays: 0}, noiseAmp: 1.4, noiseScale: 3});
  const roots: Puff[] = [];
  const base = 42;
  for (let z = 60; z > -1100;) {
    const sp = 11;
    const half = 0.95 * Math.abs(z) + 140;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const m = fbm(x / 85, 0.5, z / 85, 9) + 0.35 * fbm(x / 28, 2.5, z / 28, 10);
      if (m > 0.1) continue;
      const edge = Math.max(0.35, Math.min(1, (0.1 - m) / 0.25));
      const r = rand.range(7, 11) * (0.6 + 0.4 * edge);
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: base + r * 0.6 + 5 * fbm(x / 90, 3, z / 90, 11) + (1 - edge) * r * 0.6, z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  body.puffs = roots.concat(billow(rand, roots, {gens: 2, kids: 4, up: -0.7}));
  body.thin = [150, 550, 0.12];
  const aims: NoteAim[] = [
    {body: 0, aim: [-50, 42, -90], depth: 5, r: 24, push: 0.1, front: 0.6},
    {body: 0, aim: [100, 42, -300], depth: 8, r: 46, push: 0.08, front: 0.6},
    {body: 0, aim: [-200, 42, -600], depth: 10, r: 70, push: 0.06, front: 0.6}
  ];
  return {cam, bodies: [body], aims};
}

/* ---- D: deck and towers (geometry as look 2) ---- */
function deckAndTowers(rand: Random, cw: Colourway): {cam: Camera; bodies: Body[]; aims: NoteAim[]} {
  const cam = camera([0, 55, 0], [0, 55 - Math.tan(11 * Math.PI / 180) * 100, -100], 44);
  const deck = new Body({seed: 21, inks: inks(cw.bodies[0]), sun: norm([0.75, 0.35, 0.2]), pitchPx: 6.5, bias: 0.1, contrast: 2.8, inkBand: 0.35, toneScale: 50, tilt: [0.16, 0.14, 0.35],
    rules: {shell: 0.34, inner: 0.04, halo: 0.02, innerDepth: 2.0, patchScale: 9, patchAmt: 0.8, strays: 0}, noiseAmp: 1.4, noiseScale: 3});
  const roots: Puff[] = [];
  for (let z = -20; z > -820;) {
    const sp = 11;
    const half = 0.95 * -z + 80;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const cell = fbm(x / 140, 0.5, z / 140, 5), gap = fbm(x / 110, 2.5, z / 110, 8) + 0.3 * fbm(x / 35, 3.5, z / 35, 9);
      if (gap > 0.14) continue;
      const edge = Math.max(0.4, Math.min(1, (0.14 - gap) / 0.25));
      const r = rand.range(7, 11) * (0.8 + 0.5 * cell) * edge;
      const lift = 12 * cell + 3 * fbm(x / 40, 1, z / 40, 6) - (1 - edge) * r;
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: -r * 0.4 + lift, z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  deck.puffs = roots.concat(billow(rand, roots, {gens: 2, kids: 4, up: 0.75}));
  deck.baseY = -24;
  deck.thin = [150, 700, 0.2];
  const tower = (i: number, seed: number, x: number, z: number, w: number, h: number, d: number, towers: number): Body => {
    const b = new Body({seed, inks: inks(cw.bodies[i]), sun: norm([0.6, 0.55, 0.45]), pitchPx: 6.5, bias: 0.08, contrast: 2.8, inkBand: 0.35, toneScale: w / 3, tilt: [-0.18, 0.16, rand.range(-1, 1)],
      rules: {shell: 0.55, inner: 0.06, halo: 0.03, innerDepth: 2.2, patchScale: w / 14, patchAmt: 0.8, strays: 0}, noiseAmp: w / 150, noiseScale: w / 30});
    b.puffs = heap(rand, {x, y: -6, z, w, h, d, towers, gens: 3, kids: 4, up: 0.7, minR: w / 70});
    b.baseY = -6;
    return b;
  };
  const bodies = [deck, tower(1, 22, -120, -320, 120, 105, 75, 1), tower(2, 23, 210, -600, 170, 150, 110, 1), tower(3, 24, -20, -1000, 240, 190, 150, 0)];
  bodies[3].thin = [800, 1200, 0.5];
  const aims: NoteAim[] = [
    {body: 1, aim: [-110, 45, -320], depth: 8, r: 26, push: 0.12, front: 0.6},
    {body: 0, aim: [-30, 4, -150], depth: 4, r: 24, push: 0.1, front: 0.6},
    {body: 2, aim: [210, 60, -600], depth: 12, r: 42, push: 0.1, front: 0.6}
  ];
  return {cam, bodies, aims};
}

const BUILD = {S: insideSheets, C: ceiling, D: deckAndTowers};
const NAMES = {S: 'inside-sheets', C: 'ceiling', D: 'deck-and-towers'};

export function buildInkLook(which: 'S' | 'C' | 'D', ink: number, notes: boolean, seed: number): {look: InkLook; dots: Dots; perBody: number[]; swapped: number} {
  const cw = COLOURWAYS[which][ink - 1];
  if (!cw) throw new Error('No colourway ' + which + ink);
  // Same generator order for every colourway and for silent and sounding: one set of clouds per composition.
  const rand = mulberry32(seed * 1013 + {S: 3, C: 5, D: 2}[which] * 7);
  const {cam, bodies, aims} = BUILD[which](rand, cw);
  bodies.forEach(b => b.index());
  const dots = new Dots(), perBody: number[] = [], stats = {bands: 0, coarse: 0, fine: 0};
  bodies.forEach((b, i) => { const before = dots.n; sampleBody(b, i, cam, dots, seed, stats); perBody.push(dots.n - before); });
  const list: InkNote[] = notes ? aims.slice(0, cw.notes.length).map((a, k) => ({
    body: a.body, at: lightAt(bodies[a.body], cam, a.aim, a.depth), core: rgb(cw.notes[k][0]), ring: rgb(cw.notes[k][1]), r: a.r, push: a.push, front: a.front, coreK: 0.6
  })) : [];
  const swapped = finishInk(dots, list, cam, seed);
  return {look: {name: NAMES[which], cam, bodies, notes: list, ground: rgb(cw.ground)}, dots, perBody, swapped};
}

/** The live scene's build: one composition's dots once, with each dot's light and dither draw recorded, so any of its
    three colourways is a recolouring (inkIndex) that gives exactly the silent still's inks. The generator order is the
    one buildInkLook uses, and ink choice never changes how many draws are made, so the dots are the same in all three. */
export function buildInkComposition(which: 'S' | 'C' | 'D', seed: number): {cam: Camera; bodies: Body[]; dots: Dots; rec: InkRecord; perBody: number[]} {
  const rand = mulberry32(seed * 1013 + {S: 3, C: 5, D: 2}[which] * 7);
  const {cam, bodies} = BUILD[which](rand, COLOURWAYS[which][0]);
  bodies.forEach(b => b.index());
  const dots = new Dots(), perBody: number[] = [], stats = {bands: 0, coarse: 0, fine: 0}, rec: InkRecord = {L: [], u: []};
  bodies.forEach((b, i) => { const before = dots.n; sampleBody(b, i, cam, dots, seed, stats, rec); perBody.push(dots.n - before); });
  return {cam, bodies, dots, rec, perBody};
}
/** A colourway's inks as RGB (0..1). */
export const inkRGB = rgb;
