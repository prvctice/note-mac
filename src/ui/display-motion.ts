/* The Display's motion and printing (note-display.ts): its inks (the deal's, note-deal.ts), the strengths and levels a
   part prints at, the animators (each moving part a pure function of time, state and the output level: record, play,
   loop, the mark and its logo sequences, the metronome, the caps' press-in, every part's and icon's hover) and the one
   way a frame is printed (paint, paintCap). See note-display.ts's header for what each animator does. */
import type {Glyph, Bitmap, MarkGeo, PartId, IconName, IconAnimState, LogoName, Display, Layer, Frame, AnimState, HoverField, Animators, ShapeName, LogoSeq, Metro} from './note-display.js';
import type {Role} from './note-deal.js';
import {NoteDeal} from './note-deal.js';
import {face, FACE_S, FACE_B, bitmap, TR, CAP, CAP_R, loopGlyph, metroIcon, METRO_ICON_DEG, clickIcon, waveIcon, ICON, VALUE, glyph, measure, mark, METRO, metronome} from './display-glyphs.js';

// Inks and the colour deal (an ink per role, one deal per page load): note-deal.js's NoteDeal, shared
// with the Tracks. The face prints white where no role applies (the mark, ▶, the icons) and record in vermilion.
export const Deal = NoteDeal;
export const INK = Deal.INK;
export const PANEL = Deal.PANEL;
/** The kit's attention ink (--note-danger, styles/instrument-tokens.css): what needs the player's eye now. The sound key
    and the sound part print in it while sound is off. */
export const ATTENTION = '#ff6b5e';

let probe: CanvasRenderingContext2D | null = null;
export function rgb(css: string): number[] {
  const c = probe || (probe = document.createElement('canvas').getContext('2d')!);
  c.fillStyle = '#ffffff'; c.fillStyle = css || '#ffffff';
  const v = c.fillStyle as string;
  if (v[0] === '#') return [1, 3, 5].map(i => parseInt(v.slice(i, i + 2), 16));
  const m = v.match(/[\d.]+/g) || [255, 255, 255];
  return [+m[0], +m[1], +m[2]];
}
export const fill = (c: number[], a = 1) => `rgba(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])},${a})`;

// Levels print as tints of the ink on the panel: labels and leading zeros recede.
export const LEVEL = {full: 1, label: .38, rest: .5}; // rest: a quiet cap glyph (record and loop when off)
// How strongly a part prints: at rest, under the pointer or open, and held down. Values print at full
// ink at rest (capped at 1); hover and open lift only the quiet labels, so the screen stays vivid.
export const STRENGTH = {rest: 1, full: 1.6, press: .6};
export const UNLIT = .045;
export const DIVIDER = .085; // the matrix itself, and the dot columns between parts, white on the panel
export const FADE = 120;
export const SWEEP = 180;
// ===== Animators: the Display's moving parts, each a pure function of time, so more modes can join later.
// ANIMATORS[name] = {frame(t, s, level, geo) -> {w, h, layers, face?, replace?}, moving(t, s, level) -> bool}: w × h
// is the frame's grid (a cap centres it), face a lit cap's face ink (NoteDeal.face), replace (the mark) that the
// frame prints instead of the part's still dots, and a layer is
// {dots: [c, r, …], ink, alpha (one number, or one per dot), quiet (lifts under the pointer as labels do)} on
// the part's own grid (geo: its static geometry). t: ms (performance.now()); s: the display's state with
// s.clock {click, beat, length, meter} (the click's and the tracks' beats), s.since {rec, play, loop} (when a
// cap last changed: its press-in), s.hov {part: 0–1} (each part's hover animation, HOVER_MS each way), s.seq
// ({name, at}: the logo sequence playing, LOGO), s.audible (the output is sounding), s.inks (the deal's inks by
// role, CSS), s.still (reduced motion: static states only); level: the output level, 0–1, smoothed. Frames
// run only while some animator is moving.
//   ANIMATORS.hover   each Display part's own hover animation, a displacement of its value's dots
//   ICON_HOVER        each rail icon's own (applied by ANIMATORS.icon)
//   LOGO              the NOTE mark's sequences (ANIMATORS.mark)
export const PRESS_IN = 200;
export const HOVER_MS = 480;
export const REST = .5;
const layerOf = (g: Glyph, ink: string, alpha: number | number[], quiet = false): Layer => ({dots: g.dots, ink, alpha, quiet});
// Shapes of time, 0–1: a hump (0 at both ends), its eased form, and an ease.
const bump = (x: number) => x <= 0 || x >= 1 ? 0 : Math.sin(Math.PI * x);
export const ease = (x: number) => x <= 0 ? 0 : x >= 1 ? 1 : x * x * (3 - 2 * x);
export const hovering = (p: number) => p > 0 && p < 1;
/** Whether a fill from the centre of a w × h grid has reached a dot at p, 0–1 (a step, not a fade). `far`: its
    farthest dot's distance (the grid's corner by default). */
