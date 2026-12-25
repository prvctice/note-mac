/* What Settings → Skills, a skill's own window and the add pop-up share: a skill's pictogram on its tile, the ink it wears, its phrase on a screen,
   its step numbers, and when it last ran in plain words.

   - **Each skill wears one of the deal's four poster pairs** (`NoteDeal.current.tracks`, never a written ink), by its
     place in the list: NOTE's own first, then Yours. Its dot pictogram prints on a key-faced tile in the pair's block ink;
     the chosen row's tile is a solid block of it, the dots in its letter ink.
   - **Pictograms** are the rail's idiom (two-dot strokes, about ten rows), printed by the Display's own painter.
   - **The phrase** (what to say to your assistant) is a reading meant to carry across a room: lamps, in the skill's ink,
     balanced over at most two lines, its micro label above it, the two centred in the screen's zone together. */
import {h, dotGrid} from './kit.js';
import type {GraphicDraw, GraphicPainter} from './kit.js';
import {paint} from './display-motion.js';
import {bitmap, ICON, FACE_S} from './display-glyphs.js';
import type {Bitmap} from './note-display.js';
import {textDots} from './matrix-text.js';
import {NoteDeal} from './note-deal.js';
import type {SkillSummary} from '../desktop/skills.js';

/** The pictograms: a skill's icon (metadata.icon), and the Assistant page's own. */
export const GLYPH: Record<string, Bitmap> = {
  drums: ICON.drums,
  keys: bitmap('......#..... .....###.... ......#..... ............ ############ #.##.##.##.# #.##.##.##.# #..#..#..#.# #..#..#..#.# ############'),
  record: bitmap('...#####... .##.....##. .#.......#. #...###...# #..#...#..# #..#.#.#..# #..#...#..# #...###...# .#.......#. .##.....##. ...#####...'),
  master: bitmap('.........## .........## ......##.## ......##.## ...##.##.## ...##.##.## ##.##.##.## ##.##.##.## ##.##.##.## ........... ###########'),
  arrange: ICON.tracks,
  tape: bitmap('########### #.........# #.###.###.# #.#.#.#.#.# #.###.###.# #.........# #..#####..# #.#.....#.# ###########'),
  mic: bitmap('...###... ..#####.. ..#####.. ..#####.. ..#####.. #.#####.# #..###..# .#.....#. ..#####.. ....#.... ..#####..'),
  spark: bitmap('.....#..... .....#..... .....#..... ....###.... ...#####... ########### ...#####... ....###.... .....#..... .....#..... .....#.....'),
  recipe: bitmap('##.######## ##.######## ........... ##.######## ##.######## ........... ##.######## ##.######## ........... ##.#####...'),
  terminal: bitmap('########### #.........# #.#.......# #..#......# #...#.....# #..#......# #.#..####.# #.........# ###########'),
  chat: bitmap('########### #.........# #.#######.# #.........# #.#####...# #.........# ########### ..##....... .##........'),
};
/** A skill's pictogram (an unknown icon is a spark). */
export const glyphOf = (icon: string): Bitmap => GLYPH[icon] && !['recipe', 'terminal', 'chat'].includes(icon) ? GLYPH[icon] : GLYPH.spark;

/** The pair a skill wears: its place in the whole list (NOTE's own, then Yours) round the deal's four. */
export function skillInk(index: number): {bg: string; fg: string} {
  const T = NoteDeal.current.tracks;
  const t = T[((index % T.length) + T.length) % T.length];
  return {bg: t.bg, fg: t.fg};
}
/** Its place in the list (0 when it is not there). */
export const placeOf = (all: readonly SkillSummary[], name: string): number => Math.max(0, all.findIndex(s => s.name === name));

/** A pictogram on its tile: the key face with the glyph's dots in `ink`, or (solid) a block of the ink with the dots in
    its pair. Never a picture: the Display's dots. */
export function tile(glyph: Bitmap, ink: string | (() => string), pair: string, {solid = false, size = 36} = {}): HTMLSpanElement {
  const own = typeof ink === 'function' ? ink : () => ink;
  const grid = dotGrid(glyph.w, glyph.h, 2, (ctx, p) => paint(ctx, [{dots: glyph.dots, ink: solid ? pair : own(), alpha: 1, quiet: false}], 0, 0, p, 1));
  const t = h('span', 'skill-tile' + (solid ? ' solid' : ''), grid.canvas);
  t.setAttribute('aria-hidden', 'true');
  t.style.setProperty('--tile-ink', own()); t.style.width = t.style.height = size + 'px';
  return t;
}
/** The text colour as a dot ink (the Assistant page's pictograms: printed, not dealt). */
export function paperInk(): string {
  const v = typeof getComputedStyle === 'function' ? getComputedStyle(document.documentElement).getPropertyValue('--note-text').trim() : '';
  return /^#[0-9a-f]{6}$/i.test(v) ? v : '#f2efe8';
}

