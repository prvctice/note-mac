/* The Sound panel: the instrument, and beside it that instrument's own controls, docked in
   the split view (side-panel.ts) on the desktop and the website, and popped out into a window of its own on the desktop.
   Its state is the main window's: in a window the same view is built in that window's page and driven by the same
   controller over the main window's served state (src/ui/panels/controls-bridge.ts).

   The view is built once, as this module is evaluated, which src/app.ts does before ./core/main.js, and waits in the
   hidden, inert #panel-park (play-panel.ts makes it) until the panel mounts; unmount() moves it back, so every
   getElementById keeps finding the ids the instrument's own modules have always read and written
   (sound-controls.ts, sound-pad.ts, main.js, message-line.ts). The kit controls carry those ids:
     #instrument-buttons   the choice of instrument (sound-controls' segmented() hands it to kitChoice): a list of kit
                           rows, the stock suite (or the website's built-ins) first, then the library's own; the lit row
                           is the one chosen. Each row's button keeps data-value, aria-label and aria-pressed.
     #set-attack, #set-release, #set-brightness, #set-reverb, #set-k1, #set-k2, #set-k3, #set-glide, #set-volume
                           the native ranges, each kept inside a standing knob (knobForRange) in a .panel-row that
                           sound-controls hides when the instrument has no such control; their -val readouts (hidden)
                           are the knobs' printed values, and k1..k3 and glide take their names from the row's <label>.
     #organ-registration-row, #organ-chorus-row, #rotary-row and their -buttons
                           selectors, shown only for an instrument that has them.
     #sound-pad (#sound-pad-surface), #sound-square (#sound-square-plane)
                           the instrument's pad (sound-pad.ts draws and drives it) and the capture square.
     #mute-buttons         the Mute latch, carried into the panel's head while it shows; on the website the head also
                           holds #sound-devices, the door to Audio & MIDI (audio-midi-panel.ts).
     #instrument-description, #instrument-status
                           lines kept as text: the description is the display's hint; the status is message-line's.
   The display reads out `sound` and the instrument, then each of its knobs by name; a touched control names itself
   (the pad reads both axes). */
import {NoteDeal} from '../note-deal.js';
import type {SidePanel, PanelContext} from '../side-panel.js';
import {webKeyResponse} from './controller-settings.js';
import {h, key, iconKey, latch, selector, knobForRange, section, row, scroller, reports, openMenu} from '../kit.js';
import {listFolder, type ListFolder} from '../list-folder.js';
import {familyMenu, navigateFamilies, type FamilyMenu} from '../family-menu.js';
import {instrumentItems} from '../../desktop/instrument-files.js';
import {chooseRecording} from '../../desktop/make.js';
import {settingsBridge} from '../../desktop/settings.js';
import {NoteStorage} from '../../core/storage.js';
import {toast, dismiss} from '../notify.js';
import {desktop, desktopStatus} from '../../desktop/client.js';
import {desktopCapabilities} from '../../desktop/capabilities.js';
import type {DisplayPart, MenuItem, Option} from '../kit.js';
import type {ChoiceOption, SoundPadModel, PlayerControlView} from '../sound-controls.js';
import {readoutValue, levelFromText, LEVEL_FLOOR_DB, LEVEL_TOP_DB} from '../sound-controls.js';
import {NoteInstruments} from '../../audio/audio-instruments.js';
import type {GraphicPainter} from '../kit.js';
import {footLive, ticker, fill, hline, word, dbShare} from './foot-live.js';
import {trackChannel} from '../../core/tracks.js';
import {FOLLOWS, laneNow} from '../automation.js';

// ===== The foot screen: the instrument's level over the last four seconds, from the armed track's
// strip meter (the mixer's RMS, sampled twenty times a second while Sound is docked), a lamp column a sample in the
// sound ink over a faint fill, the loudest of them held as a line. The four seconds run the whole width of the screen,
// each sample a column or a few (the pad's position is on the pad itself; the touched control's line names it).
const HISTORY = 80;
const heard: number[] = [];
function soundLevel(g: GraphicPainter): string {
  const W = g.lampCols, H = g.lampRows, ink = g.ink('sound'), G = Math.max(8, Math.min(H - 4, 40)), y0 = H - G;
  if (W < 60 || H < 12) return 'none';
  const n = W, list = heard.slice(-HISTORY), off = HISTORY - list.length, col = (i: number) => Math.floor(i * n / HISTORY);
  // The history: the newest sample at the right of its field, sample i over columns col(i) … col(i + 1) − 1.
  const body: number[] = [], tops: number[] = [];
  let loud = -Infinity;
  list.forEach((db, i) => {
    loud = Math.max(loud, db); const h = Math.round(dbShare(db) * G); if (h < 1) return;
    const c0 = col(off + i), c1 = col(off + i + 1);
    for (let c = c0; c < c1; c++) { tops.push(c, y0 + G - h); fill(body, c, y0 + G - h + 1, 1, h - 1); }
  });
  g.lamps(hline([], 0, H - 1, n, 2), g.white, .14);
  g.lamps(body, ink, .22); g.lamps(tops, ink);
  if (Number.isFinite(loud) && loud > -48) {
    const y = y0 + G - Math.round(dbShare(loud) * G);
    g.lamps(hline([], 0, y - 1, n, 2), g.white, .45);
    word(g, 'peak ' + (loud < -.05 ? '−' : '') + Math.abs(Math.round(loud)), n - 1, y - 2, {right: true});
  }
  word(g, 'last 4 s', 0, y0 - 1);
  const last = heard.length ? heard[heard.length - 1] : -Infinity;
  return `level samples ${list.length} last ${Number.isFinite(last) ? last.toFixed(1) : '-inf'} width ${n}`;
}
const listen = ticker(() => {
  const lp = footLive.looper(), m = footLive.meter(trackChannel(lp ? Math.max(0, lp.armed) : 0));
  heard.push(m && Number.isFinite(m.rms) ? m.rms : -Infinity); if (heard.length > HISTORY) heard.splice(0, heard.length - HISTORY);
  soundRedraw(); followRoom();
});
let soundRedraw = () => {}, followRoom = () => {};

declare module '../side-panel.js' {
  interface SidePanelIds { sound: true }
}

type Pick = (value: unknown) => void;
interface ChoiceHost extends HTMLElement { kitChoice?(options: ChoiceOption<unknown>[], current: unknown, pick: Pick): void }

/** The layout's measures (px): the list's column (its least in a narrow panel), the width from which the list and the
    instrument stand side by side, the pad's least short side, the up axis's words' column (16 and 8 of air), the across
    axis's words' row under the pad (6 and 16), a section label's block (16, 8, the rule, 16), a standing knob's height. */
