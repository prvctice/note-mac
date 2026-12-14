/* The Visual panel (DIRECTION.md, The Visual panel; the owner, 2026-11-13: "the visual menu seems a bit out of place being
   the only one that doesn't open from the side"): the scenes, and beside them the chosen scene's own choices (its look
   and its subject), docked in the split view (side-panel.ts) on the desktop and the website, and popped out into a window
   of its own on the desktop. It replaces the scene tray that rose into the keyboard's slot.

   Its state is the main window's scene shell's (src/ui/scene-shell.ts, the `visual` source): the catalogue in its order
   (scene-catalog.ts ORDER), the scene on screen, its looks and subject and which are chosen. Docked, the panel reads that
   source directly; in its own window (src/panel-app.ts) the same view reads it over the panel bridge (panel-bridge.ts,
   'visual': src/app.ts serves it), and a choice made there is run by the main window's shell, so the scene beside or
   behind it changes at once and both windows show the same thing.

   As built (no visuals sent first: "just build it"), in the kit's list language, as Sound is:
     - the list: one kit row per scene, its name; the scene on screen is the lit row (its lamp and name in the ink). A
       row chosen switches the scene at once (a film recording asks first, as the tray did). The list takes the room
       first, always: its column runs the body's height and scrolls in itself with its cue when it cannot show whole
       (data-want); narrow (under TWO_FROM inside), the list stands whole over the choices and the body scrolls.
     - beside it, past a hairline, the chosen scene's name over its choices: Look (a selector) and its subject (a
       selector under the subject's own label: Floating, Dancers, Shape, Centre). A scene with neither (Signal,
       Living Garden) shows its picture alone; only assistive tech is told it has nothing to choose.
     - the display: `visual` the scene's name, `look`, and the subject; while a row or key is touched it names it. Where
       the room is left over once the list shows whole (its own window), the display grows a picture of the scene's
       poster in lamps of the deal's visual ink.
   No words describe a scene (the owner, 2026-11-11: "They don't make any sense anymore").

   Hooks the tests read: the view is .vis-view (data-layout two | stack); each row's button carries data-scene-id and
   aria-pressed; the selectors are .vis-look and .vis-subject (kit selectors: role radio, aria-checked). */
import type {SidePanel, PanelContext} from '../side-panel.js';
import {h, row, selector, section, labelled, scroller, reports, list as kitList, SCREEN_PITCH} from '../kit.js';
import type {DisplayPart} from '../kit.js';
import {bridgeClient} from '../panel-bridge.js';
import {paint, paintField, UNLIT} from '../display-motion.js';
import {NoteDeal} from '../note-deal.js';

declare module '../side-panel.js' {
  interface SidePanelIds { visual: true }
}

/** One scene of the catalogue, as the panel shows it. */
export interface VisualScene { readonly id: string; readonly name: string; readonly poster: string }
/** The scene shell's state for the panel (plain JSON: it crosses the panel bridge). */
export interface VisualState {
  readonly scenes: readonly VisualScene[];
  /** The scene on screen. */
  readonly scene: string;
  readonly looks: readonly {readonly id: string; readonly name: string}[];
  /** The chosen look (null: the scene's values match none of them, or it has none). */
  readonly look: string | null;
  readonly subject: {readonly label: string; readonly options: readonly {readonly value: string; readonly label: string}[]} | null;
  readonly subjectValue: string | null;
}
/** Where the panel reads and sends: the scene shell in the main window, the bridge in a window of its own. */
export interface VisualSource {
  state(): VisualState | null;
  subscribe(fn: () => void): () => void;
  /** Switch to a scene. */
  choose(id: string): void;
  look(id: string): void;
  subject(value: string): void;
}

/** The main window's source over the panel bridge (a popped-out Visual panel's window). */
export function remoteVisual(): VisualSource {
  const b = bridgeClient<VisualState>('visual');
  return {
    state: () => b.state(),
    subscribe(fn) { return b.subscribe(() => fn()); },
    choose(id) { b.ask('choose', id); },
    look(id) { b.ask('look', id); },
    subject(value) { b.ask('subject', value); },
  };
}

