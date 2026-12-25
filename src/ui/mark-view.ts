/* The NOTE mark on a canvas of its own, large and alive (the Home plate's screen, the Home key's face). It is the foot
   Display's mark, not a copy: the dots are display-glyphs.ts mark() (sampled from assets/note-logo.svg), the sequences
   are display-motion.ts LOGO played through logoFrame (the one seam the foot Display plays them through too), and the
   dots are printed by the Display's painter. What is its own: when the sequences play, and the mark in two inks.

   Two inks (where the mark greets, not on the foot, which prints it white). At rest the box takes the deal's selection
   ink and the ring the sound ink (or the next value ink the box does not wear: a deal may give both one ink). A sequence
   moves the dots out of the mark's form (the notes, the shapes, the rain, the scatter): a dot keeps its part's ink while
   it is within a dot of its home, and wears the box's ink once it has left, so whatever the dots regroup into reads in
   one ink (the beamed notes are never speckled) and the two parts' inks come back as the dots land.

   Playing: greet() the opening (the dots gather out of a scatter into the mark, the second half of disassemble, then
   regroup into two beamed notes and back: about 3.4 s); play(name or names) a named sequence or one at random (never the
   last; its owner plays one at random when the pointer comes onto it); at rest one plays every idle[0]–idle[1] ms.
   Frames run only while a sequence plays. Reduced motion (as the foot Display): it holds still and plays nothing. */
import {dotGrid, selectionInk, whiteAt, hexAt} from './kit.js';
import {mark} from './display-glyphs.js';
import {paint, paintField, logoFrame, logoMs, LOGO, LOGO_IDLE, UNLIT} from './display-motion.js';
import {NoteDeal} from './note-deal.js';
import type {ResolvedDeal, Role} from './note-deal.js';
import type {AnimState, Layer, LogoName, MarkGeo} from './note-display.js';

/** The mark's inks where it greets: the box and the ring. */
export interface MarkInks { box: string; ring: string }
/** The box in the deal's selection ink, the ring in the sound ink or the next value ink that differs from it. */
export function markInks(deal: ResolvedDeal = NoteDeal.current): MarkInks {
  const box = selectionInk(deal);
  const ring = (['sound', 'time', 'tempo', 'visual'] as Role[]).map(r => deal.ink(r)).find(ink => ink.toLowerCase() !== box.toLowerCase()) || NoteDeal.INK.white;
  return {box, ring};
}

/** The mark's geometry at a height, once per height (the sequences cache their targets per geometry). */
const geos = new Map<number, MarkGeo>();
function geoOf(rows: number): MarkGeo {
  let g = geos.get(rows);
  if (!g) geos.set(rows, g = {...mark(rows), rows});
  return g;
}

/** A frame's layers in two inks: a dot within a dot of home keeps its part's ink, a dot away wears the box's. */
export function twoInks(layers: Layer[], geo: MarkGeo, inks: MarkInks): Layer[] {
  const out: Layer[] = [];
  for (const l of layers) {
    const box: number[] = [], ring: number[] = [], boxA: number[] = [], ringA: number[] = [], per = Array.isArray(l.alpha);
    for (let i = 0; i < l.dots.length; i += 2) {
      const k = i / 2, home = Math.abs(l.dots[i] - geo.dots[i]) <= 1 && Math.abs(l.dots[i + 1] - geo.dots[i + 1]) <= 1;
      const toRing = home && geo.ring[k] === 1, a = per ? (l.alpha as number[])[k] : l.alpha as number;
      (toRing ? ring : box).push(l.dots[i], l.dots[i + 1]); (toRing ? ringA : boxA).push(a);
    }
    out.push({dots: box, ink: inks.box, alpha: boxA, quiet: false}, {dots: ring, ink: inks.ring, alpha: ringA, quiet: false});
  }
  return out;
}

/** A step of a sequence: from and to, in ms of its run. */
interface Step { name: LogoName; from: number; to: number }
/** The opening greeting: the gather (disassemble's second half), then the notes. */
const GREETING: {name: LogoName; from: number; to: number | null}[] = [{name: 'disassemble', from: .5, to: 1}, {name: 'notes', from: 0, to: 1}];

export interface MarkViewOptions {
  /** The mark's height in dots, and the dots' pitch in css px. */
  rows: number;
  pitch: number;
  /** Its inks (null: the Display's own white, at `rest` strength). */
  inks(): MarkInks | null;
  /** Strength in white (the Home key at rest). Default 1. */
  rest?: number;
  /** At rest a sequence plays after a pause between these (ms); null: never by itself. */
  idle?: [number, number] | null;
  /** A screen of its own, cols × rows dots, the mark centred on it over the unlit matrix (the Display's). None: the
      canvas is the mark's size and clear around it. */
  field?: {cols: number; rows: number};
}
export interface MarkView {
  readonly el: HTMLCanvasElement;
  /** Its width in dots. */
  readonly cols: number;
  /** The sequence playing now (null: at rest). */
  readonly playing: LogoName | null;
  /** The opening greeting. */
  greet(): void;
  /** A sequence by name, or one at random from names (never the last one played); LOGO_IDLE: any of them. */
  play(names: LogoName | readonly LogoName[]): void;
  /** Print it again (its inks changed). */
  repaint(): void;
  /** Hold it `ms` into the greeting (pictures and tests), or at rest with null. Holds until play or greet. */
  pose(ms: number | null): void;
  /** Stop: nothing plays or waits until greet or play. */
  stop(): void;
}

