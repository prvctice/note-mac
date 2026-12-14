/* The Home plate's recent songs: a screen of its own (the Display's family: #141414, radius 10, its dots by the Display's
   painter) beside the mark's. The songs are the Library's (src/desktop/songs.ts: the open song first, then the others,
   most recent first; their names as the Library prints them, songNames). The open song is lit: its lamp, its name and
   "open now" in the selection ink; the others dim white with when they last changed in the labels ink. The pointed (or
   focused) song lights its inverse plate, the screen Menu's rule. More songs than the screen holds: its last line says
   how many more are in the Library and opens it. No songs yet (a first launch's one empty song): what to press.

   Each song is a button laid over its line (the dots take no pointer): the open song puts the plate away, another asks
   to open it (the Library's own path, songs.open). The screen's size is fixed per plate size; only its lines change. */
import {h, dotGrid, pairOf, selectionInk} from '../kit.js';
import {FACE_S, FACE_L} from '../display-glyphs.js';
import {paint, paintField, UNLIT} from '../display-motion.js';
import {NoteDeal} from '../note-deal.js';
import {textDots, textWidth, fitText, shifted} from '../matrix-text.js';
import {songNames, songTime} from '../../desktop/songs.js';
import type {Songs} from '../../desktop/songs.js';
import type {Layer} from '../note-display.js';
import type {HomeSize} from './home-size.js';

export interface SongsScreen {
  readonly el: HTMLElement;
  /** Draw the list again (the songs changed, or the deal). */
  render(): void;
}
export interface SongsScreenOptions {
  size: HomeSize;
  songs: Songs | null;
  /** Open a song that is not open (the Library's path). */
  open(id: string): void;
  /** The open song was chosen: the plate goes away. */
  stay(): void;
  /** The Library, for the songs the screen has no room for. */
  library(): void;
  /** A song was pointed at (the mark answers). */
  pointed(): void;
}

/** The screen's lines, in dots: the label's top, the first song's, a line's height, how many lines it holds. */
const LINES = {large: {top: 7, line: 12, shown: 6}, small: {top: 5, line: 11, shown: 4}, narrow: {top: 5, line: 11, shown: 4}} as const;
const MARGIN = {left: 9, right: 5};

export function songsScreen(o: SongsScreenOptions): SongsScreen {
  const {cols, rows, pitch} = o.size.songs, L = LINES[o.size.name];
  const el = h('div', 'home-screen home-songs');
  el.setAttribute('role', 'group'); el.setAttribute('aria-label', 'Recent songs');
  let pointed = -1, lines: {id: string | null; name: string; time: string; open: boolean; more?: number}[] = [];
  const hits: HTMLButtonElement[] = [];

  function draw(ctx: CanvasRenderingContext2D, p: number): void {
    const deal = NoteDeal.current, on = selectionInk(deal), white = NoteDeal.INK.white;
    const labels = deal.ink('labels'), tint = NoteDeal.labelTint(labels);
    const layers: Layer[] = [], lit: number[] = [];
    const put = (dots: number[], ink: string, alpha = 1) => { layers.push({dots, ink, alpha, quiet: false}); lit.push(...dots); };
    const text = (t: string, x: number, y: number, ink: string, alpha = 1, face = FACE_S) => { const d = textDots(face, t); put(shifted(d, x, y), ink, alpha); return d.w; };
    const x = MARGIN.left, right = cols - MARGIN.right;
    text('recent songs', x, L.top, labels, tint, FACE_L);
    if (!lines.length) {
      text('none yet', x, L.top + 10, deal.ink('time'));
      text('press new song to start one', x, L.top + 24, labels);
      text('or show me around for a tour', x, L.top + 24 + L.line, labels);
    }
    lines.forEach((s, i) => {
      const y = L.top + 10 + i * L.line, point = i === pointed;
      if (point) { const plate: number[] = []; for (let r = y - 2; r < y + 10; r++) for (let c = x - 3; c < right + 3; c++) plate.push(c, r); put(plate, on); }
      const ink = point ? pairOf(on) : s.open ? on : white;
      if (s.more != null) { text(fitText(FACE_S, s.name, right - x), x, y, point ? ink : labels, point ? 1 : tint); return; }
      // The open song's lamp: a 2 × 2 block, as the Display's lamps.
      if (s.open && !point) put([x - 5, y + 2, x - 4, y + 2, x - 5, y + 3, x - 4, y + 3], on);
      const tw = textWidth(FACE_S, s.time);
      text(fitText(FACE_S, s.name, right - x - tw - 6), x, y, ink, point || s.open ? 1 : .62);
      text(s.time, right - tw, y, point ? ink : s.open ? on : labels, point || s.open ? 1 : tint);
    });
    paintField(ctx, cols, rows, lit, white, UNLIT, 0, 0, p);
    paint(ctx, layers, 0, 0, p, 1);
  }
  const grid = dotGrid(cols, rows, pitch, draw);
  el.append(grid.canvas);

  const point = (i: number) => { if (pointed === i) return; pointed = i; grid.repaint(); if (i >= 0 && lines[i]?.more == null) o.pointed(); };
  function hit(i: number): HTMLButtonElement {
    if (hits[i]) return hits[i];
    const b = h('button', 'home-song'); b.type = 'button';
    Object.assign(b.style, {left: (MARGIN.left - 4) * pitch + 'px', width: (cols - MARGIN.left - MARGIN.right + 8) * pitch + 'px',
      top: (L.top + 10 + i * L.line - 2) * pitch + 'px', height: L.line * pitch + 'px'});
    b.addEventListener('pointerenter', () => point(i));
    b.addEventListener('pointerleave', () => { if (pointed === i && !b.matches(':focus-visible')) point(-1); });
    b.addEventListener('focus', () => point(i));
    b.addEventListener('blur', () => { if (pointed === i) point(-1); });
    b.addEventListener('click', () => {
      const s = lines[i]; if (!s) return;
      if (s.more != null) o.library(); else if (s.open) o.stay(); else if (s.id) o.open(s.id);
    });
    el.append(b);
    return hits[i] = b;
  }

  function render(): void {
    // A first launch's one song, open, untouched and unnamed, is no song yet: the screen says what to press.
    const listed = o.songs?.list?.songs || [], first = listed.length === 1 && listed[0].current && listed[0].empty && !listed[0].name;
    const all = first ? [] : listed, names = songNames(all), now = new Date();
    const fit = all.length > L.shown ? L.shown - 1 : all.length;
    lines = all.slice(0, fit).map(s => ({id: s.id, name: names.get(s.id) || '', open: s.current, time: s.current ? 'open now' : songTime(s.modified, now)}));
    if (all.length > fit) lines.push({id: null, name: '+ ' + (all.length - fit) + ' more in the library', open: false, time: '', more: all.length - fit});
    hits.forEach((b, i) => { b.hidden = i >= lines.length; });
    lines.forEach((s, i) => {
      const b = hit(i); b.hidden = false;
      b.setAttribute('aria-label', s.more != null ? 'Library: ' + s.more + ' more songs' : s.open ? s.name + ', the open song' : 'Open ' + s.name + ', changed ' + s.time);
      b.dataset.songId = s.id || '';
      b.classList.toggle('open', s.open);
    });
    if (pointed >= lines.length) pointed = -1;
    grid.repaint();
  }
  render();
  return {el, render};
}
