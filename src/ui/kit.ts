/* The faceplate kit (DESIGN_SYSTEM.md) provides the shared controls and panel shell.
   Styles in styles/kit.css are scoped to .kit. The controls use the Display painter
   for dot-matrix text and icons (display-motion.ts and display-glyphs.ts).

   Colour. No ink is written here or in kit.css: every ink comes from the page's deal by role, as the Display and the
   Tracks band take theirs.
     dealKit(root, deal = NoteDeal.current)   puts the deal on a kit root: --deal-<role> and --deal-<role>-pair for
                                              every role (the pair: pairOf, the ink's first curated PAIRS letter ink
                                              that reads on it at 4.5:1). Selections, focus rings and the primary key
                                              take `on`. Lit is solid: a block of the ink, letters in its pair. And
                                              --deal-plate and --deal-plate-pair: an ink plate's (plateInk: the first-run
                                              guide's) and the type printed straight on it (its pair at 7:1).
     inked(el, ink)                           gives one part its own ink (a strip, a pattern, the click): a Role
                                              (follows the deal) or a #rrggbb ink (its pair computed).
     pairOf(ink, least = 4.5)                 an ink's letter ink (the first of its PAIRS that reads at `least`).
     plateInk(deal)                           the ink a solid plate takes (the selection ink, kept to one type reads
                                              on at 7:1 and that stands out on a dark scene).

   Controls. Each returns its element (and sync() where it shows a value its owner keeps): the owner keeps the state,
   the control reads it through value()/on()/read() and writes through choose()/set()/input(). Tests find them by
   role, aria-label and data-kit, never by class.
     key(label, {icon, compact, primary, danger, title, disabled, run})       an action (button)
     iconKey(icon, title, o)                                                  an icon-only key, named by title
     latch(label, {on, set, compact, ink, disabled}) -> {el, sync}            on/off: aria-pressed, a lamp; the label
                                                                              is the noun, never the state
     selector({label, options, value, choose, compact, fill, stack, disabled})  choose one: a radiogroup, one tab stop
                     -> {el, sync, setOptions}                                (roving), arrows, Home, End; the lit
                                                                              plate glides to the chosen key
     octave({value, choose, size, disabled, label}) -> {el, sync}             a selector laid out as an octave (0–11)
     windowed({label, value, text, unit, reserve, min, max, step, hero, compact, readout, steps, ink, input, parse,
               disabled}) -> {el, sync}                                       a number you set: a spinbutton window of
                                                                              matrix figures; drag, arrows, PageUp/Down,
                                                                              Home/End, Enter types; minus and plus keys
     picker({label, options, value, choose, compact, width, screen}) -> {el, sync, setOptions}   choose from a list:
                                                                              the value in matrix in a window, the
                                                                              chevron key attached (screen: false, a
                                                                              key showing it); opens the Menu
     knob({label, min, max, step, bipolar, ink, setting, read, input, reset, parse, disabled}) -> {el, sync}
                                                                              a continuous amount: a slider (the
                                                                              Tracks band's drum Knob and NoteKnob
                                                                              merged: drag right/up, ⇧ fine, keys,
                                                                              double-click resets, Enter types)
     knobForRange(input, o) -> {el, sync}                                     a knob over a native range it keeps
                                                                              (hidden, with its id and value)
     fader({label, read, input, meter, ink, parse, height, disabled}) -> {el, sync, tick}   a level: a vertical
                                                                              slider with the mixer's pointer, wheel (once chosen),
                                                                              keys and 0 dB detent; tick() redraws the
                                                                              meter (the owner runs it)
     field({label, placeholder, value, input, search, disabled}) -> {el, input, sync}   text and search
     row({name, meta, lit, choose, keys, lamp, disabled}) -> {el, sync}; list(rows, {label, empty})
     reading(value, {lamp, screen}) -> {el, set}; readout(text, {ink, window}) -> {el, set}; path(full) -> {el, set};
     section(title, ...kids); labelled(label, control); columns(a, b, {min})
     openMenu(opener | {x, y}, items, {label, layers, keyboard, columns, onClose, screen}) -> KitMenu   every pop-up list,
                                                                              a screen of matrix rows by default:
                                                                              role menu, menuitem / menuitemradio,
                                                                              arrows, Home/End, typeahead, Enter and
                                                                              Space, Esc and Tab close, focus goes back
                                                                              to the opener; in the top layer
     contextMenu(el, items)                                                   the same Menu on right-click (and the
                                                                              ContextMenu key, ⇧F10)
     scroller({lines, most}) -> {el, body, fit, thumbs}                    a scrolling box with the flat thumbs; its view
                                                                              ends on a whole line (lines)
     shell({title, pages, tools, status, popOut, close, putBack, display}) -> {root, head, body, display, foot,
           setTitle, setPages, setStatus, thumbs}                             the panel casing: head 56, the panel's
                                                                              display (setStatus is its hint), a
                                                                              scrolling body with a flat 2 px thumb
     display({rest, hint}) -> {el, rest(parts), touch(part), release(), hint(text), text}   the panel's display: a
                                                                              screen that reads out the panel at rest
                                                                              and names a touched control; role=status
     reports(el, info) -> {changed(), hold(on)}                               how every control names itself to its
                                                                              panel's display: bubbling kit-touch and
                                                                              kit-release events the shell hears
     dotGrid(cols, rows, pitch, draw) -> {canvas, repaint, resize}           a canvas of dots that reprints itself (a
                                                                              screen drawn by its owner: the Home plate's)
     icon(name, state, pitch)                                                 a bare icon (pitch 3: a faced key's face)
     repaintAll(root?)                                                        reprint every dot grid (the device pixel
                                                                              ratio changed: done by itself; the deal
                                                                              changed: dealKit does it)

   Screens: what is printed on the faceplate is Helvetica (labels, key legends, the
   title); what the machine says is dot matrix on a screen, in the deal's inks by the Display's rules: the panel's
   display, the Menu, a picker's value, readings and readouts. How a value shows is kept apart from how a control
   behaves: a control prints its value through a ValueView (text, a matrix window, a readout), so each has both forms
   (the mixer's compact knob values stay printed by default). Text never shrinks below the rail Display's small-face
   pitch and never wraps; what does not fit ends in the face's ellipsis; a character a face lacks is the small face's or
   a blank cell (display-glyphs.ts glyphIn). Reduced motion: the plate does not glide (the glide token is 0 there). */
import {paint, paintField, fillAt, PRESS_IN, STRENGTH, UNLIT, DIVIDER} from './display-motion.js';
import {FACE_S, FACE_B, FACE_L, KIT_ICON} from './display-glyphs.js';
import {textDots, textWidth, fitText, shifted as moved} from './matrix-text.js';
import {atRest} from './list-glide.js';
import type {KitIconName} from './display-glyphs.js';
import type {Face} from './note-display.js';
import {NoteDeal} from './note-deal.js';
import type {ResolvedDeal, Role} from './note-deal.js';
import type {SurfaceName} from './palette.js';
import type {Layers, Layer} from './layer.js';

export type {KitIconName};
/** Words for a panel's display, in the lengths it may choose from: one form, or several
    longest first. The display shows the longest form that fits its line and drops the words when none does: words are
    shortened by their writer, never cut, wrapped or shrunk. result(…) marks something the app just did (an export, a
    delete): it outranks the rest readout, whose parts give way to it. */
export type Words = string | readonly string[] | {readonly result: string | readonly string[]};
/** Something the app just did, in its forms (longest first): the display gives it the room, the rest parts giving way. */
export const result = (...forms: string[]): Words => ({result: forms});
/** A Words' forms (longest first, empty ones dropped) and whether it is a result. */
export function formsOf(w: Words | null | undefined): {forms: string[]; result: boolean} {
  if (w == null) return {forms: [], result: false};
  const isResult = typeof w === 'object' && !Array.isArray(w) && 'result' in w;
  const raw = isResult ? (w as {result: string | readonly string[]}).result : w as string | readonly string[];
  const forms = (typeof raw === 'string' ? [raw] : [...raw]).map(s => s.trim()).filter(Boolean);
  return {forms, result: isResult && forms.length > 0};
}
/** A Words' longest form (what assistive tech and the tests read). */
export const fullWords = (w: Words | null | undefined): string => formsOf(w).forms[0] || '';
/** A control's short hint for its panel's display: words (one form or several, longest first), or words worked out when
    it is touched. */
export type Hint = Words | (() => Words);
const hintOf = (hint: Hint | undefined): Words | undefined => typeof hint === 'function' ? hint() : hint;
/** An ink: a deal role (it follows the deal) or a #rrggbb poster ink. */
export type Ink = Role | string;

// ===== The deal
const ROLES = NoteDeal.ROLES;
const NAME: Record<string, string> = Object.fromEntries(Object.entries(NoteDeal.INK).map(([n, hex]) => [hex.toLowerCase(), n]));
const isRole = (ink: string): ink is Role => (ROLES as string[]).includes(ink);
/** An ink's letter ink: the first of its curated PAIRS that reads on it at `least` (4.5:1, the Tracks band's rule) or
    more; an ink with none that does takes offblack or white, whichever reads better. */
export function pairOf(ink: string, least = 4.5): string {
  const {INK, PAIRS, contrast} = NoteDeal, list = PAIRS[NAME[ink.toLowerCase()]] || [];
  const hit = list.find(p => contrast(INK[p], ink) >= least);
  return INK[hit || (contrast(INK.offblack, ink) >= contrast(INK.white, ink) ? 'offblack' : 'white')];
}
/** Put a deal on a kit root: every role's ink and its pair, as --deal-<role> and --deal-<role>-pair. */
/** Selections never light in gold in the panels (no amber there): where a deal's
    on ink is gold (the gold and night deals), selections, focus rings and the primary key take the first of its loop,
    flip and time inks that is not gold. The one switch: false lights them in the deal's own on ink again. Only `on`
    changes: pattern, track and tempo inks, and the rail's own caps, are untouched. */
export const SELECTIONS_AVOID_GOLD = true;
/** The ink a kit root's selections take in a deal (its on ink, unless that is gold: SELECTIONS_AVOID_GOLD). */
export function selectionInk(deal: ResolvedDeal = NoteDeal.current): string {
  const on = deal.ink('on'), gold = NoteDeal.INK.gold.toLowerCase();
  if (!SELECTIONS_AVOID_GOLD || on.toLowerCase() !== gold) return on;
  for (const r of ['loop', 'flip', 'time'] as Role[]) { const ink = deal.ink(r); if (ink.toLowerCase() !== gold) return ink; }
  return on;
}
/** Type printed straight on an ink plate reads at 7:1 or more; the plate itself reads on the
    #141414 panel at 4.5:1 or more, so it stands out on a dark scene and is never dark. */
export const PLATE_TYPE = 7, PLATE_ON_PANEL = 4.5;
const plateHolds = (ink: string) => NoteDeal.contrast(ink, NoteDeal.PANEL) >= PLATE_ON_PANEL && NoteDeal.contrast(pairOf(ink, PLATE_TYPE), ink) >= PLATE_TYPE;
/** The ink a solid plate takes in a deal: its selection ink (selectionInk: on, never gold), else the first of the deal's
    loop, flip, time, visual, sound, tempo, metronome and labels inks that holds (not gold while selections avoid it),
    else sunny. Its type: pairOf(plate, PLATE_TYPE). Every holding deal's selection ink holds (pink, sunny or skyblue). */
export function plateInk(deal: ResolvedDeal = NoteDeal.current): string {
  const first = selectionInk(deal), gold = NoteDeal.INK.gold.toLowerCase();
  if (plateHolds(first)) return first;
  for (const r of ['loop', 'flip', 'time', 'visual', 'sound', 'tempo', 'metronome', 'labels'] as Role[]) {
    const ink = deal.ink(r);
    if (!(SELECTIONS_AVOID_GOLD && ink.toLowerCase() === gold) && plateHolds(ink)) return ink;
  }
  return NoteDeal.INK.sunny;
}
export function dealKit<E extends HTMLElement>(root: E, deal?: ResolvedDeal): E {
  if (!deal) { deal = NoteDeal.current; keepsUp(root, 'deal', () => dealKit(root)); }
  const put = (role: string, ink: string, pair: string) => {
    // In a colored case the root carries both readings: the screens' (--screen-…, which the tokens' black surfaces take
    // back as --deal-…) and the case's, where everything lit or chosen is the case's own.
    for (const [name, value, own] of [[role, ink, '--case-on'], [role + '-pair', pair, '--case-on-text']]) {
      root.style.setProperty('--deal-' + name, deal!.case ? `var(${own}, ${value})` : value);
      if (deal!.case) root.style.setProperty('--screen-' + name, value); else root.style.removeProperty('--screen-' + name);
    }
  };
  for (const r of ROLES) { const ink = r === 'on' ? selectionInk(deal) : deal.ink(r); put(r, ink, pairOf(ink)); }
  const plate = plateInk(deal); put('plate', plate, pairOf(plate, PLATE_TYPE));
  root.dataset.deal = deal.id;
  if (root.isConnected) repaintAll(root);
  return root;
}
/** What inked() adds in a colored case. */
const WORN = ['--kit-ink-word', '--kit-ink-screen', '--kit-ink-screen-pair', '--kit-ink-panel', '--kit-ink-panel-pair', '--kit-ink-panel-word'];
/** Give one part its own ink (and what it holds): lit keys, plates, arcs and stripes inside take it. */
export function inked<E extends HTMLElement>(el: E, ink: Ink, pair?: string): E {
  const {case: worn, on} = NoteDeal.current, set = (name: string, value: string) => el.style.setProperty(name, value);
  if (isRole(ink)) { set('--kit-ink', `var(--deal-${ink})`); set('--kit-ink-pair', `var(--deal-${ink}-pair)`); }
  else { const own = on.case.block(ink, pair || pairOf(ink)); set('--kit-ink', own.ink); set('--kit-ink-pair', own.pair); if (worn) set('--kit-ink-word', own.word); }
  // In a colored case, what it takes on a black screen and on a panel (.kit-inked inside one: kit.css).
  el.classList.toggle('kit-inked', !!worn);
  if (worn) {
    const dark = isRole(ink) ? '' : on.screen.ink(ink), panel = isRole(ink) ? null : on.panel.block(ink, pair || pairOf(ink));
    set('--kit-ink-screen', dark || `var(--screen-${ink})`); set('--kit-ink-screen-pair', dark ? pairOf(dark) : `var(--screen-${ink}-pair)`);
    set('--kit-ink-panel', panel?.ink ?? 'var(--case-on)'); set('--kit-ink-panel-pair', panel?.pair ?? 'var(--case-on-text)'); set('--kit-ink-panel-word', panel?.word ?? 'var(--case-on)');
  } else for (const name of WORN) el.style.removeProperty(name);
  keepsUp(el, 'ink', () => inked(el, ink, pair));
  return el;
}
function uninked(el: HTMLElement): void {
  for (const name of ['--kit-ink', '--kit-ink-pair', ...WORN]) el.style.removeProperty(name);
  el.classList.remove('kit-inked');
  delete again.get(el)?.ink;
}
// The colors changed (NoteDeal.subscribe): what was dealt or inked here is again, every dot grid reprints, and each dealt
// root is told (COLORS), for what a panel draws itself. The elements are held weakly: one that is gone drops out.
/** On a kit root after its page's colors changed: a panel that keeps a color of its own takes it again. */
export const COLORS = 'kit-colors';
const kept = new Set<WeakRef<HTMLElement>>(), again = new WeakMap<HTMLElement, {deal?: () => void; ink?: () => void}>();
function keepsUp(el: HTMLElement, what: 'deal' | 'ink', run: () => void): void {
  const known = again.get(el);
  if (known) { known[what] = run; return; }
  again.set(el, {[what]: run}); kept.add(new WeakRef(el));
  if (kept.size % 512 === 0) for (const ref of kept) if (!ref.deref()) kept.delete(ref);
}
NoteDeal.subscribe(() => {
  const roots: HTMLElement[] = [];
  for (const ref of [...kept]) {
    const el = ref.deref(), a = el && again.get(el);
    if (!a) { kept.delete(ref); continue; }
    a.deal?.(); a.ink?.(); if (a.deal) roots.push(el);
  }
  for (const root of roots) root.dispatchEvent(new Event(COLORS));
  if (typeof document !== 'undefined') repaintAll();
});
const cssVar = (el: Element, name: string): string => getComputedStyle(el).getPropertyValue(name).trim();
/** An element's ink as a colour now (its own --kit-ink: the deal's on unless it was inked). */
const inkOf = (el: Element): string => cssVar(el, '--kit-ink') || NoteDeal.INK.white;
const roleInk = (el: Element, ink: Ink | undefined): string => !ink ? whiteAt(el) : isRole(ink) ? cssVar(el, '--deal-' + ink) || NoteDeal.INK.white : hexAt(el, ink);
/** What an element stands on (the tokens' --case-surface): the case, a light panel, or black. */
const surfaceOf = (el: Element): SurfaceName => { const at = NoteDeal.current.case && cssVar(el, '--case-surface'); return at === 'case' || at === 'panel' ? at : 'screen'; };
/** Whether it stands on a color, not on black. */
const onColor = (el: Element): boolean => surfaceOf(el) !== 'screen';
/** What is printed white on the screens and the black case: a colored case's own word color on it. */
export const whiteAt = (el: Element): string => onColor(el) ? cssVar(el, '--note-text') : NoteDeal.INK.white;
/** A poster ink as it reads where the element is. */
export const hexAt = (el: Element, ink: string): string => NoteDeal.current.on[surfaceOf(el)].ink(ink);

// ===== Printing dots (the Display's painter). Every dot grid is a canvas.kit-mx that knows how to reprint itself; it
// prints when laid out (a shared ResizeObserver), when its control's state changes, and when the pixel ratio does.
interface KitCanvas extends HTMLCanvasElement { kitRepaint?: () => void }
let shown: ResizeObserver | null = null, dprQuery: MediaQueryList | null = null;
function watchPixelRatio() {
  if (typeof matchMedia !== 'function') return;
  dprQuery?.removeEventListener('change', onPixelRatio);
  dprQuery = matchMedia(`(resolution: ${globalThis.devicePixelRatio || 1}dppx)`);
  dprQuery.addEventListener('change', onPixelRatio);
}
function onPixelRatio() { repaintAll(); watchPixelRatio(); }
/** Reprint every dot grid under `root` (the document by default). */
export function repaintAll(root: ParentNode = document): void {
  for (const c of root.querySelectorAll<KitCanvas>('canvas.kit-mx')) c.kitRepaint?.();
}
/** A canvas `cols` × `rows` dots at `pitch` css px, printed by draw(ctx, p) at the device's pitch. resize() changes
    its grid. */