export function fillAt(w: number, h: number, p: number, far = Math.hypot((w - 1) / 2, (h - 1) / 2) + .5): (c: number, r: number) => boolean {
  const cx = (w - 1) / 2, cy = (h - 1) / 2, reach = p * far + .5;
  return (c, r) => Math.hypot(c - cx, r - cy) <= reach;
}
// Press-in: for PRESS_IN ms after a cap changes, its dots fill in from the centre.
function pressIn(layers: Layer[], t: number, since: number, w: number, h: number, still: boolean): Layer[] {
  const p = (t - since) / PRESS_IN; if (still || !(p >= 0 && p < 1)) return layers;
  const reached = fillAt(w, h, p);
  return layers.map(l => {
    const alpha: number[] = [];
    for (let i = 0; i < l.dots.length; i += 2) alpha.push(reached(l.dots[i], l.dots[i + 1]) ? (Array.isArray(l.alpha) ? l.alpha[i / 2] : l.alpha) : 0);
    return Object.assign({}, l, {alpha});
  });
}
// A glyph's dots in order round its centre, clockwise from the top (index -> rank 0–1).
function clockwise(g: Bitmap) {
  const cx = (g.w - 1) / 2, cy = (g.h - 1) / 2, n = g.dots.length / 2, idx = [...Array<unknown>(n).keys()];
  const ang = (i: number) => (Math.atan2(g.dots[2 * i] - cx, -(g.dots[2 * i + 1] - cy)) + 2 * Math.PI) % (2 * Math.PI);
  idx.sort((x, y) => ang(x) - ang(y));
  const rank = new Array<number>(n); idx.forEach((i, k) => { rank[i] = k / n; }); return {order: idx, rank};
}
const REC_ORDER = clockwise(TR.rec), RING_ORDER = clockwise(TR.recRing);
// The record disc's edge, in order round from the top, clockwise: a darker dot travels it once a bar.
const REC_EDGE = (() => {
  const g = TR.rec, has = new Set<string>(), edge: number[] = [];
  for (let i = 0; i < g.dots.length; i += 2) has.add(g.dots[i] + ',' + g.dots[i + 1]);
  for (let i = 0; i < g.dots.length; i += 2) {
    const c = g.dots[i], r = g.dots[i + 1];
    if ([[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dc, dr]) => !has.has((c + dc) + ',' + (r + dr)))) edge.push(i / 2);
  }
  return REC_ORDER.order.filter(i => edge.includes(i));
})();
const barMs = (s: AnimState) => (s.clock.meter || 4) * 60000 / Math.max(20, s.bpm || 120);
// Per-dot alphas and moved dots, one buffer per use, refilled each frame (paint reads them at once).
const buffer = (b: number[], n: number, v: number) => { b.length = n; b.fill(v); return b; }, OUT_A: number[] = [], REC_A: number[] = [], PLAY_A: number[] = [], PLAY_D: number[] = [], MARK_A: number[] = [], ICON_D: number[] = [], ICON_A: number[] = [];
// Dots moved by a function (c, r) -> its move, set with at(dc, dr) (rounded: dot-grid-true), into a buffer.
export const MOVE = [0, 0];
export const at = (dc: number, dr: number) => { MOVE[0] = dc; MOVE[1] = dr; return MOVE; };
// A value's figures as dots from (x, y), cached by text and place.
const valueCache = new Map<string, number[]>();
// The caps whose value is a superscript: the count-in, whose key stands in the band's right column at the width of
// Snap, Follow and the song's ⋯.
const VALUE_SUP = new Set(['countIn']);
// Precompose the two lines once per mode, using the same type as the instrument name.
const monitorLabels = new Map<string, Bitmap>();
function monitorLabel(mode: string): Bitmap {
  const cached = monitorLabels.get(mode);
  if (cached) return cached;
  const lines = mode.split(/ (.+)/, 2), widths = lines.map(s => measure(FACE_S, s));
  const w = Math.max(...widths), dots: number[] = [];
  lines.forEach((line, row) => {
    let x = Math.round((w - widths[row]) / 2);
    for (const ch of line) {
      const g = glyph(FACE_S, ch);
      for (let i = 0; i < g.dots.length; i += 2) dots.push(x + g.dots[i], row * 9 + g.dots[i + 1]);
      x += g.w + 1;
    }
  });
  const label = {w, h: 16, dots};
  monitorLabels.set(mode, label);
  return label;
}
function valueDots(text: string, x: number, y: number): number[] {
  const key = text + '@' + x + ',' + y; if (valueCache.has(key)) return valueCache.get(key)!;
  const dots: number[] = [];
  for (const ch of text) { const f = glyph(VALUE, ch); for (let i = 0; i < f.dots.length; i += 2) dots.push(x + f.dots[i], y + f.dots[i + 1]); x += f.w + 1; }
  valueCache.set(key, dots); return dots;
}
export function moved(g: Glyph, out: number[], fn: (c: number, r: number) => number[]) { out.length = g.dots.length; for (let i = 0; i < g.dots.length; i += 2) { const m = fn(g.dots[i], g.dots[i + 1]); out[i] = g.dots[i] + Math.round(m[0]); out[i + 1] = g.dots[i + 1] + Math.round(m[1]); } return out; }