// ===== The scene's picture: its poster on a screen in lamps of the deal's visual ink (the old tray's posters, said in
// the faceplate's language: the machine shows what the scene looks like). Each lamp's light is the poster's brightness
// there, cover-fitted to the screen; the unlit grid under it as on every screen. It shows the scene under the pointer or
// focus in the list (a look before choosing), else the one on screen. Read once per poster and size; painted only when
// either changes, never per frame.
const posters = new Map<string, HTMLImageElement>();
function posterImage(src: string, loaded: () => void): HTMLImageElement | null {
  let img = posters.get(src);
  if (!img) { img = new Image(); img.decoding = 'async'; img.src = src; posters.set(src, img); }
  if (img.complete && img.naturalWidth) return img;
  img.addEventListener('load', loaded, {once: true});
  return null;
}
/** The poster's light per lamp (cols × rows), row by row: 0 (dark) to 1. */
function posterLight(img: HTMLImageElement, cols: number, rows: number): Float32Array | null {
  const c = document.createElement('canvas'); c.width = cols; c.height = rows;
  const x = c.getContext('2d', {willReadFrequently: true}); if (!x) return null;
  const s = Math.max(cols / img.naturalWidth, rows / img.naturalHeight), w = img.naturalWidth * s, hh = img.naturalHeight * s;
  x.drawImage(img, (cols - w) / 2, (rows - hh) / 2, w, hh);
  let data: Uint8ClampedArray;
  try { data = x.getImageData(0, 0, cols, rows).data; } catch (_) { return null; }
  const out = new Float32Array(cols * rows);
  for (let i = 0; i < out.length; i++) out[i] = (0.2126 * data[i * 4] + 0.7152 * data[i * 4 + 1] + 0.0722 * data[i * 4 + 2]) / 255;
  // Its own range (the 4th to the 98th percentile) spread over the lamps' light, so a dim poster still shows its shapes;
  // a pale one (Ink's paper) is read the other way round, its drawing lit on the dark screen, never a solid block.
  const sorted = Float32Array.from(out).sort(), lo = sorted[Math.floor(sorted.length * .04)], hi = sorted[Math.floor(sorted.length * .98)];
  const mean = out.reduce((a, v) => a + v, 0) / out.length, pale = mean > .55, span = Math.max(.08, hi - lo);
  for (let i = 0; i < out.length; i++) { const v = Math.min(1, Math.max(0, (out[i] - lo) / span)); out[i] = pale ? 1 - v : v; }
  return out;
}
/** The screen: a #141414 window the column's width, the poster in lamps (4 px: two of the screen's dots). */
function posterScreen(): {el: HTMLElement; show(src: string): void; resize(): void; readonly shown: string} {
  const el = h('div', 'kit-screen vis-screen'); el.dataset.kit = 'screen'; el.setAttribute('aria-hidden', 'true');
  const c = document.createElement('canvas') as HTMLCanvasElement & {kitRepaint?: () => void}; c.className = 'kit-mx'; el.append(c);
  let src = '', drawn = '', asked = 0;
  const print = () => {
    asked = 0;
    const W = el.clientWidth, H = el.clientHeight; if (!W || !H || !src) return;
    const d = Math.max(1, Math.round(globalThis.devicePixelRatio || 1)), P = SCREEN_PITCH * d;
    const cols = Math.floor(W / SCREEN_PITCH), rows = Math.floor(H / SCREEN_PITCH), m = 6;
    const lc = Math.floor((cols - 2 * m) / 2), lr = Math.floor((rows - 2 * m) / 2);
    if (lc < 8 || lr < 6) return;
    const img = posterImage(src, () => { drawn = ''; ask(); }); if (!img) return;
    const key = [src, W, H, d, getComputedStyle(el).getPropertyValue('--deal-visual')].join(' ');
    if (key === drawn) return;
    const light = posterLight(img, lc, lr); if (!light) return;
    if (c.width !== W * d || c.height !== H * d) { c.width = W * d; c.height = H * d; }
    c.style.width = W + 'px'; c.style.height = H + 'px';
    const ctx = c.getContext('2d'); if (!ctx) return;
    ctx.clearRect(0, 0, c.width, c.height);
    const ox = Math.round((W - cols * SCREEN_PITCH) / 2) * d, oy = Math.round((H - rows * SCREEN_PITCH) / 2) * d;
    // Lamps lit where the poster has light (the darkest stay unlit), brighter where it is brighter.
    const cells: number[] = [], alpha: number[] = [], lit: number[] = [];
    for (let r = 0; r < lr; r++) for (let k = 0; k < lc; k++) {
      const y = light[r * lc + k]; if (y < .16) continue;
      cells.push(k, r); alpha.push(Math.min(.92, .1 + Math.pow((y - .16) / .84, 1.3) * .85));
      const cc = m + 2 * k, rr = m + 2 * r; lit.push(cc, rr, cc + 1, rr, cc, rr + 1, cc + 1, rr + 1);
    }
    paintField(ctx, cols, rows, lit, NoteDeal.INK.white, UNLIT, ox, oy, P);
    const ink = getComputedStyle(el).getPropertyValue('--deal-visual').trim() || NoteDeal.INK.white;
    paint(ctx, [{dots: cells, ink, alpha, quiet: false}], ox + m * P, oy + m * P, 2 * P, 1);
    drawn = key; el.dataset.poster = src.replace(/^.*\//, '').replace(/\?.*$/, '');
  };
  const ask = () => { if (!asked) asked = requestAnimationFrame(print); };
  // A deal or pixel-ratio change reprints every dot grid (kit.ts repaintAll).
  c.kitRepaint = () => { drawn = ''; ask(); };
  if (typeof ResizeObserver === 'function') new ResizeObserver(ask).observe(el);
  return {el, get shown() { return src; }, show(next) { if (next === src) return; src = next; ask(); }, resize: ask};
}

/** The layout's measures (px): the list's column (its least in a smaller panel), the width from which the list and the
    choices stand side by side. */
const LIST_W = 208, LIST_LEAST = 160, TWO_FROM = 440, SCREEN_LEAST = 96;

export interface VisualView {
  readonly el: HTMLElement;
  rest(): DisplayPart[];
  onChange(fn: () => void): () => void;
  /** Lay out the columns for the room there is. */
  fit(): void;
  /** Bring the lit row into the list's view. */
  reveal(): void;
  /** Stop following the source. */
  dispose(): void;
}

/** Build the view over a source (each mount builds its own: the panel is cheap and the source is the owner). */
export function buildVisualView(source: VisualSource): VisualView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  let state = source.state();

  // ===== The list: a row per scene, in a column of its own that scrolls inside itself.
  const box = scroller({lines: '.kit-row'});
  const listSection = section('Visuals', box.el); listSection.classList.add('vis-list-col');
  let rows: {id: string; sync(): void}[] = [], drawnScenes = '';
  function drawRows(): void {
    const scenes = state?.scenes || [], ids = scenes.map(s => s.id + ':' + s.name).join('|');
    if (ids === drawnScenes) { for (const r of rows) r.sync(); return; }
    drawnScenes = ids;
    const made = scenes.map(scene => {
      const r = row({name: scene.name, lit: () => state?.scene === scene.id, choose: () => { source.choose(scene.id); }});
      const main = r.el.querySelector<HTMLButtonElement>('button.main')!;
      main.dataset.sceneId = scene.id; main.setAttribute('aria-label', scene.name);
      // Touched, a row reads as the Display's part does: "visual" over the scene's name (after the row's own report).
      reports(main, () => ({label: 'visual', value: scene.name}));
      r.el.classList.add('vis-row'); r.el.dataset.sceneId = scene.id;
      return {id: scene.id, el: r.el, sync: r.sync};
    });
    rows = made;
    const l = kitList(made, {label: 'Visuals'}); l.classList.add('vis-list');
    box.body.replaceChildren(l);
    requestAnimationFrame(() => box.fit());
  }

  // ===== The choices: the chosen scene's name over its Look and its subject, then its picture on a screen.
  // Side by side they are a column of their own that scrolls in itself where the body is too short for them (one scroller
  // per column: the body itself never scrolls then); stacked, they stand whole under the list.
  const screen = posterScreen(), choices = h('div', 'vis-choices');
  const ownBox = scroller({lines: '.kit-sel, .kit-ctl > .lab, .vis-none'});
  ownBox.body.append(choices, screen.el);
  const own = section('', ownBox.el); own.classList.add('vis-own-col');
  const ownTitle = own.querySelector('.sh') as HTMLElement;
  // The picture is the scene under the pointer or focus in the list, else the one on screen.
  let pointed: string | null = null;
  const posterOf = (id: string | null) => state?.scenes.find(x => x.id === id)?.poster || '';
  const showPoster = () => { screen.show(posterOf(pointed) || posterOf(state?.scene ?? null)); };
  const rowOf = (t: EventTarget | null | undefined) => (t as Element | null)?.closest?.<HTMLElement>('.vis-row')?.dataset.sceneId ?? null;
  const point = (id: string | null) => { if (id !== pointed) { pointed = id; showPoster(); } };
  // The pointer first, then focus: leaving the list with the pointer gives the picture back to the focused row, if any.
  box.body.addEventListener('pointerover', e => point(rowOf(e.target)));
  box.body.addEventListener('pointerleave', () => point(box.body.contains(document.activeElement) ? rowOf(document.activeElement) : null));
  box.body.addEventListener('focusin', e => { if (!box.body.matches(':hover')) point(rowOf(e.target)); });
  box.body.addEventListener('focusout', e => { if (!box.body.matches(':hover')) point(rowOf(e.relatedTarget)); });
  let drawnChoices = '', look: ReturnType<typeof selector<string>> | null = null, subject: ReturnType<typeof selector<string>> | null = null;
  function drawChoices(): void {
    if (!state) { choices.replaceChildren(); return; }
    const name = state.scenes.find(s => s.id === state!.scene)?.name || '';
    const key = [state.scene, state.looks.map(l => l.id + ':' + l.name).join(','), state.subject ? state.subject.label + ':' + state.subject.options.map(o => o.value + '=' + o.label).join(',') : ''].join('|');
    ownTitle.textContent = name;
    if (key !== drawnChoices) {
      drawnChoices = key;
      look = state.looks.length ? selector<string>({label: 'Look', options: state.looks.map(l => ({value: l.id, label: l.name})), stack: 'auto',
        value: () => state?.look ?? '', choose: v => { source.look(v); }}) : null;
      subject = state.subject ? selector<string>({label: state.subject.label, options: state.subject.options.map(o => ({value: o.value, label: o.label})), stack: 'auto',
        value: () => state?.subjectValue ?? '', choose: v => { source.subject(v); }}) : null;
      const parts: HTMLElement[] = [];
      if (look) { look.el.classList.add('vis-look'); parts.push(labelled('Look', look.el)); }
      if (subject && state.subject) { subject.el.classList.add('vis-subject'); parts.push(labelled(state.subject.label, subject.el)); }
      // Nothing to choose (Signal, Living Garden: the owner's, 2026-11-14): the picture alone, said only to assistive tech.
      if (!parts.length) parts.push(h('p', 'vis-none kit-sr', name + ' has nothing to choose.'));
      choices.replaceChildren(...parts);
    }
    look?.sync(); subject?.sync();
  }

  const cols = h('div', 'vis-cols', listSection, h('i', 'col-rule'), own);
  const el = h('div', 'pg vis-view', cols);

  // ===== The layout (DIRECTION.md, Short panels; The list takes the room first, always).
  //   two     the list in its column (scrolling inside it), past a hairline the choices at the column's width.
  //   stack   a narrow panel (under TWO_FROM inside): the list whole, then the choices; the body is the one scroller.
  // The page says the height its list needs whole (data-want) so the shell gives it that before the display's picture,
  // and its tall height (data-tall: the list whole with its label, or the choices if taller) so it knows when it is short.
  let laidOut = '';
  function fit(): void {
    if (!el.isConnected || !el.clientWidth) return;
    const cs = getComputedStyle(el), W = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    const two = W >= TWO_FROM, shortShell = !!el.closest('.kit-shell.short');
    const listW = !two ? 0 : W >= 600 ? LIST_W : Math.max(LIST_LEAST, Math.min(LIST_W, Math.round(W * .36)));
    const list = box.body.firstElementChild as HTMLElement | null, lcs = getComputedStyle(box.body);
    const need = list ? list.offsetHeight + parseFloat(lcs.paddingTop) + parseFloat(lcs.paddingBottom) : 0;
    // The list's own need, side by side: the page's height with every row in view (measured on the column's box, not its
    // view: the view is trimmed to a whole row while it scrolls).
    const want = two && box.el.clientHeight && need ? Math.ceil(el.clientHeight - box.el.clientHeight + need) : 0;
    // Tall: the page's top padding (20, and 4 of air), the list's label (16 + 8 + its rule + 16) and the whole list at its
    // tall rows (its column runs through the foot padding), or the choices' column if that is taller.
    const rowsN = state?.scenes.length || 0, tallList = 24 + 41 + rowsN * 40 + Math.max(0, rowsN - 1) * 2;
    const tall = two ? Math.max(tallList, 24 + 41 + choices.offsetHeight + 24) : 0;
    const key = [two, listW, want, tall, shortShell].join(' ');
    if (key !== laidOut) {
      laidOut = key;
      el.dataset.layout = two ? 'two' : 'stack'; el.classList.toggle('two', two);
      el.style.setProperty('--vis-list-w', listW + 'px');
      if (tall) el.dataset.tall = String(tall); else delete el.dataset.tall;
      if (want) el.dataset.want = String(want); else delete el.dataset.want;
    }
    // The screen takes what the column leaves under the choices, at most 1.6 times as wide as tall and never less than
    // SCREEN_LEAST (else it steps out); stacked, the column's width at 16:10.
    const cw = choices.clientWidth;
    // Side by side: under the choices (16 between), down to the column's foot.
    const sh = two ? Math.min(ownBox.el.clientHeight - choices.offsetHeight - 16, Math.round(cw / 1.6)) : Math.round(cw / 1.6);
    const showScreen = sh >= SCREEN_LEAST && cw >= 160;
    screen.el.hidden = !showScreen;
    if (showScreen && screen.el.style.height !== sh + 'px') screen.el.style.height = Math.floor(sh) + 'px';
    // Short with room to spare (DIRECTION.md, Short panels): the list's rows grow back toward their tall 40 to fill their
    // column before anything else, and stop there; short of room they keep the dense 32 and the list scrolls.
    const n = state?.scenes.length || 0, rowH = two && shortShell && n ? Math.max(32, Math.min(40, Math.floor((box.el.clientHeight - 2 * (n - 1)) / n))) : 0;
    const rowWas = el.style.getPropertyValue('--vis-row-h'), rowNow = rowH ? rowH + 'px' : '';
    if (rowWas !== rowNow) { if (rowNow) el.style.setProperty('--vis-row-h', rowNow); else el.style.removeProperty('--vis-row-h'); }
    box.fit(); ownBox.fit();
    keepLitInView();
  }
  /** The lit row stays in the list's view as the list's room changes or another scene is chosen (MIDI, the other window):
      the list scrolls just enough (its own box only), never against a scroll of the player's since. */
  function keepLitInView(): void {
    const r = box.body.querySelector<HTMLElement>('.vis-row.lit'), v = box.body; if (!r || v.scrollHeight <= v.clientHeight + 1) return;
    const at = (e: Element) => e.getBoundingClientRect().top - v.getBoundingClientRect().top + v.scrollTop;
    const top = at(r), bottom = top + r.offsetHeight, view = v.clientHeight;
    // Scrolled by whole rows: the view starts on a row's top, never on a cut row (a focus or a travelling frame may
    // have left it between two).
    const tops = [...box.body.querySelectorAll<HTMLElement>('.vis-row')].map(at), first = tops[0] ?? 0;
    let to = v.scrollTop;
    if (top < to) to = top; else if (bottom > to + view) to = tops.find(t => t >= bottom - view - 1) ?? top;
    if (to > first + 1) { const whole = [...tops].reverse().find(t => t <= to + 1) ?? first; to = bottom <= whole + view + 1 ? whole : tops.find(t => t > to) ?? to; }
    else to = 0;
    if (Math.abs(v.scrollTop - to) > .5) v.scrollTop = to;
    box.thumbs();
  }
  const ro = new ResizeObserver(() => fit()); ro.observe(el);
  const roList = new ResizeObserver(() => requestAnimationFrame(fit)); roList.observe(box.body);

  function render(): void {
    state = source.state();
    drawRows(); drawChoices(); showPoster(); changed();
    requestAnimationFrame(fit);
  }
  const off = source.subscribe(render);
  render();

  const sceneName = () => state?.scenes.find(s => s.id === state!.scene)?.name || '';
  return {el, fit,
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    reveal() { keepLitInView(); },
    rest() {
      if (!state) return [];
      const lookName = state.looks.find(l => l.id === state!.look)?.name, option = state.subject?.options.find(o => o.value === state!.subjectValue);
      return [{label: 'visual', value: sceneName(), ink: 'visual'},
        ...(lookName ? [{label: 'look', value: lookName}] : []),
        ...(state.subject && option ? [{label: state.subject.label.toLowerCase(), value: option.label}] : [])];
    },
    dispose() { off(); ro.disconnect(); roList.disconnect(); listeners.clear(); }};
}

/** The Visual panel over its source (the scene shell's in the main window; remoteVisual() in a window of its own). */
export function visualPanel(_doc: Document, source: VisualSource): SidePanel {
  let ctx: PanelContext | null = null, view: VisualView | null = null, offChange: (() => void) | null = null;
  const show = (): void => {
    if (!ctx || !view) return;
    ctx.display?.rest(view.rest());
  };
  return {
    id: 'visual', title: 'Visual',
    // Opened from a press, focus goes to the scene on screen's row.
    focusRoot: () => view?.el.querySelector<HTMLElement>('.vis-row.lit > button.main') || null,
    mount(root, context) {
      ctx = context || null;
      view = buildVisualView(source);
      root.append(view.el);
      offChange = view.onChange(show);
      const v = view;
      show();
      requestAnimationFrame(() => { v.fit(); v.reveal(); });
    },
    unmount() {
      offChange?.(); offChange = null;
      view?.dispose(); view = null; ctx = null;
    },
  };
}