/** A step's number: a matrix figure in a small window, in the skill's ink (a moment; the words stay Helvetica). */
export function stepNumber(n: number, ink: string): HTMLSpanElement {
  const fig = textDots(FACE_S, String(n));
  const no = h('span', 'step-no');
  no.append(dotGrid(Math.max(1, fig.w), 8, 2, (ctx, p) => paint(ctx, [{dots: fig.dots, ink: NoteDeal.current.on.screen.ink(ink), alpha: 1, quiet: false}], 0, 0, p, 1)).canvas);
  no.setAttribute('aria-hidden', 'true');
  return no;
}

/** Words wrapped to `cols` by the face's widths, in as few lines as fit (at most `most`), the lines balanced so no word
    is left alone on the last one; null when they do not fit. */
export function wrap(text: string, cols: number, width: (t: string) => number, most = 2): string[] | null {
  if (width(text) <= cols) return [text];
  const words = text.split(' ');
  let best: {c: string[]; m: number} | null = null;
  const split = (ws: string[], n: number): string[][] => {
    if (n === 1) { const l = ws.join(' '); return width(l) <= cols ? [[l]] : []; }
    const out: string[][] = [];
    for (let i = 1; i < ws.length; i++) { const head = ws.slice(0, i).join(' '); if (width(head) > cols) break; for (const rest of split(ws.slice(i), n - 1)) out.push([head, ...rest]); }
    return out;
  };
  for (let n = 2; n <= most && !best; n++) for (const c of split(words, n)) {
    const m = Math.max(...c.map(width));
    if (!best || m < best.m) best = {c, m};
  }
  return best ? best.c : null;
}
/** The lamp row a block of `rows` lamp rows starts on, its micro label (6 lamp rows with its air) above it, the two
    centred in the zone together: a tall screen never leaves the reading on its floor under an empty sky. */
export const centred = (g: GraphicPainter, rows: number): number => 6 + Math.max(0, Math.floor((g.lampRows - 6 - rows) / 2));

/** What to say, on the screen: the phrase in lamps (in quotes), else in the small face where the zone is too short,
    its label above it. Words that are no phrase (a skill with no `say`: its summary) print without quotes. */
export function sayGraphic(text: string, ink: string, {label = 'say to your assistant', quoted = true} = {}): GraphicDraw {
  const shown = quoted ? '“' + text + '”' : text;
  return g => {
    let lines = wrap(shown, g.lampCols, t => g.textWidth(t, 'small'));
    const lampFace = !!lines && g.lampRows >= (lines.length * 10 - 2) + 6;
    if (lampFace && lines) {
      const top = centred(g, lines.length * 10 - 2);
      lines.forEach((l, i) => g.text(l, 0, top + i * 10, {face: 'small', ink, lamps: true}));
      g.text(label, 0, g.lampRow(top) - 11);
      return 'say ' + lines.join(' / ');
    }
    lines = wrap(shown, g.cols, t => g.textWidth(t, 'small'), 3) || [shown];
    const top = g.rows - lines.length * 10;
    lines.forEach((l, i) => g.text(l, 0, top + i * 10, {face: 'small', ink}));
    g.text(label, 0, top - 11);
    return 'say(small) ' + lines.join(' / ');
  };
}
/** A name alone in lamps under its label (the add pop-up's new skill): the small face when the lamps do not fit. */
export function nameGraphic(text: string, ink: string, label: string): GraphicDraw {
  return g => {
    const lines = wrap(text, g.lampCols, t => g.textWidth(t, 'small'));
    if (lines && g.lampRows >= lines.length * 10 - 2 + 6) {
      const top = centred(g, lines.length * 10 - 2);
      g.text(label, 0, g.lampRow(top) - 11);
      lines.forEach((l, i) => g.text(l, 0, top + i * 10, {face: 'small', ink, lamps: true}));
      return label + ' ' + lines.join(' / ');
    }
    const top = Math.max(11, Math.floor((g.rows - 8) / 2));
    g.text(label, 0, top - 11); g.text(text, 0, top, {face: 'small', ink});
    return label + '(small) ' + text;
  };
}

/** A skill's words as printed (a SKILL.md is plain text): an apostrophe between letters is the typographer's (’), as
    the rest of NOTE prints it. Not for the screen, whose face prints the plain one. */
export const typeset = (text: string): string => text.replace(/(\p{L})'(\p{L})/gu, '$1’$2').replace(/(\p{L}s)'(?=\s|$)/gu, '$1’');

/** When something last ran, as short as a screen's value: "today", "yesterday", else the date ("Nov 26"); "never". */
export function ranWords(at: number | null, now = Date.now()): string {
  if (at == null) return 'never';
  const day = (t: number) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  if (days <= 0) return 'today';
  if (days === 1) return 'yesterday';
  return new Date(at).toLocaleDateString([], {month: 'short', day: 'numeric'});
}