// ===== Hover: each Display part's own (ANIMATORS.hover[part](p, c, r, fd, name, out) sets out.dc, out.dr, out.a for
// one dot of the part's value field; p runs 0 -> 1 over HOVER_MS as the pointer arrives and back as it leaves,
// and every animation is still at both ends, so it settles on the static glyph).
const HOVER_FIELDS: Partial<Record<PartId, HoverField>> = {
  // visual: the scene's name ripples left to right.
  scene(p, c, r, fd, name, o) { o.dr = -1.6 * bump(p * 1.7 - c / fd.cols * .7); },
  // sound: the name bounces like a waveform passing through it.
  sound(p, c, r, fd, name, o) { o.dr = -1.4 * Math.sin(c * .55 - p * 9) * bump(p); },
  // the time code: its digits roll up one after another and drop back (clipped to their row).
  time(p, c, r, fd, name, o) { const k = Math.floor(c / (fd.f['0'].w + 1)); o.dr = -6 * fd.f.rows / FACE_B.rows * bump(p * 1.8 - k * .16); o.clip = true; },
  // tempo: the bpm pulses twice; the key wobbles.
  tempo(p, c, r, fd, name, o) { if (name === 'bpm') o.a = 1 - .6 * bump(p) * Math.abs(Math.sin(2 * Math.PI * p)); else o.dc = 1.4 * Math.sin(p * 4 * Math.PI) * bump(p); }
};
// ===== The rail icons' own hovers, on their glyphs (dots moved, or dimmed): (g, p, alpha) -> dots.
const MIXER_KNOBS = [4, 1, 6], MIXER_LINES = [1, 5, 9];
const ICON_HOVER: Record<IconName, (g: Bitmap, p: number) => number[]> = {
  // Recall winds the minute hand back a quarter turn around the centre dot.
  recall: (g, p) => {
    const angle = Math.PI / 2 * bump(p);
    return moved(g, ICON_D, (c, r) => c === 6 && (r === 3 || r === 4)
      ? at(-(5 - r) * Math.sin(angle), (5 - r) * (1 - Math.cos(angle))) : at(0, 0));
  },
  // the faders slide up and down, each its own way
  // (a knob is the dots either side of its line, so the line stays whole as the knob moves along it)
  mixer: (g, p) => moved(g, ICON_D, (c, r) => {
    const f = MIXER_LINES.findIndex(x => Math.abs(c - x) === 1), k = MIXER_KNOBS[f];
    if (f < 0 || r < k || r > k + 1) return at(0, 0);
    return at(0, Math.max(-k, Math.min(8 - k, Math.round(2.6 * Math.sin(2 * Math.PI * p + f * 2.1) * bump(p)))));
  }),
  // the lanes' regions slide, alternate ways
  tracks: (g, p) => moved(g, ICON_D, (c, r) => at(Math.round(2 * Math.sin(2 * Math.PI * p) * bump(p)) * (Math.floor(r / 3) % 2 ? -1 : 1), 0)),
  // the pads press in, one after another, as a pattern playing across them
  drums: (g, p) => moved(g, ICON_D, (c, r) => at(0, Math.round(bump(p * 1.8 - (Math.floor(r / 3) * 3 + Math.floor(c / 4)) * .09)))),
  // the takes drop onto the shelf, one after another
  library: (g, p) => moved(g, ICON_D, (c, r) => at(0, r >= 9 ? 0 : -4 * bump(p * 1.6 - c / 11 * .6))),
  // the keys press in sequence (dims, below)
  keys: (g, p) => g.dots,
  // the band's caps. mute: the cross blinks out twice (dims, below)
  mute: (g, p) => g.dots,
  // solo: the cups close in, as headphones going on
  solo: (g, p) => moved(g, ICON_D, (c, r) => at(r >= 4 ? Math.round(bump(p) * 1.2) * (c < 4 ? 1 : -1) : 0, 0)),
  // quantize: the arrows push onto the line, twice
  quantize: (g, p) => moved(g, ICON_D, (c, r) => at(c === 4 ? 0 : Math.round(1.4 * bump((2 * p) % 1)) * (c < 4 ? 1 : -1), 0)),
  // the options: the three dots hop in turn
  more: (g, p) => moved(g, ICON_D, c => at(0, -2 * bump(p * 1.7 - Math.floor(c / 4) * .35))),
  // the count-in: the metronome's arm swings over and back
  countIn: (g, p) => metroIcon(METRO_ICON_DEG * Math.cos(2 * Math.PI * p)).dots,
  // Snap: the poles click onto the magnet, twice
  snap: (g, p) => moved(g, ICON_D, (c, r) => at(0, r <= 1 ? Math.round(bump((2 * p) % 1)) : 0)),
  // Follow: the arrow pushes on, twice
  follow: (g, p) => moved(g, ICON_D, c => at(c >= 2 ? 1.6 * bump((2 * p) % 1) : 0, 0)),
  // zoom: the lens circles, scanning
  zoomIn: (g, p) => moved(g, ICON_D, () => at(1.4 * Math.sin(2 * Math.PI * p) * bump(p), -1.4 * (1 - Math.cos(2 * Math.PI * p)) / 2 * bump(p))),
  zoomOut: (g, p) => ICON_HOVER.zoomIn(g, p),
  // Arm: the dot swells once, as a take about to start
  arm: (g, p) => moved(g, ICON_D, (c, r) => at(Math.round((c - 4) / 4 * bump(p)), Math.round((r - 4) / 4 * bump(p)))),
  // Monitor: the waves go out, twice
  monitor: (g, p) => moved(g, ICON_D, c => at(c >= 7 ? Math.round(bump((2 * p) % 1)) : 0, 0)),
  // Download (the website's rail): the arrow drops into its tray, twice
  download: (g, p) => moved(g, ICON_D, (c, r) => at(0, r <= 6 ? Math.round(bump((2 * p) % 1)) : 0)),
  // the Display's parts on the rail. sound: the wave travels a period, as the Display's sound bounces like one
  sound: (g, p) => waveIcon(10 * ease(p)).dots,
  // the tempo: the note ticks up twice, as the bpm pulses
  tempo: (g, p) => moved(g, ICON_D, c => at(0, c <= 3 ? -2 * bump((2 * p) % 1) : 0)),
  // the click: one swing, as the Display's metronome's hover
  click: (g, p) => clickIcon(METRO.swing * Math.sin(2 * Math.PI * p)).dots
};
// An icon's ink role when lit (the deal's on ink, or the click's metronome ink, as the Display's metronome).
const ICON_INK: Partial<Record<IconName, Role>> = {click: 'metronome'};
// The click on the rail keeps the Display metronome's three states: off, dim and still; sounding (the clock's click
// beat), lit and swinging at its extreme on each beat (reduced motion: upright, the weight flipping ink on each beat);
// armed, lit and still.
const clickAngle = (s: IconAnimState) => s.on && s.clock.click != null && !s.still ? METRO.swing * Math.cos(Math.PI * s.clock.click) : 0;
const clickLive = (s: IconAnimState) => s.name === 'click' && !!s.on && s.clock.click != null;
const ICON_DIM: Partial<Record<IconName, (c: number, r: number, p: number) => number>> = {keys: (c, r, p) => r >= 3 && r <= 6 && c > 0 && c < 11 && bump(p * 1.8 - Math.floor((c - 1) / 3) * .26) > .55 ? .3 : 1,
  mute: (c, r, p) => c >= 7 && Math.sin(4 * Math.PI * p) > .2 ? .15 : 1};