const LIST_W = 208, LIST_LEAST = 132, TWO_FROM = 440, PAD_MIN = 150, POLE = 24, WORDS = 22, HEAD = 41, KNOB_H = 78;

export interface SoundView {
  browse(id: string): void;
  readonly el: HTMLElement;
  /** The Mute latch's host (#mute-buttons): the panel puts it in its head. */
  readonly mute: HTMLElement;
  readonly presets: HTMLElement | null;
  /** The square's Reset key (#sound-square-reset, desktop): in the head beside Mute, shown while the armed track's
      sound was moved from the instrument as made; it gives the instrument's own sound back (sound-controls.ts). */
  readonly reset: HTMLElement | null;
  /** The rest readout. */
  rest(): DisplayPart[];
  /** The hint (the chosen instrument's description). */
  hint(): string;
  onChange(fn: () => void): () => void;
  /** Lay out the columns for the room there is; the list ends on a whole row. */
  fit(): void;
  /** Bring the chosen row into the list's view. */
  reveal(): void;
}

/** A selector over one of sound-controls' choices (organ registration, chorus, rotary). */
function choiceSelector(id: string, label: string, changed: () => void): HTMLElement {
  const el = h('div', 'sound-choice') as ChoiceHost; el.id = id;
  let control: ReturnType<typeof selector<unknown>> | null = null, labels: Option<unknown>[] = [], current: unknown = null, pick: Pick = () => {};
  el.kitChoice = (options, now, next) => {
    const same = options.length === labels.length && options.every((o, i) => o.value === labels[i].value && o.label === labels[i].label);
    labels = options.map(o => ({value: o.value, label: o.label})); current = now; pick = next;
    if (!control) { control = selector({label, options: labels, value: () => current, choose: v => pick(v)}); el.replaceChildren(control.el); }
    else if (!same) control.setOptions(labels);
    control.sync(); changed();
  };
  return el;
}

/** Typed text to a range's value, in the units its readout prints (the value-entry rules of a typed readout). */
function fromDisplay(input: HTMLInputElement, text: string, instrument: () => string): number {
  // An instrument's own knob (k1..k3) reads its own readout (sound-controls.ts sets it from the instrument).
  if (input.dataset.readout) { try { return readoutValue({name: '', label: '', value: 0, default: 0, readout: JSON.parse(input.dataset.readout)}, text); } catch (_) { return NaN; } }
  if (input.id === 'set-volume') return levelFromText(text);
  const match = String(text).trim().match(/^([+-]?(?:\d+(?:\.\d*)?|\.\d+))\s*(ms|s|%)?$/i);
  if (!match) return NaN;
  let value = Number(match[1]); const unit = (match[2] || '').toLowerCase();
  if (input.id === 'set-reverb') return unit && unit !== '%' ? NaN : value / 100;
  if (input.id === 'set-brightness') return unit && unit !== '%' ? NaN : value * 85;
  if (unit === '%') return NaN;
  if (unit === 's') value *= 1000;
  // Each voice inverts its own release curve, caps and floors included (audio-instruments.ts).
  if (input.id === 'set-release') { try { value = NoteInstruments.resolve(instrument()).releaseFromDisplay(value / 1000); } catch (_) { return NaN; } }
  return value;
}

/** Build the view (once, before the instrument starts; src/app.ts imports this ahead of ./core/main.js). */
/** Builder's "Set up…" (desktop): opens Settings at the Assistant page (soundPanel's setup). */
let openSetup: (() => void) | null = null;
/** An assistant is set up: Settings → Assistant shows a Connect done (an assistant's link lit) or a Last used line (an
    assistant has started the engineer, note-mcp's assistant-used.json). The key then reads Edit…: it still opens that
    page (…: a window follows). Read again when the window comes back to the front or shows, and every
    10 s while it shows, so a Connect in the Settings window is followed. */
let assistantSetUp = false;
const setupKey = desktop && desktopCapabilities.assistant ? key('Set up…', {compact: true, hint: () => assistantSetUp ? ['change or check the assistant that builds instruments', 'the assistant'] : ['connect an AI assistant to build instruments', 'connect an assistant'], run: () => openSetup?.()}) : null;
if (setupKey) {
  setupKey.classList.add('sound-setup');
  const label = setupKey.querySelector('.kit-label')!;
  const readAssistant = (): void => {
    const bridge = settingsBridge();
    if (!bridge || document.hidden) return;
    bridge.assistant().then(a => {
      assistantSetUp = !!a.lastUsed || a.codex.state === 'connected' || a.claudeCode.state === 'connected' || a.claudeApp.state === 'connected';
      label.textContent = assistantSetUp ? 'Edit…' : 'Set up…';
      setupKey.classList.toggle('is-set-up', assistantSetUp);
    }, () => {});
  };
  readAssistant();
  addEventListener('focus', readAssistant);
  document.addEventListener('visibilitychange', readAssistant);
  setInterval(readAssistant, 10000);
}
/** Custom's "New instrument…" (desktop): the system's file chooser for instruments and recordings (src/desktop/make.ts chooseRecording);
    instrument files go to the library and recordings open the capture window. */
const addKey = desktop && desktopCapabilities.userLibrary ? key('New instrument…', {compact: true, title: 'Import a .noteinstrument file or make an instrument from a recording', hint: ['import a NOTE instrument or use a recording', 'instrument or recording'], run: () => {
  chooseRecording().catch(error => console.error(error));
}}) : null;
if (addKey) addKey.classList.add('sound-add');
/** The website (a host that is not the desktop app: desktopCapabilities.desktopApp false, on the web host, where
    `desktop` is true too): the list keeps System and Builder (no Custom: there is no library of the player's own), and
    Builder's line carries Download in place of Set up…, opening "NOTE on the web" (src/ui/web-about.ts) as the rail's
    Download key does. Its opener is set from src/app.ts once that plate exists (soundPanelGetApp). */
const web = desktop && !desktopCapabilities.desktopApp;
let openGetApp: (() => void) | null = null;
export function soundPanelGetApp(open: (() => void) | null): void { openGetApp = open; }
const getKey = web ? key('Download', {compact: true, hint: ['get the desktop app', 'get the app'], run: () => openGetApp?.()}) : null;
if (getKey) { getKey.classList.add('sound-get'); getKey.setAttribute('aria-label', 'Download the app'); }
// A preset is a copy of the instrument controls, independent of the track level
// and of the last position the native session remembers automatically.
type Position = Record<string, number>;
type Slots = (Position | null)[];
function readPresets(): Record<string, Slots> {
  try {
    const data = JSON.parse(NoteStorage.readText('soundPresets') || '{}');
    if (data && typeof data === 'object' && !Array.isArray(data)) return data;
  } catch { /* unreadable preferences */ }
  return {};
}

