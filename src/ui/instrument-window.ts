/* The instrument window (docs/ui-pass/DIRECTION.md, the desktop rule: progress screens are pop-up windows): making an
   instrument from a recording, in a small native window of its own, built as the Export window is
   (src-tauri/src/panels.rs: a dialog, `panel-instrument`, 460 x 264, centred over the main window as its child), loaded
   as panel.html?desktop=1&panel=instrument and booted by src/panel-app.ts. The main window opens it as a capture begins
   (src/desktop/make.ts: Sound's "New instrument…", or a recording dropped on the main window).

   Everything it shows comes from the native side, on the state lane (instrumentCapture: captureViewOf). The display is
   the hero, in the Export window's form and casing (the same classes): the recording's name; the step in words (in
   forms); one lamp bar across its width, where a lamp travels while it works (the capture reports no fraction); the
   time it has taken. Made: the new instrument's name, the bar lit, and Done (it is then the chosen instrument in Sound
   → Custom, as before). Failed: "Not made", the bar dark, make.rs's sentence (the reason and what to do next) on the
   display's line, and Done. Done,
   Return (once it is over), Escape and the window's close button close it; closed while it works, the capture goes on
   and the main window's voice carries it. The hooks the tests read: #instrument-screen (data-state, data-step,
   data-hint), #instrument-done. */
import {dealKit, display, h, key, result, FOOT} from './kit.js';
import type {GraphicPainter, DisplayPart, PanelDisplay} from './kit.js';
import {captureViewOf, instrumentWindow, STEP_WORDS} from '../desktop/make.js';
import type {CaptureView} from '../desktop/make.js';
import {duration} from '../desktop/export.js';
import {snapshot, subscribe} from '../desktop/client.js';

const TRAVEL_MS = 1200, TRAVEL_STEP_MS = 50;
const seconds = (v: CaptureView, now = Date.now()) => v.started == null ? 0 : Math.max(0, now - v.started) / 1000;
/** Words over the bar: the step while it works, else how it ended. */
function stateWords(v: CaptureView): readonly string[] {
  if (v.state === 'running') return STEP_WORDS[v.step];
  return v.state === 'made' ? ['Made', 'Made'] : ['Not made', 'Failed'];
}
/** The hero: the name, the words, the bar (lit when made, dark when failed, a travelling lamp while it works). */
function painter(v: CaptureView, travel: number) {
  return (g: GraphicPainter): string => {
    const white = g.white, ink = g.ink('on'), quiet = .16;
    const lamps = g.lampRows >= 26 && g.lampCols >= 60;
    const W = lamps ? g.lampCols : g.cols, H = lamps ? g.lampRows : g.rows;
    const barH = lamps ? Math.min(5, Math.max(3, Math.floor(g.lampRows / 8))) : 3;
    const text = (t: string, x: number, y: number, o: {face?: 'micro' | 'small' | 'big'; ink?: string; alpha?: number}) => g.text(t, x, y, {...o, lamps});
    const width = (t: string, face: 'micro' | 'small' | 'big') => g.textWidth(t, face);
    const block = 7 + 3 + 11 + 3 + (lamps ? barH : barH * 2), top = Math.max(0, Math.floor((H - block) / 2));
    // The name: the recording's while it works, the instrument's once made.
    let shown = v.state === 'made' && v.made ? v.made : v.name;
    while (shown.length > 1 && width(shown, 'small') > W) shown = shown.slice(0, -2).trimEnd() + '…';
    text(shown, 0, top, {face: 'small', ink: white});
    const fy = top + 10;
    // A failure's sentence is the display's hint line (said once): the hero says "Not made".
    const said: string[] | null = null;
    {
      const word = stateWords(v).find(w => width(w, 'small') <= W) ?? '';
      if (word) text(word, 0, fy + 4, {face: 'small', ink: v.state === 'failed' ? ink : white, alpha: v.state === 'running' ? .8 : 1});
    }
    const by = fy + 11 + 3, cells: number[] = [], lit: number[] = [];
    const cols = lamps ? W : Math.floor(W / 2), rows = barH, y0 = lamps ? by : Math.floor(by / 2);
    const to = v.state === 'made' ? cols : -1;
    const runner = v.state === 'running' ? Math.round(travel * (cols - 1)) : -99;
    for (let c = 0; c < cols; c++) for (let r = 0; r < rows; r++) (c < to || Math.abs(c - runner) <= 1 ? lit : cells).push(c, y0 + r);
    if (lamps) { g.lamps(cells, white, quiet); g.lamps(lit, ink); }
    else {
      const off = g.rows - 2 * g.lampRows;
      const at = (list: number[]) => { const out: number[] = []; for (let i = 0; i < list.length; i += 2) out.push(list[i], list[i + 1] - Math.ceil(off / 2)); return out; };
      g.lamps(at(cells), white, quiet); g.lamps(at(lit), ink);
    }
    return `instrument ${v.state} ${v.state === 'running' ? v.step : ''} bar ${Math.max(0, to)}/${cols}${runner >= 0 ? ' runner ' + runner : ''} ${lamps ? 'lamps' : 'dots'}`.replace(/\s+/g, ' ');
  };
}