export function markView(o: MarkViewOptions): MarkView {
  const geo = geoOf(o.rows), state = {bpm: 120} as unknown as AnimState;
  const reduce = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;
  const still = () => !!reduce?.matches;
  let queue: Step[] = [], cur: (Step & {at: number}) | null = null, held: Layer[] | null = null, last: LogoName | null = null;
  let frame = 0, idleTimer = 0, layers: Layer[] = [];
  const rest = (): Layer[] => [{dots: geo.dots, ink: NoteDeal.INK.white, alpha: 1, quiet: false}];
  const cols = o.field?.cols ?? geo.w, rows = o.field?.rows ?? o.rows;
  // The mark's place on its screen, in dots.
  const dx = Math.round((cols - geo.w) / 2), dy = Math.round((rows - o.rows) / 2);
  function draw(ctx: CanvasRenderingContext2D, p: number): void {
    // On a colored case itself (the Home key) its white is the case's word color and its inks read on the case.
    const inks = o.inks(), now = held || layers, white = whiteAt(ctx.canvas as HTMLCanvasElement), own = (ink: string) => hexAt(ctx.canvas as HTMLCanvasElement, ink);
    const printed = inks ? twoInks(now, geo, {box: own(inks.box), ring: own(inks.ring)}) : now.map(l => ({...l, ink: l.ink === NoteDeal.INK.white ? white : l.ink}));
    if (o.field) paintField(ctx, cols, rows, printed.flatMap(l => l.dots.map((v, i) => v + (i % 2 ? dy : dx))), NoteDeal.INK.white, UNLIT, 0, 0, p);
    paint(ctx, printed, dx * p, dy * p, p, inks ? 1 : o.rest ?? 1);
  }
  const grid = dotGrid(cols, rows, o.pitch, draw);
  grid.canvas.classList.add('mark-view');
  layers = rest();

  function waitIdle(): void {
    clearTimeout(idleTimer);
    if (!o.idle || still()) return;
    const [a, b] = o.idle;
    idleTimer = window.setTimeout(() => { if (!document.hidden && grid.canvas.isConnected) view.play(LOGO_IDLE); else waitIdle(); }, a + Math.random() * (b - a));
  }
  function tick(t: number): void {
    frame = 0;
    if (!cur && queue.length) cur = {...queue.shift()!, at: t};
    if (!cur) return;
    const ms = cur.from + (t - cur.at);
    layers = frameAt(cur.name, Math.min(ms, cur.to));
    if (ms >= cur.to) { cur = null; if (!queue.length) { layers = rest(); grid.repaint(); waitIdle(); return; } }
    grid.repaint();
    frame = requestAnimationFrame(tick);
  }
  function run(steps: Step[]): void {
    if (still()) return;
    held = null; queue = steps; cur = null; clearTimeout(idleTimer);
    if (!frame) frame = requestAnimationFrame(tick);
  }
  /** A sequence's frame, copied (the sequences share one buffer with the foot Display's mark). */
  const frameAt = (name: LogoName, ms: number): Layer[] => logoFrame(name, ms, geo, state).map(l => ({...l, dots: [...l.dots], alpha: Array.isArray(l.alpha) ? [...l.alpha] : l.alpha}));
  const span = (name: LogoName, from: number, to: number): Step => { const ms = logoMs(name, state); return {name, from: from * ms, to: to * ms}; };

  const view: MarkView = {
    el: grid.canvas, cols: geo.w,
    get playing() { return cur?.name ?? queue[0]?.name ?? null; },
    greet() { last = 'notes'; run(GREETING.map(g => span(g.name, g.from, g.to ?? 1))); },
    play(names) {
      const list = (typeof names === 'string' ? [names] : [...names]).filter(n => LOGO[n]);
      const pool = list.filter(n => n !== last), name = pool[Math.floor(Math.random() * pool.length)] || list[0];
      if (!name) return;
      last = name; run([span(name, 0, 1)]);
    },
    repaint() { grid.repaint(); },
    pose(ms) {
      view.stop();
      if (ms == null) { held = null; layers = rest(); grid.repaint(); return; }
      let left = ms;
      for (const g of GREETING) {
        const s = span(g.name, g.from, g.to ?? 1), d = s.to - s.from;
        if (left <= d) { held = frameAt(s.name, s.from + left); grid.repaint(); return; }
        left -= d;
      }
      held = rest(); grid.repaint();
    },
    stop() { if (frame) cancelAnimationFrame(frame); frame = 0; clearTimeout(idleTimer); queue = []; cur = null; layers = rest(); },
  };
  reduce?.addEventListener('change', () => { if (still()) { view.stop(); held = null; grid.repaint(); } });
  return view;
}
