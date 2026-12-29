/* The Export window: export progress shows in a pop-up, as in other apps. A small native window of its own (src-tauri/src/panels.rs: a dialog, `panel-export`,
   460 x 264, centred over the main window as its child), loaded as panel.html?desktop=1&panel=export and booted here by
   src/panel-app.ts. The main window opens it once an export's file is chosen (src/desktop/export.ts exportRun); the main
   window itself never changes for an export.

   Before an export it can be open for Listen… (songs.listen, desktop_finish_listen): the loudest 20 seconds of the song
   under each finish (#export-feels), Play/Stop (#export-play), and Export (#export-write), which asks for the file with
   the feel chosen. Closing the window ends it.

   Everything it shows comes from the native side, on the state lane: the export under way (songs.export) and how the
   last one ended (songs.ended: finished with its receipt, failed with its sentence, or stopped) until it is dismissed
   (exportViewOf). Stop is desktop_export_cancel; Show in Finder is desktop_settings reveal `export`; Done dismisses the
   ending (desktop_export_dismiss) and closes the window. Return presses Done once it is over; Escape closes the window
   in any state, as its close button does. Closed while it runs, the export goes on and the main window's voice carries
   it.

   The display is the hero: the song's name and the format, one lamp bar across its width with the percent in big
   figures, the phase in words (in forms, longest first; stems say which render: "Rendering 3 of 7"), the time it has
   taken. While the instruments load (no fraction yet) a lamp travels along the bar. Under it, kit keys: Stop while it runs; when it is over, where the file went
   (exportedForms) with Show in Finder and Done; a failure's sentence and what to do next with Done (the bar dark); or
   "Stopped. Nothing was saved." with Done. Done is the primary key.

   Cost: a step of the fraction repaints the display once (one paint a frame at most, none when nothing changed: the
   display paints on the next frame and only when asked). The hooks the tests read: #export-screen (its data-state,
   data-phase, data-percent, data-hint), #export-stop, #export-reveal, #export-done, and the display's data-graphic and
   data-hint-shown. */
import {dealKit, display, h, key, result, selector, FOOT} from './kit.js';
import type {GraphicPainter, DisplayPart, PanelDisplay} from './kit.js';
import {endedForms, exportSeconds, exportViewOf, exportWindow, kindWord, percent, phaseForms, duration, FINISHES, finishWord, rememberFinish, sendExport} from '../desktop/export.js';
import type {ExportView} from '../desktop/export.js';
import {snapshot, subscribe} from '../desktop/client.js';
import {settingsBridge} from '../desktop/settings.js';
import type {ExportFinish, ExportListen, SongsState} from '../platform/protocol.generated.js';

const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');
/** The format as the window names it: WAV, AIFF…, MIDI or Stems, with its finish. */
const formatOf = (v: ExportView) => kindWord(v.kind) + (v.finish ? ' · ' + finishWord(v.finish) : '');
/** Listen… (the finishes heard before an export) speaks while no export runs past its save sheet. */
const listening = (songs: SongsState | null | undefined): ExportListen | null =>
  songs?.export && songs.export.phase !== 'choosing' ? null : songs?.listen ?? null;
/** Its excerpts still rendering, drawn as an export's progress is. */
const preparingView = (l: ExportListen): ExportView => ({state: 'running', kind: l.request.kind, name: l.request.name, phase: 'rendering', fraction: l.fraction,
  renders: null, started: null, took: null, receipt: null, message: [], id: null});
/** Ready to hear: the song and the format, and the chosen feel under them (lit while it sounds). */
function listenPainter(l: ExportListen) {
  return (g: GraphicPainter): string => {
    const lamps = g.lampRows >= 26 && g.lampCols >= 60, W = lamps ? g.lampCols : g.cols, H = lamps ? g.lampRows : g.rows;
    const text = (t: string, x: number, y: number, ink: string) => g.text(t, x, y, {face: 'small', ink, lamps});
    const format = kindWord(l.request.kind), fw = g.textWidth(format, 'small'), top = Math.max(0, Math.floor((H - 19) / 2));
    let name = l.request.name;
    while (name.length > 1 && g.textWidth(name, 'small') > W - fw - 8) name = name.slice(0, -2).trimEnd() + '…';
    text(name, 0, top, g.white);
    text(format, W - fw, top, g.ink('sound'));
    const word = finishWord(l.request.finish ?? 'asis');
    text(word, 0, top + 12, l.playing ? g.ink('on') : g.white);
    return `listen ${l.playing ? 'playing' : 'stopped'} ${word} ${lamps ? 'lamps' : 'dots'}`;
  };
}
/** The phase or the outcome in words, longest first (the graphic's line beside the figures). */
function stateWords(v: ExportView): readonly string[] {
  if (v.state === 'running') return phaseForms(v);
  if (v.state === 'finished') return ['Saved'];
  if (v.state === 'stopped') return ['Stopped'];
  return ['Not saved', 'Failed'];
}
/** The travelling lamp while it prepares: where it is now (a 1.2 s sweep, a step every 50 ms). */
const TRAVEL_MS = 1200, TRAVEL_STEP_MS = 50;