// ===== The logo: LOGO[name] = {ms, frame(u, geo, s) -> layers} plays the NOTE mark through a sequence, u 0 -> 1,
// on its own fine grid (geo: its dots, w, rows), ending on the mark. Dots move between grid positions (eased,
// rounded: no blur); colour comes from the deal. Hover on the mark plays one at random; at rest one plays every
// 20–40 s (never while recording); while the music plays the mark breathes with it and now and then pulses on
// a downbeat.
const LOGO_D: number[] = [], LOGO_A: number[] = [], LOGO_B: number[] = [];
const centreOf = (geo: MarkGeo) => [(geo.w - 1) / 2, (geo.rows - 1) / 2];
// Dots carried from home to a target shape (points [[c, r]…], matched by angle round each centre) and back:
// phase 0 home, 1 the shape.
const angleOrder = (pts: number[][], cx: number, cy: number) => pts.map((q, i) => [Math.atan2(q[1] - cy, q[0] - cx), i]).sort((x, y) => x[0] - y[0]).map(e => e[1]);
const shapeCache = new Map<MarkGeo, Record<string, number[][]>>();
export function toward(geo: MarkGeo, key: string, points: (geo: MarkGeo) => number[][], phase: number, out: number[]) {
  let m = shapeCache.get(geo); if (!m) shapeCache.set(geo, m = {});
  if (!m[key]) {
    const n = geo.dots.length / 2, [cx, cy] = centreOf(geo), home: number[][] = [];
    for (let i = 0; i < n; i++) home.push([geo.dots[2 * i], geo.dots[2 * i + 1]]);
    const pts = points(geo), ho = angleOrder(home, cx, cy), po = angleOrder(pts, cx, cy), target = new Array<number[]>(n);
    ho.forEach((i, k) => { target[i] = pts[po[Math.floor(k * po.length / ho.length)]]; });
    m[key] = target;
  }
  const target = m[key], e = ease(phase); out.length = geo.dots.length;
  for (let i = 0; i < geo.dots.length; i += 2) { const t = target[i / 2]; out[i] = Math.round(geo.dots[i] + (t[0] - geo.dots[i]) * e); out[i + 1] = Math.round(geo.dots[i + 1] + (t[1] - geo.dots[i + 1]) * e); }
  return out;
}
// Outlines on the mark's grid: a circle, a square, a triangle, and two beamed notes (♫).
const outline = (geo: MarkGeo, fn: (f: number, cx: number, cy: number, R: number) => number[], n = 120) => { const [cx, cy] = centreOf(geo), R = Math.min(geo.w, geo.rows) * .42, pts: number[][] = []; for (let k = 0; k < n; k++) pts.push(fn(k / n, cx, cy, R)); return pts.map(q => [Math.round(q[0]), Math.round(q[1])]); };
const poly = (corners: number[][], f: number) => { const m = corners.length, x = f * m, k = Math.floor(x) % m, u = x - Math.floor(x), a = corners[k], b = corners[(k + 1) % m]; return [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]; };
const SHAPES: Record<ShapeName, (geo: MarkGeo) => number[][]> = {
  circle: geo => outline(geo, (f, cx, cy, R) => [cx + R * Math.cos(2 * Math.PI * f), cy + R * Math.sin(2 * Math.PI * f)]),
  square: geo => outline(geo, (f, cx, cy, R) => poly([[cx - R * .85, cy - R * .85], [cx + R * .85, cy - R * .85], [cx + R * .85, cy + R * .85], [cx - R * .85, cy + R * .85]], f)),
  triangle: geo => outline(geo, (f, cx, cy, R) => poly([[cx, cy - R], [cx + R * .95, cy + R * .7], [cx - R * .95, cy + R * .7]], f)),
  notes: geo => { const N = bitmap(NOTE_GLYPH), sc = Math.max(1, Math.floor(geo.rows / N.h)), ox = Math.round((geo.w - N.w * sc) / 2), oy = Math.round((geo.rows - N.h * sc) / 2), pts: number[][] = [];
    for (let i = 0; i < N.dots.length; i += 2) for (let a = 0; a < sc; a++) for (let b = 0; b < sc; b++) pts.push([ox + N.dots[i] * sc + a, oy + N.dots[i + 1] * sc + b]); return pts; }
};
const NOTE_GLYPH = '...######## ...######## ...#......# ...#......# ...#......# ...#......# ...#......# ...#......# ...#......# ...#......# .###....### #####..#### #####..#### .###....###';
// A phase that goes there (a), holds, and comes back (b): 0 -> 1 -> 0.
const there = (u: number, a = .32, b = .68) => u < a ? u / a : u < b ? 1 : (1 - u) / (1 - b);
export function one(dots: number[], ink: string, alpha: number | number[] = 1): Layer { return {dots, ink, alpha, quiet: false}; }
export const LOGO: Record<LogoName, LogoSeq> = {
  // the ring and the box fly apart into dots and come back together
  disassemble: {ms: 1900, frame(u, geo, s) {
    const [cx, cy] = centreOf(geo), e = bump(u); LOGO_D.length = geo.dots.length;
    for (let i = 0; i < geo.dots.length; i += 2) { const dx = geo.dots[i] - cx, dy = geo.dots[i + 1] - cy, d = Math.hypot(dx, dy) || 1, k = (2 + (i * 7 % 5)) * e;
      LOGO_D[i] = Math.round(geo.dots[i] + dx / d * k); LOGO_D[i + 1] = Math.round(geo.dots[i + 1] + dy / d * k); }
    return [one(LOGO_D, INK.white)];
  }},
  // the dots regroup into two beamed notes, then back into the mark
  notes: {ms: 2400, frame(u, geo, s) { const ph = there(u); return [one(toward(geo, 'notes', SHAPES.notes, ph, LOGO_D), INK.white)]; }},
  // circle, square, triangle, home
  shapes: {ms: 2800, frame(u, geo, s) {
    const legs: ShapeName[] = ['circle', 'square', 'triangle'], k = Math.min(2, Math.floor(u * 4)), local = u * 4 - k;
    if (u >= .75) return [one(toward(geo, 'triangle', SHAPES.triangle, 1 - (u - .75) * 4, LOGO_D), INK.white)];
    const name = legs[k], from = k ? legs[k - 1] : null, e = ease(Math.min(1, local * 1.6));
    if (!from) return [one(toward(geo, name, SHAPES[name], e, LOGO_D), INK.white)];
    // shape to shape: through the dots' homes' targets, both eased, so every dot keeps its own path
    const a = toward(geo, from, SHAPES[from], 1, LOGO_A), bb = toward(geo, name, SHAPES[name], 1, LOGO_B); LOGO_D.length = a.length;
    for (let i = 0; i < a.length; i++) LOGO_D[i] = Math.round(a[i] + (bb[i] - a[i]) * e);
    return [one(LOGO_D, INK.white)];
  }},
  // the dots fall in a shower, column by column, and stack back up
  rain: {ms: 2200, frame(u, geo, s) {
    const bottom = geo.rows - 1; LOGO_D.length = geo.dots.length;
    for (let i = 0; i < geo.dots.length; i += 2) { const c = geo.dots[i], r = geo.dots[i + 1], lag = c / geo.w * .22;
      const f = u < .5 ? ease((u - lag) / .26) : 1 - ease((u - .5 - lag) / .26), fall = f * f;
      LOGO_D[i] = c; LOGO_D[i + 1] = Math.round(r + (bottom - r) * fall); }
    return [one(LOGO_D, INK.white)];
  }},
  // the mark beats four times at the tempo: each beat it swells a little and flashes to full white over a dimmer rest
  pulse: {ms: 0, beats: 4, frame(u, geo, s) {
    const [cx, cy] = centreOf(geo), beat = Math.min(3, Math.floor(u * 4)), f = u * 4 - beat, k = 1 + .1 * Math.exp(-f * 5) * (u < 1 ? 1 : 0);
    LOGO_D.length = geo.dots.length;
    for (let i = 0; i < geo.dots.length; i += 2) { LOGO_D[i] = Math.round(cx + (geo.dots[i] - cx) * k); LOGO_D[i + 1] = Math.round(cy + (geo.dots[i + 1] - cy) * k); }
    return [one(LOGO_D, INK.white, u >= 1 ? 1 : .62 + .38 * Math.exp(-f * 4))];
  }},
  // a run of brighter white travels the outline over a dimmed mark (dimming in and out at the ends)
  sparkle: {ms: 1600, frame(u, geo, s) {
    const n = geo.order.length, alpha = buffer(MARK_A, n, 0), head = u * (n + 24) - 12, rest = 1 - .4 * bump(u);
    geo.order.forEach((i, k) => { alpha[i] = Math.min(1, rest + (1 - rest) * 1.3 * Math.max(0, 1 - Math.abs(k - head) / 12)); });
    return [one(geo.dots, INK.white, alpha)];
  }}
};
export const LOGO_IDLE: LogoName[] = ['disassemble', 'notes', 'shapes', 'rain', 'sparkle'];
export const logoMs = (name: LogoName, s: AnimState) => LOGO[name].ms || LOGO[name].beats! * 60000 / Math.max(40, s.bpm || 120);
/** A logo sequence's frame `ms` into its run (held at both ends): the one way the mark is played, on the foot Display
    (ANIMATORS.mark) and on the Home plate (mark-view.ts). */