export function savedPositions(id: string, controls: PlayerControlView[], bank = readPresets()): Slots {
  return [0, 1, 2].map(i => {
    const slot = bank[id]?.[i];
    if (!slot || !controls.some(c => c.name in slot)) return null;
    // A control the instrument gained since the preset was saved rests.
    const values = controls.map(c => [c.name, slot[c.name] ?? c.default] as const);
    return values.every(([, v]) => Number.isFinite(v) && v >= 0 && v <= 1) ? Object.fromEntries(values) : null;
  });
}

function presetKeys(surface: HTMLElement & {kitPresets?: (p: SoundPadModel) => void}): HTMLElement {
  const bar = h('div', 'sound-presets');
  bar.id = 'sound-presets';
  bar.hidden = true;
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', 'Instrument presets');
  const notice = h('span', 'kit-sr');
  notice.setAttribute('role', 'status');
  let model: SoundPadModel | null = null, instrument = '', bank = readPresets(), last = -1;
  const indices = [0, 1, 2];
  const position = (i: number, controls: PlayerControlView[]) => savedPositions(instrument, controls, bank)[i];
  const recall = (i: number) => {
    const controls = model?.controls();
    if (!controls || model?.instrument?.() !== instrument) return;
    const values = position(i, controls);
    if (values) { last = i; model.set(values, instrument); sync(); }
    else store(i);
  };
  const store = (i: number, clear = false) => {
    const controls = model?.controls();
    if (!controls || !instrument || model?.instrument?.() !== instrument) return;
    const fresh = readPresets();
    // Don't replace a slot changed in another window while the menu was open.
    if (JSON.stringify(fresh[instrument]?.[i]) !== JSON.stringify(bank[instrument]?.[i])) {
      bank = fresh; sync(); return;
    }
    const id = instrument, before = position(i, controls) && fresh[id][i], beforeLast = last;
    const saved = clear ? null : Object.fromEntries(controls.map(c => [c.name, c.value]));
    if (!write(id, i, saved)) return;
    last = clear ? -1 : i;
    const word = 'Preset ' + (i + 1) + (clear ? ' cleared' : before ? ' replaced' : ' saved');
    notice.textContent = word;
    sync();
    // A preset that was there comes back with Undo, unless the slot has been written again since.
    if (before) toast(word, {quiet: true, key: 'sound-preset', action: {label: 'Undo', run: () => {
      if (JSON.stringify(readPresets()[id]?.[i] ?? null) !== JSON.stringify(saved) || !write(id, i, before)) return;
      if (instrument === id) last = beforeLast;
      notice.textContent = 'Preset ' + (i + 1) + ' is back';
      sync();
    }}});
    else dismiss('sound-preset');
  };
  /** Slot `i` of instrument `id` as saved from now on (null: empty); false when it could not be saved. */
  const write = (id: string, i: number, value: Position | null): boolean => {
    const fresh = readPresets();
    const next = {...fresh, [id]: indices.map(n => n === i ? value : fresh[id]?.[n] ?? null)};
    if (!NoteStorage.write('soundPresets', JSON.stringify(next))) {
      notice.textContent = 'Could not save presets.'; desktopStatus(notice.textContent); return false;
    }
    bank = next;
    return true;
  };
  const buttons = indices.map(i => {
    const b = key(String(i + 1), {compact: true, run: () => recall(i), hint: () => b.title});
    b.dataset.slot = String(i + 1);
    return b;
  });
  const menu = key('Presets', {compact: true, hint: 'save, recall or clear a preset', run: () => {
    const controls = model?.controls(), id = instrument;
    if (!controls || !id) return;
    const saved = indices.filter(i => position(i, controls));
    const items: MenuItem[] = [];
    for (const i of saved) items.push({label: 'Recall ' + (i + 1), run: () => recall(i)});
    items.push({label: 'Factory sound', run: () => model?.set(Object.fromEntries(controls.map(c => [c.name, c.default])), id)}, '-');
    for (const i of indices) items.push({label: (saved.includes(i) ? 'Replace ' : 'Save to ') + (i + 1), run: () => store(i)});
    if (saved.length) items.push('-');
    for (const i of saved) items.push({label: 'Clear ' + (i + 1), danger: true, run: () => store(i, true)});
    pop = openMenu(menu, items, {label: 'Instrument presets'});
  }});
  menu.setAttribute('aria-haspopup', 'menu');
  menu.setAttribute('aria-label', 'Presets');
  let pop: ReturnType<typeof openMenu> | undefined;
  const sync = () => {
    const id = model?.instrument?.() || '', controls = model?.controls();
    if (instrument !== id || !controls) { last = -1; pop?.close(false); }
    instrument = id;
    bar.hidden = !id || !controls?.length;
    if (!controls || bar.hidden) return;
    // If two slots sound identical, light the one the player just used.
    const positions = savedPositions(instrument, controls, bank);
    const matches = positions.map(v => !!v && controls.every(c => Math.abs(c.value - v[c.name]) < 1e-6));
    const selected = matches[last] ? last : matches.indexOf(true);
    buttons.forEach((b, i) => {
      const values = positions[i], active = selected === i;
      b.classList.toggle('lit', active);
      b.classList.toggle('empty', !values);
      b.title = (values ? 'Recall preset ' : 'Save to empty preset ') + (i + 1);
      b.setAttribute('aria-label', b.title);
      b.setAttribute('aria-pressed', String(active));
    });
  };
  surface.kitPresets = p => { model = p; sync(); };
  window.addEventListener('storage', e => {
    if (e.key === NoteStorage.keys.soundPresets.key || e.key === null) {
      pop?.close(false); bank = readPresets(); sync();
    }
  });
  bar.append(menu, ...buttons, notice);
  return bar;
}

