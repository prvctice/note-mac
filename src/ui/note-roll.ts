/* The notes of one track, close up (the Tracks band's "Edit notes"). It is not a second editor: the lanes' canvas
   (note-timeline.ts) draws it, with the same note blocks, selection, drag transactions, commands, snap, auto-scroll,
   menus and undo. This file holds what only the close-up has:
   - its geometry, pure (tested in node: tests/note-roll.mjs): one row per semitone over the whole MIDI range, the pitch
     scroll and the row height, and the velocity lane under the notes (a stem per note; what a drag over the stems
     changes);
   - the velocity lane's drawing, on the canvas it is handed;
   - the column where the track headers were: the track's name and a flat piano keyboard whose keys audition, and the
     band's "Tracks" key that goes back (createNoteRollUi).
   Styles: the "one track's notes" block of transport-ui.css. */
import type {TimelineView} from './note-timeline.js';
import {key as kitKey, dealKit} from './kit.js';

/** Row heights (px), the velocity lane's bounds, and the least room the notes keep before that lane goes. */
export const ROLL = {ROW: 16, ROW_MIN: 12, ROW_MAX: 22, VEL_MIN: 36, VEL_MAX: 76, VEL_GAP: 6, NOTES_MIN: 96} as const;
const PITCHES = 128;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The close-up in a canvas of this height under a ruler: the notes from top to bottom, the velocity lane from velTop
    (velH 0: the band is too short for it, and the notes take it all). */
export interface RollLayout {top: number; bottom: number; velTop: number; velH: number}
export function rollLayout(height: number, ruler: number): RollLayout {
  const area = Math.max(0, height - ruler);
  let velH = Math.round(clamp(area * .24, ROLL.VEL_MIN, ROLL.VEL_MAX));
  if (area - velH - ROLL.VEL_GAP < ROLL.NOTES_MIN) velH = 0;
  const bottom = ruler + area - (velH ? velH + ROLL.VEL_GAP : 0);
  return {top: ruler, bottom, velTop: ruler + area - velH, velH};
}
export const rowHeight = (h: number) => clamp(h, ROLL.ROW_MIN, ROLL.ROW_MAX);
/** The furthest the rows scroll (px) in a view this tall. */
export const pitchMax = (rowH: number, viewH: number) => Math.max(0, PITCHES * rowH - viewH);
export const pitchClamp = (scroll: number, rowH: number, viewH: number) => clamp(scroll, 0, pitchMax(rowH, viewH));
/** The top of a pitch's row, from the top of the notes. */
export const pitchTop = (midi: number, rowH: number, scroll: number) => (PITCHES - 1 - midi) * rowH - scroll;
/** The scroll that puts these pitches' middle in the middle of the view (none: middle C). Spread wider than the view (a
    drum-like part), the middle may hold nothing: then the stretch of rows with the most notes is centred instead. */
export function pitchCenter(pitches: readonly number[], rowH: number, viewH: number): number {
  const sorted = [...pitches].sort((a, b) => a - b), rows = Math.max(1, Math.floor(viewH / rowH));
  let from = 0, to = sorted.length - 1;
  if (sorted.length && sorted[to] - sorted[from] >= rows) {
    let most = 0;
    for (let i = 0, j = 0; i < sorted.length; i++) {
      while (j < sorted.length && sorted[j] - sorted[i] < rows) j++;
      if (j - i > most) { most = j - i; from = i; to = j - 1; }
    }
  }
  const mid = sorted.length ? (sorted[from] + sorted[to]) / 2 : 60;
  return pitchClamp(Math.round((PITCHES - .5 - mid) * rowH - viewH / 2), rowH, viewH);
}
/** The least scroll that shows the rows from lo to hi (hi first when both do not fit). */
export function pitchReveal(scroll: number, rowH: number, viewH: number, lo: number, hi: number): number {
  const top = (PITCHES - 1 - hi) * rowH, bottom = (PITCHES - lo) * rowH;
  let next = scroll;
  if (bottom - next > viewH) next = bottom - viewH;
  if (top < next) next = top;
  return pitchClamp(next, rowH, viewH);
}
/** The scroll that keeps the pitch at anchor (px from the top of the notes) there as the rows change height. */
export const pitchZoom = (scroll: number, rowH: number, next: number, anchor: number, viewH: number) =>
  pitchClamp((scroll + anchor) / rowH * next - anchor, next, viewH);

// ===== Velocity
const HEAD = 3, PAD_TOP = 7, PAD_FOOT = 4;
const travel = (l: RollLayout) => Math.max(1, l.velH - PAD_TOP - PAD_FOOT);
/** Where a velocity's stem ends (canvas y), and the velocity (1–127) a pointer there sets. */
export const stemTop = (velocity: number, l: RollLayout) => l.velTop + l.velH - PAD_FOOT - clamp(velocity, 0, 1) * travel(l);
export const velocityAt = (y: number, l: RollLayout) => clamp(Math.round((l.velTop + l.velH - PAD_FOOT - y) / travel(l) * 127), 1, 127);
/** A note in the velocity lane: its start (beats), where its stem stands (x) and its velocity 0–1. No id: not edited
    (a loop's repeat, a note being recorded). */