/** A sentence's longest form that wraps onto at most `most` lines of the zone's width in the small face (whole words),
    as its lines; null when none does. */
function sentence(g: GraphicPainter, forms: readonly string[], most: number): string[] | null {
  for (const form of forms) {
    const lines: string[] = [];
    for (const word of form.split(/\s+/).filter(Boolean)) {
      const next = lines.length ? lines[lines.length - 1] + ' ' + word : word;
      if (lines.length && g.textWidth(next, 'small') <= g.cols) lines[lines.length - 1] = next;
      else if (g.textWidth(word, 'small') <= g.cols) lines.push(word);
      else { lines.length = most + 1; break; }
    }
    if (lines.length && lines.length <= most) return lines;
  }
  return null;
}
/** The hero: the bar, the percent, the name and format, the phase. `travel`: the travelling lamp's place, 0–1. The bar is
    lit to the fraction while it runs and full once finished; a failed or stopped export's bar is dark (lit at the
    fraction it reached, it would read as progress). */
function painter(v: ExportView, travel: number) {
  return (g: GraphicPainter): string => {
    const white = g.white, ink = g.ink('on'), quiet = .16;
    const fraction = v.state === 'finished' ? 1 : v.state === 'running' && v.phase !== 'preparing' ? v.fraction ?? 0 : null;
    const p = v.state === 'finished' ? '100%' : v.state === 'running' && fraction != null ? percent(fraction) : '';
    const words = stateWords(v), name = v.name, format = formatOf(v);
    // Large (lamps: a reading that carries across a room) when the zone has the rows for it, else in dots.
    const lamps = g.lampRows >= 26 && g.lampCols >= 60;
    const W = lamps ? g.lampCols : g.cols, H = lamps ? g.lampRows : g.rows;
    const barH = lamps ? Math.min(5, Math.max(3, Math.floor(g.lampRows / 8))) : 3;
    const text = (t: string, x: number, y: number, o: {face?: 'micro' | 'small' | 'big'; ink?: string; alpha?: number}) => g.text(t, x, y, {...o, lamps});
    const width = (t: string, face: 'micro' | 'small' | 'big') => g.textWidth(t, face);
    // Rows, from the top of the block: the name (7), a gap, the figures' line (11), a gap, the bar.
    const block = 7 + 3 + 11 + 3 + (lamps ? barH : barH * 2), top = Math.max(0, Math.floor((H - block) / 2));
    // The name and, at the right, the format. A name too long for the lamps takes the fine dots on the same line (twice
    // as many letters); only one longer still is cut.
    const fw = width(format, 'small');
    if (!lamps || width(name, 'small') <= W - fw - 8) {
      let shown = name;
      while (shown.length > 1 && width(shown, 'small') > W - fw - 8) shown = shown.slice(0, -2).trimEnd() + '…';
      text(shown, 0, top, {face: 'small', ink: white});
    } else {
      let shown = name;
      const room = g.cols - 2 * fw - 12;
      while (shown.length > 1 && width(shown, 'small') > room) shown = shown.slice(0, -2).trimEnd() + '…';
      g.text(shown, 0, g.lampRow(top) + 3, {face: 'small', ink: white});
    }
    text(format, W - fw, top, {face: 'small', ink: g.ink('sound')});
    // The figures' line: the percent large, the phase or outcome after it, in the longest form that fits. A failure in
    // lamps says its sentence there instead, in the fine dots, on up to three lines (its longest form that does).
    const fy = top + 10;
    const said = v.state === 'failed' && lamps ? sentence(g, v.message, 3) : null;
    if (said) {
      let y = g.lampRow(top + 7) + 5;
      for (const line of said) { g.text(line, 0, y, {face: 'small', ink: g.ink('on')}); y += 9; }
    } else {
      let x = 0;
      if (p) { text(p, 0, fy, {face: 'big', ink: white}); x = width(p, 'big') + 6; }
      const word = words.find(w => x + width(w, 'small') <= W) ?? '';
      if (word) text(word, x, fy + 4, {face: 'small', ink: v.state === 'failed' ? g.ink('on') : white, alpha: v.state === 'running' ? .8 : 1});
    }
    // The bar: its whole width, lit to the fraction; while it prepares, a lamp travels along it.
    const by = fy + 11 + 3, cells: number[] = [], lit: number[] = [];
    const cols = lamps ? W : Math.floor(W / 2), rows = barH, y0 = lamps ? by : Math.floor(by / 2);
    const to = fraction == null ? -1 : Math.round(fraction * cols);
    const runner = fraction == null && v.state === 'running' ? Math.round(travel * (cols - 1)) : -99;
    for (let c = 0; c < cols; c++) for (let r = 0; r < rows; r++) {
      const on = c < to || Math.abs(c - runner) <= 1;
      (on ? lit : cells).push(c, y0 + r);
    }
    if (lamps) { g.lamps(cells, white, quiet); g.lamps(lit, ink); }
    else {
      // In dots, the bar's lamps are 2 x 2 dots, on the zone's own lamp grid (its rows from the zone's foot).
      const off = g.rows - 2 * g.lampRows;
      const at = (list: number[]) => { const out: number[] = []; for (let i = 0; i < list.length; i += 2) out.push(list[i], list[i + 1] - Math.ceil(off / 2)); return out; };
      g.lamps(at(cells), white, quiet); g.lamps(at(lit), ink);
    }
    return `export ${v.state} ${v.state === 'running' ? v.phase : ''} ${p || '-'} bar ${Math.max(0, to)}/${cols}${runner >= 0 ? ' runner ' + runner : ''}${said ? ' said ' + said.length : ''} ${lamps ? 'lamps' : 'dots'}`.replace(/\s+/g, ' ');
  };
}