export function buildSoundView(_doc: Document): SoundView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  const hidden = <K extends keyof HTMLElementTagNameMap>(tag: K, id: string, text = ''): HTMLElementTagNameMap[K] => { const e = h(tag, 'kit-sr'); e.id = id; e.textContent = text; return e; };
  const watch = (el: Node) => new MutationObserver(changed).observe(el, {childList: true, characterData: true, subtree: true});

  // ===== The instrument: a list of rows in a column of its own, scrolling inside it.
  let families: FamilyMenu | undefined;
  NoteDeal.subscribe(() => families?.recolor());
  const list = scroller({lines: '.kit-row, .family-name, .family-art, .sound-folder-head, .sound-folder-empty'});
  const rows = h('div', 'kit-list sound-list'); rows.setAttribute('role', 'list'); rows.setAttribute('aria-label', 'Instruments'); rows.dataset.kit = 'list';
  const instruments = h('div', 'sound-instruments', rows) as ChoiceHost; instruments.id = 'instrument-buttons';
  list.body.append(instruments);
  let options: ChoiceOption<unknown>[] = [], current: unknown = null, pick: Pick = () => {};
  let drawn: {el: HTMLElement; sync(): void}[] = [];
  let candidate = '', marked: HTMLElement | undefined;
  function browse(id: string) {
    candidate = id;
    const row = id ? drawn[options.findIndex(o => o.value === id)]?.el : undefined;
    if (marked === row) return;
    marked?.classList.remove('browsing');
    marked = row;
    if (!row) { families?.reveal(String(current)); return; }
    families?.reveal(id);
    row.classList.add('browsing');
    const folder = row.closest<HTMLElement>('.sound-folder-group')?.dataset.folder as FolderId | undefined;
    if (folder && row.closest<HTMLElement>('.sound-folder-body')?.hidden) toggle(folder, true);
    requestAnimationFrame(reveal);
  }
  // Keep focus and the page position still. The compact layout scrolls
  // the whole Sound column instead of just the instrument list.
  function reveal() {
    if (!marked?.offsetHeight) return;
    let box: HTMLElement | null = list.body;
    while (box && box !== document.body && !/auto|scroll/.test(getComputedStyle(box).overflowY)) box = box.parentElement;
    if (!box || box === document.body) return;
    const view = box.getBoundingClientRect(), row = marked.getBoundingClientRect();
    if (row.top < view.top) box.scrollTop += row.top - view.top;
    else if (row.bottom > view.bottom) box.scrollTop += row.bottom - view.bottom;
  }
  instruments.kitChoice = (given, now, next) => {
    const same = given.length === options.length && given.every((o, i) => o.value === options[i].value && o.label === options[i].label && o.group === options[i].group && o.origin === options[i].origin
      && !!o.disabled === !!options[i].disabled && (o.note || '') === (options[i].note || '') && (o.title || '') === (options[i].title || ''));
    options = given; current = now; pick = next;
    if (!same) {
      drawn = given.map(o => {
        // A library instrument's own Menu (Export as file…, Delete…): its ⋯ and its right-click, as a song's row in the
        // Library (src/desktop/instrument-files.ts). Stock rows have none.
        const items = () => o.group === 'library' ? instrumentItems({id: String(o.value), name: o.label}) : [];
        const more = desktop && items().length ? iconKey('more', 'More', {compact: true}) : null;
        const r = row({name: o.label, meta: o.note, lit: () => current === o.value, choose: () => pick(o.value), disabled: () => !!o.disabled, keys: more ? [more] : []});
        const main = r.el.querySelector<HTMLButtonElement>('button.main')!;
        main.dataset.value = String(o.value); main.setAttribute('aria-label', o.label);
        if (o.title) main.title = o.title;
        if (o.group === 'library') r.el.classList.add('is-library');
        if (more) {
          const label = 'Options for ' + o.label;
          more.setAttribute('aria-label', label); more.classList.add('sound-more');
          more.addEventListener('click', e => { openMenu(more, items(), {label, keyboard: e.detail === 0}); });
          r.el.addEventListener('kit-touch', e => { const d = (e as CustomEvent<{label: string; value?: string; hint?: unknown}>).detail; if (d && e.target === more) Object.assign(d, {label: o.label, hint: 'export · delete'}); });
          // A right-click on the row (at the pointer), or the ContextMenu key or ⇧F10 on it (under it): the same Menu.
          r.el.addEventListener('contextmenu', e => { e.preventDefault(); openMenu({x: e.clientX, y: e.clientY}, items(), {label, keyboard: e.button !== 2}); });
          r.el.addEventListener('keydown', e => {
            if (e.key !== 'ContextMenu' && !(e.key === 'F10' && e.shiftKey)) return;
            e.preventDefault(); e.stopPropagation();
            const b = r.el.getBoundingClientRect();
            openMenu({x: b.left, y: b.bottom + 4}, items(), {label, keyboard: true});
          });
        }
        return r;
      });
      rows.replaceChildren(...folderRows(given));
      families?.sync(String(now));
      browse(candidate);
      requestAnimationFrame(() => list.fit());
    }
    families?.sync(String(now));
    for (const r of drawn) r.sync();
    lightHeads();
    changed();
  };
  // ===== The folders (desktop): System (the stock suite), Custom (the player's own library instruments), Builder (the
  // ones an assistant builds through NOTE's engineer (note-mcp): a library record whose \`origin\` is \`builder\`; a recording's or an
  // import's is Custom). Custom's header carries "New instrument…" (an instrument file or recording). Each folder is a header
  // (a chevron, its name, a quiet count) over its rows; closed, a header whose folder holds the chosen instrument lights
  // its lamp. Open or closed is kept (note.sound-folders.v1). The website has System and Builder, Builder's line
  // carrying Download (the desktop app).
  type FolderId = 'system' | 'custom' | 'builder';
  const FOLDERS: {id: FolderId; name: string; empty: string}[] = web ? [
    {id: 'system', name: 'System', empty: ''},
    {id: 'builder', name: 'Builder', empty: 'Build your own with an assistant in the desktop app.'}] : [
    {id: 'system', name: 'System', empty: ''},
    {id: 'custom', name: 'Custom', empty: 'Drop a NOTE instrument or recording here'},
    {id: 'builder', name: 'Builder', empty: 'Instruments your assistant builds appear here.'}];
  const closedNow = (): Partial<Record<FolderId, true>> => { try { return JSON.parse(NoteStorage.readText('soundFolders') || '{}') || {}; } catch (_) { return {}; } };
  const folders: {id: FolderId; folder: ListFolder; values: unknown[]}[] = [];
  // (The website has no Custom folder: anything that is not Builder's lists under System.)
  function folderOf(o: ChoiceOption<unknown>): FolderId { return o.group !== 'library' ? 'system' : o.origin === 'builder' ? 'builder' : web ? 'system' : 'custom'; }
  function folderRows(given: ChoiceOption<unknown>[]): HTMLElement[] {
    folders.length = 0;
    families = undefined;
    // One plain list without folders on a page with no host, and on a desktop host with no library of the player's own
    // (the website has its two folders: System and Builder).
    if (!desktop || (!desktopCapabilities.userLibrary && !web)) return drawn.map(r => r.el);
    const closed = closedNow(), out: HTMLElement[] = [];
    for (const f of FOLDERS) {
      const mine = drawn.filter((_, i) => folderOf(given[i]) === f.id), values = given.filter(o => folderOf(o) === f.id).map(o => o.value);
      const folder = listFolder({id: f.id, name: f.name, toggle: () => toggle(f.id), keys: f.id === 'builder' ? [setupKey, getKey] : f.id === 'custom' ? [addKey] : []}), {body} = folder;
      folder.count(mine.length); folder.open(!closed[f.id]);
      if (f.id === 'system' && !web && mine.length) {
        families = familyMenu(mine.map((r, index) => ({id: String(values[index]), el: r.el})), () => requestAnimationFrame(() => list.fit()));
        body.append(families.el);
      } else if (mine.length) body.append(...mine.map(r => r.el));
      else if (f.empty) { const e = h('div', 'sound-folder-empty', f.empty); body.append(e); }
      folders.push({id: f.id, folder, values});
      out.push(folder.el);
    }
    return out;
  }
  function toggle(id: FolderId, open?: boolean) {
    const closed = closedNow(), shut = open == null ? !closed[id] : !open;
    if (shut) closed[id] = true; else delete closed[id];
    NoteStorage.write('soundFolders', Object.keys(closed).length ? JSON.stringify(closed) : '');
    folders.find(f => f.id === id)?.folder.open(!shut);
    lightHeads(); requestAnimationFrame(() => list.fit());
  }
  // A closed folder holding the chosen instrument lights its header's lamp.
  function lightHeads() { for (const {folder, values} of folders) folder.head.classList.toggle('holds', folder.body.hidden && values.includes(current)); }
  // Up and Down travel the rows and the folders' headers that show.
  rows.addEventListener('keydown', e => { navigateFamilies(rows, e); });
  const name = () => String(options.find(o => o.value === current)?.label || '');
  const listSection = section('Instruments', list.el); listSection.classList.add('sound-list-col');

  // ===== The instrument's own controls: the pad (or the capture square), its knobs, the organ's and rotary's selectors.
  const pole = (side: string) => { const p = h('span', 'sound-pad-pole is-' + side); p.setAttribute('aria-hidden', 'true'); return p; };
  const surface = h('div', 'sound-pad-surface'); surface.id = 'sound-pad-surface'; surface.tabIndex = 0;
  Object.entries({role: 'slider', 'aria-roledescription': 'pad', 'aria-describedby': 'instrument-description', 'aria-valuemin': '0', 'aria-valuemax': '100'}).forEach(([k, v]) => surface.setAttribute(k, v));
  const homeMark = h('span', 'sound-pad-home'), point = h('span', 'sound-pad-point');
  homeMark.setAttribute('aria-hidden', 'true'); point.setAttribute('aria-hidden', 'true');
  surface.append(homeMark, point);
  const pad = h('div', 'sound-pad', pole('top'), pole('left'), surface, pole('right'), pole('bottom')); pad.id = 'sound-pad'; pad.hidden = true;
  // Touched, the pad reads both axes: each one's name and where the point is along it.
  const padTouch = reports(surface, () => {
    const text = surface.getAttribute('aria-valuetext') || '';
    return {label: 'pad', value: text.replace(/,\s*/g, ' · ').toLowerCase()};
  });
  new MutationObserver(() => padTouch.changed()).observe(surface, {attributes: true, attributeFilter: ['aria-valuetext']});

  const plane = h('div', 'sound-plane'); plane.id = 'sound-square-plane'; plane.tabIndex = 0;
  Object.entries({role: 'slider', 'aria-label': 'Clean to worn, close to far', 'aria-roledescription': 'two-way field', 'aria-valuemin': '0', 'aria-valuemax': '100'}).forEach(([k, v]) => plane.setAttribute(k, v));
  const dot = h('span', 'sound-dot'); dot.setAttribute('aria-hidden', 'true'); plane.append(dot);
  const word = (side: string, text: string) => { const w = h('span', 'sound-pole is-' + side, text); w.setAttribute('aria-hidden', 'true'); return w; };
  const square = h('div', 'sound-field field-square', word('top', 'Far'), word('left', 'Clean'), plane, word('right', 'Worn'), word('bottom', 'Close')); square.id = 'sound-square'; square.hidden = true;
  // Reset: the instrument's own sound back, as it was made (sound-controls.ts shows it and does it, on this event).
  const squareReset = desktop ? key('Reset', {compact: true, hint: ['back to the instrument\'s own sound', 'its own sound'], run: () => { squareReset!.dispatchEvent(new Event('note-square-reset')); }}) : null;
  if (squareReset) { squareReset.id = 'sound-square-reset'; squareReset.hidden = true; new MutationObserver(changed).observe(squareReset, {attributes: true, attributeFilter: ['hidden']}); }
  const squareTouch = reports(plane, () => ({label: 'clean to worn · close to far', value: (plane.getAttribute('aria-valuetext') || '').replace(/,\s*/g, ' · ').toLowerCase()}));
  new MutationObserver(() => squareTouch.changed()).observe(plane, {attributes: true, attributeFilter: ['aria-valuetext']});

  // The knobs: each a native range in a standing knob, in the row sound-controls shows or hides; the value it prints is
  // the readout sound-controls writes (-val), and a typed value is read in those units.
  interface Dial { row: HTMLElement; label: HTMLLabelElement; value: HTMLElement; name(): string }
  const dials: Dial[] = [];
  // The armed track's reverb is the Mixer's own: automation on it is shown here too.
  let roomShown: string | null = null, level: HTMLInputElement | null = null;
  const roomHeld = () => {
    const u = laneNow(level?.dataset.channel ?? '', 'reverb');
    return u == null ? null : {value: u, text: Math.round(u * 100) + '%'};
  };
  const dial = (id: string, setting: string | null, label: string, range: [number, number, number], extra = ''): HTMLElement => {
    const input = h('input'); input.type = 'range'; input.id = id; [input.min, input.max, input.step] = range.map(String) as [string, string, string];
    if (setting) input.dataset.setting = setting;
    if (id === 'set-volume') level = input;
    input.setAttribute('aria-orientation', 'horizontal');
    const value = hidden('span', id + '-val'), name = h('label', 'kit-sr', label); name.htmlFor = id;
    const knob = knobForRange(input, {label, ...(id === 'set-volume' ? {
      step: .5, target: () => input.dataset.channel, hint: 'Armed track level · double-click for 0 dB',
      reset: () => { input.value = '0'; input.dispatchEvent(new Event('input', {bubbles: true})); },
    } : /^set-(k[123]|glide)$/.test(id) ? {
      target: () => String(current) + ':' + input.ownerDocument.getElementById('set-volume')?.dataset.channel,
      hint: () => input.dataset.note || 'Double-click to reset this knob',
      reset: () => { input.dispatchEvent(new Event('note-knob-reset')); },
    } : id === 'set-reverb' && desktop ? {held: roomHeld, hint: () => roomHeld() ? FOLLOWS : ''} : {}), format: () => value.textContent || '', parse: text => fromDisplay(input, text, () => String(current ?? ''))});
    new MutationObserver(() => { knob.sync(); changed(); }).observe(value, {childList: true, characterData: true, subtree: true});
    new MutationObserver(() => { knob.rename(name.textContent || label); changed(); }).observe(name, {childList: true, characterData: true, subtree: true});
    const r = h('div', 'panel-row sound-dial' + extra, name, knob.el, value);
    if (/^set-(k[123]|glide)$/.test(id) || id === 'set-volume') r.dataset.midiTarget = id === 'set-volume' ? 'level' : id.slice(4);
    new MutationObserver(changed).observe(r, {attributes: true, attributeFilter: ['hidden']});
    if (id === 'set-reverb') followRoom = () => { const held = roomHeld()?.text ?? null; if (held === roomShown) return; roomShown = held; knob.sync(); changed(); };
    dials.push({row: r, label: name, value, name: () => name.textContent || label});
    return r;
  };
  const attack = dial('set-attack', 'attackMs', 'Attack', [120, 500, 1]); attack.hidden = true;
  const knobs = h('div', 'sound-dials',
    attack,
    dial('set-release', 'releaseMs', 'Release', [50, 3000, 10]),
    dial('set-brightness', 'brightness', 'Tone', [1500, 14000, 100]),
    dial('set-reverb', 'reverb', 'Reverb', [0, 1, 0.01]),
    dial('set-k1', null, 'k1', [0, 1, 0.005], ' sound-pad-knob'),
    dial('set-k2', null, 'k2', [0, 1, 0.005], ' sound-pad-knob'),
    dial('set-k3', null, 'k3', [0, 1, 0.005], ' sound-pad-knob'),
    dial('set-glide', null, 'Glide', [0, 1, 0.005], ' sound-pad-knob'),
    dial('set-volume', null, 'Level', [LEVEL_FLOOR_DB, LEVEL_TOP_DB, .1], ' sound-level'));
  for (const id of ['set-k1', 'set-k2', 'set-k3', 'set-glide']) (knobs.querySelector('#' + id)!.closest('.panel-row') as HTMLElement).hidden = true;

  const choiceRow = (id: string, label: string, buttons: string) => {
    const r = h('div', 'kit-ctl sound-switch', h('span', 'lab', label), choiceSelector(buttons, label, changed)); r.id = id; r.hidden = true;
    return r;
  };
  const switches = h('div', 'sound-switches',
    choiceRow('organ-registration-row', 'Organ', 'organ-registration-buttons'),
    choiceRow('organ-chorus-row', 'Chorus', 'organ-chorus-buttons'),
    choiceRow('rotary-row', 'Rotary', 'rotary-buttons'));

  const description = hidden('p', 'instrument-description'), status = hidden('p', 'instrument-status');
  status.setAttribute('role', 'status'); status.setAttribute('aria-live', 'polite');
  watch(description);
  // sound-controls names the instrument in the section's title (.instrument-editor .space-subtitle) and keeps the knob
  // count on .menu-character.
  // The knobs and selectors share one column: in the tall layout it is no box of its own (display: contents); in the
  // compact one (a short body) it stands at the right of the pad and scrolls inside itself.
  const controls = scroller({lines: '.kit-knob, .kit-ctl > .lab, .kit-sel'}); controls.el.classList.add('sound-controls-col');
  controls.body.append(knobs, switches);
  const own = section('Instrument', h('div', 'menu-character sound-own', pad, square, controls.el), description, status);
  own.classList.add('instrument-editor', 'sound-own-col');
  own.querySelector('.sh')!.classList.add('space-subtitle');

  // ===== Mute: the latch in the panel's head; sound-controls hands it Sound on / Muted.
  const mute = h('div', 'sound-mute') as ChoiceHost; mute.id = 'mute-buttons';
  // Older versions used Level for global monitoring. Never raise that gain without an explicit choice.
  const restore = key('Output 0 dB', {compact: true, hint: ['listening level only', 'exports keep the full mix'], run: () => {
    openMenu(restore, [{title: 'Playback only · ' + restore.dataset.output},
      ...[-18, -12, -6, -3, 0].map(db => ({
        label: db === 0 ? 'Match export · 0 dB' : '−' + Math.abs(db) + ' dB',
        checked: restore.dataset.output === (db === 0 ? '0 dB' : '−' + Math.abs(db) + ' dB'),
        run: () => restore.dispatchEvent(new CustomEvent('note-restore-monitor', {detail: db}))
      }))]);
  }});
  restore.id = 'restore-monitor'; restore.hidden = true;
  if (desktop) mute.append(restore);
  let muted = false, setMuted: Pick = () => {}, muteLatch: ReturnType<typeof latch> | null = null;
  mute.kitChoice = (_given, now, next) => {
    muted = now === true; setMuted = next;
    if (!muteLatch) { muteLatch = latch('Mute', {on: () => muted, set: v => setMuted(v), compact: true, hint: ['mute all sound', 'all sound']}); mute.prepend(muteLatch.el); }
    muteLatch.sync(); changed();
  };

  // Credits wait here for Help: never shown in this panel.
  const credits = h('p', 'audio-credit'); credits.id = 'sound-credits'; credits.hidden = true;
  credits.innerHTML = '<a href="help.html" target="_blank" rel="noopener">Playing, keeping your song &amp; privacy</a>';

  const cols = h('div', 'sound-cols', listSection, h('i', 'col-rule'), own);
  const el = h('div', 'pg sound-view', cols, credits);
  // ===== The layout. The pad is the hero: never
  // narrower than it is tall, at most 1.6 times as wide, at least PAD_MIN on its short side where the panel has it.
  //   stack   a narrow panel (under TWO_FROM inside): the list (whole: the body is its one scroller), then the pad at the
  //           panel's width and its knobs in a row beneath.
  //   under   the list in its column (scrolling inside it: its column's one scroller), past a hairline the pad at its
  //           column's width and the knobs standing in a row beneath it.
  //   beside  a short body: the pad and, at its right, the knobs in their compact form, one column.
  // Under is taken whenever the pad can keep 1.6:1 at its column's width; else whichever gives the pad more area. The
  // page declares its tall height (data-tall: under, with its section labels, at this width) so the shell knows when it is
  // short; short, the section labels step out (the display names the instrument). Laid out from the box's size on a
  // resize and when the knobs change, never per frame; CSS reads the sizes it writes.
  const measure = document.createElement('canvas').getContext('2d');
  /** The widest shown knob label, whole (line) and by its longest word (word: what it needs wrapped). */
  const labelWidth = () => {
    let line = 0, word = 0;
    for (const d of dials) if (!d.row.hidden) {
      const lab = d.row.querySelector<HTMLElement>('.kit-knob .lab'); if (!lab || !measure) continue;
      const cs = getComputedStyle(lab), text = lab.textContent || ''; measure.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
      line = Math.max(line, Math.ceil(measure.measureText(text).width));
      for (const w of text.split(/\s+/)) word = Math.max(word, Math.ceil(measure.measureText(w).width));
    }
    return {line: line || 48, word: word || 48};
  };
  let laidOut = '';
  const fit = () => {
    if (!el.isConnected || !el.clientWidth) return;
    const shortShell = !!el.closest('.kit-shell.short'), cs = getComputedStyle(el);
    const W = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    const H = el.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    const n = Math.max(1, dials.filter(d => !d.row.hidden).length), {line: lw, word: ww} = labelWidth();
    const swH = [...switches.children].some(c => !(c as HTMLElement).hidden) ? switches.offsetHeight + 16 : 0;
    const compactW = 36 + 8 + lw;
    // A standing knob's column: its label on one line; or, where that would take the knobs a second row, the first of
    // these that would not: every label in a two-line box (wrap), closer together, both.
    let standW = Math.max(64, lw + 12), wrap = false;
    const stand = (w: number) => {
      for (const [sw, two] of [[standW, false], [Math.max(64, ww + 12), true], [Math.max(56, lw + 4), false], [Math.max(56, ww + 4), true]] as const)
        if (Math.floor((w + 4) / (sw + 4)) >= n) { standW = sw; wrap = two; return; }
    };
    const two = W >= TWO_FROM;
    let layout: 'stack' | 'under' | 'beside', listW = 0, padW: number, padH: number, kcols: number, tall = 0, beside: [number, number] | null = null;
    const knobRows = (w: number) => { const c = Math.max(1, Math.min(n, Math.floor((w + 4) / (standW + 4)))); const r = Math.ceil(n / c); return {c, h: r * (wrap ? KNOB_H + 16 : KNOB_H) + (r - 1) * 16}; };
    if (!two) {
      stand(W);
      layout = 'stack'; padW = W - POLE; padH = padW / 1.25; kcols = knobRows(W).c;
    } else {
      listW = W >= 600 ? LIST_W : shortShell ? LIST_LEAST : Math.max(LIST_LEAST, Math.min(LIST_W, Math.round(W * .3)));
      const ownTall = W - listW - 49, ownNow = W - listW - (shortShell ? 25 : 49), head = shortShell ? 0 : HEAD;
      stand(ownNow);
      const kt = knobRows(ownTall);
      tall = Math.ceil(44 + HEAD + (ownTall - POLE) / 1.6 + WORDS + 16 + kt.h + swH);
      const k = knobRows(ownNow), fullW = ownNow - POLE, underH = H - head - WORDS - 16 - k.h - swH;
      // An instrument with neither pad nor square (the website's): its knobs and selectors take the column's width.
      if (pad.hidden && square.hidden) { layout = 'under'; padW = fullW; padH = 0; kcols = k.c; tall = Math.ceil(44 + HEAD + kt.h + swH); }
      else if (underH >= fullW / 1.6) { layout = 'under'; padW = fullW; padH = Math.min(underH, fullW); kcols = k.c; }
      else {
        // Under, its width narrowed to 1.6 times what height it has; or beside, the knobs' column at its right.
        const uH = underH, uW = Math.min(fullW, 1.6 * uH), bWa = ownNow - compactW - 12 - POLE, bHa = H - head - WORDS;
        const bH = Math.min(bHa, bWa), bW = Math.min(bWa, 1.6 * bH); beside = [bW, bH];
        if (uH >= PAD_MIN && uW * uH >= bW * bH) { layout = 'under'; padW = uW; padH = uH; kcols = k.c; }
        else { layout = 'beside'; padW = bW; padH = bH; kcols = 1; }
      }
    }
    padW = Math.max(0, Math.floor(padW)); padH = Math.max(0, Math.floor(padH));
    // The list's own need, side by side: the page's height with every folder and row of the list in view (data-want).
    // The list takes the room first, always: its column runs the body's full height (to the display row, whatever the
    // pad and knobs beside it take: styles/panels.css), the shell gives it the height before the display's graphic, and
    // where it cannot be had whole the display stays one line and the list scrolls in all the rest, with its cue.
    // Measured on the column's box (list.el), not its view: the view is trimmed to a whole row and the cue's room only
    // while it scrolls, which a whole list does not.
    families?.recolor();
    const lcs = getComputedStyle(list.body);
    const listNeed = two && list.el.clientHeight ? Math.ceil(el.clientHeight - list.el.clientHeight + instruments.offsetHeight + parseFloat(lcs.paddingTop) + parseFloat(lcs.paddingBottom)) : 0;
    // Never narrower than its columns: a pad narrowed to its height does not cost the knobs a second row.
    const rowW = (pad: number) => Math.max(pad + POLE, kcols * (standW + 4) - 4);
    const key = [layout, listW, padW, padH, kcols, standW, compactW, tall, wrap && layout !== 'beside', listNeed].join(' ');
    if (key !== laidOut) {
      laidOut = key;
      el.dataset.layout = layout; el.classList.toggle('two', two); el.toggleAttribute('data-wrap', wrap && layout !== 'beside');
      for (const [k, v] of [['--sound-list-w', listW], ['--pad-w', padW], ['--pad-h', padH], ['--dials-w', rowW(padW)], ['--knob-cols', kcols], ['--knob-w', compactW]] as const) el.style.setProperty(k, k === '--knob-cols' ? String(v) : v + 'px');
      if (tall) el.dataset.tall = String(tall); else delete el.dataset.tall;
      // The display grows only past what the pad could use up to 1.25:1 (past that it is a tall, mostly empty level screen).
      el.dataset.natural = String(tall ? Math.round(tall + (W - listW - 49 - POLE) * (1 / 1.25 - 1 / 1.6)) : 0);
      if (listNeed) el.dataset.want = String(listNeed); else delete el.dataset.want;
    }
    // The column as laid out must fit the page (its own scroller is the list's: one scroller per column). Where the
    // knobs and selectors under the pad took more than the estimate gave them (in-between sizes), the pad gives way by
    // as much, to PAD_MIN at 1.6:1; under that, the knobs go beside it.
    if (layout === 'under' && padH > 0) {
      const over = el.scrollHeight - el.clientHeight;
      if (over > 1) {
        const h2 = Math.floor(padH - over), w2 = Math.floor(Math.min(padW, 1.6 * h2));
        if (h2 >= PAD_MIN && w2 >= h2) { el.style.setProperty('--pad-h', h2 + 'px'); el.style.setProperty('--pad-w', w2 + 'px'); el.style.setProperty('--dials-w', rowW(w2) + 'px'); laidOut += ' fitted ' + h2; }
        else if (beside) {
          el.dataset.layout = 'beside'; laidOut += ' beside';
          el.style.setProperty('--pad-w', Math.floor(beside[0]) + 'px'); el.style.setProperty('--pad-h', Math.floor(beside[1]) + 'px'); el.style.setProperty('--knob-cols', '1');
          el.toggleAttribute('data-wrap', false);
        }
      }
    }
    list.fit(); requestAnimationFrame(() => controls.fit());
  };
  const ro = new ResizeObserver(() => fit()); ro.observe(el);
  // The list's rows (a folder opened or closed, an instrument added) change what it needs.
  new ResizeObserver(() => { requestAnimationFrame(fit); if (marked) requestAnimationFrame(reveal); }).observe(instruments);
  // The knobs an instrument shows (sound-controls hides the rest) change what the layout needs.
  for (const e of [...dials.map(d => d.row), pad, square, ...switches.children]) new MutationObserver(() => requestAnimationFrame(fit)).observe(e, {attributes: true, attributeFilter: ['hidden']});
  // A list that must scroll to its lit row goes on to that family's name at the top: the drawing and the instruments
  // after it show too.
  const showLit = () => {
    const row = rows.querySelector<HTMLElement>('.kit-row.lit'), box = list.body; row?.scrollIntoView({block: 'nearest'});
    const head = row?.closest('.family-group')?.querySelector('.family-name');
    if (head && box.scrollTop > 0) box.scrollTop = Math.max(box.scrollTop, box.scrollTop + head.getBoundingClientRect().top - box.getBoundingClientRect().top);
    list.thumbs();
  };
  // The first opening after launch lays the panel out around that reveal: the list has no height yet, so it scrolls
  // past the family's drawing and stays there. While this opening settles, each new size of the list reveals the row
  // again from the top, as a later opening does; the player's own touch ends it at once.
  let settled = false;
  const settle = () => {
    settled = true;
    const again = new ResizeObserver(() => { list.body.scrollTop = 0; list.fit(); showLit(); list.fit(); });
    const done = () => { again.disconnect(); clearTimeout(timer); for (const e of TOUCH) el.removeEventListener(e, done, true); };
    const TOUCH = ['pointerdown', 'wheel', 'keydown'], timer = setTimeout(done, 1000);
    for (const e of TOUCH) el.addEventListener(e, done, {capture: true, passive: true});
    again.observe(list.body);
  };
  const presets = desktop && desktopCapabilities.desktopApp ? presetKeys(pad) : null;
  return {el, mute, presets, reset: squareReset, browse, fit, onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    reveal() {
      // The parked panel can still have its fallback ink. Resolve the
      // mounted panel's colour before its artwork is seen for the first time.
      families?.recolor();
      families?.reveal(candidate || String(current));
      showLit();
      if (!settled) settle();
    },
    rest: () => [{label: 'sound', value: name()},
      ...dials.filter(d => !d.row.hidden && d.value.textContent).map(d => ({label: d.name(), value: d.value.textContent || ''})),
      ...(muted ? [{label: 'mute', value: 'on', ink: 'on'}] : [])],
    hint: () => ''};   // the instrument's description is no hint: a sentence the display could only cut
}