export function dotGrid(cols: number, rows: number, pitch: number, draw: (ctx: CanvasRenderingContext2D, p: number) => void) {
  const c = document.createElement('canvas') as KitCanvas;
  c.className = 'kit-mx'; c.setAttribute('aria-hidden', 'true');
  const size = () => { c.style.width = cols * pitch + 'px'; c.style.height = rows * pitch + 'px'; };
  const repaint = () => {
    const d = Math.max(1, Math.round(globalThis.devicePixelRatio || 1)), p = pitch * d;
    if (c.width !== cols * p) c.width = cols * p;
    if (c.height !== rows * p) c.height = rows * p;
    const ctx = c.getContext('2d'); if (!ctx) return;
    ctx.clearRect(0, 0, c.width, c.height);
    if (c.isConnected) draw(ctx, p);
  };
  // A state change (a value, a hover, a focus) prints at once, but at most once a frame: what asks again within the
  // frame (a drag's every move) is printed once, on the next.
  let asked = 0, last = -1e9;
  const later = () => {
    if (asked) return;
    const t = performance.now();
    if (t - last >= 16) { last = t; repaint(); return; }
    asked = requestAnimationFrame(() => { asked = 0; last = performance.now(); repaint(); });
  };
  const now = () => { if (asked) { cancelAnimationFrame(asked); asked = 0; } repaint(); };
  c.kitRepaint = now; size();
  if (!shown && typeof ResizeObserver === 'function') { shown = new ResizeObserver(entries => { for (const e of entries) (e.target as KitCanvas).kitRepaint?.(); }); watchPixelRatio(); }
  shown?.observe(c);
  return {canvas: c, repaint: later, resize(nc: number, nr: number) { if (nc === cols && nr === rows) return; cols = nc; rows = nr; size(); now(); }};
}
// ===== Value views: how a control's value shows, apart from how it behaves (screen forms plug in here).
/** A value's face: set(text) prints it; repaint() reprints it (its ink may have changed). */
export interface ValueView { readonly el: HTMLElement; set(text: string): void; repaint(): void }
/** Printed: Helvetica text in a span. */
function textView(cls: string): ValueView {
  const el = h('span', cls);
  return {el, set(text) { if (el.textContent !== text) el.textContent = text; }, repaint() {}};
}
/** The machine speaking: figures in a face on the window's matrix, right-aligned in `reserve`'s room, unlit dots
    showing. ink(): the figures' ink now; dim(): disabled. */
function matrixView(o: {face: Face; pitch: number; reserve: string; ink(): string; dim(): boolean}): ValueView & {readonly text: string} {
  const el = h('span', 'kit-figures'), rows = o.face === FACE_B ? 11 : 7;
  let text = '', cols = textWidth(o.face, o.reserve);
  const grid = dotGrid(cols, rows, o.pitch, (ctx, p) => {
    const t = textDots(o.face, text), off = cols - t.w, dots: number[] = [];
    for (let i = 0; i < t.dots.length; i += 2) { const c = t.dots[i] + off; if (c >= 0) dots.push(c, t.dots[i + 1]); }
    paintField(ctx, cols, rows, dots, NoteDeal.INK.white, UNLIT, 0, 0, p);
    paint(ctx, [{dots, ink: o.ink(), alpha: o.dim() ? .28 : 1, quiet: false}], 0, 0, p, 1);
  });
  el.append(grid.canvas);
  return {el, get text() { return text; }, set(next) {
    text = next; const need = Math.max(textWidth(o.face, o.reserve), textWidth(o.face, next));
    if (need > cols) { cols = need; grid.resize(cols, rows); } else grid.repaint();
  }, repaint: grid.repaint};
}

/** A window's figures on their own, for a window whose behaviour lives elsewhere (the Play panel's tempo, whose drag,
    arrows and typing are the instrument's own handlers): the matrix view, right-aligned in `reserve`'s room. ink():
    the figures' ink now (a Role follows the deal). */
export function figures(o: {hero?: boolean; big?: boolean; reserve: string; ink(): Ink; dim?(): boolean}): ValueView {
  let el: HTMLElement | null = null;
  // hero: the big figures at twice the screen pitch (74 px windows); big: the big figures at the screen's pitch (a key-
  // high window: the short panel's hero); else the small face.
  const view = matrixView({face: o.hero || o.big ? FACE_B : FACE_S, pitch: o.hero ? 4 : 2, reserve: o.reserve, ink: () => el ? roleInk(el, o.ink()) : NoteDeal.INK.white, dim: () => !!o.dim?.()});
  el = view.el;
  return view;
}

// ===== Icons. A kit icon prints as a rail cap prints its glyph, by the same painter, but louder: the rail's quiet .5
// reads too light on a 28 px key, so it rests at .75 and goes full under the pointer and when lit.
export const ICON_ALPHA = {rest: .75, hover: 1, press: .45, off: .16, lit: 1};
/** A bare icon in dots (a folder's chevron; a faced key's face at pitch 3): `state` is the element whose states it shows. */
export function icon(name: KitIconName, state: HTMLElement, pitch = 2): HTMLSpanElement { const e = h('span', 'kit-icon'); e.setAttribute('aria-hidden', 'true'); e.append(iconView(e, name, pitch, state).canvas); return e; }
/** `filled`: the icon's other face, which it takes while lit. Its dots light in the host's ink from the centre outward
    (the caps' press-in), and go out the same way back, a little quicker; turned back halfway, from where they are. */
function iconView(host: HTMLElement, name: KitIconName, pitch = 2, state: HTMLElement = host, filled?: KitIconName): {canvas: HTMLCanvasElement; repaint(): void} {
  const g = KIT_ICON[name], full = filled && KIT_ICON[filled];
  const far = full && Math.max(...full.dots.map((_, i, d) => i % 2 ? 0 : Math.hypot(d[i] - (g.w - 1) / 2, d[i + 1] - (g.h - 1) / 2)));
  const fill = full && filling(() => { (grid.canvas as KitCanvas).kitRepaint?.(); });
  const grid = dotGrid(g.w, g.h, pitch, (ctx, p) => {
    // `state`: the element whose states it shows (a picker's chevron key shows its picker's).
    const off = state.matches(':disabled, [aria-disabled="true"]'), lit = state.classList.contains('lit') || state.classList.contains('primary');
    const pressed = state.matches(':active'), hover = state.matches(':hover'), strength = pressed ? STRENGTH.press : 1;
    // On a colored case the quiet words' ink, solid, in place of a tint of white.
    const colored = onColor(host), quiet = !colored ? NoteDeal.INK.white : cssVar(host, hover ? '--note-text' : '--note-text-muted');
    const offAlpha = colored ? .4 : ICON_ALPHA.off, rest = off ? offAlpha : pressed ? ICON_ALPHA.press : colored || hover ? ICON_ALPHA.hover : ICON_ALPHA.rest;
    if (full && fill) {
      const at = fill(lit), reached = fillAt(g.w, g.h, at, far), empty = !lit && !at;
      const part = (dots: readonly number[], inside: boolean) => dots.filter((_, i) => (!empty && reached(dots[i & ~1], dots[i | 1])) === inside);
      paint(ctx, [{dots: part(g.dots, false), ink: quiet, alpha: rest, quiet: false}, {dots: part(full.dots, true), ink: inkOf(host), alpha: ICON_ALPHA.lit, quiet: false}], 0, 0, p, strength);
      return;
    }
    // At rest the Display's white; lit (or a primary key) the key's own letter colour: its ink's pair.
    const ink = lit ? getComputedStyle(host).color : quiet;
    paint(ctx, [{dots: g.dots, ink, alpha: off ? offAlpha : lit ? ICON_ALPHA.lit : rest, quiet: false}], 0, 0, p, strength);
  });
  // The pointer's states and every attribute that changes how it prints reprint it.
  for (const ev of ['pointerenter', 'pointerleave', 'pointerdown', 'pointerup', 'pointercancel']) state.addEventListener(ev, grid.repaint);
  if (typeof MutationObserver === 'function') new MutationObserver(() => grid.repaint()).observe(state, {attributes: true, attributeFilter: ['class', 'disabled', 'aria-disabled', 'aria-pressed', 'aria-expanded', 'style']});
  return grid;
}
/** How far a filled icon has filled, 0 to 1, read each time it prints: it plays when `lit` is not what it last printed,
    asking to be printed again (`again`) each frame until it is there, and stands otherwise. */
function filling(again: () => void): (lit: boolean) => number {
  let was: boolean | null = null, from = 0, since = 0, asked = 0;
  return lit => {
    const t = performance.now(), over = (up: boolean) => up ? PRESS_IN : PRESS_IN * .7;
    const at = (up: boolean) => Math.min(1, Math.max(0, from + (up ? 1 : -1) * (t - since) / over(up)));
    if (was === null || matchMedia('(prefers-reduced-motion: reduce)').matches) { from = lit ? 1 : 0; since = t; }
    else if (was !== lit) { from = at(was); since = t; }
    was = lit;
    const now = at(lit);
    if (now !== (lit ? 1 : 0) && !asked) asked = requestAnimationFrame(() => { asked = 0; again(); });
    return now;
  };
}

// ===== Small DOM helpers
type Kid = Node | string | null | undefined | false;
/** An element with a class and children. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string | null, ...kids: Kid[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag); if (cls) e.className = cls;
  for (const k of kids) if (k != null && k !== false) e.append(k);
  return e;
}
const span = (cls: string, text: string) => { const s = h('span', cls); s.textContent = text; return s; };
let ids = 0;
const uid = (what: string) => 'kit-' + what + '-' + (++ids);
let gestures = 0;
/** A new gesture id (one per drag, one per key press): the default when a control is given none. */
export const kitGesture = (): number => ++gestures;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const decimals = (step: number) => { const s = String(step); return s.includes('.') ? s.length - s.indexOf('.') - 1 : 0; };
const snap = (v: number, min: number, step: number) => step > 0 ? +(min + Math.round((v - min) / step) * step).toFixed(decimals(step)) : v;
const defaultParse = (text: string) => { const n = Number(String(text).trim().replace('−', '-').replace(/[^\d.+-]+$/, '')); return Number.isFinite(n) ? n : NaN; };
/** A keydown the kit took: no default, and not the instrument's (the keys play notes elsewhere). */
const took = (e: Event) => { e.preventDefault(); e.stopPropagation(); };
/** Follow a drag on the window while it is held (and capture the pointer too), so it ends wherever it is released. */
function holdPointer(el: Element, e: PointerEvent, move: (e: PointerEvent) => void, end: (e: PointerEvent | null) => void, revert?: () => void): () => void {
  const view = el.ownerDocument.defaultView || window, id = e.pointerId;
  let x = e.clientX, y = e.clientY, finished = false;
  const blur = () => finish(null);
  const key = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || !revert || !el.isConnected || el.ownerDocument.activeElement !== el) return;
    took(event); finish(null); revert();
  };
  const onMove = (ev: PointerEvent) => {
    if (ev.pointerId !== id) return;
    if (!el.isConnected || (!(ev.buttons & 1) && ev.pointerType === 'mouse')) { finish(ev); return; }
    // A stationary pointer can emit a move after reflow. Don't snap a stored
    // value to the dial's step until the user actually moves.
    if (ev.clientX === x && ev.clientY === y) return;
    x = ev.clientX; y = ev.clientY; move(ev);
  };
  const finish = (ev: PointerEvent | null) => {
    if (finished || (ev && ev.pointerId !== id)) return;
    finished = true;
    view.removeEventListener('blur', blur);
    if (revert) view.removeEventListener('keydown', key, true);
    view.removeEventListener('pointermove', onMove, true); view.removeEventListener('pointerup', finish, true); view.removeEventListener('pointercancel', finish, true);
    el.removeEventListener('lostpointercapture', lost);
    try { if (el.hasPointerCapture(id)) el.releasePointerCapture(id); } catch (_) { /* gone */ }
    // On a fast flick the last distance can arrive only on pointerup.
    // Never interpret cancellation, blur or capture loss as another move.
    if (ev?.type === 'pointerup' && el.isConnected && (ev.clientX !== x || ev.clientY !== y)) move(ev);
    end(ev);
  };
  const lost = (ev: Event) => { if ((ev as PointerEvent).buttons === 0) finish(ev as PointerEvent); };
  try { el.setPointerCapture(id); } catch (_) { /* the window listeners still follow it */ }
  view.addEventListener('pointermove', onMove, true); view.addEventListener('pointerup', finish, true); view.addEventListener('pointercancel', finish, true);
  el.addEventListener('lostpointercapture', lost);
  view.addEventListener('blur', blur);
  if (revert) view.addEventListener('keydown', key, true);
  return () => finish(null);
}

// ===== Screens: what the machine says is dot matrix on a #141414 screen, printed by
// the Display's painter in the deal's inks by the Display's rules: labels in the micro face as a tint of the labels ink
// (NoteDeal.labelTint: the least that reads 3:1), values at full ink in the small face, one large value in the big
// figures, parts parted by a faint dot column (DIVIDER), the unlit grid at UNLIT. The pitch is the rail Display's small
// face's at 1x (2 px), never less; text never wraps: what does not fit ends in the face's ellipsis.
export const SCREEN_PITCH = 2;
/** The deal's ink for a role or a colour, as this element wears it (its kit root's deal). */
const inkAt = (el: Element, ink: Ink): string => roleInk(el, ink);
const labelsOf = (el: Element) => { const ink = inkAt(el, 'labels'); return {ink, alpha: NoteDeal.labelTint(ink)}; };
// The value inks in the Display's order: a part takes the next one its neighbours do not wear.
const VALUE_ROLES: Role[] = ['sound', 'time', 'tempo', 'visual', 'metronome'];
/** Inks for n parts, a part's own (fixed[i]) kept, the others dealt so that neighbours never share one. */
export function partInks(el: Element, n: number, fixed: (string | null | undefined)[] = []): string[] {
  const out: string[] = []; let k = 0;
  for (let i = 0; i < n; i++) {
    if (fixed[i]) { out.push(fixed[i]!); continue; }
    let ink = inkAt(el, VALUE_ROLES[k++ % VALUE_ROLES.length]);
    for (let t = 0; t < VALUE_ROLES.length && (ink === out[i - 1] || ink === fixed[i + 1]); t++) ink = inkAt(el, VALUE_ROLES[k++ % VALUE_ROLES.length]);
    out.push(ink);
  }
  return out;
}

/** A part of a panel's display at rest: a micro label over a small value. */
export interface DisplayPart { label: string; value: string; ink?: Ink }
/** What a touched control says: its name, its value (large where the big figures have it), a unit, a short hint. */
export interface TouchInfo { label: string; value?: string; unit?: string; hint?: Words; ink?: Ink }
export interface PanelDisplay {
  readonly el: HTMLDivElement;
  /** What it reads out when nothing is touched. */
  rest(parts: DisplayPart[]): void;
  /** A control touched (hovered, focused, turned): its name and value large, the hint beside it. */
  touch(part: TouchInfo): void;
  /** Back to the rest form. */
  release(): void;
  /** The hint the foot's status line carried: beside the rest parts, and beside a touched control without its own; in
      the longest of its forms that fits, or not at all. A result(…) takes the room from the rest parts. */
  hint(text: Words): void;
  /** The words it shows now (its status text for assistive tech). */
  readonly text: string;
  /** A graphic above the readout line, drawn whenever the screen has the height for it: on a resize,
      a deal or pixel-ratio change, and redraw(). null: none, and the display keeps its one-line form. */
  graphic(draw: GraphicDraw | null): void;
  /** The panel asks for its graphic again (something it draws changed). */
  redraw(): void;
  /** It has a graphic (the shell gives it room). */
  readonly hasGraphic: boolean;
}
/** What a graphic draws with: the zone above the readout line, in the screen's dots (cols × rows at its pitch) and on
    its lamp grid (one lamp per 2 × 2 dots, anchored to the zone's foot: lampCols × lampRows), in the deal's inks as
    this display wears them, by the Display's painter. */
export interface GraphicPainter {
  readonly cols: number; readonly rows: number; readonly lampCols: number; readonly lampRows: number;
  /** A role's ink (or a colour as given); white: the machine's neutral. */
  ink(role: Ink): string; readonly white: string;
  /** The labels' ink and its tint. */
  readonly labels: {ink: string; alpha: number};
  /** Dots of the zone, [col, row, …]. */
  dots(dots: number[], ink: string, alpha?: number): void;
  /** Lamps, [lampCol, lampRow, …]: one dot of twice the pitch over its 2 × 2 block of the matrix. */
  lamps(cells: number[], ink: string, alpha?: number): void;
  /** A text at dot (x, y) (its top; x its left, or its centre with centre), in the micro or small face, or the big
      figures (11 rows: figures; a character they lack prints in the small face on their foot). lamps: each dot a lamp
      (twice the pitch), x and y on the lamp grid: a reading meant to carry across a room. */
  text(text: string, x: number, y: number, o?: {face?: 'micro' | 'small' | 'big'; ink?: string; alpha?: number; centre?: boolean; lamps?: boolean}): void;
  textWidth(text: string, face?: 'micro' | 'small' | 'big'): number;
  /** The dot row of a lamp row's top. */
  lampRow(r: number): number;
}
/** A graphic: draws with the painter; what it returns (a short state, for tests and the curious) is kept as the
    display's data-graphic. */
export type GraphicDraw = (g: GraphicPainter) => string | void;
/** The foot display's sizes: its one-line form, the most a graphic may grow it to, the readout's distance from the foot
    once it grows (dots), the side margin (dots), the least graphic zone (dots), and the least height that holds that
    zone (px: the zone, the rule's gap, the readout line and its foot, at the screen's pitch); less than that, one line. */
/** What the short shell's display row gives back to its body (its padding 16 / 24 becomes 8 / 12: styles/kit.css). */
export const SHORT_SAVES = 20;
export const FOOT = {line: 52, cap: 256, pad: 5, margin: 6, zoneMin: 32, least: SCREEN_PITCH * (6 - 1 + 32 + 7 + 17 + 5)};
/** A display printed straight on an ink plate (the first-run guide's): one ink for everything, the element's CSS
    colour (the plate's type, --deal-plate-pair); labels a tint of it; the unlit grid and the dividers raised from the
    screen's UNLIT and DIVIDER so ink on ink still shows them. */
export const PRINTED = {label: NoteDeal.LABEL_MAX, unlit: .06, divider: .16};
/** The panel's display: one screen, the rail Display's family (#141414, radius 6, 52 high), at the panel's foot.
    role=status and aria-live=polite, carrying its words as text (the dots are invisible to assistive tech). printed:
    no screen of its own, the machine's words printed on the plate it stands on (PRINTED). */