export function logoFrame(name: LogoName, ms: number, geo: MarkGeo, s: AnimState): Layer[] {
  return LOGO[name].frame(Math.max(0, Math.min(1, ms / logoMs(name, s))), geo, s);
}

export const ANIMATORS: Animators = {
  hover: HOVER_FIELDS,
  // ● recording: solid vermilion on a vermilion face, one darker dot (with a short soft tail) going round the
  // edge once a bar. Hover: its dots draw in clockwise.
  record: {
    moving: (t, s) => !s.recordDisabled && !s.still && (s.recording || t - s.since.rec < PRESS_IN || hovering(s.hov.rec)),
    frame(t, s) {
      if (s.recordDisabled) {
        const g = TR.recOff;
        return {w: g.w, h: g.h, face: null, layers: [layerOf(g, INK.white, .32, true)]};
      }
      const g = s.recording ? TR.rec : TR.recRing, lit = s.recording || s.armed, ink = lit ? INK.vermilion : INK.white, p = s.hov.rec;
      let alpha: number | number[] = lit ? 1 : REST;
      if (s.recording && !s.still) {
        const n = REC_EDGE.length, head = ((t - s.since.rec) / barMs(s) % 1) * n;
        alpha = buffer(REC_A, g.dots.length / 2, 1);
        REC_EDGE.forEach((i, k) => { const d = Math.min(Math.abs(k - head), n - Math.abs(k - head)); (alpha as number[])[i] = 1 - .5 * Math.max(0, 1 - d / 1.6); });
      }
      if (hovering(p)) {
        const rank = (s.recording ? REC_ORDER : RING_ORDER).rank, e = ease(p);
        if (!Array.isArray(alpha)) alpha = buffer(REC_A, g.dots.length / 2, alpha);
        for (let i = 0; i < rank.length; i++) if (rank[i] > e) alpha[i] *= .18;
      }
      return {w: g.w, h: g.h, face: s.recording ? Deal.face(INK.vermilion) : s.open === 'rec' ? Deal.face(s.inks.on) : null,
        layers: pressIn([layerOf(g, s.open === 'rec' && !lit ? s.inks.on : ink, s.open === 'rec' ? 1 : alpha, !lit && s.open !== 'rec')], t, s.since.rec, g.w, g.h, s.still)};
    }
  },
  // ■ while the tracks run: a soft band of slightly darker dots sweeps across it once a beat. Hover: its dots
  // stream right and settle.
  play: {
    moving: (t, s) => !s.still && ((s.playing && s.clock.beat != null) || t - s.since.play < PRESS_IN || hovering(s.hov.play)),
    frame(t, s) {
      const g = s.playing ? TR.stop : TR.play, quiet = !s.playing && !s.canPlay, p = s.hov.play;
      let alpha: number | number[] = quiet ? REST : 1;
      if (s.playing && s.clock.beat != null && !s.still) {
        const w = -.25 + (((s.clock.beat % 1) + 1) % 1) * 1.5;
        alpha = buffer(PLAY_A, g.dots.length / 2, 1);
        for (let i = 0; i < g.dots.length; i += 2) { const d = (g.dots[i] + g.dots[i + 1] - 1) / 14; alpha[i / 2] = 1 - .3 * Math.exp(-(((d - w) / .13) ** 2)); }
      }
      const dots = hovering(p) ? moved(g, PLAY_D, (c, r) => at(2.4 * bump(p * 1.5 - c / g.w * .5 - Math.abs(r - 4.5) / 10 * .2), 0)) : g.dots;
      return {w: g.w, h: g.h, layers: pressIn([{dots, ink: INK.white, alpha, quiet}], t, s.since.play, g.w, g.h, s.still)};
    }
  },
  // ↻ on: the ring turns once per loop cycle while the tracks run, head leading, on a face of its ink; off: still
  // and dim. Hover: one turn.
  loop: {
    moving: (t, s) => !s.still && ((s.loop && s.playing && s.clock.beat != null && s.clock.length > 0) || t - s.since.loop < PRESS_IN || hovering(s.hov.loop)),
    frame(t, s) {
      let turn = s.loop && s.playing && s.clock.beat != null && s.clock.length > 0 && !s.still ? (((s.clock.beat % s.clock.length) + s.clock.length) % s.clock.length) / s.clock.length * 360 : 0;
      if (hovering(s.hov.loop)) turn += 360 * ease(s.hov.loop);
      const g = loopGlyph(turn);
      return {w: g.w, h: g.h, face: s.loop ? Deal.face(s.inks.loop) : null, layers: pressIn([layerOf(g, s.loop ? s.inks.loop : INK.white, s.loop ? 1 : REST, !s.loop)], t, s.since.loop, g.w, g.h, s.still)};
    }
  },
  // The sound key: on, a speaker sounding, lit on a face of the on ink; off, the speaker struck out on a face of the
  // attention ink, so a silent instrument is plain at a glance (not merely unlit like an idle key). Hover: the waves draw
  // out from the speaker (on) or the stroke draws in (off).
  out: {
    moving: (t, s) => !s.still && (t - s.since.out < PRESS_IN || hovering(s.hov.out)),
    frame(t, s) {
      const ink = s.soundOn ? s.inks.on : ATTENTION, p = s.hov.out;
      if (s.monitorMode) {
        const label = monitorLabel(s.monitorMode);
        return {w: label.w, h: label.h, face: Deal.face(ink), layers: pressIn([layerOf(label, ink, 1)], t, s.since.out, label.w, label.h, s.still)};
      }
      const g = s.soundOn ? TR.speaker : TR.speakerOff;
      let alpha: number | number[] = 1;
      if (hovering(p)) { const e = ease(p); alpha = buffer(OUT_A, g.dots.length / 2, 1); for (let i = 0; i < g.dots.length; i += 2) if (g.dots[i] >= 6) alpha[i / 2] = Math.min(1, .25 + .75 * Math.max(0, 1 - Math.abs((g.dots[i] - 6) / 6 - e) * 3)); }
      return {w: g.w, h: g.h, face: Deal.face(ink), layers: pressIn([layerOf(g, ink, alpha)], t, s.since.out, g.w, g.h, s.still)};
    }
  },
  // The NOTE mark, always in its own white: a logo sequence (LOGO) prints instead of its still dots; otherwise,
  // while the output sounds, the mark rests a little dimmer and the dots nearest its centre brighten with the
  // level, so it breathes with the music.
  mark: {
    moving: (t, s) => !s.still && (!!s.seq || s.audible),
    frame(t, s, level, geo) {
      if (s.seq) return {w: geo.w, h: 0, replace: true, layers: logoFrame(s.seq.name, t - s.seq.at, geo, s)};
      if (!s.audible) return {w: geo.w, h: 0, layers: []};
      const n = geo.order.length, alpha = buffer(MARK_A, n, 0);
      for (let i = 0; i < n; i++) alpha[i] = geo.levels[i] * (.72 + .28 * Math.min(1, Math.max(0, level * 1.5 - geo.dist[i])));
      return {w: geo.w, h: 0, replace: true, layers: [{dots: geo.dots, ink: INK.white, alpha, quiet: false}]};
    }
  },
  // The metronome: off, dim and upright; on, lit, the arm at its extreme on each beat (cos easing, as a
  // pendulum), re-rasterised on the grid at every angle. Reduced motion keeps it upright and flips the
  // weight's ink on each beat instead. Hover: a single swing, on or off.
  metronome: {
    moving: (t, s) => (s.click && s.clock.click != null) || (!s.still && hovering(s.hov.click)),
    frame(t, s) {
      const on = s.click, b = s.clock.click, swinging = on && b != null && !s.still, p = s.hov.click;
      const angle = swinging ? METRO.swing * Math.PI / 180 * Math.cos(Math.PI * b) : !s.still && hovering(p) ? METRO.swing * Math.PI / 180 * Math.sin(2 * Math.PI * p) : 0;
      const g = metronome(angle);
      const odd = on && b != null && s.still && Math.floor(b) % 2 === 1, a = on ? 1 : LEVEL.label;
      return {w: METRO.base, h: 17, layers: [{dots: g.body, ink: INK.white, alpha: a, quiet: !on}, {dots: g.arm, ink: on ? s.inks.metronome : INK.white, alpha: a, quiet: !on},
        {dots: g.weight, ink: !on ? INK.white : odd ? s.inks.flip : s.inks.metronome, alpha: a, quiet: !on}]};
    }
  },
  // A rail icon (display.icon): on, its glyph in the deal's on ink on a face of that ink; off, quiet white. It
  // presses in when it turns on or off, and plays its own hover (ICON_HOVER). s: {on, since, p, name, inks,
  // still}; geo: its glyph (ICON).
  // A value (s.value: {text, lit}, VALUE figures) prints two columns after the glyph, centred on it, in the
  // cap's ink: full while lit (a grid set, a count-in on), quiet otherwise. s.reserve: the widest value, so the
  // glyph stays put as the value changes.
  icon: {
    moving: (t, s) => clickLive(s) || (!s.still && (t - s.since < PRESS_IN || hovering(s.p))),
    frame(t, s, level, g) {
      const p = !s.still && hovering(s.p) ? s.p : 0, dim = p && ICON_DIM[s.name], skin = s.skin, base = s.on || skin ? 1 : REST, role = ICON_INK[s.name] || 'on';
      const ink = skin ? s.on ? skin.onText : s.alert ? skin.alert : s.hover ? skin.hover : skin.quiet : s.alert ? ATTENTION : s.on ? s.inks[role] : INK.white;
      const own = skin && (s.on ? skin.on : skin.cap);
      if (s.name === 'click') {
        // A swing in time (or its hover's), the weight its own layer so it can flip ink on the beat under reduced motion.
        const live = clickLive(s), c = clickIcon(live && !s.still ? clickAngle(s) : p ? METRO.swing * Math.sin(2 * Math.PI * p) : 0);
        const flip = live && s.still && Math.floor(s.clock.click!) % 2 === 1;
        const layers = [{dots: c.body, ink, alpha: base, quiet: !s.on}, {dots: c.weight, ink: flip && !skin ? s.inks.flip : ink, alpha: flip && skin ? .5 : base, quiet: !s.on}];
        return {w: c.w, h: c.h, face: own ? own : s.on ? Deal.face(ink) : null, layers: pressIn(layers, t, s.since, c.w, c.h, s.still)};
      }
      // In the attention ink the glyph prints whole; open, the face keeps its own ink, else it is the attention's too.
      const full = s.alert ? 1 : base, face = own ? own : s.on ? Deal.face(s.inks[role]) : s.alert ? Deal.face(ATTENTION) : null;
      let alpha: number | number[] = full;
      if (dim) { alpha = buffer(ICON_A, g.dots.length / 2, full); for (let i = 0; i < g.dots.length; i += 2) alpha[i / 2] = full * dim(g.dots[i], g.dots[i + 1], p); }
      const dots = p ? ICON_HOVER[s.name](g, p) : g.dots, layers: Layer[] = [{dots, ink, alpha, quiet: !s.on && !s.alert}];
      let w = g.w;
      if (s.value) {
        // Beside the glyph, centred on it (quantize's grid); or a superscript, a column after it at its top (the
        // count-in's bars, VALUE_SUP), so the cap is no wider than the column's others.
        const sup = VALUE_SUP.has(s.name), gap = sup ? 1 : 2;
        const v = valueDots(s.value.text, g.w + gap, sup ? 0 : Math.floor((g.h - VALUE.rows) / 2)), lit = s.on || s.value.lit;
        w = g.w + gap + Math.max(measure(VALUE, s.reserve || ''), measure(VALUE, s.value.text));
        layers.push({dots: v, ink, alpha: lit || skin ? 1 : REST, quiet: !lit});
      }
      return {w, h: g.h, face, layers: pressIn(layers, t, s.since, w, g.h, s.still)};
    }
  }
};