/** The view, built as this module is evaluated (before ./core/main.js), parked until Sound mounts. */
const park = typeof document !== 'undefined' ? (() => {
  let p = document.getElementById('panel-park');
  if (!p) { p = document.createElement('div'); p.id = 'panel-park'; p.hidden = true; p.inert = true; p.className = 'kit'; document.body.append(p); }
  return p;
})() : null;
export const soundView: SoundView | null = park ? buildSoundView(document) : null;
if (park && soundView) park.append(soundView.el, soundView.mute, ...(soundView.presets ? [soundView.presets] : []), ...(soundView.reset ? [soundView.reset] : []));

/** The Sound panel: the parked view moved in on mount (its Mute latch into the head) and back on unmount. devices: the
    website's Audio & MIDI (the browser's input and keyboard permissions), whose door is a key in this panel's head. */
export function soundPanel(_doc: Document, o: {devices?: (() => void) | null; setup?: (() => void) | null} = {}): SidePanel {
  openSetup = o.setup || null;
  let ctx: PanelContext | null = null, offChange: (() => void) | null = null;
  const devices = o.devices ? key('Audio & MIDI', {compact: true, hint: 'your microphone and MIDI keyboard', run: () => o.devices!()}) : null;
  const response = web ? webKeyResponse() : null;
  if (devices) devices.id = 'sound-devices';
  const show = (): void => {
    if (!ctx || !soundView) return;
    ctx.display?.rest(soundView.rest()); ctx.status(soundView.hint());
    ctx.display?.graphic(footLive.connected && footLive.meter('master') ? soundLevel : null);
  };
  return {
    id: 'sound', title: 'Sound',
    // Opened from a press, focus goes to the chosen instrument's row.
    focusRoot: () => soundView?.el.querySelector<HTMLElement>('#instrument-buttons .kit-row.lit > button.main') || null,
    mount(root, context) {
      if (!soundView) return;
      ctx = context || null;
      root.append(soundView.el);
      ctx?.tools.prepend(...(soundView.presets ? [soundView.presets] : []), ...(devices ? [devices] : []), ...(soundView.reset ? [soundView.reset] : []), soundView.mute);
      if (response) {
        ctx?.tools.prepend(response.button);
        root.append(response.dialog);
      }
      offChange = soundView.onChange(show);
      show();
      heard.length = 0; soundRedraw = () => ctx?.display?.redraw(); listen.start();
      // Reveal before accepting the first click. A deferred reveal could undo
      // a quick press on the already-open family while the panel enters.
      soundView.reveal();
      requestAnimationFrame(() => { if (ctx) soundView.fit(); });
    },
    unmount() {
      listen.stop(); soundRedraw = () => {}; ctx?.display?.graphic(null);
      offChange?.(); offChange = null; ctx = null;
      response?.close(); response?.button.remove(); response?.dialog.remove();
      devices?.remove();
      if (soundView && park) park.append(soundView.el, soundView.mute, ...(soundView.presets ? [soundView.presets] : []), ...(soundView.reset ? [soundView.reset] : []));
    },
  };
}
