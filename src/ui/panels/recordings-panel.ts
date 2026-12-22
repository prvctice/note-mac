/* Recordings: the website's takes, in the kit shell, docked in the split view. Website
   only: on the web a take (the Display's ● menu: Film + sound or Sound only) is kept in this browser (IndexedDB, the
   take shelf: src/record/takes.ts), and this is where a visitor plays, renames, downloads or deletes it. The desktop
   keeps songs instead (Library, library-panel.ts). It does not float (floats: false): the takes are this page's. The
   rail's Library opens it on the web (src/app.ts); so does the record menu's View recordings, and a take just saved.

   A tools row (Find a recording), then the takes as kit rows: the name (14/500), its length and date quiet at the right
   (a take not yet saved says so there); Play, a latch lit while that take plays (a film opens in the player overlay);
   the more key opening a screen Menu: Rename, its downloads under a title (the take's own file first, then WAV, MID,
   Session, Share where the browser can: the export registry, note-export.ts), and Delete in danger, last (a take never
   downloaded is confirmed first, in the browser's own dialog: takes-shelf.ts). A right-click on a row opens the same
   Menu. A take whose save failed offers Retry save first. The rows' keys always show (the website runs on touch too).

   Select (a latch in the head) turns the rows into choices (each row's lamp lit while chosen); Download and Delete keys
   in the head act on the chosen ones (one file, or one zip; one confirmation for the lot: takes.ts api). Esc or Select
   again leaves it; so does an empty list.

   The display at rest: how many takes, the storage they take in this browser and whether it is kept; while a take
   plays, its name. Its hint: the last word (a download started, a name saved, takes deleted). A
   foot line offers to keep the browser's storage from automatic cleanup where the browser can (navigator.storage).
   Hooks the tests use: each row is .take-row[data-take-id] (role listitem); its keys are "Play X" / "Stop X" and
   "Options for X"; the head's keys are #rec-select, #rec-download, #rec-delete. */
import type {SidePanel, PanelContext} from '../side-panel.js';
import {h, key, iconKey, latch, field, openMenu, scroller} from '../kit.js';
import type {MenuItem, KitMenu, DisplayPart, TouchInfo, Words} from '../kit.js';
import type {TakesView} from '../takes-shelf.js';
import {fmtDur} from '../takes-shelf.js';
import type {Take, TakeShelf} from '../../record/takes.js';

declare module '../side-panel.js' {
  interface SidePanelIds { recordings: true }
}

export interface RecordingsParts {
  /** The take shelf's actions (takes-shelf.ts). */
  view: TakesView;
  /** The shelf's batch: save several (one file or a zip) and delete several (one confirmation). */
  batch: TakeShelf['api'];
  /** This browser's storage (NoteLibrary): how much the takes use and whether it is kept from automatic cleanup; ask to
      keep it. */
  storage: {status(): Promise<{usage?: number; persistent?: boolean}>; protect(): Promise<boolean>};
}

const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');
const when = (ms: number | undefined) => ms ? new Date(ms).toLocaleDateString(undefined, {month: 'short', day: 'numeric'}) : '';

interface RecordingsView {
  readonly el: HTMLElement;
  readonly tools: HTMLElement[];
  rest(): DisplayPart[];
  hint(): Words;
  onChange(fn: () => void): () => void;
  leave(): void;
  refresh(): void;
}