export function display(o: {rest?: DisplayPart[]; hint?: Words; printed?: boolean} = {}): PanelDisplay {
  const el = h('div', 'kit-screen kit-display' + (o.printed ? ' printed' : '')); el.dataset.kit = 'display';
  el.setAttribute('role', 'status'); el.setAttribute('aria-live', 'polite');
  const c = document.createElement('canvas') as KitCanvas; c.className = 'kit-mx'; c.setAttribute('aria-hidden', 'true');
  const words = span('kit-sr', ''); el.append(c, words);
  let rest = o.rest || [], hint: Words = o.hint || '', touched: TouchInfo | null = null, drawGraphic: GraphicDraw | null = null;
  const lower = (t: string) => t.toLowerCase();
  // The words a touched control or the panel gives: the control's own, else the panel's (assistive tech hears the
  // longest form; the screen prints the longest that fits).
  const touchWords = (): Words => touched && formsOf(touched.hint).forms.length ? touched.hint! : hint;
  function say() {
    const t = touched ? [[lower(touched.label), touched.value, touched.value && touched.unit].filter(Boolean).join(' '), fullWords(touchWords())].filter(x => x && x.trim()).join('. ')
      : [...rest.map(p => lower(p.label) + ' ' + p.value), fullWords(hint)].filter(Boolean).join(', ');
    if (words.textContent !== t) words.textContent = t;
  }
  // Its size, read where layout is already clean (the ResizeObserver's turn), never in the paint itself.
  let W = 0, H = 0, asked = 0;
  const measure = () => { W = el.clientWidth; H = el.clientHeight; };
  // Whatever asks (a touch, a value, rest, hint, the graphic's data) asks for a print; one print per frame, a single
  // clear-and-draw (the canvas resized only when its size did change: a resize clears it).
  const repaint = () => { if (!asked) asked = requestAnimationFrame(() => { asked = 0; print(); }); };
  const now = () => { if (asked) { cancelAnimationFrame(asked); asked = 0; } print(); };
  function print() {
    if (!W || !H) measure(); if (!W || !H) return;
    const d = Math.max(1, Math.round(globalThis.devicePixelRatio || 1)), P = SCREEN_PITCH * d;
    const perf = (globalThis as {__kitPerf?: {display: number; resizes: number}}).__kitPerf; if (perf) perf.display++;
    if (c.width !== W * d || c.height !== H * d) { c.width = W * d; c.height = H * d; if (perf) perf.resizes++; }
    if (c.style.width !== W + 'px') c.style.width = W + 'px'; if (c.style.height !== H + 'px') c.style.height = H + 'px';
    const ctx = c.getContext('2d'); if (!ctx) return; ctx.clearRect(0, 0, c.width, c.height);
    const cols = Math.floor(W / SCREEN_PITCH), rows = Math.floor(H / SCREEN_PITCH), right = cols - 6;
    const ox = Math.round((W - cols * SCREEN_PITCH) / 2) * d, oy = Math.round((H - rows * SCREEN_PITCH) / 2) * d;
    // Printed on a plate: every ink the plate's type (its CSS colour), the matrix and dividers in it too.
    const type = o.printed ? getComputedStyle(el).color : '', field = o.printed ? type : NoteDeal.INK.white;
    const labels = o.printed ? {ink: type, alpha: PRINTED.label} : labelsOf(el), lit: number[] = [], layers: {dots: number[]; ink: string; alpha: number; quiet: boolean}[] = [], divs: number[] = [];
    const put = (dots: number[], ink: string, alpha: number) => { layers.push({dots, ink, alpha, quiet: false}); for (const v of dots) lit.push(v); };
    // A touched control's value is large where the big figures have every character, else the small face.
    const value = touched ? (touched.value || '') : '', big = !!touched && !!value && [...value].every(ch => FACE_B[ch] || ch === '−');
    // The readout line: centred in the one-line form; once the screen grows, on its foot (FOOT.pad rows up).
    const block = big ? 7 + 1 + 11 : 7 + 2 + 8, top = Math.max(0, Math.floor((rows - block) / 2), rows - FOOT.pad - block);
    let x = FOOT.margin;
    const divider = () => { divs.push(x + 4); x += 9; };
    // A hint: the small face in the labels ink, on the value's line, in the longest of its forms that fits the room
    // after a divider (9 dots) where something stands before it; none fits, no hint (never an ellipsis).
    let shown = '';
    const formFor = (w: Words, from: number, lead: boolean) => formsOf(w).forms.find(f => from + (lead ? 9 : 0) + textWidth(FACE_S, f) <= right) ?? '';
    const hintAt = (text: string) => {
      const t = textDots(FACE_S, text); if (!t.w) return;
      put(moved(t, x, top + (big ? 10 : 9)), labels.ink, 1); x += t.w; shown = text;
    };
    if (touched) {
      const ink = o.printed ? type : touched.ink ? inkAt(el, touched.ink) : partInks(el, 1)[0];
      const L = textDots(FACE_L, fitText(FACE_L, lower(touched.label), right - x)); put(moved(L, x, top), labels.ink, labels.alpha);
      const face = big ? FACE_B : FACE_S, vy = top + (big ? 8 : 9);
      const unitW = touched.unit ? textWidth(FACE_S, touched.unit) + 3 : 0;
      const V = textDots(face, fitText(face, value, Math.max(0, right - x - unitW))); put(moved(V, x, vy), ink, 1);
      let w = Math.max(L.w, V.w);
      if (touched.unit) { const U = textDots(FACE_S, touched.unit); put(moved(U, x + V.w + 3, vy + (big ? 4 : 0)), ink, 1); w = Math.max(w, V.w + unitW); }
      x += w;
      const form = formFor(touchWords(), x, true);
      if (form) { divider(); hintAt(form); }
    } else {
      const inks = o.printed ? rest.map(() => type) : partInks(el, rest.length, rest.map(p => p.ink ? inkAt(el, p.ink) : null));
      const partW = (p: DisplayPart) => Math.max(textWidth(FACE_L, lower(p.label)), textWidth(FACE_S, p.value));
      // A result takes the room: its longest form with as many rest parts as still fit before it; else a shorter form.
      let count = rest.length, form = '';
      const {result: isResult} = formsOf(hint);
      if (isResult) {
        const ends: number[] = [x]; for (let i = 0; i < rest.length; i++) ends.push(ends[i] + (i ? 9 : 0) + partW(rest[i]));
        found: for (const f of formsOf(hint).forms) for (let k = rest.length; k >= 0; k--) {
          if (ends[k] + (k ? 9 : 0) + textWidth(FACE_S, f) <= right) { count = k; form = f; break found; }
        }
        if (!form) count = rest.length;
      }
      for (let i = 0; i < count && x < right; i++) {
        if (i) divider();
        const p = rest[i], L = textDots(FACE_L, fitText(FACE_L, lower(p.label), right - x)), V = textDots(FACE_S, fitText(FACE_S, p.value, right - x));
        put(moved(L, x, top), labels.ink, labels.alpha); put(moved(V, x, top + 9), inks[i], 1);
        x += Math.max(L.w, V.w);
      }
      if (!isResult) form = formFor(hint, x, count > 0);
      if (form) { if (count) divider(); hintAt(form); }
    }
    // What the hint printed as (its chosen form; empty when it was dropped), for the tests.
    if (el.dataset.hintShown !== shown) el.dataset.hintShown = shown;
    const div: number[] = []; for (const dx of divs) for (let r = top; r < top + block; r++) div.push(dx, r);
    // The graphic zone: above the readout line, a faint dot rule between them, while it has FOOT.zoneMin rows.
    const m = FOOT.margin, zy = m - 1, zh = top - 7 - zy, zw = cols - 2 * m;
    const lampLayers: {dots: number[]; ink: string; alpha: number; quiet: boolean}[] = [], fine: typeof lampLayers = [];
    let state = '';
    if (drawGraphic && zh >= FOOT.zoneMin) {
      const lc = Math.floor(zw / 2), lr = Math.floor(zh / 2), ly = zh - 2 * lr;   // the lamp grid stands on the zone's foot
      const own = (ink: string) => o.printed ? ink : NoteDeal.current.on.screen.ink(ink);
      const g: GraphicPainter = {cols: zw, rows: zh, lampCols: lc, lampRows: lr, white: NoteDeal.INK.white, labels,
        ink: role => o.printed ? type : inkAt(el, role),
        dots(d, ink, alpha = 1) { const dd = moved({dots: d}, m, zy); fine.push({dots: dd, ink: own(ink), alpha, quiet: false}); for (const v of dd) lit.push(v); },
        lamps(cells, ink, alpha = 1) {
          lampLayers.push({dots: cells, ink: own(ink), alpha, quiet: false});
          for (let i = 0; i < cells.length; i += 2) { const cc = m + 2 * cells[i], rr = zy + ly + 2 * cells[i + 1]; lit.push(cc, rr, cc + 1, rr, cc, rr + 1, cc + 1, rr + 1); }
        },
        text(t, tx, ty, q = {}) {
          const face = q.face === 'big' ? FACE_B : q.face === 'small' ? FACE_S : FACE_L, d = textDots(face, t);
          if (q.lamps) { g.lamps(moved(d, q.centre ? Math.round(tx - d.w / 2) : tx, ty), q.ink || labels.ink, q.alpha ?? (q.ink ? 1 : labels.alpha)); return; }
          g.dots(moved(d, q.centre ? Math.round(tx - d.w / 2) : tx, ty), q.ink || labels.ink, q.alpha ?? (q.ink ? 1 : labels.alpha));
        },
        textWidth: (t, face) => textWidth(face === 'big' ? FACE_B : face === 'small' ? FACE_S : FACE_L, t),
        lampRow: r => ly + 2 * r};
      state = drawGraphic(g) || '';
      for (let xx = m; xx < cols - m; xx += 2) div.push(xx, top - 4);
      el.dataset.zone = zw + 'x' + zh;
    } else el.dataset.zone = 'none';
    if (state) el.dataset.graphic = state; else delete el.dataset.graphic;
    paintField(ctx, cols, rows, lit.concat(div), field, o.printed ? PRINTED.unlit : UNLIT, ox, oy, P);
    paint(ctx, [{dots: div, ink: field, alpha: o.printed ? PRINTED.divider : DIVIDER, quiet: false}, ...layers], ox, oy, P, 1);
    if (lampLayers.length) paint(ctx, lampLayers, ox + m * P, oy + (zy + zh - 2 * Math.floor(zh / 2)) * P, 2 * P, 1);
    if (fine.length) paint(ctx, fine, ox, oy, P, 1);
  }
  c.kitRepaint = now;
  if (typeof ResizeObserver === 'function') new ResizeObserver(() => { measure(); now(); }).observe(el);
  const show = () => { say(); repaint(); };
  say();
  return {el, get text() { return words.textContent || ''; },
    rest(parts) { rest = parts; if (!touched) show(); },
    touch(part) { touched = part; show(); },
    release() { if (!touched) return; touched = null; show(); },
    hint(text) { hint = text; show(); },
    get hasGraphic() { return !!drawGraphic; },
    graphic(draw) { const had = !!drawGraphic; drawGraphic = draw; repaint(); if (had !== !!draw) el.dispatchEvent(new Event('kit-graphic', {bubbles: true})); },
    redraw() { if (drawGraphic) repaint(); }};
}

/** A control reporting itself to its panel's display: it dispatches a bubbling `kit-touch` (detail: TouchInfo) when the
    pointer comes over it, when it takes focus, and as its value changes while either holds or a drag does; and
    `kit-release` when none does any longer. The shell listens; a panel wires nothing. */
export function reports(el: HTMLElement, info: () => TouchInfo) {
  let over = false, focused = false, held = false;
  const send = () => el.dispatchEvent(new CustomEvent<TouchInfo>('kit-touch', {bubbles: true, detail: info()}));
  const maybe = () => { if (!over && !focused && !held) el.dispatchEvent(new CustomEvent('kit-release', {bubbles: true})); };
  el.addEventListener('pointerenter', () => { over = true; send(); });
  el.addEventListener('pointerleave', () => { over = false; maybe(); });
  el.addEventListener('focusin', () => { if (!focused) { focused = true; send(); } });
  el.addEventListener('focusout', e => { if (el.contains(e.relatedTarget as Node)) return; focused = false; maybe(); });
  return {changed() { if (over || focused || held) send(); }, hold(on: boolean) { held = on; if (on) send(); else maybe(); }};
}

/** A matrix readout: text in the small face (white: the machine's neutral figures, or an ink), bare on the line of its
    label or (window) in a small window. Its words stay text for assistive tech. */
export function readout(text: string, o: {ink?: Ink; window?: boolean; label?: string} = {}): {el: HTMLSpanElement; set(text: string): void} {
  const el = h('span', 'kit-readout' + (o.window ? ' in-win' : '')); el.dataset.kit = 'readout';
  const words = span('kit-sr', ''), t = {dots: [] as number[], w: 0};
  let now = '';
  const grid = dotGrid(1, 8, SCREEN_PITCH, (ctx, p) => paint(ctx, [{dots: t.dots, ink: roleInk(el, o.ink), alpha: el.closest('[aria-disabled="true"], :disabled') ? .3 : 1, quiet: false}], 0, 0, p, 1));
  el.append(grid.canvas, words);
  const set = (next: string) => { now = next; const d = textDots(FACE_S, now); t.dots = d.dots; t.w = d.w; words.textContent = (o.label ? o.label + ' ' : '') + now; grid.resize(Math.max(1, d.w), 8); grid.repaint(); };
  set(text);
  return {el, set};
}

/** A readout as a control's value view (a knob's or a picker's screen form). */
function readoutView(o: {window?: boolean; ink?: Ink} = {}): ValueView {
  const r = readout('', o);
  return {el: r.el, set: r.set, repaint() { repaintAll(r.el); }};
}
/** A Menu row in its screen form: the small face; the pointed (focused) row an inverse plate of the on ink, printed in
    its pair; a lit dot before the checked item; the shortcut at the right in the labels tint; danger in vermilion. */
function screenRow(r: HTMLElement, item: {label: string; shortcut?: string; checked?: boolean; mark?: boolean; danger?: boolean; disabled?: boolean}, cols: () => {w: number}) {
  const L = textDots(FACE_S, item.label), S = item.shortcut ? textDots(FACE_S, item.shortcut) : null;
  const grid = dotGrid(cols().w, 8, SCREEN_PITCH, (ctx, p) => {
    const W = cols().w, pointed = r.matches(':focus'), on = inkAt(r, 'on'), pair = pairOf(on), labels = labelsOf(r), off = !!item.disabled;
    const ink = pointed ? pair : item.danger ? NoteDeal.INK.vermilion : NoteDeal.INK.white;
    const layers = [{dots: moved(L, 6, 0), ink, alpha: off ? .3 : 1, quiet: false}];
    if (item.checked) layers.push({dots: [1, 3, 2, 3, 1, 4, 2, 4], ink: pointed ? pair : on, alpha: 1, quiet: false});
    if (item.mark) layers.push({dots: [W - 6, 3, W - 5, 3, W - 6, 4, W - 5, 4], ink: pointed ? pair : on, alpha: 1, quiet: false});
    if (S) layers.push({dots: moved(S, W - 4 - S.w, 0), ink: pointed ? pair : labels.ink, alpha: pointed ? 1 : off ? .3 : labels.alpha, quiet: false});
    paint(ctx, layers, 0, 0, p, 1);
  });
  r.append(grid.canvas);
  for (const ev of ['focus', 'blur']) r.addEventListener(ev, () => grid.repaint());
}
/** A Menu's separator in its screen form: a row of faint dots. */
function screenRule(r: HTMLElement, cols: () => {w: number}) {
  const grid = dotGrid(cols().w, 1, SCREEN_PITCH, (ctx, p) => { const dots: number[] = []; for (let c = 0; c < cols().w; c += 2) dots.push(c, 0); paint(ctx, [{dots, ink: NoteDeal.INK.white, alpha: DIVIDER * 2, quiet: false}], 0, 0, p, 1); });
  r.append(grid.canvas);
  return grid;
}

// ===== Key
export interface KeyOptions { icon?: KitIconName; /** What the icon fills to while the key is lit (a star). */ filled?: KitIconName; compact?: boolean; primary?: boolean; danger?: boolean; title?: string; disabled?: boolean; run?(): void; hint?: Hint }
/** A key: an action. A label of '' with an icon makes an icon key, named by `title`. */
export function key(label: string, o: KeyOptions = {}): HTMLButtonElement {
  const b = h('button', 'kit-key'); b.type = 'button'; b.dataset.kit = label ? 'key' : 'icon-key';
  if (o.compact) b.classList.add('compact');
  if (o.primary) b.classList.add('primary');
  if (o.danger) b.classList.add('danger');
  if (o.icon) {
    if (!label) { b.classList.add('icon'); b.setAttribute('aria-label', o.title || o.icon); }
    b.append(iconView(b, o.icon, 2, b, o.filled).canvas);
  }
  if (o.title) b.title = o.title;
  if (label) b.append(span('kit-label', label));
  if (o.disabled) b.disabled = true;
  if (o.run) b.addEventListener('click', () => o.run!());
  // The label as it reads now (a key may be renamed: Builder's Set up… / Edit…).
  reports(b, () => ({label: (label && b.querySelector('.kit-label')?.textContent) || label || o.title || o.icon || '', hint: hintOf(o.hint)}));
  return b;
}
/** An icon key: close, pop out, plus, minus, chevron, more, search. */
export const iconKey = (icon: KitIconName, title: string, o: Omit<KeyOptions, 'icon' | 'title'> = {}): HTMLButtonElement => key('', {...o, icon, title});

// ===== Latch
export interface LatchOptions { on(): boolean; set(v: boolean): void; compact?: boolean; ink?: Ink; disabled?(): boolean; hint?: Hint }
/** On/off: a key with a lamp, lit when on (aria-pressed). The label is the noun ("Click"), never the state. */
export function latch(label: string, o: LatchOptions): {el: HTMLButtonElement; sync(): void} {
  const b = h('button', 'kit-key latch' + (o.compact ? ' compact' : ''), h('i', 'lamp'), span('kit-label', label));
  b.type = 'button'; b.dataset.kit = 'latch';
  if (o.ink) inked(b, o.ink);
  const me = reports(b, () => ({label, value: o.on() ? 'on' : 'off', ink: o.ink, hint: hintOf(o.hint)}));
  const sync = () => { const on = !!o.on(); b.classList.toggle('lit', on); b.setAttribute('aria-pressed', String(on)); b.disabled = !!o.disabled?.(); me.changed(); };
  b.addEventListener('click', () => { if (b.disabled) return; o.set(!o.on()); sync(); });
  sync();
  return {el: b, sync};
}

// ===== Choose one: the shared roving radio group (selector and octave)
export interface Option<T> {
  value: T; label: string; ink?: Ink; disabled?: boolean; name?: string;
  /** Shorter forms of its label, longest first ("Major pent.", "Maj pent"): a selector shows, for all its options
      together, the longest forms whose words fit one line with SELECTOR_AIR of side room in every key. */
  forms?: readonly string[];
  /** The letter ink lit on `ink` (a curated pair, as a pattern's); by default the kit's pairOf(ink). */
  pair?: string;
  /** Its label prints in its ink while not chosen (default true; false: printed as any key's, lit in the ink). */
  print?: boolean;
}
/** Give a key (or a plate) an option's ink and its pair. */
function inkOption(el: HTMLElement, op: {ink?: Ink; pair?: string}): void {
  if (op.ink) inked(el, op.ink, op.pair); else uninked(el);
}
/** One tab stop on the chosen radio (else the first enabled); arrows and Home/End move and choose, skipping disabled
    ones (note-ui.ts rove and choice, as a radiogroup: a radio chosen by arrows is chosen). */