// ===== Printing an animator's frame: one way, shared by the face and the rail icons.
// At two physical pixels the whole dot falls on antialiased edges. Fill the
// cell a little more so a resting key stays legible on standard-density screens.
// At one (the mark on a 1x screen) a dot is its pixel: an arc under half a
// pixel rounds away to nothing, so it prints at a dot's share of the cell.
export const dotR = (p: number) => p === 2 || p === 1 ? p / 2 : p * .42;
// The layers at (ox, oy), pitch p, at the part's strength k: a quiet layer lifts with k as labels do; a lit
// one prints at full ink, dimmed only by a press. Dots that share an alpha share one path.
export function paint(ctx: CanvasRenderingContext2D, layers: Layer[], ox: number, oy: number, p: number, k: number) {
  const perf = (globalThis as {__kitPerf?: KitPerf}).__kitPerf, t0 = perf ? performance.now() : 0;
  paintLayers(ctx, layers, ox, oy, p, k);
  if (perf) { perf.paints++; perf.paintMs += performance.now() - t0; for (const l of layers) perf.dots += l.dots.length / 2; }
}
/** The painters' counters, when a test sets window.__kitPerf (tests/desktop-ui/perf-panels.mjs). */
export interface KitPerf { paints: number; paintMs: number; dots: number; display: number; resizes: number }
// One dot, printed once per ink and pitch into a p × p sprite: a dot is then one drawImage (or, for a whole field,
// one pattern fill), not a path of thousands of arcs. Only on whole device pixels (the sprite would blur between them).
const sprites = new Map<string, HTMLCanvasElement | OffscreenCanvas>();
function sprite(ink: string, p: number): HTMLCanvasElement | OffscreenCanvas | null {
  const key = ink + '|' + p; let s = sprites.get(key);
  if (!s) {
    if (typeof document === 'undefined') return null;
    const c = document.createElement('canvas'); c.width = c.height = p;
    const x = c.getContext('2d'); if (!x) return null;
    x.fillStyle = ink;
    if (p === 1) { x.globalAlpha = Math.PI / 4; x.fillRect(0, 0, 1, 1); } else { x.beginPath(); x.arc(p / 2, p / 2, dotR(p), 0, Math.PI * 2); x.fill(); }
    if (sprites.size > 256) sprites.clear();
    sprites.set(key, s = c);
  }
  return s;
}
const whole = (...v: number[]) => v.every(n => Number.isInteger(n));
/** The matrix itself: every dot of a cols × rows field at (ox, oy), pitch p, in `ink` at `alpha`, but those `lit`
    ([col, row, …]) leaves dark for what prints over it. One pattern fill and a clear per lit dot. */