/** Boot the Export window's page: the display and its keys, following the state lane. */
export function mountExportWindow(doc: Document): {element: HTMLElement} {
  const body = doc.body;
  body.classList.add('export-window-body');
  doc.title = 'Export';
  const hero: PanelDisplay = display(); hero.el.classList.add('export-hero'); hero.el.setAttribute('aria-live', 'off'); hero.el.setAttribute('data-live', '');
  const sr = h('span', 'kit-sr'); sr.setAttribute('role', 'status'); sr.setAttribute('aria-live', 'polite');
  let said = '', drawn = '', timer = 0, travelStart = performance.now(), last: ExportView | null = null, closing = false;
  /** Its words for assistive tech: the phase and how it ended (not every percent). */
  const announce = (text: string) => { if (said !== text) { said = text; sr.textContent = text; } };
  const stop = key('Stop', {run: () => { void exportWindow.stop().catch(error => announce(message(error))); }, hint: ['stops it; nothing is saved', 'nothing is saved']});
  stop.id = 'export-stop';
  const reveal = key('Show in Finder', {run: () => {
    void settingsBridge()?.reveal('export').catch(error => { hero.hint(result(message(error), 'Not found')); });
  }, hint: ['shows the file in its folder', 'the file in its folder']});
  reveal.id = 'export-reveal';
  /** Done: how it ended is dismissed (no window shows it any more), and the window closes. */
  function close(): void {
    if (closing) return; closing = true;
    const id = last && last.state !== 'running' ? last.id : null;
    void (id != null ? exportWindow.dismiss(id).catch(() => false) : Promise.resolve(false)).then(() => exportWindow.close()).catch(error => { closing = false; console.warn('The Export window did not close.', error); });
  }
  const done = key('Done', {primary: true, run: close, hint: ['closes this window', 'close']}); done.id = 'export-done';
  // Listen…: the three feels, Play/Stop, then Export.
  const say = (error: unknown) => { hero.hint(result(message(error))); announce(message(error)); };
  const feels = selector<ExportFinish>({label: 'Finish', options: FINISHES.map(value => ({value, label: finishWord(value)})),
    value: () => listening(snapshot.songs)?.request.finish ?? 'asis',
    choose: finish => { rememberFinish(finish); void exportWindow.listen({action: 'choose', finish}).catch(say); }});
  feels.el.id = 'export-feels';
  const play = key('Play', {run: () => { void exportWindow.listen({action: listening(snapshot.songs)?.playing ? 'stop' : 'play'}).catch(say); }});
  play.id = 'export-play';
  const write = key('Export', {primary: true, run: () => {
    const l = listening(snapshot.songs); if (!l) return;
    const {finish, ...request} = l.request;
    void sendExport(finish && finish !== 'asis' ? {...request, finish} : request).catch(say);
  }});
  write.id = 'export-write';
  const keys = h('div', 'export-keys', feels.el, play, write, stop, reveal, done);
  const page = h('div', 'export-page', hero.el, keys, sr); page.id = 'export-screen'; page.tabIndex = -1;
  const root = dealKit(h('div', 'kit export-window', page));
  body.append(root);
  /** The readout line: under a graphic that already names the song, the format and the phase, only the time; in the
      one-line form, all of it. */
  const big = () => hero.el.clientHeight >= FOOT.least;
  function rest(view: ExportView): DisplayPart[] {
    const time = {label: 'time', value: duration(exportSeconds(view))};
    // A finished audio file's loudness, as measured (BS.1770): a reading only.
    // Only its integrated loudness: the one readout that fits beside the line saying where the file went.
    const lufs = view.state === 'finished' ? view.receipt?.loudness : null;
    const read = lufs == null ? null : {label: 'lufs', value: lufs.toFixed(1).replace('-', '\u2212')};
    // In the window's big form it takes the time's place.
    if (big()) return [read ?? time];
    return [{label: 'song', value: view.name}, {label: 'as', value: formatOf(view)}, time, ...(read ? [read] : [])];
  }
  /** Everything it shows, from the state lane's view; the keys only when its state changed. */
  function render(): void {
    const l = listening(snapshot.songs);
    feels.el.hidden = play.hidden = write.hidden = !l;
    if (l) { renderListen(l); return; }
    const view = exportViewOf(snapshot.songs) ?? (last && last.state !== 'running' ? last : null);
    last = view;
    if (!view) { page.dataset.state = 'none'; hero.graphic(null); hero.rest([]); hero.hint(''); stop.hidden = true; reveal.hidden = true; done.hidden = false; drawn = 'none'; return; }
    const pct = view.state === 'finished' ? '100%' : view.state === 'running' && view.phase !== 'preparing' ? percent(view.fraction) : '';
    page.dataset.state = view.state; page.dataset.phase = view.state === 'running' ? view.phase : ''; page.dataset.percent = pct;
    const travel = ((performance.now() - travelStart) % TRAVEL_MS) / TRAVEL_MS;
    hero.graphic(painter(view, travel)); hero.redraw();
    hero.rest(rest(view));
    hero.hint(view.state !== 'running' ? result(...endedForms(view)) : big() ? '' : [...phaseForms(view)]);
    page.dataset.hint = view.state === 'running' ? phaseForms(view)[0] : endedForms(view)[0];
    announce(view.state === 'running' ? phaseForms(view)[0] : endedForms(view)[0]);
    if (view.state !== drawn) {
      drawn = view.state;
      const running = view.state === 'running';
      stop.hidden = !running; done.hidden = running; reveal.hidden = view.state !== 'finished';
      // Focus: the window itself while it runs (Return must not press Stop), then Done once it is over.
      (running ? page : done).focus({preventScroll: true});
    }
    tick(view);
  }
  function renderListen(l: ExportListen): void {
    clearTimeout(timer); timer = 0; last = null;
    stop.hidden = reveal.hidden = done.hidden = true;
    const state = l.message ? 'failed' : l.ready ? 'listen' : 'preparing';
    page.dataset.state = state; page.dataset.phase = ''; page.dataset.percent = l.ready ? '' : percent(l.fraction);
    hero.graphic(l.ready ? listenPainter(l) : painter(l.message ? {...preparingView(l), state: 'failed', message: [l.message]} : preparingView(l), 0)); hero.redraw();
    hero.rest([]);
    const words = l.message ? [l.message] : l.ready ? ['The loudest 20 seconds, matched in loudness.', 'Loudest 20 seconds, matched.'] : ['Getting the sound ready', 'Getting ready'];
    hero.hint(l.message ? result(l.message) : words);
    page.dataset.hint = words[0];
    announce(words[0]);
    feels.sync();
    const label = play.querySelector('.kit-label')!; label.textContent = l.playing ? 'Stop' : 'Play';
    play.disabled = !l.ready;
    if (state !== drawn) { drawn = state; (l.ready ? play : page).focus({preventScroll: true}); }
  }
  /** The clock (each second) and the travelling lamp (while it prepares), only while the window is in view. */
  function tick(view: ExportView): void {
    clearTimeout(timer); timer = 0;
    if (view.state !== 'running' || doc.visibilityState === 'hidden') return;
    const preparing = view.phase === 'preparing' && view.fraction == null;
    const since = view.started == null ? 0 : Date.now() - view.started;
    timer = window.setTimeout(render, preparing ? TRAVEL_STEP_MS : 1000 - (since % 1000) + 5);
  }
  // A state lane poll that changed nothing the window shows draws nothing (the display paints only when asked).
  let seen = '';
  subscribe(s => {
    const key = JSON.stringify([s.songs?.export ?? null, s.songs?.ended ?? null, s.songs?.listen ?? null]);
    if (key === seen) return; seen = key; render();
  });
  doc.addEventListener('visibilitychange', () => { if (last) tick(last); });
  // Return presses Done once it is over; Escape closes the window in any state (closed while it runs, the export goes
  // on). Never a bare printable key.
  doc.addEventListener('keydown', event => {
    // ⌘R is never the webview's reload here either.
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'r') { event.preventDefault(); return; }
    if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
    if (event.key === 'Escape') { event.preventDefault(); close(); }
    else if (event.key === 'Enter' && !done.hidden && (doc.activeElement === done || !(doc.activeElement instanceof HTMLButtonElement))) { event.preventDefault(); close(); }
  });
  render();
  return {element: root};
}