export function roving<T>(group: HTMLElement, radios: () => {b: HTMLButtonElement; o: Option<T>}[], pick: (v: T) => void, order?: (key: string, at: number, n: number) => number | null) {
  group.addEventListener('keydown', e => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const all = radios(), live = all.filter(r => !r.b.disabled), at = live.findIndex(r => r.b === e.target);
    if (at < 0 || !live.length) return;
    let to: number | null = null;
    const own = order?.(e.key, at, live.length);
    if (own != null) to = own;
    else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') to = (at + 1) % live.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') to = (at - 1 + live.length) % live.length;
    else if (e.key === 'Home') to = 0;
    else if (e.key === 'End') to = live.length - 1;
    else if (e.key === ' ' || e.key === 'Enter') { took(e); pick(live[at].o.value); return; }
    if (to == null) return;
    took(e); live[to].b.focus(); pick(live[to].o.value);
  });
}
/** The radios' tab stops and checked states. */
export function checkRadios<T>(radios: {b: HTMLButtonElement; o: Option<T>}[], value: T, off: boolean) {
  const at = radios.findIndex(r => r.o.value === value);
  const stop = at >= 0 && !radios[at].b.disabled ? at : radios.findIndex(r => !r.b.disabled);
  radios.forEach((r, i) => {
    r.b.classList.toggle('chosen', i === at); r.b.setAttribute('aria-checked', String(i === at));
    r.b.tabIndex = !off && i === stop ? 0 : -1;
  });
  return at;
}
/** The plate under the chosen key: placed now, without gliding the first time (and on a resize). */
function placePlate(plate: HTMLElement, b: HTMLElement | null, glide: boolean) {
  if (!b || !b.offsetWidth) { plate.hidden = true; return; }
  // A page change may synchronously sync twice. Never cancel a glide to the same destination.
  const left = b.offsetLeft + 'px', top = b.offsetTop + 'px', width = b.offsetWidth + 'px', height = b.offsetHeight + 'px';
  const radius = getComputedStyle(b).borderRadius, style = plate.style;
  if (!plate.hidden && style.left === left && style.top === top && style.width === width &&
      style.height === height && style.borderRadius === radius) return;
  if (!glide || plate.hidden) style.transition = 'none';
  plate.hidden = false;
  Object.assign(style, {left, top, width, height, borderRadius: radius});
  if (plate.style.transition) { void plate.offsetWidth; plate.style.transition = ''; }
}

// ===== Selector
export interface SelectorOptions<T> {
  label: string;
  options: Option<T>[];
  value(): T;
  choose(v: T): void;
  compact?: boolean;
  /** The group fills its row, keys sharing it equally (else each key is as wide as its own label). */
  fill?: boolean;
  /** Keys of one width (the widest label's), the group at its own width: page selectors, Free | In key. */
  even?: boolean;
  /** Two keys a row at every width, all of one size, so groups of any length and any words look alike. */
  pairs?: boolean;
  disabled?(): boolean;
  hint?: Hint;
}
const gcd = (a: number, b: number): number => b ? gcd(b, a % b) : a;
/** The least room a selector key keeps at each side of its words (a selector's words in forms). */
export const SELECTOR_AIR = 8;
/** An option's words at a level of shortening (0: its label; past its last form, its last). */
const formAt = <T,>(op: Option<T>, level: number): string => level <= 0 || !op.forms?.length ? op.label : op.forms[Math.min(level, op.forms.length) - 1];
/** Choose one: keys in a group (a radiogroup), the lit plate gliding to the chosen key. A key with its own ink shows
    its label in it, and lights in it. */