export function paintField(ctx: CanvasRenderingContext2D, cols: number, rows: number, lit: number[], ink: string, alpha: number, ox: number, oy: number, p: number): void {
  const s = whole(ox, oy, p) ? sprite(ink, p) : null, pat = s && ctx.createPattern(s as CanvasImageSource, 'repeat');
  if (!pat || typeof DOMMatrix !== 'function') {
    const on = new Set<number>(); for (let i = 0; i < lit.length; i += 2) on.add(lit[i + 1] * 4096 + lit[i]);
    const out: number[] = []; for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) if (!on.has(r * 4096 + c)) out.push(c, r);
    paint(ctx, [{dots: out, ink, alpha, quiet: false}], ox, oy, p, 1); return;
  }
  const perf = (globalThis as {__kitPerf?: KitPerf}).__kitPerf, t0 = perf ? performance.now() : 0;
  pat.setTransform(new DOMMatrix().translate(ox, oy));
  ctx.save(); ctx.globalAlpha = alpha; ctx.fillStyle = pat; ctx.fillRect(ox, oy, cols * p, rows * p); ctx.restore();
  for (let i = 0; i < lit.length; i += 2) { const c = lit[i], r = lit[i + 1]; if (c >= 0 && r >= 0 && c < cols && r < rows) ctx.clearRect(ox + c * p, oy + r * p, p, p); }
  if (perf) { perf.paints++; perf.paintMs += performance.now() - t0; perf.dots += lit.length / 2; }
}
function paintLayers(ctx: CanvasRenderingContext2D, layers: Layer[], ox: number, oy: number, p: number, k: number) {
  if (whole(ox, oy, p) && typeof document !== 'undefined') {
    for (const l of layers) {
      const s = sprite(l.ink, p); if (!s) break;
      const per = Array.isArray(l.alpha), scale = l.quiet ? k / STRENGTH.rest : Math.min(1, k);
      let was = -1;
      for (let i = 0; i < l.dots.length; i += 2) {
        const a = Math.min(1, (per ? (l.alpha as number[])[i / 2] : l.alpha as number) * scale); if (a < .004) continue;
        const q = Math.round(a * 32) / 32; if (q !== was) { ctx.globalAlpha = was = q; }
        ctx.drawImage(s as CanvasImageSource, ox + l.dots[i] * p, oy + l.dots[i + 1] * p);
      }
    }
    ctx.globalAlpha = 1; return;
  }
  const r = dotR(p);
  for (const l of layers) {
    const groups = new Map<number, Path2D>(), per = Array.isArray(l.alpha), scale = l.quiet ? k / STRENGTH.rest : Math.min(1, k);
    for (let i = 0; i < l.dots.length; i += 2) {
      const a = Math.min(1, (per ? (l.alpha as number[])[i / 2] : l.alpha as number) * scale); if (a < .004) continue;
      const q = Math.round(a * 32) / 32;
      let path = groups.get(q); if (!path) groups.set(q, path = new Path2D());
      const cx = ox + l.dots[i] * p + p / 2, cy = oy + l.dots[i + 1] * p + p / 2;
      path.moveTo(cx + r, cy); path.arc(cx, cy, r, 0, Math.PI * 2);
    }
    for (const [a, path] of groups) { ctx.globalAlpha = a; ctx.fillStyle = l.ink; ctx.fill(path); }
  }
  ctx.globalAlpha = 1;
}
// A flat key cap (#1c1c1b, radius 6, no bevel) at (x, y, w, h) with a frame centred on it; a lit frame's cap
// takes its face (f.face: a flat tint of its ink, NoteDeal.face).
export function paintCap(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, f: Frame, p: number, k: number, dpr: number) {
  ctx.globalAlpha = 1; ctx.fillStyle = f.face || CAP; ctx.beginPath(); ctx.roundRect(x, y, w, h, CAP_R * dpr); ctx.fill();
  paint(ctx, f.layers, Math.round(x + (w - f.w * p) / 2), Math.round(y + h / 2 - f.h / 2 * p), p, k);
}