export interface Stem {id: number | null; beat: number; x: number; velocity: number; selected: boolean; lit: boolean; faded: boolean}
/** The stem a press takes: within 6 px along the time, a selected one first, else the one whose head is nearest. */
export function pickStem(stems: readonly Stem[], x: number, y: number, l: RollLayout): Stem | null {
  let best: Stem | null = null, score = Infinity;
  for (const s of stems) {
    const dx = Math.abs(s.x - x);
    if (s.id == null || dx > 6) continue;
    const at = (s.selected ? 0 : 1e6) + dx * 100 + Math.abs(stemTop(s.velocity, l) - y);
    if (at < score) { score = at; best = s; }
  }
  return best;
}
/** The notes a drag passed over between two beats (either way): their ids. */
export function crossedStems(stems: readonly Stem[], from: number, to: number): number[] {
  const lo = Math.min(from, to), hi = Math.max(from, to), out: number[] = [];
  for (const s of stems) if (s.id != null && s.beat >= lo && s.beat <= hi) out.push(s.id);
  return out;
}
/** Selected notes dragged together: each moves as far as the pressed one (0–1 values in, 1–127 steps, held in range). */
export function groupVelocity(from: ReadonlyMap<number, number>, anchor: number, value: number): Map<number, number> {
  const delta = value - Math.round((from.get(anchor) ?? 0) * 127);
  return new Map([...from].map(([id, v]) => [id, clamp(Math.round(v * 127) + delta, 1, 127) / 127]));
}
/** Stems drawn and dragged as one: the notes of a chord. id, velocity: its loudest note's. */
export interface Bar extends Stem {ids: number[]}
/** The lane's bars: notes struck together (each within `gap` beats of the one before, the chord within `span`) share
    one. While notes are selected, theirs stand apart from the rest of their chord, and every other bar steps back. */
export function chordBars(stems: readonly Stem[], gap: number, span: number, selecting: boolean): Bar[] {
  const out: Bar[] = [], open = new Map<string, {bar: Bar; from: number; last: number}>();
  for (const s of [...stems].sort((a, b) => a.beat - b.beat)) {
    const chosen = selecting && s.selected, kind = (s.id == null) + ':' + s.faded + ':' + chosen, o = open.get(kind);
    if (o && s.beat - o.last <= gap && s.beat - o.from <= span) {
      const b = o.bar; o.last = s.beat; b.lit ||= s.lit;
      if (s.id != null) b.ids.push(s.id);
      if (s.velocity > b.velocity) { b.velocity = s.velocity; b.id = s.id; }
      continue;
    }
    const bar: Bar = {...s, selected: chosen, faded: s.faded || selecting && !chosen, ids: s.id == null ? [] : [s.id]};
    out.push(bar); open.set(kind, {bar, from: s.beat, last: s.beat});
  }
  return out;
}
/** A chord's notes with its loudest at value (1–127): the rest keep their balance to it (0–1 values in). */
export function chordVelocity(from: ReadonlyMap<number, number>, value: number): Map<number, number> {
  const top = Math.max(...from.values(), 1 / 127);
  return new Map([...from].map(([id, v]) => [id, clamp(Math.round(value * v / top), 1, 127) / 127]));
}
/** The velocity lane's stems, flat: a line in the track's ink and a square head, the selected ones in the ring. */
export function drawStems(ctx: CanvasRenderingContext2D, stems: readonly Stem[], l: RollLayout, ink: {bg: string; lit: string; ring: string}) {
  const foot = l.velTop + l.velH - PAD_FOOT;
  // One path per look, so thousands of stems are a few fills.
  const pass = (color: string, alpha: number, has: (s: Stem) => boolean) => {
    ctx.fillStyle = color; ctx.globalAlpha = alpha; ctx.beginPath();
    for (const s of stems) {
      if (!has(s)) continue;
      const top = Math.round(stemTop(s.velocity, l));
      ctx.rect(Math.round(s.x) - 1, top, 2, foot - top);
      ctx.rect(Math.round(s.x) - HEAD, top - HEAD, HEAD * 2, HEAD * 2);
    }
    ctx.fill();
  };
  pass(ink.bg, .38, s => s.faded);
  pass(ink.bg, 1, s => !s.faded && !s.lit && !s.selected);
  pass(ink.lit, 1, s => !s.faded && s.lit && !s.selected);
  pass(ink.ring, 1, s => !s.faded && s.selected);
  ctx.globalAlpha = 1;
}
/** The stretches of [from, to] (beats) that no part covers. */
export function quietSpans(parts: readonly {start: number; end: number}[], from: number, to: number): [number, number][] {
  const out: [number, number][] = [];
  let at = from;
  for (const p of [...parts].sort((a, b) => a.start - b.start)) {
    if (p.start > at && at < to) out.push([at, Math.min(to, p.start)]);
    at = Math.max(at, p.end);
  }
  if (at < to) out.push([at, to]);
  return out;
}