/** Boot the instrument window's page: the display and Done, following the state lane. */
export function mountInstrumentWindow(doc: Document): {element: HTMLElement} {
  const body = doc.body;
  body.classList.add('export-window-body', 'instrument-window-body');
  doc.title = 'New instrument';
  const hero: PanelDisplay = display(); hero.el.classList.add('export-hero'); hero.el.setAttribute('aria-live', 'off'); hero.el.setAttribute('data-live', '');
  const sr = h('span', 'kit-sr'); sr.setAttribute('role', 'status'); sr.setAttribute('aria-live', 'polite');
  let said = '', drawn = '', timer = 0, closing = false, last: CaptureView | null = null;
  const travelStart = performance.now();
  const announce = (text: string) => { if (said !== text) { said = text; sr.textContent = text; } };
  function close(): void {
    if (closing) return; closing = true;
    void instrumentWindow.close().catch(error => { closing = false; console.warn('The instrument window did not close.', error); });
  }
  const done = key('Done', {primary: true, run: close, hint: ['closes this window', 'close']}); done.id = 'instrument-done';
  const keys = h('div', 'export-keys', done);
  const page = h('div', 'export-page instrument-page', hero.el, keys, sr); page.id = 'instrument-screen'; page.tabIndex = -1;
  const root = dealKit(h('div', 'kit export-window instrument-window', page));
  body.append(root);
  const big = () => hero.el.clientHeight >= FOOT.least;
  function rest(v: CaptureView): DisplayPart[] {
    const time = {label: 'time', value: duration(seconds(v))};
    return big() ? [time] : [{label: 'from', value: v.name}, time];
  }
  /** What it says once it is over, in forms. */
  const endedForms = (v: CaptureView): string[] => v.state === 'made'
    ? [...new Set(['Made ' + (v.made || v.name) + '. It plays now: Sound → Custom.', 'Made ' + (v.made || v.name) + '. It plays now.', 'Made ' + (v.made || v.name)])]
    : [...new Set([v.line, v.line.split(/(?<=[.!?])\s/)[0], 'Not made'])];
  function render(): void {
    const view = captureViewOf(snapshot.instrumentCapture) ?? last;
    last = view;
    if (!view) { page.dataset.state = 'none'; hero.graphic(null); hero.rest([]); hero.hint(''); done.hidden = false; drawn = 'none'; return; }
    page.dataset.state = view.state; page.dataset.step = view.state === 'running' ? view.step : '';
    const travel = ((performance.now() - travelStart) % TRAVEL_MS) / TRAVEL_MS;
    hero.graphic(painter(view, travel)); hero.redraw();
    hero.rest(rest(view));
    hero.hint(view.state !== 'running' ? result(...endedForms(view)) : big() ? '' : [...STEP_WORDS[view.step]]);
    page.dataset.hint = view.state === 'running' ? STEP_WORDS[view.step][0] : endedForms(view)[0];
    announce(view.state === 'running' ? STEP_WORDS[view.step][0] : endedForms(view)[0]);
    if (view.state !== drawn) {
      drawn = view.state;
      done.hidden = view.state === 'running';
      (view.state === 'running' ? page : done).focus({preventScroll: true});
    }
    clearTimeout(timer); timer = 0;
    if (view.state === 'running' && doc.visibilityState !== 'hidden') timer = window.setTimeout(render, TRAVEL_STEP_MS);
  }
  let seen = '';
  subscribe(s => {
    const c = s.instrumentCapture, k = JSON.stringify(c ? [c.name, c.working, c.step, c.started, c.outcome, c.made, c.line] : null);
    if (k === seen) return; seen = k; render();
  });
  doc.addEventListener('visibilitychange', () => { if (last?.state === 'running') render(); });
  doc.addEventListener('keydown', event => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'r') { event.preventDefault(); return; }
    if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
    if (event.key === 'Escape') { event.preventDefault(); close(); }
    else if (event.key === 'Enter' && !done.hidden && (doc.activeElement === done || !(doc.activeElement instanceof HTMLButtonElement))) { event.preventDefault(); close(); }
  });
  render();
  return {element: root};
}