export function selector<T>(o: SelectorOptions<T>): {el: HTMLDivElement; sync(): void; setOptions(options: Option<T>[]): void} {
  const g = h('div', 'kit-sel' + (o.fill ? ' fill' : '') + (o.even ? ' even' : '') + (o.pairs ? ' pairs' : '')); g.setAttribute('role', 'radiogroup'); g.setAttribute('aria-label', o.label); g.dataset.kit = 'selector';
  const plate = h('i', 'plate'); plate.hidden = true;
  let radios: {b: HTMLButtonElement; o: Option<T>}[] = [], at = -1, level = 0;
  function build(options: Option<T>[]) {
    for (const r of radios) r.b.remove();
    radios = options.map(op => {
      const b = h('button', 'kit-key' + (o.compact ? ' compact' : ''), span('kit-label', op.label)); b.type = 'button'; b.setAttribute('role', 'radio');
      const r = {b, o: op};
      dress(r, op);
      b.addEventListener('click', () => { if (!b.disabled && !g.classList.contains('off')) pick(r.o.value); });
      b.addEventListener('pointerdown', () => { if (b.classList.contains('chosen')) plate.classList.add('pressed'); });
      return r;
    });
    g.prepend(...radios.map(r => r.b)); g.append(plate);
  }
  /** A key shows its option: label, name, disabled, ink and pair. */
  function dress(r: {b: HTMLButtonElement; o: Option<T>}, op: Option<T>) {
    r.o = op;
    const label = r.b.querySelector('.kit-label')!, words = formAt(op, level); if (label.textContent !== words) label.textContent = words;
    // Shortened, the key keeps its whole name for assistive tech.
    if (op.name || words !== op.label) r.b.setAttribute('aria-label', op.name || op.label); else r.b.removeAttribute('aria-label');
    r.b.disabled = !!op.disabled;
    inkOption(r.b, op); r.b.classList.toggle('inked', !!op.ink && op.print !== false);
  }
  const pick = (v: T) => { if (g.classList.contains('off')) return; o.choose(v); sync(true); };
  addEventListener('pointerup', () => plate.classList.remove('pressed'));
  const me = reports(g, () => { const now = radios.find(r => r.o.value === o.value())?.o; return {label: o.label, value: now ? now.label : '', ink: now?.ink, hint: hintOf(o.hint)}; });
  function sync(glide = false) {
    const off = !!o.disabled?.();
    g.classList.toggle('off', off); g.setAttribute('aria-disabled', String(off));
    for (const r of radios) if (off) r.b.setAttribute('aria-disabled', 'true'); else r.b.removeAttribute('aria-disabled');
    const was = at; at = checkRadios(radios, o.value(), off);
    inkOption(plate, at >= 0 ? radios[at].o : {});
    placePlate(plate, at >= 0 ? radios[at].b : null, glide && was !== at);
    if (was !== at) me.changed();
  }
  /** The longest forms, all options at one level, whose words fit their keys on one line with SELECTOR_AIR at each side
      (measured: the keys as laid out, the words on one line). None fits: the shortest. */
  const roomy = () => radios.every(({b}) => { const w = (b.querySelector('.kit-label') as HTMLElement).offsetWidth; return !b.offsetWidth || w + 2 * SELECTOR_AIR <= b.clientWidth; });
  /** True when they fit. */
  function shorten(): boolean {
    const most = Math.max(0, ...radios.map(r => r.o.forms?.length || 0));
    if (!most && !level) return roomy();
    for (level = 0; level <= most; level++) {
      for (const r of radios) dress(r, r.o);
      if (roomy()) break;
    }
    const fits = level <= most;
    level = Math.min(level, most);
    for (const r of radios) dress(r, r.o);
    g.dataset.forms = String(level);
    return fits;
  }
  /** Two rows, the first holding the larger half, each row's keys equal and filling it. */
  function wrapRows() {
    const n = radios.length, a = Math.ceil(n / 2), bn = n - a, cols = a * bn / gcd(a, bn);
    g.classList.add('wrap'); g.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr))`;
    radios.forEach(({b}, i) => {
      const first = i < a, k = first ? i : i - a, per = first ? a : bn, wide = cols / per;
      b.style.gridRow = first ? '1' : '2'; b.style.gridColumn = `${k * wide + 1} / span ${wide}`;
      const tl = first && k === 0, tr = first && k === per - 1, bl = !first && k === 0, br = !first && k === per - 1;
      b.style.borderRadius = [tl, tr, br, bl].map(c => c ? '6px' : '2px').join(' ');
    });
  }
  function fit() {
    if (o.fill) {
      // A row that even the shortest forms do not fit with their air takes two rows (and the longest forms that fit there).
      g.classList.remove('wrap'); g.style.gridTemplateColumns = '';
      for (const {b} of radios) { b.style.gridColumn = ''; b.style.gridRow = ''; b.style.borderRadius = ''; }
      if (!shorten() && radios.length > 2) { wrapRows(); shorten(); }
      placePlate(plate, at >= 0 ? radios[at].b : null, false);
      return;
    }
    shorten();
    placePlate(plate, at >= 0 ? radios[at].b : null, false);
  }
  // Up and down stay in their column; where it has one key only, they move as left and right do.
  roving(g, () => radios, pick, o.pairs ? (key, at, n) => {
    if (key !== 'ArrowDown' && key !== 'ArrowUp') return null;
    const column = Array.from({length: n}, (_, i) => i).filter(i => i % 2 === at % 2);
    const to = column[(column.indexOf(at) + (key === 'ArrowDown' ? 1 : -1) + column.length) % column.length];
    return to === at ? null : to;
  } : undefined);
  build(o.options); sync();
  if (typeof ResizeObserver === 'function') {
    // Wrapping changes the height of both the selector and its parent. Apply
    // it once per frame, outside the resize notification that requested it.
    let frame = 0;
    const scheduleFit = () => {
      if (!frame) frame = requestAnimationFrame(() => { frame = 0; if (g.isConnected) fit(); });
    };
    const ro = new ResizeObserver(scheduleFit);
    ro.observe(g);
    requestAnimationFrame(() => { if (g.parentElement) ro.observe(g.parentElement); fit(); });
  }
  return {el: g, sync: () => sync(true), setOptions(options) {
    // The same values: each key takes its option in place (focus and the plate stay); else the keys are built again.
    if (options.length === radios.length && options.every((op, i) => op.value === radios[i].o.value)) { options.forEach((op, i) => dress(radios[i], op)); sync(true); return; }
    build(options); sync(); fit();
  }};
}

// ===== Octave
const NOTES: [string, string, 'natural' | 'sharp', number, string?][] = [['C', 'C', 'natural', 1, 'c'], ['C♯', 'C sharp', 'sharp', 2, 'cs'], ['D', 'D', 'natural', 3],
  ['D♯', 'D sharp', 'sharp', 4], ['E', 'E', 'natural', 5], ['F', 'F', 'natural', 7], ['F♯', 'F sharp', 'sharp', 8], ['G', 'G', 'natural', 9],
  ['G♯', 'G sharp', 'sharp', 10], ['A', 'A', 'natural', 11], ['A♯', 'A sharp', 'sharp', 12, 'as'], ['B', 'B', 'natural', 13, 'b']];
export interface OctaveOptions { value(): number; choose(n: number): void; size?: 'large'; disabled?(): boolean; label?: string; hint?: Hint }
/** Choose a root note, 0 (C) to 11 (B): seven naturals, five sharps above and between, the same lit plate. Arrows
    move a semitone, Home is C, End is B. */
export function octave(o: OctaveOptions): {el: HTMLDivElement; sync(): void} {
  const g = h('div', 'kit-oct' + (o.size === 'large' ? ' large' : '')); g.setAttribute('role', 'radiogroup'); g.setAttribute('aria-label', o.label || 'Root note'); g.dataset.kit = 'octave';
  const plate = h('i', 'plate'); plate.hidden = true;
  const radios = NOTES.map(([n, spoken, kind, col, extra], pc) => {
    const b = h('button', `kit-key ${kind}` + (extra ? ' ' + extra : ''), span('kit-label', n)); b.type = 'button'; b.setAttribute('role', 'radio');
    b.setAttribute('aria-label', spoken); b.style.gridColumn = `${col} / span 2`;
    b.addEventListener('click', () => pick(pc));
    g.append(b); return {b, o: {value: pc, label: n}};
  });
  g.append(plate);
  let at = -1;
  const pick = (n: number) => { if (o.disabled?.()) return; o.choose(n); sync(true); };
  const me = reports(g, () => ({label: o.label || 'Root note', value: NOTES[o.value()]?.[0] || '', hint: hintOf(o.hint)}));
  function sync(glide = false) {
    const off = !!o.disabled?.(); g.classList.toggle('off', off); g.setAttribute('aria-disabled', String(off));
    const was = at; at = checkRadios(radios, o.value(), off);
    placePlate(plate, radios[at]?.b || null, glide && was !== at);
    if (was !== at) me.changed();
  }
  roving(g, () => radios, pick);
  sync();
  if (typeof ResizeObserver === 'function') new ResizeObserver(() => placePlate(plate, radios[at]?.b || null, false)).observe(g);
  return {el: g, sync: () => sync(true)};
}

// ===== Window
export interface WindowOptions {
  label: string;
  value(): number;
  /** The figures for a value (default: the value at its step's decimals). */
  text?(v: number): string;
  unit?: string;
  /** The widest text it must hold ('000' for a tempo): its figures sit right-aligned in that room. */
  reserve: string;
  min: number; max: number; step: number;
  /** The page's one hero reading: the big figures, the keys stacked at its right. */
  hero?: boolean;
  compact?: boolean;
  /** A readout: shows, takes no hand (no keys, no drag, not a spinbutton). */
  readout?: boolean;
  /** Attach minus and plus keys. */
  steps?: boolean;
  /** The figures' ink (a Role follows the deal): the Display's white by default. */
  ink?: Ink;
  input?(v: number, gesture: number): void;
  /** Typed text to a value, NaN when it is not one. */
  parse?(text: string): number;
  disabled?(): boolean;
  gesture?(): number;
  hint?: Hint;
}
/** A number you set: a window of matrix figures, the unit in 12 muted (a spinbutton). Drag right or up (⇧ fine),
    arrows a step (⇧ ten), PageUp/PageDown ten steps, Home/End the ends; Enter or a double-click types a value (printed
    in the on ink as it is typed; Enter sets it, Esc puts it back). Minus and plus keys step it. */
export function windowed(o: WindowOptions): {el: HTMLElement; sync(): void} {
  const text = o.text || ((v: number) => v.toFixed(decimals(o.step)));
  const w = h('div', 'kit-win' + (o.hero ? ' hero' : o.compact ? ' compact' : '') + (o.readout ? ' readout' : ' settable'));
  w.dataset.kit = o.readout ? 'readout' : 'window';
  const off = () => !!o.disabled?.();
  let typing: HTMLInputElement | null = null;
  const view = matrixView({face: o.hero ? FACE_B : FACE_S, pitch: o.hero ? 4 : 2, reserve: o.reserve,
    ink: () => typing ? inkOf(w) : roleInk(w, o.ink), dim: off});
  w.append(view.el);
  if (o.unit) w.append(span('unit', o.unit));
  const sr = span('kit-sr', ''); if (o.readout) w.append(sr);
  const gesture = o.gesture || kitGesture;
  const me = reports(w, () => ({label: o.label, value: text(o.value()), unit: o.unit, ink: o.ink, hint: hintOf(o.hint)}));
  function sync() {
    const v = o.value(), t = text(v);
    me.changed();
    if (!typing) view.set(t);
    const spoken = t.replace('−', '-') + (o.unit ? ' ' + o.unit : '');
    if (o.readout) { sr.textContent = o.label + ' ' + spoken; return; }
    w.setAttribute('aria-valuenow', String(v)); w.setAttribute('aria-valuetext', spoken);
    w.setAttribute('aria-disabled', String(off())); w.tabIndex = off() ? -1 : 0;
    w.classList.toggle('off', off());
    for (const k of stepKeys) k.disabled = off();
  }
  const set = (v: number, g: number) => { if (off()) return; const next = clamp(snap(v, o.min, o.step), o.min, o.max); if (next !== o.value()) o.input?.(next, g); sync(); };
  const stepKeys: HTMLButtonElement[] = [];
  if (!o.readout) {
    w.setAttribute('role', 'spinbutton'); w.setAttribute('aria-label', o.label);
    w.setAttribute('aria-valuemin', String(o.min)); w.setAttribute('aria-valuemax', String(o.max));
    // Typing: a transparent field over the window; what it holds prints in the window's dots.
    const type = () => {
      if (typing || off()) return;
      const field = typing = h('input', 'kit-entry'); field.type = 'text'; field.inputMode = 'decimal'; field.setAttribute('aria-label', o.label + ' value');
      field.value = text(o.value()); w.classList.add('editing'); w.append(field); field.focus(); field.select();
      view.set(field.value);
      const close = (commit: boolean) => {
        if (typing !== field) return;
        const v = commit ? (o.parse || defaultParse)(field.value) : NaN;
        typing = null; field.remove(); w.classList.remove('editing');
        if (Number.isFinite(v)) set(v, gesture()); else sync();
        view.repaint();
      };
      field.addEventListener('input', () => view.set(field.value));
      field.addEventListener('keydown', e => {
        e.stopPropagation();
        if (e.key === 'Enter') { e.preventDefault(); close(true); w.focus(); }
        else if (e.key === 'Escape') { e.preventDefault(); close(false); w.focus(); }
      });
      field.addEventListener('blur', () => close(true));
    };
    w.addEventListener('keydown', e => {
      if (e.target !== w || e.metaKey || e.ctrlKey || e.altKey || off()) return;
      const k = e.key, s = o.step * (e.shiftKey ? 10 : 1), v = o.value();
      const next = k === 'ArrowUp' || k === 'ArrowRight' ? v + s : k === 'ArrowDown' || k === 'ArrowLeft' ? v - s
        : k === 'PageUp' ? v + o.step * 10 : k === 'PageDown' ? v - o.step * 10 : k === 'Home' ? o.min : k === 'End' ? o.max : null;
      if (next != null) { took(e); set(next, gesture()); return; }
      if (k === 'Enter') { took(e); type(); }
    });
    w.addEventListener('dblclick', type);
    // A drag: right or up raises it, a step every 4 px (16 with ⇧), one gesture.
    w.addEventListener('pointerdown', e => {
      if (e.button !== 0 || off() || typing || w.classList.contains('dragging')) return;
      e.preventDefault(); w.focus({preventScroll: true});
      const start = o.value(), g = gesture();
      let at = e.clientX - e.clientY, steps = 0;
      w.classList.add('dragging'); me.hold(true);
      holdPointer(w, e, ev => {
        const next = ev.clientX - ev.clientY;
        // Keep the fractional step even when precision changes, but discard
        // overtravel at either limit so reversing direction works immediately.
        steps = clamp(steps + (next - at) / (ev.shiftKey ? 16 : 4), (o.min - start) / o.step, (o.max - start) / o.step);
        at = next;
        set(start + Math.trunc(steps) * o.step, g);
      }, () => { w.classList.remove('dragging'); me.hold(false); }, () => set(start, g));
    });
    if (o.steps) {
      const small = !!o.compact && !o.hero;
      const minus = iconKey('minus', 'Less', {compact: small}), plus = iconKey('plus', 'More', {compact: small});
      minus.setAttribute('aria-label', 'Lower ' + o.label.toLowerCase()); plus.setAttribute('aria-label', 'Raise ' + o.label.toLowerCase());
      // One tab stop: the window takes the keys; the step keys are for the pointer.
      for (const [b, d] of [[minus, -1], [plus, 1]] as const) { b.tabIndex = -1; b.dataset.kit = 'step'; b.addEventListener('click', () => set(o.value() + d * o.step, gesture())); stepKeys.push(b); }
      sync();
      if (o.hero) return {el: h('div', 'kit-win-group hero', w, h('div', 'steps', plus, minus)), sync};
      minus.classList.add('lead');
      return {el: h('div', 'kit-win-group', minus, w, plus), sync};
    }
  }
  sync();
  return {el: w, sync};
}

// ===== Picker
export interface PickerOptions<T> {
  label: string; options: Option<T>[]; value(): T; choose(v: T): void; compact?: boolean; width?: number; disabled?(): boolean; layers?: Layers; hint?: Hint;
  /** Its Menu's items when they are more than its options (groups, actions after a rule); the options still name the
      current value. */
  items?(): MenuItem[];
  /** A lamp in its window, lit when this says so (the value changed since it was kept). */
  lamp?(): boolean;
  /** Pressed (or opened from the keys), this runs instead of its Menu: a picker whose choices live elsewhere (the
      website's effects racks: their chains are the desktop app's, src/ui/get-app.ts). */
  open?(): void;
  /** The screen form (the default): the value in matrix in a window, the chevron an icon key attached at its right.
      false: the printed form, a key showing the value. */
  screen?: boolean;
}
/** Choose from a list: the current value in matrix in a window with the chevron key attached (or, screen: false, a key
    showing the value); it opens the Menu (the choices as checked items). One button either way. */
export function picker<T>(o: PickerOptions<T>): {el: HTMLButtonElement; sync(): void; setOptions(options: Option<T>[]): void} {
  let options = o.options;
  const screen = o.screen !== false;
  const b = h('button', (screen ? 'kit-picker' : 'kit-key picker') + (o.compact ? ' compact' : '')); b.type = 'button'; b.dataset.kit = 'picker';
  b.setAttribute('aria-haspopup', 'menu'); b.setAttribute('aria-expanded', 'false');
  // The screen form's room for its value, in dots: the window's padding (12 each side) and the chevron key (28 compact,
  // 36) with its 2 px gap. Without a width it is as wide as its longest option.
  const chevW = o.compact ? 28 : 36, frame = 24 + 2 + chevW + (o.lamp ? 14 : 0);
  const size = () => { if (!screen) { if (o.width) b.style.width = o.width + 'px'; return; }
    const w = o.width || frame + SCREEN_PITCH * Math.max(0, ...options.map(op => textWidth(FACE_S, op.label))) + 2;
    b.style.width = w + 'px'; room = Math.floor((w - frame) / SCREEN_PITCH); };
  let room = 999, lampEl: HTMLElement | null = null;
  let value: ValueView;
  if (screen) {
    value = readoutView();
    const chev = h('span', 'kit-key icon chev' + (o.compact ? ' compact' : ''));
    chev.append(iconView(chev, 'chevron', 2, b).canvas);
    const win = h('span', 'kit-win picker-win', value.el);
    if (o.lamp) { lampEl = h('i', 'lamp picker-lamp'); lampEl.setAttribute('aria-hidden', 'true'); win.append(lampEl); }
    b.append(win, chev);
  } else {
    value = textView('v');
    b.append(value.el, iconView(b, 'chevron').canvas);
  }
  const me = reports(b, () => ({label: o.label, value: options.find(op => op.value === o.value())?.label || '', hint: hintOf(o.hint)}));
  function sync() {
    const now = options.find(op => op.value === o.value());
    // Disabled first: the value's dots read it as they paint (painted before, a picker enabled here kept its dim dots
    // until something else repainted it).
    b.disabled = !!o.disabled?.();
    const lit = !!o.lamp?.();
    if (lampEl) lampEl.classList.toggle('on', lit);
    value.set(now ? fitText(FACE_S, now.label, screen ? room - (lampEl ? 7 : 0) : 999) : '');
    me.changed();
    b.setAttribute('aria-label', o.label + ': ' + (now ? now.name || now.label : 'none') + (lit ? ', changed' : ''));
  }
  const open = (keyboard: boolean) => {
    if (b.disabled) return;
    if (o.open) { o.open(); return; }
    openMenu(b, o.items ? o.items() : options.map(op => ({label: op.label, checked: op.value === o.value(), disabled: op.disabled, run: () => { o.choose(op.value); sync(); }})),
      {label: o.label, keyboard, layers: o.layers});
  };
  b.addEventListener('click', e => open(e.detail === 0));
  b.addEventListener('keydown', e => { if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { took(e); open(true); } });
  size(); sync();
  return {el: b, sync, setOptions(next) { options = next; size(); sync(); }};
}

/** A picker over a native select that keeps it (hidden, with its id, its options and its value: writers that set
    select.value or fill its options, and readers of its change event, work as before). A choice sets the select's value
    and fires its change event; a value or options written from elsewhere show at once. */
export function pickerForSelect(select: HTMLSelectElement, o: Omit<PickerOptions<string>, 'options' | 'value' | 'choose'>): {el: HTMLButtonElement; sync(): void; setOptions(options: Option<string>[]): void} {
  const options = () => [...select.options].map(op => ({value: op.value, label: op.textContent || op.value}));
  const p = picker<string>({...o, options: options(), value: () => select.value, disabled: () => select.disabled || !!o.disabled?.(),
    choose: v => { if (select.value === v) return; select.value = v; select.dispatchEvent(new Event('change', {bubbles: true})); }});
  select.classList.add('kit-sr'); select.tabIndex = -1; select.setAttribute('aria-hidden', 'true');
  const proto = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!;
  Object.defineProperty(select, 'value', {configurable: true, get() { return proto.get!.call(this); }, set(v: string) { proto.set!.call(this, v); p.sync(); }});
  const disabled = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'disabled')!;
  Object.defineProperty(select, 'disabled', {configurable: true, get() { return disabled.get!.call(this); }, set(v: boolean) { disabled.set!.call(this, v); p.sync(); }});
  if (typeof MutationObserver === 'function') new MutationObserver(() => p.setOptions(options())).observe(select, {childList: true, subtree: true, characterData: true});
  select.addEventListener('change', () => p.sync());
  return p;
}

// ===== Knob
const SVGNS = 'http://www.w3.org/2000/svg';
const svgEl = (tag: string, attrs: Record<string, string | number>) => { const e = document.createElementNS(SVGNS, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v)); return e; };
export interface KnobOptions {
  label: string;
  min: number; max: number;
  /** Snapped to on a drag; a key moves a step (a hundredth of the range without one). */
  step?: number;
  /** The arc runs from 12 o'clock. */
  bipolar?: boolean;
  ink?: Ink;
  /** standing: label above, value below; compact: a 36 px dial, label and value at its right (dense columns). */
  setting?: 'standing' | 'compact';
  /** `follows`: automation has it. It shows where that is, with a dot by its name, and no hand moves it. */
  read(): {value: number; text: string; locked?: boolean; follows?: boolean};
  input(v: number, gesture: number): void;
  /** Ignore a drag or typed entry if the shared knob now controls a different target. */
  target?(): string | undefined;
  /** A double-click (and Delete): back to its default. */
  reset?(gesture: number): void;
  /** Typed text to a value, NaN when it is not one: with it, Enter (or a click on the value) types one. */
  parse?(text: string): number;
  disabled?(): boolean;
  gesture?(): number;
  hint?: Hint;
  /** Print the value as a matrix readout (the screen form; the compact setting's values stay printed by default). */
  screen?: boolean;
}
/** A continuous amount: one flat knob (track ring, ink arc, pointer) and its value, a slider. Drag right or up (the
    whole range in 160 px; 1600 with ⇧), from where it was; arrows a step (⇧ ten), PageUp/PageDown ten, Home/End the
    ends; a double-click resets it. While it turns its value shows in its ink. */
export function knob(o: KnobOptions): {el: HTMLDivElement; sync(): void; rename(label: string): void} {
  const compact = o.setting === 'compact';
  let label = o.label;
  const k = h('div', 'kit-knob' + (compact ? ' compact' : '')); k.dataset.kit = 'knob';
  if (o.ink) inked(k, o.ink);
  k.setAttribute('role', 'slider'); k.setAttribute('aria-label', label);
  k.setAttribute('aria-valuemin', String(o.min)); k.setAttribute('aria-valuemax', String(o.max));
  const S = 36, c = S / 2, R = S / 2 - 1.5, r = S / 3;
  const at = (u: number, rad: number) => { const a = (225 - 270 * u) * Math.PI / 180; return [c + rad * Math.cos(a), c - rad * Math.sin(a)]; };
  const arcPath = (u0: number, u1: number) => { const [x0, y0] = at(u0, R), [x1, y1] = at(u1, R); return `M${x0} ${y0} A${R} ${R} 0 ${(u1 - u0) * 270 > 180 ? 1 : 0} 1 ${x1} ${y1}`; };
  const dial = svgEl('svg', {class: 'dial', viewBox: `0 0 ${S} ${S}`, width: S, height: S, 'aria-hidden': 'true'});
  const arc = svgEl('path', {class: 'arc', fill: 'none', 'stroke-width': 3}), ptr = svgEl('line', {class: 'ptr', 'stroke-width': 2, 'stroke-linecap': 'round'});
  dial.append(svgEl('path', {class: 'ring', d: arcPath(0, 1), fill: 'none', 'stroke-width': 3}), arc, svgEl('circle', {class: 'face', cx: c, cy: c, r}), ptr);
  const name = span('lab', label), value: ValueView = o.screen ? readoutView() : textView('val');
  if (compact) k.append(dial, h('div', 'txt', name, value.el)); else k.append(name, dial, value.el);
  const off = () => !!o.disabled?.(), gesture = o.gesture || kitGesture, step = o.step || 0;
  const me = reports(k, () => ({label, value: o.read().text, ink: o.ink, hint: hintOf(o.hint)}));
  let now = o.min, follows = false;
  function sync() {
    const {value: v, text, locked, follows: led} = o.read(); now = v; follows = !!led;
    me.changed();
    const u = clamp((v - o.min) / (o.max - o.min || 1), 0, 1), from = o.bipolar ? .5 : 0;
    if (Math.abs(u - from) > .004) arc.setAttribute('d', arcPath(Math.min(from, u), Math.max(from, u))); else arc.removeAttribute('d');
    const [x0, y0] = at(u, 4), [x1, y1] = at(u, r - 2.5);
    Object.entries({x1: x0, y1: y0, x2: x1, y2: y1}).forEach(([a, n]) => ptr.setAttribute(a, String(n)));
    if (!entry) value.set(text);
    k.classList.toggle('locked', !!locked); k.classList.toggle('follows', follows);
    k.setAttribute('aria-valuenow', String(Math.round(v * 1000) / 1000));
    k.setAttribute('aria-valuetext', text + (locked ? ', locked' : follows ? ', automated' : ''));
    k.classList.toggle('off', off()); k.setAttribute('aria-disabled', String(off() || follows)); k.tabIndex = off() ? -1 : 0;
  }
  const set = (v: number, g: number) => { if (follows) return; v = clamp(step ? snap(v, o.min, step) : v, o.min, o.max); if (v !== now) { now = v; o.input(v, g); } sync(); };
  k.addEventListener('pointerdown', e => {
    if (e.button !== 0 || off() || k.classList.contains('turning') || (e.target as Element).closest('.kit-entry')) return;
    e.preventDefault(); k.focus({preventScroll: true});
    if (follows) return;
    const start = now, g = gesture(), target = o.target?.();
    let at = e.clientX - e.clientY, raw = start;
    k.classList.add('turning'); me.hold(true);
    // Only the *next* distance uses the new precision. Retain unsnapped travel
    // between events and rebase at the stops, including on bipolar knobs.
    const valid = () => !off() && !follows && target === o.target?.();
    const stop = holdPointer(k, e, ev => {
      if (!valid()) { stop(); return; }
      const next = ev.clientX - ev.clientY;
      raw = clamp(raw + (next - at) * (o.max - o.min) / (ev.shiftKey ? 1600 : 160), o.min, o.max);
      at = next;
      set(raw, g);
    }, () => { k.classList.remove('turning'); me.hold(false); }, () => {
      // A loaded patch may start off the grid. Restore its exact value.
      if (valid() && now !== start) { o.input(start, g); sync(); }
    });
  });
  k.addEventListener('dblclick', e => { if (off() || follows || (e.target as Element).closest('.kit-entry')) return; if (o.reset) { o.reset(gesture()); sync(); } });
  let entry: HTMLInputElement | null = null;
  const type = () => {
    if (!o.parse || entry || off() || follows) return;
    const field = entry = h('input', 'kit-entry'); field.type = 'text'; field.inputMode = 'decimal'; field.setAttribute('aria-label', label + ' value');
    const target = o.target?.();
    field.value = o.read().text; value.el.replaceWith(field); field.focus(); field.select();
    const close = (commit: boolean, back: boolean) => {
      if (entry !== field) return;
      const v = commit && target === o.target?.() ? o.parse!(field.value) : NaN;
      entry = null; field.replaceWith(value.el);
      if (Number.isFinite(v)) set(v, gesture()); else sync();
      if (back) k.focus();
    };
    field.addEventListener('keydown', e => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); close(true, true); } else if (e.key === 'Escape') { e.preventDefault(); close(false, true); } });
    field.addEventListener('blur', () => close(true, false));
  };
  if (o.parse) value.el.addEventListener('click', e => { e.stopPropagation(); type(); });
  value.el.addEventListener('pointerdown', e => { if (o.parse) e.stopPropagation(); });
  k.addEventListener('keydown', e => {
    if (e.target !== k || e.metaKey || e.ctrlKey || e.altKey || off()) return;
    const s = (step || (o.max - o.min) / 100) * (e.shiftKey ? 10 : 1), page = (step || (o.max - o.min) / 100) * 10, key = e.key;
    const next = key === 'ArrowUp' || key === 'ArrowRight' ? now + s : key === 'ArrowDown' || key === 'ArrowLeft' ? now - s
      : key === 'PageUp' ? now + page : key === 'PageDown' ? now - page : key === 'Home' ? o.min : key === 'End' ? o.max : null;
    if (next != null) { took(e); set(next, gesture()); }
    else if (key === 'Enter' && o.parse) { took(e); type(); }
    else if ((key === 'Delete' || key === 'Backspace') && o.reset) { took(e); if (!follows) o.reset(gesture()); sync(); }
  });
  sync();
  // A knob whose name follows something else (an instrument's own knobs): its label, its accessible name, what it reports.
  const rename = (next: string) => { if (next === label) return; label = next; name.textContent = next; k.setAttribute('aria-label', next); me.changed(); };
  return {el: k, sync, rename};
}
/** A knob over a native range that keeps it (hidden inside the knob, with its id and its value: writers that set
    input.value and readers that read it work as before). A turn sets the range's value and fires its input event (and
    change at the end); a value written to it from elsewhere shows at once. o.label defaults to the range's own label.
    o.held: where automation holds it now (null: nothing does), shown over the range's own value. */
export function knobForRange(input: HTMLInputElement, o: Partial<Omit<KnobOptions, 'read' | 'input' | 'min' | 'max'>> & {format?(v: number): string; held?(): {value: number; text: string} | null} = {}): {el: HTMLDivElement; sync(): void; rename(label: string): void} {
  const format = o.format || ((v: number) => String(v));
  const label = o.label || input.getAttribute('aria-label') || input.labels?.[0]?.textContent?.trim() || input.id;
  const fire = (type: string) => input.dispatchEvent(new Event(type, {bubbles: true}));
  let last = 0;
  const kn = knob({...o, label, min: Number(input.min || 0), max: Number(input.max || 100), step: o.step ?? (Number(input.step) || 0),
    disabled: () => input.disabled || !!o.disabled?.(),
    read: () => { const held = o.held?.(); return held ? {...held, follows: true} : {value: Number(input.value), text: format(Number(input.value))}; },
    input: (v, g) => { input.value = String(v); fire('input'); if (g !== last) { last = g; queueMicrotask(() => fire('change')); } }});
  input.hidden = true; input.tabIndex = -1; kn.el.append(input);
  // Follow writes to .value made elsewhere: the instance's own accessor over the prototype's.
  const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!;
  Object.defineProperty(input, 'value', {configurable: true, get() { return proto.get!.call(this); }, set(v: string) { proto.set!.call(this, v); kn.sync(); }});
  input.addEventListener('input', () => kn.sync()); input.addEventListener('change', () => kn.sync());
  return kn;
}

// ===== Fader. The mixer's numbers (mixer-ui.ts): −60 … +6 dB, −60 is off (−∞). Travel 0–1000: +6 at the top, 0 dB at
// three quarters, a square-law taper below to off at the foot; a detent snaps the travel near 0 dB onto it.
const TOP = 6, FLOOR = -60, UNITY = 750, DETENT = 12, CAP = 20;
const dbOf = (pos: number) => pos >= UNITY ? Math.min(1000, pos - UNITY) / (1000 - UNITY) * TOP : FLOOR * ((UNITY - Math.max(0, pos)) / UNITY) ** 2;
const posOf = (db: number) => !(db > FLOOR) ? 0 : db >= 0 ? UNITY + Math.min(TOP, db) / TOP * (1000 - UNITY) : UNITY - UNITY * Math.sqrt(db / FLOOR);
const fromPos = (raw: number) => { const p = clamp(raw, 0, 1000); return Math.abs(p - UNITY) <= DETENT ? 0 : dbOf(p); };
const roundDb = (db: number) => Math.round(clamp(db, FLOOR, TOP) * 10) / 10;
export const FADER = {TOP, FLOOR, UNITY, DETENT, dbOf, posOf};
/** A level wherever one is printed (the Mixer, a drum voice, the volume lane), without its unit: a sign, one decimal;
    off reads −∞. */
export const fmtDb = (db: number): string => !(db > FLOOR) ? '−∞' : (db > 0.04 ? '+' : db < -0.04 ? '−' : '') + Math.abs(db).toFixed(1);
/** A pan wherever one is printed: C, or L or R and a percentage. */
export const fmtPan = (v: number): string => Math.abs(v) < .005 ? 'C' : (v < 0 ? 'L ' : 'R ') + Math.round(Math.abs(v) * 100);
export interface FaderOptions {
  label: string;
  /** The level now (dB, FLOOR or below is off) and its figures (without the unit). */
  read(): {db: number; text: string};
  input(db: number, gesture: number): void;
  /** The meter: one or two channels' level and held peak, dB. */
  meter?(): {level: number[]; peak?: number[]};
  ink?: Ink;
  parse?(text: string): number;
  /** The lane's height; without one it fills its grid row. */
  height?: number;
  disabled?(): boolean;
  gesture?(): number;
  hint?: Hint;
}
/** A level: a flat track, a key-faced cap with an ink stripe, a meter beside it, the level in a window under it. One
    slider over the column: press the cap to drag it from where it was grabbed, the track to jump there first; then it
    follows the pointer (⇧ a tenth as fast); Esc during a drag puts it back; a double-click is 0 dB; the wheel moves
    it only once it is chosen (pressed, tabbed to or keyed, and still focused: a passing scroll scrolls the panel); Up/Down half a dB, PageUp/PageDown 3, Home +6, End off, 0 to 0 dB; Enter types one (with parse). */
export function fader(o: FaderOptions): {el: HTMLDivElement; sync(): void; tick(): void} {
  const f = h('div', 'kit-fader' + (o.height ? '' : ' fills')); f.dataset.kit = 'fader';
  if (o.ink) inked(f, o.ink);
  const lane = h('div', 'lane'), meter = h('div', 'meter'), track = h('div', 'track', lane, meter);
  // Paint only: what moves inside the meter never moves anything else (the shell does not measure for it).
  meter.dataset.live = '';
  if (o.height) lane.style.height = o.height + 'px';
  track.setAttribute('role', 'slider'); track.setAttribute('aria-label', o.label); track.setAttribute('aria-orientation', 'vertical');
  track.setAttribute('aria-valuemin', '0'); track.setAttribute('aria-valuemax', '1000');
  const ticks = [6, 0, -6, -12, -24, -48].flatMap(d => ['', ' r'].map(side => {
    const t = h('i', 'tick' + side + (d === 0 ? ' zero' : ''));
    t.dataset.db = String(d);
    lane.append(t);
    return [t, d] as const;
  }));
  const cap = h('i', 'cap'); lane.prepend(h('i', 'slot')); lane.append(cap);
  const bars = [0, 1].map(i => { const bar = h('i'), peak = h('b'); bar.style.left = peak.style.left = (i ? 6 : 1) + 'px'; meter.append(bar, peak); return {bar, peak}; });
  const level = matrixView({face: FACE_S, pitch: 2, reserve: '+00.0', ink: () => whiteAt(level.el), dim: () => !!o.disabled?.()});
  const win = h('div', 'kit-win compact readout', level.el, span('unit', 'dB'));
  f.append(track, win);
  const off = () => !!o.disabled?.(), gesture = o.gesture || kitGesture;
  const me = reports(f, () => ({label: o.label, value: o.read().text, unit: 'dB', ink: o.ink, hint: hintOf(o.hint)}));
  let db = 0;
  const travel = () => Math.max(1, lane.clientHeight - CAP);
  const y = (d: number) => Math.round(CAP / 2 + (1 - posOf(d) / 1000) * travel());
  function layout() {
    if (!lane.clientHeight) return;
    for (const [t, d] of ticks) t.style.top = y(d) + 'px';
    cap.style.top = y(db) + 'px';
    tick();
  }
  function tick() {
    const m = o.meter?.(); if (!lane.clientHeight) return;
    bars.forEach(({bar, peak}, i) => {
      const lv = m ? m.level[Math.min(i, m.level.length - 1)] : -Infinity, pk = m?.peak ? m.peak[Math.min(i, m.peak.length - 1)] : -Infinity;
      const showBar = lv > FLOOR, showPeak = pk > FLOOR;
      if (bar.hidden === showBar) bar.hidden = !showBar;
      if (peak.hidden === showPeak) peak.hidden = !showPeak;
      if (showBar) { const top = y(lv) + 'px'; if (bar.style.top !== top) { bar.style.top = top; bar.style.bottom = CAP / 2 + 'px'; } }
      if (showPeak) { const top = (y(pk) - 1) + 'px'; if (peak.style.top !== top) peak.style.top = top; }
    });
  }
  function sync() {
    const r = o.read(); db = r.db;
    level.set(r.text); me.changed();
    track.setAttribute('aria-valuenow', String(Math.round(posOf(db)))); track.setAttribute('aria-valuetext', r.text.replace('−', '-') + ' dB');
    track.tabIndex = off() ? -1 : 0; track.setAttribute('aria-disabled', String(off())); f.classList.toggle('off', off());
    layout();
  }
  const commit = (next: number, g: number) => { next = roundDb(Number.isFinite(next) ? next : next > 0 ? TOP : FLOOR); if (next === db) return; db = next; o.input(next, g); sync(); };
  let drag: {raw: number; y: number; start: number; g: number; stop(): void} | null = null;
  let wheel: {raw: number; value: number; time: number; g: number} | null = null;
  // The player chose this fader. Focus given by NOTE (a panel opening) does not count.
  let chosen = false;
  track.addEventListener('blur', () => { if (document.activeElement !== track) chosen = false; });
  track.addEventListener('keyup', e => { if (e.key === 'Tab') chosen = true; });
  track.addEventListener('pointerdown', e => {
    if (off() || (e.pointerType === 'mouse' && e.button !== 0) || drag) return;
    wheel = null;
    const lr = lane.getBoundingClientRect(), span = lr.height - CAP;
    if (span <= 0) return;
    const knob = cap.getBoundingClientRect();
    const grabbed = cap.contains(e.target as Node) || Math.abs(e.clientY - (knob.top + knob.height / 2)) <= CAP / 2 + 4;
    e.preventDefault(); track.focus({preventScroll: true}); chosen = true;
    const g = gesture();
    const d = drag = {raw: posOf(db), y: e.clientY, start: db, g, stop: () => {}};
    if (!grabbed) { d.raw = clamp((lr.bottom - CAP / 2 - e.clientY) / span * 1000, 0, 1000); commit(fromPos(d.raw), g); }
    f.classList.add('dragging'); me.hold(true);
    d.stop = holdPointer(track, e, ev => {
      if (ev.clientY === d.y) return;
      d.raw = clamp(d.raw - (ev.clientY - d.y) / span * 1000 * (ev.shiftKey ? .1 : 1), 0, 1000);
      d.y = ev.clientY; commit(fromPos(d.raw), g);
    }, () => { drag = null; f.classList.remove('dragging'); me.hold(false); });
  });
  track.addEventListener('dblclick', () => { if (!off()) commit(0, gesture()); });
  // Preserve sub-step trackpad motion across a scroll gesture. Starting from
  // the rounded readout on every event traps a slow wheel in the 0 dB detent.
  track.addEventListener('wheel', e => {
    if (off() || !e.deltaY || drag || e.ctrlKey || !chosen || document.activeElement !== track) return;
    e.preventDefault();
    const time = performance.now();
    if (!wheel || time - wheel.time > 220 || wheel.value !== db) wheel = {raw:posOf(db), value:db, time, g:gesture()};
    wheel.raw = clamp(wheel.raw - e.deltaY * (e.deltaMode === 1 ? 16 : 1) * (e.shiftKey ? .1 : .8), 0, 1000);
    wheel.time = time;
    commit(fromPos(wheel.raw), wheel.g);
    wheel.value = db;
  }, {passive: false});
  track.addEventListener('keydown', e => {
    if (off() || e.metaKey || e.ctrlKey || e.altKey) return;
    wheel = null;
    const steps: Record<string, number> = {ArrowUp: .5, ArrowRight: .5, ArrowDown: -.5, ArrowLeft: -.5, PageUp: 3, PageDown: -3};
    let next: number | null = null;
    if (e.key in steps) next = db + steps[e.key];
    else if (e.key === 'Home') next = TOP; else if (e.key === 'End') next = FLOOR; else if (e.key === '0') next = 0;
    else if (e.key === 'Escape' && drag) { const d = drag; commit(d.start, d.g); d.stop(); took(e); return; }
    else if (e.key === 'Enter' && o.parse) { took(e); type(); return; }
    else return;
    took(e); chosen = true; commit(next, gesture());
  });
  const type = () => {
    const field = h('input', 'kit-entry'); field.type = 'text'; field.setAttribute('aria-label', o.label + ' value'); field.value = o.read().text;
    // Keep uncommitted text in a scrolling input. The matrix grows to its widest value.
    win.append(field); win.classList.add('editing'); field.focus({preventScroll: true}); field.select();
    let done = false;
    const close = (ok: boolean, refocus = true) => {
      if (done) return;
      done = true;
      const v = ok && !off() ? o.parse!(field.value) : NaN;
      field.remove(); win.classList.remove('editing');
      if (Number.isFinite(v) && v >= FLOOR && v <= TOP) commit(v, gesture());
      else sync();
      if (refocus) { track.focus({preventScroll: true}); chosen = true; }
    };
    field.addEventListener('keydown', e => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); close(true); } else if (e.key === 'Escape') { e.preventDefault(); close(false); } });
    field.addEventListener('blur', () => close(true, false));
  };
  if (typeof ResizeObserver === 'function') new ResizeObserver(layout).observe(lane);
  sync();
  return {el: f, sync, tick};
}

// ===== Field
export interface FieldOptions { label: string; placeholder?: string; value?(): string; input?(v: string): void; search?: boolean; disabled?(): boolean; width?: number; hint?: Hint }
/** Text and search: a window face with a hairline edge, the matrix search icon, a faint placeholder. */
export function field(o: FieldOptions): {el: HTMLLabelElement; input: HTMLInputElement; sync(): void} {
  const f = h('label', 'kit-field'); f.dataset.kit = 'field';
  if (o.width) f.style.width = o.width + 'px';
  const input = h('input'); input.type = o.search === false ? 'text' : 'search'; input.setAttribute('aria-label', o.label); input.placeholder = o.placeholder || '';
  if (o.search !== false) f.append(iconView(f, 'search').canvas);
  f.append(input);
  const me = reports(f, () => ({label: o.label, value: input.value, hint: hintOf(o.hint)}));
  input.addEventListener('input', () => { o.input?.(input.value); me.changed(); });
  input.addEventListener('keydown', e => { e.stopPropagation(); if (e.key === 'Escape' && input.value) { e.preventDefault(); input.value = ''; o.input?.(''); } });
  const sync = () => { if (o.value && document.activeElement !== input) input.value = o.value(); input.disabled = !!o.disabled?.(); f.classList.toggle('off', input.disabled); };
  sync();
  return {el: f, input, sync};
}

// ===== Row and list
export interface RowOptions {
  name: string; meta?: string;
  /** The open or chosen row: a lit lamp, its name and meta in the ink, its keys shown. */
  lit?(): boolean;
  /** Choosing it (a click on it, Enter or Space): with this the row is a button with aria-pressed. */
  choose?(): void;
  /** Its own keys, at the right; shown on the lit row and the row under the pointer or focus. */
  keys?: HTMLElement[];
  lamp?: boolean;
  disabled?(): boolean;
  hint?: Hint;
}
/** An item in a list: full width, a lamp, its name and meta, its keys at the right. The chosen row's plate stays the
    key face; its lamp and name take the ink (one region never holds two solid blocks). */
export function row(o: RowOptions): {el: HTMLDivElement; sync(): void} {
  const r = h('div', 'kit-row' + (o.lamp === false ? ' no-lamp' : '')); r.setAttribute('role', 'listitem'); r.dataset.kit = 'row';
  const main = h(o.choose ? 'button' : 'span', 'main');
  if (main instanceof HTMLButtonElement) { main.type = 'button'; main.addEventListener('click', () => { if (!main.disabled) { o.choose!(); sync(); } }); }
  if (o.lamp !== false) main.append(h('i', 'lamp'));
  main.append(span('name', o.name));
  if (o.meta) main.append(span('meta', o.meta));
  r.append(main, h('div', 'row-keys', ...(o.keys || [])));
  reports(main, () => ({label: o.name, value: o.meta || '', hint: hintOf(o.hint)}));
  function sync() {
    const lit = !!o.lit?.(); r.classList.toggle('lit', lit);
    if (main instanceof HTMLButtonElement) { main.setAttribute('aria-pressed', String(lit)); main.disabled = !!o.disabled?.(); }
    else if (lit) main.setAttribute('aria-current', 'true'); else main.removeAttribute('aria-current');
    r.classList.toggle('off', !!o.disabled?.());
  }
  sync();
  return {el: r, sync};
}
/** A list of rows (role list; Up/Down, Home/End move between the rows' buttons); `empty` is the one quiet line it
    shows when there are none. */
export function list(rows: {el: HTMLElement}[], o: {label?: string; empty?: string} = {}): HTMLDivElement {
  const l = h('div', 'kit-list'); l.setAttribute('role', 'list'); if (o.label) l.setAttribute('aria-label', o.label); l.dataset.kit = 'list';
  if (!rows.length) { l.append(span('list-empty', o.empty || 'Nothing here yet.')); return l; }
  l.append(...rows.map(r => r.el));
  l.addEventListener('keydown', e => {
    const mains = [...l.querySelectorAll<HTMLButtonElement>(':scope > .kit-row > button.main:not(:disabled)')], at = mains.indexOf(e.target as HTMLButtonElement);
    if (at < 0) return;
    const to = e.key === 'ArrowDown' ? Math.min(mains.length - 1, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? mains.length - 1 : -1;
    if (to < 0) return; took(e); mains[to].focus();
  });
  return l;
}

// ===== Reading, path, section, labelled, columns
/** A reading: a value NOTE shows and you cannot set. Plain bright text with no face, so never pressable; lamp leads it
    with a lamp, lit or not. */
export function reading(value: string, o: {lamp?: boolean | null; screen?: boolean} = {}): {el: HTMLSpanElement; set(value: string, lamp?: boolean): void} {
  const r = h('span', 'kit-reading'), lamp = o.lamp != null ? h('i', 'lamp' + (o.lamp ? ' on' : '')) : null; r.dataset.kit = 'reading';
  // The screen form: the value as a matrix readout in a small window.
  const v: ValueView = o.screen ? readoutView({window: true}) : textView('v'); v.set(value);
  if (lamp) r.append(lamp); r.append(v.el);
  return {el: r, set(text, on) { v.set(text); if (lamp && on != null) lamp.classList.toggle('on', on); }};
}
/** A path: a reading that truncates in the middle to its box, so its head and the folder's own name both stay. */
export function path(full: string): {el: HTMLSpanElement; set(full: string): void} {
  const el = h('span', 'kit-path'); el.dataset.kit = 'path';
  let ctx: CanvasRenderingContext2D | null = null;
  const fit = () => {
    el.title = full; el.setAttribute('aria-label', full);
    const w = el.clientWidth; el.textContent = full; if (!w) return;
    ctx ||= document.createElement('canvas').getContext('2d'); if (!ctx) return;
    const cs = getComputedStyle(el); ctx.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
    if (ctx.measureText(full).width <= w) return;
    for (let k = full.length - 1; k > 4; k--) {
      const a = Math.ceil(k * .45), t = full.slice(0, a) + '…' + full.slice(full.length - (k - a));
      if (ctx.measureText(t).width <= w) { el.textContent = t; return; }
    }
  };
  if (typeof ResizeObserver === 'function') new ResizeObserver(fit).observe(el);
  fit();
  return {el, set(next) { full = next; fit(); }};
}
/** A keycap: a key's legend printed on a key face (⌘R, Space, ⌥-drag), for reference (Help's shortcuts). Not a key:
    no hover, no press, no focus. */
export function keycap(legend: string): HTMLElement {
  const k = h('kbd', 'kit-keycap'); k.dataset.kit = 'keycap'; k.textContent = legend; return k;
}
/** A section: its label (12 / 500 muted) over a hairline, then its controls. */
export function section(title: string, ...kids: Kid[]): HTMLElement {
  const id = uid('section'), t = span('sh', title); t.id = id;
  const s = h('section', 'kit-section', t, ...kids); s.setAttribute('aria-labelledby', id);
  return s;
}
/** A control with its label (12 / 400 muted) above it. */
export function labelled(label: string, control: HTMLElement): HTMLDivElement { return h('div', 'kit-ctl', label ? span('lab', label) : null, control); }
/** A Setting: one line of Settings, its label and one line of help (words, or an element such as
    a folder's path) at the left, exactly one control at the right (styles/kit.css .kit-setting). */
export function setting(label: string, control: HTMLElement, help?: string | HTMLElement | null): HTMLDivElement {
  const txt = h('div', 'txt', span('lab', label));
  if (help) { if (typeof help === 'string') txt.append(span('help', help)); else { help.classList.add('help'); txt.append(help); } }
  // A help element (a path that shortens itself to its width) takes the room the control leaves: a definite width, so it
  // never sizes the column it fits itself to.
  const s = h('div', 'kit-setting' + (help && typeof help !== 'string' ? ' fill-help' : ''), txt, h('div', 'ctl', control)); s.dataset.kit = 'setting';
  return s;
}
/** Sections side by side, a full-height hairline between them, while each keeps at least `min` px; stacked otherwise.
    Laid out by a CSS container query on its box (styles/kit.css; a rule per `min`, written once), never from a resize
    observer: one that flipped the layout inside its own callback threw "ResizeObserver loop" when a hidden page (zero
    wide) was shown. Returns the box; the grid (.kit-cols) is its only child. */
export function columns(a: HTMLElement, b: HTMLElement, {min = 260}: {min?: number} = {}): HTMLDivElement {
  const m = Math.max(0, Math.round(min));
  const c = h('div', 'kit-cols', a, h('i', 'col-rule'), b); c.dataset.min = String(m);
  columnRule(m);
  return h('div', 'kit-cols-box', c);
}
const columnRules = new Set<number>();
/** The container query for columns of at least `min`: two of them and the hairline in 24 of air each side (49). */
function columnRule(min: number): void {
  if (columnRules.has(min) || typeof document === 'undefined') return;
  columnRules.add(min);
  const style = document.createElement('style'); style.dataset.kit = 'columns';
  style.textContent = `@container kit-cols (min-width: ${2 * min + 49}px) { .kit .kit-cols[data-min="${min}"] { grid-template-columns: minmax(0, 1fr) 1px minmax(0, 1fr); column-gap: 24px; } .kit .kit-cols[data-min="${min}"] > .col-rule { display: block; background: var(--note-rule); } }`;
  document.head.append(style);
}
/** Two columns side by side now (as its container query laid it out). */
export function columnsSideBySide(box: HTMLElement): boolean {
  const c = box.classList.contains('kit-cols') ? box : box.querySelector<HTMLElement>(':scope > .kit-cols');
  return !!c && getComputedStyle(c).gridTemplateColumns.trim().split(/\s+/).length === 3;
}

// ===== Menu
/** An item; `context`: the thing's own Menu, opened at the pointer by a right-click on its row (it takes this Menu's
    place: one Menu at a time). */
export type MenuItem = {label: string; shortcut?: string; checked?: boolean; /** A dot at the row's end (the screen form); `hint` says what it means. */ mark?: boolean; danger?: boolean; disabled?: boolean; hint?: string; caption?: string; run(): void; context?(): MenuItem[]} | {title: string} | '-';
export interface MenuOptions {
  label?: string;
  /** The page's layers (layer.ts): the Menu joins the stack (Esc, presses outside) as a non-exclusive layer. */
  layers?: Layers;
  /** Opened from the keyboard: the first item takes focus (else the Menu itself, and Down goes to the first). */
  keyboard?: boolean;
  columns?: 1 | 2;
  onClose?(): void;
  /** The screen form (the default): matrix rows on a #141414 screen. false: the printed form, a key-face sheet. */
  screen?: boolean;
}
export interface KitMenu { readonly el: HTMLElement; readonly open: boolean; close(back?: boolean): void }
let current: KitMenu | null = null;
/** One row of the Menu. Printed: a lamp (lit on the checked item), the label, the shortcut right-aligned in muted. Screen:
    the row's words stay as text for assistive tech, its dots are printed by screenRow once the Menu's width is known. */
function menuRow(item: Exclude<MenuItem, '-' | {title: string}>, screen: boolean): HTMLElement {
  // A pair of modes at the top of a menu needs a visible action as well as its name.
  const r = item.caption ? h('button', 'menu-row menu-key', span('label', item.label), span('caption', item.caption))
    : screen ? h('div', 'menu-row' + (item.danger ? ' danger' : ''), span('label kit-sr', item.label))
    : h('div', 'menu-row' + (item.danger ? ' danger' : ''), h('i', 'lamp' + (item.checked ? ' on' : '')), span('label', item.label), span('sc', item.shortcut || ''));
  if (item.caption) { r.setAttribute('type', 'button'); r.setAttribute('aria-label', item.label); r.setAttribute('aria-description', item.caption); }
  r.setAttribute('role', item.checked != null ? 'menuitemradio' : 'menuitem'); r.tabIndex = -1; r.dataset.kit = 'menuitem'; r.dataset.label = item.label;
  if (item.checked != null) r.setAttribute('aria-checked', String(item.checked));
  if (item.disabled) r.setAttribute('aria-disabled', 'true');
  if (item.shortcut) r.setAttribute('aria-keyshortcuts', item.shortcut);
  if (item.hint) { r.title = item.hint; r.setAttribute('aria-description', item.hint); }
  return r;
}
/** Open the Menu from a key (it lights and says aria-expanded while open; the Menu hangs 4 px under it, right edges
    flush, or above or left-aligned where the window has no room) or at a point. It floats in the top layer
    (popover="manual") with a hairline edge. One Menu is open at a time. */
export function openMenu(opener: HTMLElement | {x: number; y: number}, items: MenuItem[], o: MenuOptions = {}): KitMenu {
  current?.close(false);
  const from = opener instanceof HTMLElement ? opener : null;
  // Where focus goes back to: the opener, or (a Menu at a point) what had focus.
  const returnTo = from || (document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null);
  const screen = o.screen !== false;
  const sheet = h('div', 'menu' + (screen ? ' kit-screen menu-screen' : '') + (o.columns === 2 ? ' two' : '')); sheet.setAttribute('role', 'menu'); sheet.tabIndex = -1; sheet.dataset.kit = 'menu';
  if (o.label) sheet.setAttribute('aria-label', o.label);
  const pop = dealKit(h('div', 'kit kit-pop' + (screen ? ' screen' : ''), sheet)); pop.setAttribute('popover', 'manual');
  const rows: {el: HTMLElement; item: Exclude<MenuItem, '-' | {title: string}>}[] = [];
  let into: HTMLElement = sheet;
  // The screen's width in dots: the checked dot's column, the longest label, the gap, the longest shortcut.
  const named = items.filter((it): it is Exclude<MenuItem, '-' | {title: string}> => it !== '-' && !('title' in it));
  const wide = {w: 6 + Math.max(0, ...named.map(it => textWidth(FACE_S, it.label))) + (named.some(it => it.shortcut) ? 10 + Math.max(...named.map(it => it.shortcut ? textWidth(FACE_S, it.shortcut) : 0)) : 0) + (named.some(it => it.mark) ? 10 : 0) + 4};
  const cols = () => wide;
  const spans: {rule: HTMLElement; span: {w: number}; grid: ReturnType<typeof screenRule>}[] = [];
  for (const it of items) {
    if (it === '-') {
      const rule = h('div', 'menu-rule'); rule.setAttribute('role', 'separator');
      // A rule between the columns' rows spans both (its dots are laid to its width once the Menu is shown).
      if (screen) { if (o.columns === 2 && into === sheet) { const span = {w: wide.w}; spans.push({rule, span, grid: screenRule(rule, () => span)}); } else screenRule(rule, cols); }
      into.append(rule); continue;
    }
    if ('title' in it) {
      const id = uid('menu-title'), t = span('menu-title', it.title); t.id = id;
      if (screen) { t.classList.add('kit-sr'); const T = textDots(FACE_L, it.title.toLowerCase()); const tt = h('span', 'menu-title-dots'); tt.append(dotGrid(Math.max(1, T.w), 7, SCREEN_PITCH, (ctx, p) => { const l = labelsOf(tt); paint(ctx, [{dots: T.dots, ink: l.ink, alpha: l.alpha, quiet: false}], 0, 0, p, 1); }).canvas); into = h('div', 'menu-group', tt, t); }
      else into = h('div', 'menu-group', t);
      into.setAttribute('role', 'group'); into.setAttribute('aria-labelledby', id); sheet.append(into); continue;
    }
    const el = menuRow(it, screen); if (screen && !it.caption) screenRow(el, it, cols); into.append(el); rows.push({el, item: it});
    if (it.context) { const more = it.context; el.addEventListener('contextmenu', e => { e.preventDefault(); e.stopPropagation(); openMenu({x: e.clientX, y: e.clientY}, more(), {label: it.label, layers: o.layers, screen: o.screen}); }); }
  }
  (document.querySelector('dialog[open]') || document.body).append(pop);
  let open = true, typed = '', typedAt = 0, layer: Layer | null = null;
  const live = () => rows.filter(r => !r.item.disabled);
  const focusRow = (r: {el: HTMLElement} | undefined) => {
    if (!r) return;
    r.el.focus({preventScroll: true});
    if (sheet.scrollHeight > sheet.clientHeight) r.el.scrollIntoView({block: 'nearest'});
  };
  const activate = (r: typeof rows[number]) => { if (r.item.disabled) return; menu.close(true); r.item.run(); };
  function place() {
    if (!open) return;
    const m = pop.getBoundingClientRect(), W = innerWidth, H = innerHeight;
    let left: number, top: number;
    if (from) {
      const r = from.getBoundingClientRect(); left = r.right - m.width; top = r.bottom + 4;
      if (left < 8) left = r.left;
      if (top + m.height > H - 8) top = r.top - 4 - m.height;
    } else { const p = opener as {x: number; y: number}; left = p.x; top = p.y; if (top + m.height > H - 8) top = p.y - m.height; }
    pop.style.left = Math.round(clamp(left, 8, Math.max(8, W - 8 - m.width))) + 'px'; pop.style.top = Math.round(clamp(top, 8, Math.max(8, H - 8 - m.height))) + 'px';
  }
  const outside = (e: PointerEvent) => { const t = e.target as Node; if (!pop.contains(t) && !(from && from.contains(t))) menu.close(false); };
  const onResize = () => place();
  sheet.addEventListener('keydown', e => {
    const all = live(), at = all.findIndex(r => r.el === document.activeElement);
    if (e.key === 'Escape') { took(e); menu.close(true); return; }
    if (e.key === 'Tab') { e.preventDefault(); menu.close(true); return; }
    if (all[at]?.item.caption && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      took(e);
      const keys = all.filter(r => r.item.caption), offset = e.key === 'ArrowRight' ? 1 : -1;
      focusRow(keys[(keys.indexOf(all[at]) + offset + keys.length) % keys.length]); return;
    }
    if (e.key === 'ArrowDown') { took(e); focusRow(all[(at + 1) % all.length]); return; }
    if (e.key === 'ArrowUp') { took(e); focusRow(all[at < 0 ? all.length - 1 : (at - 1 + all.length) % all.length]); return; }
    if (e.key === 'Home') { took(e); focusRow(all[0]); return; }
    if (e.key === 'End') { took(e); focusRow(all.at(-1)); return; }
    if ((e.key === 'Enter' || e.key === ' ') && at >= 0) { took(e); activate(all[at]); return; }
    // Typeahead: letters typed within 600 ms of each other find the next item that begins with them.
    if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey && e.key !== ' ') {
      took(e);
      const now = performance.now(); typed = (now - typedAt > 600 ? '' : typed) + e.key.toLowerCase(); typedAt = now;
      // One letter again and again steps through the items it begins; more letters narrow from the item at focus.
      const same = [...typed].every(c => c === typed[0]), find = same ? typed[0] : typed;
      const start = same ? at + 1 : Math.max(0, at), order = [...all.slice(start), ...all.slice(0, start)];
      focusRow(order.find(r => r.item.label.toLowerCase().startsWith(find)));
      return;
    }
    // A ⌘ or Ctrl chord the Menu does not use is the page's (⌘Z undoes with a Menu open); every other key stays here.
    if (e.metaKey || e.ctrlKey) return;
    e.stopPropagation();
  });
  for (const r of rows) {
    r.el.addEventListener('click', () => activate(r));
    r.el.addEventListener('pointermove', () => { if (!r.item.disabled && document.activeElement !== r.el) r.el.focus({preventScroll: true}); });
  }
  sheet.addEventListener('pointerleave', () => { if (sheet.contains(document.activeElement)) sheet.focus({preventScroll: true}); });
  const menu: KitMenu = {el: pop, get open() { return open; }, close(back = true) {
    if (!open) return; open = false;
    if (current === menu) current = null;
    removeEventListener('pointerdown', outside, true); removeEventListener('resize', onResize);
    try { pop.hidePopover(); } catch (_) { /* not shown */ }
    pop.remove();
    if (from) { from.classList.remove('lit'); from.setAttribute('aria-expanded', 'false'); }
    layer?.changed();
    if (back && returnTo?.isConnected) returnTo.focus({preventScroll: true});
    o.onClose?.();
  }};
  current = menu;
  if (from) { from.classList.add('lit'); from.setAttribute('aria-expanded', 'true'); if (!from.hasAttribute('aria-haspopup')) from.setAttribute('aria-haspopup', 'menu'); }
  try { pop.showPopover(); } catch (_) { /* no popover support: it is fixed over the page all the same */ }
  for (const s of spans) { const pad = parseFloat(getComputedStyle(s.rule).paddingLeft) + parseFloat(getComputedStyle(s.rule).paddingRight); s.span.w = Math.max(1, Math.floor((s.rule.clientWidth - pad) / SCREEN_PITCH)); s.grid.resize(s.span.w, 1); }
  place();
  if (typeof ResizeObserver === 'function') new ResizeObserver(place).observe(pop);
  addEventListener('resize', onResize);
  // Presses outside close it: the page's layers when given (one stack for every surface), else our own listener.
  if (o.layers) { layer = o.layers.register({id: 'kit-menu', el: pop, isOpen: () => open, close: back => menu.close(back), exclusive: false, inside: t => pop.contains(t as Node) || !!(from && from.contains(t as Node))}); layer.changed(); }
  else addEventListener('pointerdown', outside, true);   // a Menu opens on click or contextmenu: its own press is over
  if (o.keyboard) focusRow(live()[0]); else sheet.focus({preventScroll: true});
  return menu;
}
/** The same Menu on right-click (at the pointer) and on the ContextMenu key or ⇧F10 (under the element). */
export function contextMenu(el: HTMLElement, items: () => MenuItem[], o: Omit<MenuOptions, 'keyboard'> = {}): void {
  el.addEventListener('contextmenu', e => { e.preventDefault(); openMenu({x: e.clientX, y: e.clientY}, items(), {...o, keyboard: e.button !== 2}); });
  el.addEventListener('keydown', e => { if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) { took(e); const r = el.getBoundingClientRect(); openMenu({x: r.left, y: r.bottom + 4}, items(), {...o, keyboard: true}); } });
}

// ===== Scroller: a body that scrolls with the shell's flat 2 px thumbs, for a panel that lays out its own body.
export interface ScrollerOptions {
  /** The lines the view may end under (a selector inside the body): when one would be cut at the view's foot, the view
      ends under the last whole line instead (with up to 3 px of air, never into the next line, so no sliver shows), and
      the thumb says there is more. Without it the view is the whole box. */
  lines?: string;
  /** The most the view gives up to end on a whole line (px; default 72): past it, the line is cut as any scroll's. */
  most?: number;
}
export interface KitScroller {
  /** The box (position it; it fills what it is given). */
  readonly el: HTMLDivElement;
  /** What scrolls: put the content here. */
  readonly body: HTMLDivElement;
  /** Fit the view's end to a whole line (lines) and redraw the thumbs: after a build or a resize. */
  fit(): void;
  /** Redraw the thumbs (done on scroll and resize by itself). */
  thumbs(): void;
}
/** A scrolling box with flat thumbs at its right and bottom edges (shown only while it scrolls that way), its view ending
    on a whole line when asked (lines). The shell's body is the same idea; this one stands alone. */
/** A scrolling view (an absolutely placed box) that has more than it shows ends under the last whole line (`lines`:
    a selector) instead of cutting one, giving up at most `most` px for it. */
function endOnWholeLine(body: HTMLElement, lines: string, most: number, reserve = 0, end?: number): void {
  atRest(body, () => { endUnder(body, lines, most, reserve, end); });
}
function endUnder(body: HTMLElement, lines: string, most: number, reserve: number, end?: number): void {
  const st = body.scrollTop;
  body.style.bottom = '0px';
  let H = body.clientHeight;
  let next = '0px';
  // Opened to its whole height, a list near its end is scrolled back by the browser: it is measured, and left, as it was.
  const back = end == null ? Math.max(0, st - body.scrollTop) : 0, last = back ? H - (body.scrollHeight - st) : 0;
  if (Math.min(body.scrollHeight, end ?? Infinity) > H + 1 || (end != null && body.scrollTop > 1 && body.scrollHeight > H + 1)) {
    // The scroll cue's room is kept under the view first (it says there is more; it covers nothing).
    H -= reserve; next = reserve + 'px';
    const top = body.getBoundingClientRect().top;
    const boxes = [...body.querySelectorAll<HTMLElement>(lines)].map(e => e.getBoundingClientRect()).filter(r => r.height > 0).map(r => ({t: r.top - top - back, b: r.bottom - top - back}));
    // A line the view's foot cuts, even a sliver of it, or leaves without 3 px of air under it: the view ends under the
    // last whole line before it, with up to 3 px of air, never reaching the cut line's top.
    const cut = boxes.filter(x => x.t < H && x.b > H - 3);
    if (last >= reserve && last <= reserve + most) next = last + 'px';   // at its very end: nothing is cut
    else if (cut.length) {
      const edge = Math.min(...cut.map(x => x.t)), end = Math.max(0, ...boxes.filter(x => x.b <= edge).map(x => x.b)), air = Math.min(3, Math.max(0, edge - end));
      if (end > 0 && H - end - air <= most) next = reserve + Math.max(0, Math.ceil(H - end - air)) + 'px';
    }
  }
  body.style.bottom = next;
  if (back) body.scrollTop = st;
}
/** The lines a panel's view may not end through: whole controls, a section's or a control's label. */
const SHELL_LINES = '.kit-key, .kit-win-group, .kit-win, .kit-oct, .kit-sel, .kit-knob, .kit-row, .kit-field, .kit-picker, .kit-reading, .kit-section > .sh, .kit-ctl > .lab';
/** "Nothing is ever clipped without saying so" (Short panels): a box that scrolls shows it at a
    glance. Its thumb sits on a track the length of the view (both flat); while there is more below, the view's foot is
    a hairline with a small key-faced tab on it, a dot chevron and "More" (a press shows the next view's worth); once
    scrolled, its head is a hairline too. The tab's room (MORE_H) is kept under the view, so it covers nothing. */
export const MORE_H = 20;
function scrollCue(view: HTMLElement, end?: () => number): {el: HTMLElement; track: HTMLElement; sync(): void} {
  const el = h('div', 'kit-more'), tab = h('span', 'tab'), track = h('i', 'track');
  el.dataset.kit = 'more'; el.setAttribute('aria-hidden', 'true'); el.hidden = true; track.hidden = true;
  tab.append(icon('chevron', tab), span('word', 'More')); el.append(tab);
  el.addEventListener('click', () => view.scrollBy({top: Math.max(40, view.clientHeight - 40), behavior: 'smooth'}));
  return {el, track, sync() {
    const {scrollTop: st, clientHeight: ch} = view, sh = end ? Math.min(view.scrollHeight, end()) : view.scrollHeight, scrolls = sh > ch + 1 || (st > 1 && view.scrollHeight > ch + 1);
    const more = scrolls && st + ch < sh - 1;
    if (el.hidden === more) el.hidden = !more;
    if (track.hidden === scrolls) track.hidden = !scrolls;
    const host = el.parentElement; if (host) host.classList.toggle('scrolled', scrolls && st > 1);
  }};
}
export function scroller(o: ScrollerOptions = {}): KitScroller {
  const el = h('div', 'kit-scroller'), body = h('div', 'scroll'), tv = h('i', 'thumb v'), th = h('i', 'thumb h');
  el.dataset.kit = 'scroller'; tv.hidden = th.hidden = true;
  const cue = scrollCue(body);
  el.append(body, cue.track, tv, th, cue.el);
  const thumbs = () => { atRest(body, readThumbs); };
  const readThumbs = () => {
    const {scrollTop: st, scrollHeight: sh, clientHeight: ch, scrollLeft: sl, scrollWidth: sw, clientWidth: cw} = body;
    tv.hidden = sh <= ch + 1; th.hidden = sw <= cw + 1;
    if (!tv.hidden) { const len = Math.max(24, ch * ch / sh); tv.style.height = len + 'px'; tv.style.top = (st / (sh - ch)) * (ch - len) + 'px'; cue.track.style.height = ch + 'px'; }
    if (!th.hidden) { const len = Math.max(24, cw * cw / sw); th.style.width = len + 'px'; th.style.left = (sl / (sw - cw)) * (cw - len) + 'px'; th.style.top = (ch - 5) + 'px'; }
    cue.sync();
  };
  // Measured without the cue's room: with it, a list that just came to fit would still seem to scroll.
  const whole = () => {
    const st = body.scrollTop;
    body.style.bottom = '0px';
    if (body.scrollHeight > body.clientHeight + 1) body.style.bottom = MORE_H + 'px';
    if (body.scrollTop !== st) body.scrollTop = st;
  };
  const fit = () => { if (o.lines) endOnWholeLine(body, o.lines, o.most ?? 72, MORE_H); else whole(); thumbs(); };
  body.addEventListener('scroll', thumbs);
  if (typeof ResizeObserver === 'function') new ResizeObserver(thumbs).observe(body);
  return {el, body, fit, thumbs};
}

// ===== Shell
export interface ShellPages { label?: string; options: Option<string>[]; value(): string; choose(v: string): void }
export interface ShellOptions {
  title: string;
  /** The page selector in the head. */
  pages?: ShellPages | null;
  /** The panel's own keys, before pop out and close. */
  tools?: HTMLElement[];
  status?: Words;
  popOut?(): void;
  close?(): void;
  putBack?(): void;
  /** The panel's display at its foot (the default; it carries the status as its hint, and the foot goes), with what
      it reads out at rest. false: the older foot and its status line. */
  display?: boolean | DisplayPart[];
}
export interface KitShell {
  root: HTMLDivElement; head: HTMLDivElement; body: HTMLDivElement;
  /** The status line, only when the shell has no display. */
  foot: HTMLDivElement | null;
  /** The panel's display, unless display: false. */
  display: PanelDisplay | null;
  setTitle(title: string): void;
  setPages(pages: ShellPages | null): void;
  /** The page selector follows a page changed elsewhere. */
  syncPages(): void;
  setStatus(text: Words): void;
  thumbs(): void;
}
/** The panel casing: the head (56: title, the page selector, then at the right the panel's keys, Put back, pop out and
    close), a body that scrolls with a flat 2 px thumb at its edge, and the panel's display at its foot. A narrow head puts the pages on their own line. Every kit control inside reports itself (kit-touch,
    kit-release) and the display names it while it is touched; setStatus(text) is the display's hint. With display:
    false the foot (36: the status line) stands in its place. */
export function shell(o: ShellOptions): KitShell {
  const root = dealKit(h('div', 'kit kit-shell')); root.dataset.kit = 'shell';
  const titleId = uid('title'), title = h('h2', 'title'); title.id = titleId; title.textContent = o.title;
  root.setAttribute('role', 'region'); root.setAttribute('aria-labelledby', titleId);
  const head = h('div', 'head', title), tools = h('div', 'tools', ...(o.tools || []));
  let pages: ReturnType<typeof selector<string>> | null = null;
  head.append(h('div', 'spacer'), tools);
  // Put back: its word, or (when the head is tight) its icon key, pop out's mirror; named "Put back" either way.
  const putBack = o.putBack ? key('Put back', {compact: true, icon: 'putBack', run: o.putBack}) : null;
  if (putBack) { putBack.classList.add('put-back'); putBack.setAttribute('aria-label', 'Put back'); tools.append(putBack); }
  if (o.popOut) tools.append(iconKey('popOut', 'Pop out', {compact: true, run: o.popOut}));
  if (o.close) tools.append(iconKey('close', 'Close', {compact: true, run: o.close}));
  const scroll = h('div', 'scroll'), tv = h('i', 'thumb v'), th = h('i', 'thumb h');
  // Where its real content ends (the lowest thing it shows: a control, a line of text, a row; a box's own padding or a
  // page's minimum height is not content), so the cue says "More" only when there is something to see below.
  let realEnd = Infinity;
  const contentEnd = (): number => {
    if (scroll.scrollHeight <= scroll.clientHeight + 1) return scroll.scrollHeight;
    const top = scroll.getBoundingClientRect().top - scroll.scrollTop;
    let end = 0;
    for (const e of scroll.querySelectorAll<HTMLElement>('*')) {
      if (e.childElementCount && ![...e.childNodes].some(n => n.nodeType === 3 && n.textContent!.trim())) continue;
      const r = e.getBoundingClientRect(); if (!r.height || !r.width) continue;
      // Inside a box that scrolls itself (a list), nothing lower than that box counts.
      const box = e.closest('.kit-scroller'), b = box && scroll.contains(box) ? Math.min(r.bottom, box.getBoundingClientRect().bottom) : r.bottom;
      if (b - top > end) end = b - top;
    }
    return Math.ceil(end);
  };
  const cue = scrollCue(scroll, () => realEnd);
  const body = h('div', 'body', scroll, cue.track, tv, th, cue.el);
  const shown = o.display !== false;
  const panelDisplay = shown ? display({rest: Array.isArray(o.display) ? o.display : [], hint: o.status || ''}) : null;
  const foot = shown ? null : h('div', 'foot');
  if (foot) { foot.setAttribute('role', 'status'); foot.textContent = fullWords(o.status); root.append(head, body, foot); }
  else { root.classList.add('with-display'); root.append(head, body, h('div', 'display-row', panelDisplay!.el)); }
  // The display at the panel's foot. One line high, unless the panel gave it a graphic: then it takes the
  // height the controls leave, up to FOOT.cap, on the 4 px grid. The controls scroll above it, their view ending on a
  // whole line (as the kit's scroller's does).
  let laid = 0;
  // ===== Short: the height counterpart of narrow. The shell is short while its body, with
  // the display at its one-line height and the tall display row, is lower than its page needs in its tall form: what a
  // page declares (data-tall on a page element, px: a page that fills the body, as the Mixer and Sound) or, for a
  // page of sections, the height its content took when last laid out tall (measured once, kept: no flapping, no
  // layout per frame). The width changing or a page turning measures again. Short: the display row tightens
  // (SHORT_SAVES), a page's sections take their labels at their left and tighter gaps, hero controls the key height,
  // rows the dense height (styles/kit.css, .kit-shell.short).
  let short = false, tallNeed = 0, tallW = -1, retry = false;
  const setShort = (on: boolean) => { if (short === on) return; short = on; root.classList.toggle('short', on); };
  const decideShort = () => {
    if (!root.clientHeight || !scroll.clientWidth) return;
    if (root.clientWidth !== tallW || retry) { tallW = root.clientWidth; retry = false; tallNeed = 0; setShort(false); }
    // The body the tall form would have: the root less the head and the display row at its one-line, tall form.
    const row = panelDisplay ? panelDisplay.el.parentElement! : foot!, shown = row.offsetHeight > 0;
    const rowLine = !shown ? 0 : panelDisplay ? row.offsetHeight - panelDisplay.el.offsetHeight + FOOT.line + (short ? SHORT_SAVES : 0) : row.offsetHeight;
    const tallBody = root.clientHeight - head.offsetHeight - rowLine;
    let declared = 0;
    for (const k of scroll.querySelectorAll<HTMLElement>('[data-tall]')) if (k.offsetParent) declared = Math.max(declared, Number(k.dataset.tall) || 0);
    if (declared) { setShort(tallBody < declared); return; }
    if (short) { if (tallNeed && tallBody >= tallNeed) setShort(false); else return; }
    // Tall now: does its content fit the tall body? (scrollHeight is the content's height once it overflows.)
    if (scroll.scrollHeight > tallBody + 1) { tallNeed = scroll.scrollHeight; setShort(true); }
  };
  // ===== The shell's measurements are paid only when what they read changed (cheap by design).
  // The short decision, the air, the display's height, the head's room and the content's end read layout, some of them
  // more than once; they run on the next frame after one of their inputs changed, and never otherwise: the panel's size
  // (a ResizeObserver on the root), the size of a page in the body (one on each of the body's children), a page added,
  // removed, shown or hidden, a declared height (data-tall), the head's title or keys, the display taking or leaving a
  // graphic. A class or style change is not an input: one that moves anything changes a size, and a size is watched.
  // Inside a box that scrolls itself (a kit scroller: the drum grid's view, Sound's list) or a live box (data-live: a
  // meter) nothing is an input but that box's own size, so a playhead lighting cells, a drag restyling steps or a list's rows changing cost the shell
  // nothing. In between, a frame does at most the thumbs.
  let dirty = true;
  const layout = () => { atRest(scroll, layOut); };
  const layOut = () => {
    laid = 0;
    if (!dirty) { thumbs(); return; }
    dirty = false;
    const perf = (globalThis as {__kitPerf?: {shell?: number}}).__kitPerf; if (perf) perf.shell = (perf.shell || 0) + 1;
    narrow();
    decideShort();
    fitSettings();
    // A page's natural height: a page that fills the body (the Mixer's strips) says the height it needs in data-natural;
    // and in data-want what it could use past that (Sound's list, whole), which it gets before the display's graphic,
    // always: while the want cannot be had whole the display stays one line.
    const naturalNow = (): number => { let n = 0; for (const k of scroll.children) if (k instanceof HTMLElement && k.offsetParent) n = Math.max(n, k.offsetTop + (Number(k.dataset.natural) || k.offsetHeight)); return n; };
    const wantNow = (): number => { let n = 0; for (const k of scroll.children) if (k instanceof HTMLElement && k.offsetParent && k.dataset.want) n = Math.max(n, k.offsetTop + Number(k.dataset.want)); return n; };
    // Short with room to spare: the spare height goes first to the rows, their gaps and
    // the list rows growing toward their tall sizes (--air, 0 to 1: styles/kit.css) and stopping there; only then to the
    // display's graphic.
    let air = 0;
    if (short && root.clientHeight) {
      root.style.setProperty('--air', '0');
      // The room with the display at its one line (a grown display gives its height back first).
      const grown = panelDisplay && panelDisplay.hasGraphic && !panelDisplay.el.hidden ? Math.max(0, panelDisplay.el.offsetHeight - FOOT.line) : 0;
      const n0 = naturalNow(), free = (scroll.parentElement as HTMLElement).clientHeight + grown - n0 - 4;
      if (free > 0) { root.style.setProperty('--air', '1'); const grow = naturalNow() - n0; air = grow > 0 ? Math.min(1, Math.floor(free / grow * 100) / 100) : 0; }
    }
    if (root.style.getPropertyValue('--air') !== String(air)) root.style.setProperty('--air', String(air));
    if (panelDisplay) {
      const el = panelDisplay.el;
      let want = '';
      if (panelDisplay.hasGraphic && !el.hidden && root.clientHeight) {
        const row = el.parentElement!, cs = getComputedStyle(row);
        let others = 0; for (const k of row.children) if (k !== el && k instanceof HTMLElement) others += k.offsetHeight + parseFloat(getComputedStyle(k).marginTop || '0');
        // A page that says what it wants (data-want: Sound's list, whole) takes the room first, always: the graphic grows
        // only into what is left once that is had whole (if that is its least). Where even a one-line display leaves too
        // little for it, the display stays one line and the page has everything else (its list scrolls with its cue):
        // never a tall graphic over a cut list. A page without a want: the graphic takes what its natural height leaves.
        const natural = naturalNow(), asked = wantNow(), wanted = Math.max(natural, asked);
        const free = root.clientHeight - head.offsetHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom) - others;
        const base = !asked ? natural : free - FOOT.line >= wanted ? wanted : Infinity;
        const fits = Math.min(FOOT.cap, Math.floor((free - base) / 4) * 4);
        if (fits >= FOOT.least) want = fits + 'px';
      }
      if (el.style.height !== want) el.style.height = want;
    }
    realEnd = contentEnd();
    endOnWholeLine(scroll, SHELL_LINES, 72, MORE_H, realEnd);
    thumbs();
  };
  // The Setting form (Setting): a control never runs past its row. While the words and the control
  // do not fit side by side, the Setting stacks (the control under its words, the row's width, its keys wrapping when
  // even that is too narrow). Measured side by side first, each time the measurements run.
  const fitSettings = () => {
    const rows = [...scroll.querySelectorAll<HTMLElement>('.kit-setting')].filter(e => e.offsetParent);
    for (const r of rows) r.classList.remove('stack');
    const over = rows.filter(r => { const c = r.querySelector<HTMLElement>(':scope > .ctl'), k = c?.firstElementChild as HTMLElement | null;
      if (!c || !k) return false;
      const R = r.getBoundingClientRect();
      return k.getBoundingClientRect().right > R.right + 1 || k.scrollWidth > c.clientWidth + 1; });
    for (const r of over) r.classList.add('stack');
  };
  const relay = () => { if (!laid) laid = requestAnimationFrame(layout); };
  /** One of the measurements' inputs changed: measure on the next frame. */
  const remeasure = () => { dirty = true; relay(); };
  root.addEventListener('kit-graphic', remeasure);
  // A page about to move its lines (list-glide.ts) needs the room they will have now, not on the next frame.
  root.addEventListener('kit-settle', () => { dirty = true; layout(); });
  // The controls report themselves; the display names the one touched (a control under the display's own row: none).
  // A touched control that goes (its page turned, hidden, removed) can no longer say it was let go: the display lets
  // it go itself.
  let touched: Element | null = null;
  const gone = (el: Element) => !el.isConnected || el.getClientRects().length === 0;
  const letGo = () => { if (!touched) return; touched = null; panelDisplay?.release(); };
  if (panelDisplay) {
    root.addEventListener('kit-touch', e => { const d = (e as CustomEvent<TouchInfo>).detail; if (d) { touched = e.target as Element; panelDisplay.touch(d); } });
    root.addEventListener('kit-release', () => { touched = null; panelDisplay.release(); });
    // Checked once a frame at most (a drag restyles its control on every move; gone() reads layout).
    let looking = 0;
    if (typeof MutationObserver === 'function') new MutationObserver(() => { if (touched && !looking) looking = requestAnimationFrame(() => { looking = 0; if (touched && gone(touched)) letGo(); }); })
      .observe(scroll, {childList: true, subtree: true, attributes: true, attributeFilter: ['hidden', 'style', 'class']});
  }
  const thumbs = () => { atRest(scroll, readThumbs); };
  const readThumbs = () => {
    const {scrollTop: st, scrollHeight: sh, clientHeight: ch, scrollLeft: sl, scrollWidth: sw, clientWidth: cw} = scroll;
    tv.hidden = sh <= ch + 1 || (realEnd <= ch + 1 && st <= 1); th.hidden = sw <= cw + 1;
    if (!tv.hidden) { const len = Math.max(24, ch * ch / sh); tv.style.height = len + 'px'; tv.style.top = (st / (sh - ch)) * (ch - len) + 'px'; cue.track.style.height = ch + 'px'; }
    if (!th.hidden) { const len = Math.max(24, cw * cw / sw); th.style.width = len + 'px'; th.style.left = (sl / (sw - cw)) * (cw - len) + 'px'; }
    cue.sync();
  };
  // ===== The head's room (the head): title, pages, the panel's keys, Put back, pop out and
  // close share one line while they fit at their own widths. When they do not, they give way in one order: the
  // panel's keys that declare data-head-move (lowest first) move to the body's first row (the element marked
  // data-head-slot that the panel keeps there; without one they stay); Put back becomes its icon key; the pages drop
  // their equal widths; the pages take their own line (narrow). Measured with every head item at its own width (none
  // shrinks), only when what it measures changed (the width, the slot, what the head holds), so moving keys never
  // loops.
  let headKey = '';
  const moved: {el: HTMLElement; parent: Node; next: Node | null}[] = [];
  const headOver = (): boolean => {
    const right = head.getBoundingClientRect().right - parseFloat(getComputedStyle(head).paddingRight || '0');
    return Math.max(...[...head.children].filter(c => (c as HTMLElement).offsetParent).map(c => c.getBoundingClientRect().right)) > right + 1;
  };
  const keyOf = (slot: HTMLElement | null): string => [root.clientWidth, !!pages, (tools.textContent || '').length + (slot?.textContent || '').length,
    tools.querySelectorAll('[data-head-move]').length + (slot ? slot.querySelectorAll('[data-head-move]').length : 0),
    [...tools.querySelectorAll('[hidden]')].length + (slot ? slot.querySelectorAll('[data-head-move][hidden]').length : 0)].join('|');
  const narrow = () => {
    if (!root.clientWidth) return;
    const slot = scroll.querySelector<HTMLElement>('[data-head-slot]');
    const k = keyOf(slot);
    const slotChanged = slot !== lastSlot; lastSlot = slot;
    if (k === headKey && !slotChanged) return;
    headKey = k;
    // Everything home first, at its own width.
    for (const m of moved.splice(0).reverse()) m.parent.insertBefore(m.el, m.next && m.next.parentNode === m.parent ? m.next : null);
    putBack?.classList.remove('iconic'); pages?.el.classList.add('even'); root.classList.remove('narrow');
    head.classList.add('measure');
    try {
      if (!headOver()) return;
      const movers = [...tools.querySelectorAll<HTMLElement>('[data-head-move]')].sort((a, b) => Number(a.dataset.headMove) - Number(b.dataset.headMove));
      if (slot) for (const m of movers) { moved.push({el: m, parent: m.parentNode!, next: m.nextSibling}); slot.append(m); if (!headOver()) return; }
      if (putBack) { putBack.classList.add('iconic'); if (!headOver()) return; }
      if (pages) { pages.el.classList.remove('even'); if (!headOver()) return; pages.el.classList.add('even'); root.classList.add('narrow'); }
    } finally { head.classList.remove('measure'); headKey = keyOf(slot); }
  };
  let lastSlot: HTMLElement | null = null;
  function setPages(p: ShellPages | null) {
    pages?.el.remove(); pages = null;
    if (p) { pages = selector({label: p.label || o.title + ' pages', options: p.options, value: p.value, choose: p.choose, compact: true, even: true}); title.after(pages.el); }
    headKey = ''; narrow(); remeasure();
  }
  setPages(o.pages || null);
  scroll.addEventListener('scroll', thumbs);
  // The content's own size (a page laid out anew, a section shown) also moves the display's height.
  const content = typeof ResizeObserver === 'function' ? new ResizeObserver(remeasure) : null;
  const watchContent = () => { if (!content) return; content.disconnect(); for (const k of scroll.children) content.observe(k); };
  if (typeof ResizeObserver === 'function') { new ResizeObserver(remeasure).observe(root); new ResizeObserver(thumbs).observe(scroll); }
  if (typeof MutationObserver === 'function') {
    // A page turned (the body's children changed) is watched and measured tall again; the head's slot made anew (a page
    // built again, anywhere in the body) is the head's room.
    const slotted = (list: NodeList): boolean => [...list].some(n => n instanceof Element && (n.matches('[data-head-slot], [data-head-move]') || !!n.querySelector('[data-head-slot]')));
    new MutationObserver(records => {
      if (records.some(r => r.target === scroll)) { watchContent(); retry = true; remeasure(); }
      else if (records.some(r => slotted(r.addedNodes) || slotted(r.removedNodes))) remeasure();
    }).observe(scroll, {childList: true, subtree: true});
    // Something shown or hidden, or a declared height (data-tall, data-want), outside the boxes that scroll themselves; a page
    // shown or hidden is measured tall again.
    // Inside a box that scrolls itself, or a live box (data-live: a meter's insides, paint only), nothing is an input; a
    // write that leaves the attribute as it was is not a change.
    const own = (n: Node): boolean => { const box = (n as Element).parentElement?.closest('.kit-scroller, [data-live]'); return !!box && scroll.contains(box); };
    const changed = (r: MutationRecord): boolean => r.oldValue !== (r.target as Element).getAttribute(r.attributeName!);
    new MutationObserver(records => {
      const moved = records.filter(r => changed(r) && (r.attributeName === 'data-tall' || r.attributeName === 'data-want' || !own(r.target)));
      if (!moved.length) return;
      if (moved.some(r => r.attributeName === 'hidden' && (r.oldValue === null) === (r.target as Element).hasAttribute('hidden') && (r.target as Element).matches?.('.pg, [data-tall]'))) retry = true;
      remeasure();
    }).observe(scroll, {subtree: true, attributes: true, attributeOldValue: true, attributeFilter: ['hidden', 'data-tall', 'data-want']});
    // The head's keys (what they hold, their words, a key shown or hidden) are the head's room.
    new MutationObserver(remeasure).observe(tools, {childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['hidden']});
  }
  return {root, head, body: scroll, foot, display: panelDisplay, thumbs, setPages, syncPages() { pages?.sync(); letGo(); },
    setTitle(text) { title.textContent = text; headKey = ''; remeasure(); },
    setStatus(text) { if (panelDisplay) panelDisplay.hint(text); else foot!.textContent = fullWords(text); }};
}