// ===== The column and the key
/** What the canvas tells the column after it draws: the close-up's layout, rows and scroll (canvas px). */
export interface RollFrame extends RollLayout {track: number; rowH: number; scroll: number; ink: string; inkText: string; pressed: number | null; sounding: readonly number[]}
export interface NoteRollUiOptions {
  band: HTMLElement; tools: HTMLElement; heads: HTMLElement; well: HTMLElement; ruler: number;
  timeline: () => TimelineView;
  name(track: number): string;
  instrument(track: number): string;
}
export interface NoteRollUi {
  /** The canvas drew the close-up (null: it closed). */
  frame(f: RollFrame | null): void;
  /** The names again (a publish). */
  refresh(): void;
}
const NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'], BLACK = [0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0];
const noteName = (m: number) => NAMES[m % 12] + (Math.floor(m / 12) - 1);
export function createNoteRollUi({band, tools, heads, well, ruler, timeline, name, instrument}: NoteRollUiOptions): NoteRollUi {
  const slot = document.createElement('div'); slot.className = 'roll-back-slot kit';
  const back = kitKey('Done', {compact: true, title: 'Back to the tracks · Escape', run: () => { timeline().closeRoll(); }});
  back.classList.add('roll-back', 'primary'); back.setAttribute('aria-label', 'Done, back to the tracks');
  slot.append(back); dealKit(slot);
  const column = document.createElement('div'); column.className = 'roll-column';
  const who = document.createElement('div'); who.className = 'roll-who';
  const title = document.createElement('span'), sound = document.createElement('span'); title.className = 'roll-name'; sound.className = 'roll-sound';
  who.append(title, sound);
  const lane = document.createElement('div'); lane.className = 'roll-velocity-word'; lane.textContent = 'Velocity';
  const keys = document.createElement('canvas'); keys.className = 'roll-keys';
  keys.setAttribute('role', 'img'); keys.setAttribute('aria-label', 'Piano keys. Press a key to hear it.');
  keys.title = 'Press a key to hear it · pinch or Option-scroll to change the row height';
  column.append(who, lane, keys);
  const ctx = keys.getContext('2d')!;
  let now: RollFrame | null = null, held: number | null = null, drawn = '';

  function words() {
    if (!now) return;
    const t = now.track, a = name(t), b = instrument(t);
    if (title.textContent !== a) title.textContent = a;
    if (sound.textContent !== b) sound.textContent = b;
    well.setAttribute('aria-label', 'Notes of ' + a);
  }
  function paint() {
    const f = now; if (!f) return;
    const h = f.bottom - f.top, w = keys.clientWidth, d = devicePixelRatio || 1;
    if (!(w > 0 && h > 0)) return;
    // The playing keyboard's materials (styles/transport-ui.css names them after keyboard.css, case by case).
    const cs = getComputedStyle(keys), of = (n: string) => cs.getPropertyValue('--roll-' + n).trim();
    const c = {under: of('under'), long: of('long'), short: of('short'), edge: of('edge'), shortEdge: of('short-edge'), label: of('label'),
      lit: of('lit'), litText: of('lit-text'), shortLit: of('short-lit'), shortLitText: of('short-lit-text'), backlit: of('backlit') === '1'};
    const key = [f.track, f.rowH, f.scroll, h, w, d, f.pressed, f.sounding, ...Object.values(c)].join();
    if (key === drawn) return;
    drawn = key;
    keys.style.height = h + 'px';
    keys.width = Math.round(w * d); keys.height = Math.round(h * d);
    ctx.setTransform(d, 0, 0, d, 0, 0);
    ctx.fillStyle = c.under; ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = c.long; ctx.fillRect(0, 0, w, h);
    const short = Math.round(w * .6), all = f.rowH >= 18, size = Math.min(10, Math.max(8, Math.round(f.rowH * .62)));
    ctx.font = `500 ${size}px ${getComputedStyle(band).getPropertyValue('--note-font').trim() || 'Helvetica Neue, sans-serif'}`;
    ctx.textBaseline = 'middle'; ctx.textAlign = 'right';
    const first = Math.max(0, PITCHES - 1 - Math.ceil((f.scroll + h) / f.rowH)), last = Math.min(PITCHES - 1, PITCHES - 1 - Math.floor(f.scroll / f.rowH));
    const lit = (m: number) => m === f.pressed || f.sounding.includes(m);
    for (let m = first; m <= last; m++) {
      const y = Math.round(pitchTop(m, f.rowH, f.scroll)), y1 = Math.round(pitchTop(m, f.rowH, f.scroll) + f.rowH), pc = m % 12, down = lit(m);
      if (BLACK[pc]) {
        // The white keys either side meet behind the black one.
        ctx.fillStyle = c.edge; ctx.fillRect(short, Math.round((y + y1) / 2), w - short, 1);
        ctx.beginPath(); ctx.roundRect(.5, y + .5, short - 1, y1 - y - 1, [0, 4, 4, 0]);
        ctx.fillStyle = c.under; ctx.fill(); ctx.fillStyle = down ? c.shortLit : c.short; ctx.fill();
        ctx.lineWidth = 1; ctx.strokeStyle = c.shortEdge; ctx.stroke();
        if (all) { ctx.fillStyle = down ? c.shortLitText : c.label; ctx.fillText(noteName(m), short - 5, (y + y1) / 2); }
      } else {
        if (down) {
          // The whole key: its row, and behind the black keys halfway to the next white one. Backlit from the front edge.
          const top = BLACK[(m + 1) % 12] ? Math.round(y - f.rowH / 2) : y, bottom = BLACK[(m + 11) % 12] ? Math.round(y1 + f.rowH / 2) : y1;
          let fill: string | CanvasGradient = c.lit;
          if (c.backlit) { const g = ctx.createLinearGradient(w, 0, 0, 0); g.addColorStop(0, c.lit); g.addColorStop(1, 'rgb(196 218 248 / .45)'); fill = g; }
          ctx.fillStyle = fill; ctx.fillRect(short, top, w - short, bottom - top); ctx.fillRect(0, y, short, y1 - y);
        }
        // E|F and B|C meet on a row's edge.
        if (pc === 0 || pc === 5) { ctx.fillStyle = c.edge; ctx.fillRect(0, y1 - 1, w, 1); }
        if (pc === 0 || all) { ctx.fillStyle = down ? c.litText : c.label; ctx.fillText(noteName(m), w - 5, (y + y1) / 2); }
      }
    }
  }
  const midiAt = (e: PointerEvent) => now ? clamp(PITCHES - 1 - Math.floor((e.clientY - keys.getBoundingClientRect().top + now.scroll) / now.rowH), 0, PITCHES - 1) : null;
  const release = () => { if (held == null) return; held = null; timeline().rollKey(null); };
  keys.addEventListener('pointerdown', e => {
    if (e.button > 0) return;
    e.preventDefault();
    if (!well.contains(document.activeElement)) well.focus({preventScroll: true});
    try { keys.setPointerCapture(e.pointerId); } catch {}
    held = midiAt(e); timeline().rollKey(held);
  });
  keys.addEventListener('pointermove', e => { if (held == null) return; const m = midiAt(e); if (m !== held) { held = m; timeline().rollKey(m); } });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'] as const) keys.addEventListener(type, release);
  addEventListener('blur', release);
  column.addEventListener('wheel', e => {
    if (!now) return;
    e.preventDefault();
    const y = e.clientY - keys.getBoundingClientRect().top + ruler, unit = e.deltaMode === 1 ? 16 : 1;
    if (e.ctrlKey || e.metaKey || e.altKey) timeline().rollRows(Math.exp(-e.deltaY * unit * .01), y);
    else timeline().rollScroll(e.deltaY * unit);
  }, {passive: false});
  // Safari's trackpad pinch over the keys: the rows.
  let pinch = 1;
  const gesture = (e: Event & {scale?: number; clientY?: number}) => {
    e.preventDefault();
    const scale = e.scale || 1;
    if (e.type === 'gesturestart') pinch = 1;
    else { timeline().rollRows(scale / pinch, (e.clientY ?? 0) - keys.getBoundingClientRect().top + ruler); pinch = scale; }
  };
  keys.addEventListener('gesturestart', gesture); keys.addEventListener('gesturechange', gesture);
  new ResizeObserver(() => { drawn = ''; paint(); }).observe(column);

  return {
    frame(f) {
      const was = now; now = f;
      band.classList.toggle('is-roll', !!f);
      if (!f) {
        release(); drawn = '';
        const focused = slot.contains(document.activeElement);
        slot.remove(); column.remove(); well.removeAttribute('aria-label'); well.removeAttribute('role');
        if (focused) well.focus({preventScroll: true});
        return;
      }
      if (!was) { tools.prepend(slot); heads.append(column); well.setAttribute('role', 'region'); }
      lane.hidden = !f.velH;
      lane.style.height = f.velH + 'px';
      words(); paint();
    },
    refresh() { words(); drawn = ''; paint(); }
  };
}