function buildView({view, batch, storage: store}: RecordingsParts): RecordingsView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  let query = '', selecting = false, menu: KitMenu | null = null, editing: string | null = null, line: Words = '', lineTimer = 0, working = false;
  const chosen = new Set<string>();
  const say = (text: Words) => { line = text; clearTimeout(lineTimer); if (text) lineTimer = window.setTimeout(() => { line = ''; changed(); }, 6000); changed(); };

  // ===== The head's keys: Select, and while selecting, Download and Delete (the chosen ones).
  const select = latch('Select', {on: () => selecting, set: v => { if (v) enter(); else leave(); }, compact: true, hint: ['choose takes to download or delete together', 'choose takes together', 'choose takes']});
  select.el.id = 'rec-select';
  const save = key('Download', {compact: true, hint: ['one file, or one zip of them', 'one file or a zip'], run: () => { void saveChosen(); }}); save.id = 'rec-download';
  const remove = key('Delete…', {compact: true, danger: true, hint: ['the chosen takes, after one question', 'the chosen takes'], run: () => { void deleteChosen(); }}); remove.id = 'rec-delete';
  function enter() { selecting = true; chosen.clear(); draw(); }
  function leave() { if (!selecting) return; selecting = false; chosen.clear(); draw(); }
  async function saveChosen() {
    if (!chosen.size || working) return;
    working = true; sync(); say('Preparing…');
    try {
      const saved = await batch.save([...chosen], (index, total) => say('Preparing ' + (index + 1) + ' of ' + total + '…'));
      say(!saved ? '' : saved.count === 1 ? 'Download started.' : ['Download started: ' + saved.count + ' recordings in one zip.', saved.count + ' recordings in one zip', 'Download started.']);
    } catch (error) { say(message(error) || ['Download could not start. Try again.', 'Download could not start.']); }
    finally { working = false; draw(); }
  }
  async function deleteChosen() {
    if (!chosen.size || working) return;
    working = true; sync();
    try { const gone = await batch.remove([...chosen]); if (gone) { say(gone === 1 ? '1 recording deleted.' : [gone + ' recordings deleted.', gone + ' deleted.']); chosen.clear(); } }
    catch (error) { say(message(error) || ['Could not delete these recordings. Try again.', 'Could not delete them. Try again.', 'Not deleted.']); }
    finally { working = false; draw(); }
  }

  // ===== The tools and the list.
  const find = field({label: 'Find a recording', placeholder: 'Find a recording', input: v => { query = v.trim().toLowerCase(); filter(); }});
  const list = h('div', 'kit-list rec-list'); list.setAttribute('role', 'list'); list.setAttribute('aria-label', 'Your recordings'); list.dataset.kit = 'list';
  const none = h('span', 'list-empty rec-empty'); none.hidden = true;
  const box = scroller({lines: '.kit-row'});
  box.body.append(list, none); box.el.classList.add('rec-scroller');
  // Keep this browser's storage (navigator.storage.persist), where it can.
  const keepWords = h('span', 'rec-keep-words');
  const keep = key('Keep', {compact: true, hint: ['asks the browser not to clear your recordings', 'keeps your recordings', 'keeps them'], run: () => { void protect(); }}); keep.id = 'rec-keep';
  const foot = h('div', 'rec-foot', keepWords, keep);
  const el = h('div', 'pg rec-page', h('div', 'rec-tools', find.el), box.el, foot);
  if (typeof ResizeObserver === 'function') new ResizeObserver(() => box.fit()).observe(box.el);

  let storage: {usage?: number; persistent?: boolean} = {};
  async function readStorage() {
    try { storage = await store.status(); } catch (_) { storage = {}; }
    sync(); changed();
  }
  async function protect() {
    keep.disabled = true;
    try { const granted = await store.protect(); await readStorage(); if (!granted) say(['Your browser did not keep it: download recordings you want to keep.', 'Not kept: download what you want to keep.', 'Not kept.']); }
    catch (_) { say(['Storage protection is unavailable. Download recordings you want to keep.', 'Protection unavailable: download to keep them.', 'Protection unavailable.']); }
    finally { keep.disabled = false; }
  }

  // ===== Rows.
  let rows: {take: Take; name: string; el: HTMLElement}[] = [];
  const meta = (take: Take) => [fmtDur(take.duration), when(take.createdAt), take.saving ? 'saving…' : take.persistent ? '' : 'not saved'].filter(Boolean).join(' · ');
  function items(take: Take, name: string, main: () => HTMLElement): MenuItem[] {
    const out: MenuItem[] = [];
    if (take.saveError) out.push({label: 'Retry save', run: () => view.retry(take)}, '-');
    out.push({label: 'Rename…', disabled: !!take.saving, run: () => rename(take, name, main())});
    const downloads = view.downloads(take);
    if (downloads.length) out.push('-', {title: 'Download'}, ...downloads.map(d => ({label: d.label, run: () => { say('Preparing ' + d.label + '…'); void d.run().then(() => say(view.note(take))); }})));
    out.push('-', {label: take.downloaded ? 'Delete' : 'Delete…', danger: true, disabled: !!take.saving, run: () => { void view.remove(take).then(done => { if (done) say('“' + name + '” deleted.'); }); }});
    return out;
  }
  const opened = (m: KitMenu) => { menu = m; };
  const menuClosed = () => { menu = null; queueMicrotask(() => { if (!menu?.open && pending) draw(); }); };
  function build(take: Take) {
    const name = view.title(take);
    const r = h('div', 'kit-row rec-row take-row'); r.setAttribute('role', 'listitem'); r.dataset.kit = 'row'; r.dataset.takeId = take.id;
    const isChosen = () => chosen.has(take.id);
    const main = h(selecting ? 'button' : 'span', 'main', h('i', 'lamp'), h('span', 'name', name), h('span', 'meta', meta(take)));
    if (main instanceof HTMLButtonElement) {
      main.type = 'button'; main.setAttribute('aria-pressed', String(isChosen())); main.setAttribute('aria-label', 'Choose ' + name);
      main.addEventListener('click', () => { if (isChosen()) chosen.delete(take.id); else chosen.add(take.id); r.classList.toggle('chosen', isChosen()); main.setAttribute('aria-pressed', String(isChosen())); sync(); changed(); });
    }
    r.classList.toggle('chosen', selecting && isChosen());
    r.classList.toggle('lit', !selecting && view.playing(take));
    // Its own words: the storage status for assistive tech and the tests (the meta says it short).
    const storageWord = h('span', 'kit-sr take-storage', view.storage(take)); storageWord.setAttribute('role', 'status');
    main.append(storageWord);
    const play = latch('Play', {on: () => view.playing(take), set: () => { void view.play(take); }, compact: true, hint: take.mode === 'video' ? 'opens the film' : 'plays it here'});
    play.el.classList.add('take-play'); play.el.setAttribute('aria-label', (view.playing(take) ? 'Stop ' : 'Play ') + name);
    const more = iconKey('more', 'More', {compact: true}); more.setAttribute('aria-label', 'Options for ' + name); more.classList.add('take-more');
    const keys = h('div', 'row-keys', play.el, more);
    r.append(main, keys);
    const mainOf = () => r.querySelector<HTMLElement>(':scope > .main')!;
    more.addEventListener('click', e => opened(openMenu(more, items(take, name, mainOf), {label: 'Options for ' + name, keyboard: e.detail === 0, onClose: menuClosed})));
    r.addEventListener('contextmenu', e => { if (selecting) return; e.preventDefault(); opened(openMenu({x: e.clientX, y: e.clientY}, items(take, name, mainOf), {label: 'Options for ' + name, keyboard: e.button !== 2, onClose: menuClosed})); });
    // A touched row reads its name and its length and date; its keys say what they do.
    r.addEventListener('kit-touch', e => {
      const d = (e as CustomEvent<TouchInfo>).detail; if (!d) return;
      Object.assign(d, {label: name, value: meta(take), hint: e.target === more ? ['rename · download · delete', 'more'] : e.target === play.el ? (take.mode === 'video' ? 'opens the film' : view.playing(take) ? 'stops it' : 'plays it here') : view.note(take) || view.storage(take).toLowerCase()});
    });
    return {take, name, el: r};
  }
  // Rename in place: the name becomes a field (Return saves, Esc puts it back, leaving it saves).
  function rename(take: Take, name: string, main: HTMLElement) {
    editing = take.id;
    const f = field({label: 'Recording name', search: false, value: () => name});
    const editor = h('div', 'main rec-rename', h('i', 'lamp'), f.el);
    main.replaceWith(editor);
    f.input.maxLength = 80; f.input.focus(); f.input.select();
    let done = false;
    const finish = async (keep: boolean) => {
      if (done) return; done = true;
      if (keep && await view.rename(take, f.input.value)) say('Name saved.');
      editing = null; draw();
      list.querySelector<HTMLElement>(`[data-take-id="${CSS.escape(take.id)}"] .take-more`)?.focus();
    };
    f.input.addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); void finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); void finish(false); }
    });
    f.input.addEventListener('blur', () => { void finish(true); });
  }
  // A redraw waits while a name is being edited or a row's Menu is open (it would take them away).
  let pending = false;
  function draw() {
    if (editing || menu?.open) { pending = true; return; }
    pending = false;
    const takes = view.takes();
    for (const id of [...chosen]) if (!takes.some(t => t.id === id)) chosen.delete(id);
    if (selecting && !takes.length) selecting = false;
    const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('.rec-row')?.dataset.takeId;
    const which = document.activeElement?.classList.contains('take-more') ? '.take-more' : document.activeElement?.classList.contains('take-play') ? '.take-play' : '.main';
    rows = takes.map(build);
    list.replaceChildren(...rows.map(r => r.el));
    list.classList.toggle('selecting', selecting);
    if (focused) list.querySelector<HTMLElement>(`[data-take-id="${CSS.escape(focused)}"] ${which}`)?.focus({preventScroll: true});
    filter(); sync(); changed();
  }
  function filter() {
    for (const r of rows) r.el.hidden = !!query && !r.name.toLowerCase().includes(query);
    const shown = rows.some(r => !r.el.hidden);
    none.hidden = shown;
    none.textContent = !rows.length ? 'No recordings yet. Record with ● on the display; your takes are kept here.' : 'No matches. Try another name.';
    find.input.disabled = !rows.length; find.el.classList.toggle('off', !rows.length);
    requestAnimationFrame(() => box.fit());
  }
  function sync() {
    const n = view.takes().length;
    select.sync(); select.el.hidden = !n && !selecting;
    save.hidden = remove.hidden = !selecting;
    save.disabled = remove.disabled = working || !chosen.size;
    const persist = !!(navigator as Navigator & {storage?: {persist?: unknown}}).storage?.persist;
    foot.hidden = !n || !persist || !!storage.persistent;
    keepWords.textContent = 'Your browser may clear recordings it needs room for.';
  }
  // Up, Down, Home and End between the rows that show (a row's own keys are Tab's); Esc leaves Select.
  list.addEventListener('keydown', e => {
    if (e.key === 'Escape' && selecting) { e.preventDefault(); e.stopPropagation(); leave(); select.el.focus(); return; }
    const stops = [...list.querySelectorAll<HTMLElement>(':scope > .kit-row:not([hidden]) > button.main, :scope > .kit-row:not([hidden]) .take-play')], at = stops.indexOf(e.target as HTMLElement);
    if (at < 0) return;
    const to = e.key === 'ArrowDown' ? Math.min(stops.length - 1, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? stops.length - 1 : -1;
    if (to < 0) return;
    e.preventDefault(); e.stopPropagation(); stops[to].focus(); stops[to].scrollIntoView({block: 'nearest'}); box.thumbs();
  });
  view.onChange(draw);
  window.addEventListener('note-library-change', () => { void readStorage(); });
  draw(); void readStorage();
  const mb = () => storage.usage != null && Number.isFinite(storage.usage) ? (storage.usage / 1048576).toFixed(1) + ' MB' : '';
  return {el, tools: [select.el, save, remove], leave,
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    refresh() { void readStorage(); requestAnimationFrame(() => box.fit()); },
    rest() {
      const takes = view.takes(), playing = takes.find(t => view.playing(t));
      if (selecting) return [{label: 'selected', value: chosen.size + ' of ' + takes.length, ink: chosen.size ? 'on' : undefined}];
      return [{label: 'takes', value: String(takes.length)}, ...(mb() ? [{label: 'stored', value: mb()}] : []),
        ...(takes.length ? [{label: 'kept', value: storage.persistent ? 'protected' : 'in this browser'}] : []),
        ...(playing ? [{label: 'playing', value: view.title(playing), ink: 'on'}] : [])];
    },
    hint: () => line || (selecting ? ['choose takes, then download or delete them', 'choose, then download or delete', 'choose takes'] : '')};
}

/** The Recordings panel (website): the view made once, moved in on mount and out on unmount. */
export function recordingsPanel(_doc: Document, parts: RecordingsParts): SidePanel {
  const view = buildView(parts);
  let ctx: PanelContext | null = null, off: (() => void) | null = null;
  const show = (): void => { if (!ctx) return; ctx.display?.rest(view.rest()); ctx.status(view.hint()); };
  return {
    id: 'recordings', title: 'Recordings', floats: false,
    focusRoot: () => view.el.querySelector<HTMLElement>('.rec-row .take-play') || view.el.querySelector<HTMLElement>('input') || null,
    mount(root, context) {
      ctx = context || null;
      root.append(view.el);
      ctx?.tools.prepend(...view.tools);
      off = view.onChange(show);
      show(); view.refresh();
    },
    unmount() {
      off?.(); off = null; ctx = null; view.leave();
      view.el.remove(); for (const t of view.tools) t.remove();
    },
  };
}
