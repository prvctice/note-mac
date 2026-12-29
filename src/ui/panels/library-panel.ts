/* The Library panel: the
   desktop's songs, docked in the split view (side-panel.ts). Desktop only: the website keeps its older Library card
   (Setups, Recordings; field-ui.ts, session-ui.ts), which is not rebuilt. The rail's
   Library is its door on the desktop (src/app.ts).

   It pops out into its own window: the song list is the native side's (desktop_songs), asked again as it
   mounts and after every change made there, an export from it opens the Export window over that window, and a deleted
   song's undo (the head's Undo key) is that window's while it shows there.

   It has a tools row (the Field "Find a song" and the primary key "New song"), then the songs as kit rows, one
   line each: the name (14/500) and when it changed (12 muted, a column at the right); the open song is the lit row
   with its lamp. Export (a compact key) and the more key show on the open row and on the row pointed at or holding
   focus, hidden but keeping their room on the others; long names end in an ellipsis. The more key opens the kit Menu
   (Rename, Export audio… ⇧⌘E, Export MIDI… ⌥⇧⌘E, Delete song); Export opens the formats (MP3 only where the add-on
   ships: desktop_settings exports, asked as the Menu opens), a lit dot on the one used last, then MIDI; a right-click on a row opens its more Menu. The list scrolls inside itself (the kit scroller, its
   thumb at the edge, ending on a whole row) under the tools, which stay.

   Behaviour kept from the Library card's Songs (createSongShelf, once session-ui.ts): open a song (its row),
   rename in place (Return saves, Esc puts the name back, leaving the field saves), delete with its undo (the hint says
   what was deleted and an Undo key stands in the head until the next deletion or until NOTE quits; ⌘Z undoes it from
   anywhere while it is the latest change), Recently deleted (a row under the songs that shows them: Restore, or Remove
   for good…, the one thing that asks first), search, New song (keeps the open one), the one-song hint, Up/Down/Home/End between the rows, and
   every refusal said in words (one export at a time, a song opening, recording). The line under the
   search is the display's hint. The display at rest: `song` the open song's name · `songs` how many. A touched row
   reads its name and when it changed.

   Hooks the tests use: each row is [data-song-id] (role listitem), its button names the song ("Open X", or "X, the
   open song"), its keys are "Export X" and "Options for X"; the Undo key is #library-undo. */
import {barBeats} from '../time-signature.js';
import type {SidePanel, PanelContext} from '../side-panel.js';
import {h, field, key, iconKey, row as kitRow, openMenu, scroller, fullWords} from '../kit.js';
import type {MenuItem, KitMenu, DisplayPart, TouchInfo, Words} from '../kit.js';
import {desktopSongs, songName, songNames, songTime, exportReady} from '../../desktop/songs.js';
import type {Songs, Song, DeletedSong} from '../../desktop/songs.js';
import {alert, confirm} from '../notify.js';
import {connectSongExport, exportRun, AUDIO_FORMATS, formatWord, lastAudioFormat, rememberAudioFormat, STEMS_LABEL, STEMS_LINE, PROJECT_LINE, FINISHES, FINISH_LINE, finishWord, lastFinish, rememberFinish} from '../../desktop/export.js';
import {openVideoOptions} from '../video-options.js';
import {settingsBridge} from '../../desktop/settings.js';
import type {AudioFormat} from '../../desktop/export.js';
import type {GraphicPainter} from '../kit.js';
import {footLive, ticker, fill, hline, word} from './foot-live.js';
import {NoteDeal} from '../note-deal.js';
import {snapshot as desktopSnapshot} from '../../desktop/client.js';
import {inkFor} from '../../drums/drum-model.js';
import {tracksShown} from '../../core/tracks.js';
import type {DrumMachine} from '../../platform/protocol.generated.js';

// ===== The foot screen: the open song's shape, from the Tracks band's own looper (its notes, length and
// position) and the song's drum machine (the desktop's snapshot). Its tracks (as many as the song uses) as rows over the song's length, a tick at
// each bar, each note a run of lamps at its pitch in its track's ink; the drums beneath in their pattern's ink, a lamp
// per step that sounds; while it plays, a column walks with the transport.
/** The steps that sound in bar `bar` of the drums (Pattern mode: the selected pattern, its pages in turn; Song mode: the
    chain's pattern for that bar), as sixteenths of the bar. */
function drumSteps(m: DrumMachine, bar: number): number[] {
  const slot = m.mode === 'song' ? m.chain?.[bar] ?? null : m.selected; if (slot == null) return [];
  const p = m.patterns.find(x => x.slot === slot); if (!p) return [];
  const steps = m.barSteps || 16, pages = Math.max(1, Math.ceil(p.length / steps)), page = (m.mode === 'song' ? 0 : bar % pages), out = new Set<number>();
  for (const lane of p.lanes) for (const st of lane.steps || []) if (Math.floor(st.at / steps) === page) out.add(st.at % steps);
  return [...out].sort((a, b) => a - b);
}
/** A lane's quiet field: every other lamp, in a checker. */
const checker = (x: number, y: number, w: number, h: number): number[] => { const out: number[] = []; for (let r = y; r < y + h; r++) for (let c = x + ((r + x) % 2); c < x + w; c += 2) out.push(c, r); return out; };
function songShape(g: GraphicPainter): string {
  const lp = footLive.looper(), len = lp?.length || 0, machine = desktopSnapshot.drums?.machine ?? null;
  if (!lp || len <= 0) return 'none';
  const W = g.lampCols, H = g.lampRows, x0 = 0, w = W, top = 5;
  // A row per track the song uses (src/core/tracks.ts tracksShown: one to six on the desktop), then the drums.
  const tracks = tracksShown(lp as Parameters<typeof tracksShown>[0]), rows = tracks + (machine ? 1 : 0), gap = 2, rh = Math.floor((H - top - gap * (rows - 1)) / rows);
  if (rh < 3 || w < 32) return 'none';
  const bar = barBeats(lp.meter), bars = Math.max(1, Math.ceil(len / bar - 1e-6)), bx = (beat: number) => x0 + Math.round(beat / len * (w - 1));
  const notes = lp.notes();
  const ticks: number[] = [];
  for (let b = 0; b < bars; b++) { const x = bx(b * bar); for (let r = top; r < H; r += 2) ticks.push(x, r); word(g, String(b + 1), x + 1, top - 1); }
  g.lamps(ticks, g.white, .16);
  let lit = 0;
  for (let t = 0; t < tracks; t++) {
    const y = top + t * (rh + gap), ink = NoteDeal.current.tracks[t]?.bg || g.white, mine = notes.filter(n => n.track === t);
    g.lamps(checker(x0, y, w, rh), ink, .1);
    if (!mine.length) continue;
    const lo = Math.min(...mine.map(n => n.midi)), hi = Math.max(...mine.map(n => n.midi)), span = Math.max(1, hi - lo);
    const on: number[] = [];
    for (const n of mine) {
      const yy = y + rh - 1 - Math.round((n.midi - lo) / span * (rh - 1)), a = bx(n.beat), b = Math.max(a + 1, bx(n.beat + n.duration));
      hline(on, a, yy, Math.min(b, x0 + w) - a);
    }
    lit += mine.length; g.lamps(on, ink);
  }
  let hits = 0;
  if (machine) {
    const y = top + tracks * (rh + gap), ink = inkFor(machine.selected)?.ink || g.white, on: number[] = [];
    g.lamps(checker(x0, y, w, rh), ink, .1);
    for (let b = 0; b < bars; b++) for (const st of drumSteps(machine, b)) { const x = bx(b * bar + st / 4); hline(on, x, y + Math.floor(rh / 2), 1); hits++; }
    g.lamps(on, ink);
  }
  const beat = lp.beat;
  let col = -1;
  if (beat != null) { col = bx(((beat % len) + len) % len); g.lamps(fill([], col, top, 1, H - top), g.white, .7); }
  return `song bars ${bars} tracks ${tracks} notes ${lit} drums ${machine ? hits : '-'} column ${col}`;
}


declare module '../side-panel.js' {
  interface SidePanelIds { library: true }
}

export interface LibraryView {
  readonly el: HTMLElement;
  /** The Undo key, for the panel's head while a deleted song can be brought back. */
  readonly undo: HTMLButtonElement;
  rest(): DisplayPart[];
  /** What it says: the last thing done (a result), or the one-song hint. */
  hint(): Words;
  onChange(fn: () => void): () => void;
  /** Read the list again (the panel opens: the times are the files'). */
  refresh(): void;
}

const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');
/** Whether this copy of NOTE ships the MP3 add-on: the native side's answer (desktop_settings exports, as Settings →
    Export reads it), asked each time the Export Menu opens (it waits for the answer, a quarter second at most); null with
    no answer (no bridge), and MP3 is offered then, as before (the export itself refuses it in words when the add-on is
    missing). */
let mp3: boolean | null = null;
async function askExports(): Promise<void> {
  const bridge = settingsBridge(); if (!bridge) return;
  try { await Promise.race([bridge.exports().then(e => { mp3 = e.mp3; }), new Promise(ok => setTimeout(ok, 250))]); } catch { /* keep what was known */ }
}
/** The formats the Export Menu offers (src/desktop/export.ts): every audio format, MP3 only with the add-on. */
const offered = (): readonly AudioFormat[] => AUDIO_FORMATS.filter(f => f !== 'mp3' || mp3 !== false);

/** Build the view: once, on the desktop, when the panel is made (src/app.ts registers it at boot, so ⌘Z reaches a
    deleted song's undo whether or not the Library is open). */
export function buildLibraryView(songs: Songs): LibraryView {
  const listeners = new Set<() => void>(), changed = () => { mark(); for (const fn of [...listeners]) fn(); };

  // ===== The tools: Find a song, New song.
  let query = '';
  const find = field({label: 'Find a song', placeholder: 'Find a song', input: v => { query = v.trim().toLowerCase(); filter(); }});
  const create = key('New song', {primary: true, run: () => act(async () => {
    say(await songs.create() ? ['A new song is open. The last one is kept.', 'A new song is open.'] : 'This song is new already.');
  })});
  const tools = h('div', 'lib-tools', find.el, create);

  // ===== The list: rows in a scroller of their own under the tools.
  const list = h('div', 'kit-list lib-list'); list.setAttribute('role', 'list'); list.setAttribute('aria-label', 'Your songs'); list.dataset.kit = 'list';
  const none = h('span', 'list-empty lib-empty'); none.hidden = true;
  const box = scroller({lines: '.kit-row'});
  box.body.append(list, none);
  box.el.classList.add('lib-scroller');
  const el = h('div', 'pg lib-page', tools, box.el);
  new ResizeObserver(() => box.fit()).observe(box.el);

  // ===== The hint: what just happened, the Undo key while a deleted song can be brought back (it names the song).
  const undo = key('Undo', {compact: true, hint: () => songs.deleted ?? '',
    run: () => { void songs.restoreDeleted().then(done => { if (done) say('Undone.'); }).catch(error => say(message(error))); }});
  undo.id = 'library-undo'; undo.hidden = true;
  // What it says: a line of what was just done (a result: the display gives it the room) in its forms, longest first.
  let line: string[] = [], lineTimer = 0, said = 0;
  // The hint as text on the page too (data-hint, its longest form, with data-said counting what was said), for the tests.
  const mark = () => { el.dataset.hint = fullWords(hint()); el.dataset.said = String(said); };
  const hint = (): Words => line.length ? {result: line}
    : (songs.list?.songs.length || 0) === 1 ? ['New song keeps this one and starts another.', 'New song keeps this one.'] : '';
  /** hold: the line stays until the next one (an export that takes a while). text: one form or several, longest first. */
  function say(text: string | string[], hold = false, ms = 5000) {
    clearTimeout(lineTimer);
    line = (typeof text === 'string' ? [text] : text).filter(Boolean); said++; mark();
    if (line.length && !hold) lineTimer = window.setTimeout(() => { line = []; mark(); changed(); }, ms);
    changed();
  }
  function showUndo() {
    undo.hidden = !songs.deleted;
    undo.title = songs.deleted ?? '';
    if (songs.undoesFirst && songs.undoLabel === songs.deleted) undo.setAttribute('aria-keyshortcuts', 'Meta+Z'); else undo.removeAttribute('aria-keyshortcuts');
  }
  async function act(fn: () => Promise<unknown>) {
    if (songs.busy) return;
    try { await fn(); } catch (error) { say(message(error)); }
  }

  // ===== Export: exportRun.busy (this page's export until it has ended, or the engine's songs.exporting). The
  // Export window (its own window: src/ui/export-window.ts) shows it once its file is chosen, and how it ended; the
  // Library says only a refusal before that (nothing while the save sheet is open).
  const exportWhy = () => !exportReady ? 'Export is not connected yet.' : exportRun.busy || songs.exporting ? 'One export at a time: this one is still going.'
    : songs.busy ? 'One moment: a song is opening.' : '';
  /** The reasons' short forms (the display's narrower lines). */
  const WHY_SHORT: Record<string, string> = {'Export is not connected yet.': 'Not connected yet.', 'One export at a time: this one is still going.': 'One export at a time.',
    'One moment: a song is opening.': 'A song is opening.'};
  function exportAs(song: Song, name: string, kind: AudioFormat | 'midi' | 'stems' | 'dawproject') {
    void act(async () => {
      const why = exportWhy(); if (why) { say(why); return; }
      if (kind !== 'midi' && kind !== 'stems' && kind !== 'dawproject') rememberAudioFormat(kind);
      // The open song as the session holds it (no id: it needs no song list); another song by id, from its file.
      const started = exportRun.start(song.current ? {kind, name} : {kind, id: song.id, name});
      render(); say('');
      try { await started; }
      catch (error) { say(message(error)); }
      finally { render(); }
    });
  }

  // ===== Rows.
  let editing: string | null = null, menu: KitMenu | null = null, drawn = '', deferred = false;
  let rows: {song: Song; name: string; el: HTMLElement}[] = [];
  // Recently deleted: one row under the songs, which shows the deleted ones under it.
  let binOpen = false, binRows: {name: string; el: HTMLElement}[] = [];
  const meta = (song: Song) => song.empty ? 'Empty' : 'Changed ' + songTime(song.modified);
  // A Menu closed (another may be opening in its place: the render waits a moment for it).
  const menuClosed = () => { menu = null; queueMicrotask(() => { if (deferred && !menu?.open) render(); }); };
  function revealCopy(copy: Song) {
    const row = rows.find(r => r.song.id === copy.id);
    if (row?.el.hidden) { query = ''; find.input.value = ''; filter(); }
    row?.el.querySelector<HTMLElement>(':scope > .main')?.focus({preventScroll: true});
    row?.el.scrollIntoView({block: 'nearest'});
  }
  async function showHistory(song: Song, name: string) {
    const versions = await songs.versionHistory(song.id);
    if (!el.isConnected || menu?.open || songs.busy) return;
    if (!versions.length) { say(['No earlier versions yet. NOTE keeps them as you edit.', 'No earlier versions yet.']); return; }
    // Use the same row menu and keyboard controls as the rest of the Library.
    // Page the versions so even short windows can reach every item.
    const pageSize = Math.max(2, Math.min(7, Math.floor((innerHeight - 152) / 32)));
    const date = new Intl.DateTimeFormat(undefined, {month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit', second: '2-digit'});
    function page(start: number) {
      const anchor = rows.find(r => r.song.id === song.id)?.el.querySelector<HTMLElement>(':scope > .main');
      if (!anchor?.isConnected) return;
      const items: MenuItem[] = [{title: 'Restore as a new copy'}];
      const visible = versions.slice(start, start + pageSize);
      for (const v of visible) {
        const label = date.format(v.savedAt);
        const repeated = versions.some(other => other !== v && date.format(other.savedAt) === label);
        items.push({
          label: label + (repeated ? ' · ' + String(v.savedAt % 1000).padStart(3, '0') + ' ms' : ''),
          shortcut: v.recovered ? 'Recovered' : undefined,
          run: () => act(async () => {
            const {copy, missingAudio} = await songs.restoreVersion(song.id, v.id);
            revealCopy(copy);
            say(['“' + copy.name + '” is in Library. The original is unchanged.', 'Restored a copy in Library.']);
            if (missingAudio) await alert('The restored copy is missing audio.', {detail:
              (missingAudio === 1 ? 'One recording or drum sample is missing.' : missingAudio + ' recordings or drum samples are missing.') +
              ' NOTE kept the file references in “' + copy.name + '”. The original song is unchanged.'});
          }),
        });
      }
      if (start || start + pageSize < versions.length) items.push('-');
      if (start) items.push({label: 'Newer versions', run: () => page(start - pageSize)});
      if (start + pageSize < versions.length) items.push({label: 'Older versions', run: () => page(start + pageSize)});
      menu = openMenu(anchor, items, {label: 'Version history for ' + name, screen: false, keyboard: true, onClose: menuClosed});
    }
    page(0);
  }
  const songItems = (song: Song, name: string, main: () => HTMLElement): MenuItem[] => [
    {label: 'Rename…', run: () => rename(song, name, main())},
    {label: 'Duplicate song', run: () => act(async () => {
      const copy = await songs.duplicate(song.id);
      revealCopy(copy);
      say(['Created “' + copy.name + '”. The open song is unchanged.', 'Created “' + copy.name + '”.', 'Copy saved in Library.']);
    })},
    {label: 'Version history…', run: () => act(() => showHistory(song, name))},
    {label: 'Export audio…', shortcut: '⇧⌘E', run: () => exportAs(song, name, lastAudioFormat())},
    finishItem(song, name, () => openSongMenu(song, name, main, true)),
    {label: 'Export MIDI…', shortcut: '⌥⇧⌘E', run: () => exportAs(song, name, 'midi')},
    {label: 'Export universal folder…', hint: STEMS_LINE, run: () => exportAs(song, name, 'stems')},
    {label: 'Export DAWproject…', hint: PROJECT_LINE, run: () => exportAs(song, name, 'dawproject')},
    videoItem(song, name, 'Export video…', main),
    '-',
    {label: 'Delete song', danger: true, run: () => act(async () => { await songs.remove(song.id); say('“' + name + '” deleted.', false, 12000); })},
  ];
  const openSongMenu = (song: Song, name: string, main: () => HTMLElement, keyboard: boolean) => {
    const anchor = main().closest('.lib-row')?.querySelector<HTMLElement>('[data-kit="icon-key"]') ?? main();
    menu = openMenu(anchor, songItems(song, name, main), {label: 'Options for ' + name, keyboard, onClose: menuClosed});
    tellLines(menu);
  };
  /** Finish: how this and the next audio or video export is mastered, in a Menu of its own that opens in this one's
      place; choosing comes back. */
  const finishItem = (song: Song, name: string, back: () => void): MenuItem => ({
    label: 'Finish: ' + finishWord(lastFinish()) + ' ▶', hint: FINISH_LINE, run: () => queueMicrotask(() => openFinish(song, name, back)),
  });
  function openFinish(song: Song, name: string, back: () => void): void {
    const anchor = rows.find(r => r.song.id === song.id)?.el.querySelector<HTMLElement>('.kit-key');
    if (!anchor?.isConnected) return;
    const chosen = lastFinish();
    menu = openMenu(anchor, [...FINISHES.map(f => ({label: finishWord(f), checked: f === chosen, run: () => { rememberFinish(f); queueMicrotask(back); }})),
      '-' as const, {label: 'Listen…', run: () => listen(song, name)}], {label: 'Finish for ' + name, keyboard: true, onClose: () => { untell(); menuClosed(); }});
  }
  /** Listen…: the finishes on the format used last, in the Export window. */
  function listen(song: Song, name: string): void {
    void act(async () => {
      const why = exportWhy(); if (why) { say(why); return; }
      const kind = lastAudioFormat();
      say('');
      try { await exportRun.listen(song.current ? {kind, name} : {kind, id: song.id, name}); }
      catch (error) { say(message(error)); }
      finally { render(); }
    });
  }
  /** Items whose line the display says while they are under the pointer or focused. */
  function tellLines(of: KitMenu): void {
    for (const [label, forms] of [[STEMS_LABEL, [STEMS_LINE, STEMS_SHORT]], ['Finish:', [FINISH_LINE, FINISH_SHORT]]] as const) {
      const item = of.el.querySelector<HTMLElement>(`[data-label^="${label}"]`);
      for (const on of ['pointerenter', 'focus']) item?.addEventListener(on, () => say([...forms], true));
      for (const off of ['pointerleave', 'blur']) item?.addEventListener(off, untell);
    }
  }
  /** The stems line's shorter form, and letting go of it (the Menu closed, or another item pointed at). */
  const STEMS_SHORT = 'For Ableton Live, Logic Pro and Reason.';
  const FINISH_SHORT = 'Audio and video only.';
  const untell = () => { if (line[0] === STEMS_LINE || line[0] === FINISH_LINE) say(''); };
  /** Video: the open song only (its visual films it as it plays here); its options step opens at `at`. */
  const videoItem = (song: Song, name: string, label: string, at: () => HTMLElement): MenuItem => song.current
    ? {label, run: () => { const why = exportWhy(); if (why) { say(why); return; } const el = at(); queueMicrotask(() => { menu = openVideoOptions(el.isConnected ? el : {x: innerWidth / 2, y: innerHeight / 3}, {name, say, onClose: menuClosed}); }); }}
    : {label, disabled: true, hint: 'Open this song to film it: the visual films the open song.', run: () => {}};
  const openExportMenu = (song: Song, name: string, exp: () => HTMLElement, keyboard: boolean) => {
    menu = openMenu(exp(), exportItems(song, name, exp), {label: 'Export ' + name + ' as', keyboard, onClose: () => { untell(); menuClosed(); }});
    // Stems or Finish under the pointer or focused: the display says what you get.
    tellLines(menu);
    // From the keyboard, focus rests on the format used last.
    if (keyboard) menu.el.querySelector<HTMLElement>('[role=menuitemradio][aria-checked=true]')?.focus();
  };
  const exportItems = (song: Song, name: string, at: () => HTMLElement): MenuItem[] => {
    const last = lastAudioFormat();
    return [...offered().map(f => ({label: formatWord(f), checked: f === last, run: () => exportAs(song, name, f)})),
      finishItem(song, name, () => openExportMenu(song, name, at, true)), '-', {label: 'MIDI', run: () => exportAs(song, name, 'midi')},
      {label: STEMS_LABEL, hint: STEMS_LINE, run: () => exportAs(song, name, 'stems')},
      {label: 'Editable project (.dawproject)', hint: PROJECT_LINE, run: () => exportAs(song, name, 'dawproject')}, videoItem(song, name, 'Video…', at)];
  };
  function build(song: Song, name: string) {
    const exp = key('Export', {compact: true}), more = iconKey('more', 'More', {compact: true});
    exp.setAttribute('aria-label', 'Export ' + name); more.setAttribute('aria-label', 'Options for ' + name);
    const why = exportWhy();
    if (why) { exp.setAttribute('aria-disabled', 'true'); exp.title = why; }
    const r = kitRow({name, meta: meta(song), lit: () => song.current, keys: [exp, more], disabled: () => songs.busy && !song.current,
      choose: () => act(async () => {
        if (song.current) return;
        say('Opening “' + name + '”…');
        await songs.open(song.id); say('');
      })});
    r.el.dataset.songId = song.id; r.el.classList.add('lib-row');
    // Its keys, touched, read the song and what they do.
    r.el.addEventListener('kit-touch', e => {
      const d = (e as CustomEvent<TouchInfo>).detail; if (!d) return;
      const now = r.el.querySelector(':scope > .main > .meta')?.textContent || d.value;   // the time as printed now
      if (e.target === exp) Object.assign(d, {label: name, value: now, hint: exportWhy() ? [exportWhy(), WHY_SHORT[exportWhy()] || ''] : 'export'});
      else if (e.target === more) Object.assign(d, {label: name, value: now, hint: 'rename · duplicate · history · export · delete'});
      else d.value = now;
    });
    const main = () => r.el.querySelector<HTMLElement>(':scope > .main')!;
    main().setAttribute('aria-label', song.current ? name + ', the open song' : 'Open ' + name);
    exp.addEventListener('click', async e => {
      const now = exportWhy(); if (now) { say(now); return; }
      const keyboard = e.detail === 0;
      await askExports();
      if (!exp.isConnected) return;
      openExportMenu(song, name, () => exp, keyboard);
    });
    more.addEventListener('click', e => { menu = openMenu(more, songItems(song, name, main), {label: 'Options for ' + name, keyboard: e.detail === 0, onClose: menuClosed}); tellLines(menu); });
    // A right-click on the row (at the pointer), or the ContextMenu key or ⇧F10 on it (under it): the same Menu.
    r.el.addEventListener('contextmenu', e => { e.preventDefault(); menu = openMenu({x: e.clientX, y: e.clientY}, songItems(song, name, main), {label: 'Options for ' + name, keyboard: e.button !== 2, onClose: menuClosed}); tellLines(menu); });
    r.el.addEventListener('keydown', e => {
      if (e.key !== 'ContextMenu' && !(e.key === 'F10' && e.shiftKey)) return;
      e.preventDefault(); e.stopPropagation();
      const b = r.el.getBoundingClientRect();
      menu = openMenu({x: b.left, y: b.bottom + 4}, songItems(song, name, main), {label: 'Options for ' + name, keyboard: true, onClose: menuClosed});
      tellLines(menu);
    });
    return {song, name, el: r.el};
  }
  // ===== Recently deleted.
  const bringBack = (song: DeletedSong, name: string) => act(async () => { await songs.bringBack(song.id); say('“' + name + '” restored.'); });
  const removeForGood = (song: DeletedSong, name: string) => act(async () => {
    if (!await confirm('Remove “' + name + '” for good?', {action: 'Remove', detail: 'NOTE cannot bring it back. Its file and versions go to the Mac’s Trash.'})) return;
    await songs.removeForGood(song.id);
    say(['“' + name + '” is in the Mac’s Trash.', 'Moved to the Mac’s Trash.']);
  });
  const deletedItems = (song: DeletedSong, name: string): MenuItem[] => [
    {label: 'Restore', run: () => bringBack(song, name)},
    '-',
    {label: 'Remove for good…', danger: true, run: () => removeForGood(song, name)},
  ];
  function buildDeleted(song: DeletedSong, name: string) {
    const restore = key('Restore', {compact: true}), more = iconKey('more', 'More', {compact: true});
    restore.setAttribute('aria-label', 'Restore ' + name); more.setAttribute('aria-label', 'Options for ' + name);
    const menuAt = (at: HTMLElement | {x: number; y: number}, keyboard: boolean) => { menu = openMenu(at, deletedItems(song, name), {label: 'Options for ' + name, keyboard, onClose: menuClosed}); };
    const r = kitRow({name, meta: 'Deleted ' + songTime(song.deleted), keys: [restore, more], disabled: () => songs.busy, choose: () => menuAt(more, false)});
    r.el.dataset.deletedId = song.id; r.el.classList.add('lib-row');
    restore.addEventListener('click', () => { void bringBack(song, name); });
    more.addEventListener('click', e => menuAt(more, e.detail === 0));
    r.el.addEventListener('contextmenu', e => { e.preventDefault(); menuAt({x: e.clientX, y: e.clientY}, e.button !== 2); });
    return {name, el: r.el};
  }
  function binRow(count: number): HTMLElement {
    const r = kitRow({name: 'Recently deleted', meta: count === 1 ? '1 song' : count + ' songs', choose: () => {
      binOpen = !binOpen; drawn = ''; render();
      list.querySelector<HTMLElement>('.lib-bin > .main')?.focus();
      if (binOpen) say(['Deleted songs stay here for 30 days, then go to the Mac’s Trash.', 'Kept here for 30 days.']);
    }});
    r.el.classList.add('lib-bin');
    r.el.querySelector(':scope > .main')!.setAttribute('aria-expanded', String(binOpen));
    return r.el;
  }
  // Rename in place: the name becomes a field (Return saves, Esc puts it back, leaving it saves).
  function rename(song: Song, name: string, main: HTMLElement) {
    editing = song.id;
    const f = field({label: 'Rename song', search: false, value: () => name});
    const editor = h('div', 'main lib-rename', h('i', 'lamp'), f.el);
    main.replaceWith(editor);
    f.input.maxLength = 80; f.input.focus(); f.input.select();
    let done = false;
    const finish = async (save: boolean) => {
      if (done) return; done = true;
      if (save) {
        // Left as the default name, it stays the default (it follows the song's first take).
        try { await songs.rename(song.id, f.input.value.trim() === name && !song.name ? '' : f.input.value); say('Renamed.'); }
        catch (error) { say(message(error)); }
      }
      editing = null; drawn = ''; render();
      list.querySelector<HTMLElement>(`[data-song-id="${CSS.escape(song.id)}"] > .main`)?.focus();
    };
    f.input.addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); void finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); void finish(false); }
    });
    f.input.addEventListener('blur', () => { void finish(true); });
  }
  // A re-render waits while a name is being edited or a row's Menu is open (it would take them away), and skips when
  // nothing it shows changed.
  function render() {
    if (editing || menu?.open) { deferred = true; return; }
    deferred = false;
    const all = songs.list?.songs || [], names = songNames(all), bin = songs.list?.deleted || [];
    create.disabled = songs.busy || !songs.list;
    // The rows are built again only when what they are changes (the songs, their order, names, which is open, whether
    // they can act); a list read again with only new times keeps the rows (and the pointer's and focus's place on them)
    // and prints the times.
    const key = JSON.stringify([all.map(s => [s.id, names.get(s.id), s.current, s.empty]), songs.busy, songs.error, exportReady, exportRun.busy || songs.exporting, !!songs.list, binOpen, bin.map(s => [s.id, s.name])]);
    if (key === drawn) {
      for (const r of rows) { const song = all.find(s => s.id === r.song.id); if (song) { r.song = song; const m = r.el.querySelector(':scope > .main > .meta'); if (m && m.textContent !== meta(song)) m.textContent = meta(song); } }
      return;
    }
    drawn = key;
    const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('.lib-row')?.dataset.songId;
    rows = all.map(song => build(song, names.get(song.id)!));
    binRows = binOpen ? bin.map(song => buildDeleted(song, songName(song))) : [];
    list.replaceChildren(...rows.map(r => r.el), ...(bin.length ? [binRow(bin.length), ...binRows.map(r => r.el)] : []));
    if (songs.error && !songs.list) say('Your songs are unavailable. ' + songs.error);
    if (focused) list.querySelector<HTMLElement>(`[data-song-id="${CSS.escape(focused)}"] > .main`)?.focus({preventScroll: true});
    filter();
    changed();
  }
  function filter() {
    for (const r of [...rows, ...binRows]) r.el.hidden = !!query && !r.name.toLowerCase().includes(query);
    const shown = [...rows, ...binRows].some(r => !r.el.hidden);
    none.hidden = shown;
    none.textContent = !rows.length ? (songs.list ? 'No songs yet. Record something and it is kept here.' : 'Reading your songs…')
      : 'No song has that name. Try another, or clear the search.';
    requestAnimationFrame(() => box.fit());
  }
  // Up, Down, Home and End between the rows that show (a row's own keys are Tab's).
  list.addEventListener('keydown', e => {
    const mains = [...list.querySelectorAll<HTMLButtonElement>(':scope > .kit-row:not([hidden]) > button.main:not(:disabled)')], at = mains.indexOf(e.target as HTMLButtonElement);
    if (at < 0) return;
    const to = e.key === 'ArrowDown' ? Math.min(mains.length - 1, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? mains.length - 1 : -1;
    if (to < 0) return;
    e.preventDefault(); e.stopPropagation(); mains[to].focus(); mains[to].scrollIntoView({block: 'nearest'}); box.thumbs();
  });
  songs.onChange(render);
  songs.onChange(showUndo);
  showUndo();
  render();
  void songs.refresh().catch(() => {});
  // ⌘Z undoes the last song action from anywhere while it is the most recent change (songs.ts: an edit of the loop
  // after it takes ⌘Z back for the looper; the Undo key still brings a deleted song back).
  document.addEventListener('keydown', event => {
    if (!(event.metaKey || event.ctrlKey) || event.shiftKey || event.altKey || event.key.toLowerCase() !== 'z' || event.defaultPrevented) return;
    if (!songs.undoesFirst || (event.target as Element | null)?.closest?.('input,textarea,select,[contenteditable]')) return;
    event.preventDefault(); event.stopPropagation();
    void songs.undo().then(done => { if (done) say('Undone.'); }).catch(error => say(message(error)));
  }, true);

  const openName = () => { const all = songs.list?.songs || [], open = all.find(s => s.current); return open ? songNames(all).get(open.id) || '' : ''; };
  return {el, undo,
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    refresh() { if (!songs.busy) void songs.refresh().catch(() => {}); requestAnimationFrame(() => box.fit()); },
    rest: () => {
      if (!songs.list) return [];
      const lp = footLive.looper(), bars = lp && lp.length > 0 ? Math.ceil(lp.length / barBeats(lp.meter) - 1e-6) : 0, key = footLive.key();
      return [{label: 'song', value: openName()}, ...(bars ? [{label: 'length', value: bars + (bars === 1 ? ' bar' : ' bars')}] : []),
        ...(footLive.tempo() ? [{label: 'tempo', value: String(footLive.tempo())}] : []), ...(key ? [{label: 'key', value: key}] : [])];
    },
    hint};
}

/** The Library panel (desktop): the view moved in on mount (its Undo key into the head) and out on unmount. */
export function libraryPanel(_doc: Document): SidePanel {
  const songs = desktopSongs();
  if (songs) connectSongExport();
  const view = songs ? buildLibraryView(songs) : null;
  let ctx: PanelContext | null = null, off: (() => void) | null = null, drawn = '';
  const show = (): void => { if (!ctx || !view) return; ctx.display?.rest(view.rest()); ctx.display?.graphic(footLive.connected ? songShape : null); ctx.status(view.hint()); };
  // The song changes (an edit, a take, another song opened) and the transport moves: drawn again when what it shows moved.
  const tick = ticker(() => {
    const lp = footLive.looper(); if (!ctx || !lp) return;
    const now = [lp.revision ?? lp.layerCount, lp.length, lp.notes().length, lp.beat == null ? '' : Math.floor(lp.beat * 4), desktopSnapshot.drums?.machine ? JSON.stringify(desktopSnapshot.drums.machine.chain || desktopSnapshot.drums.machine.selected) + desktopSnapshot.drums.machine.patterns.length : ''].join('|');
    if (now !== drawn) { drawn = now; show(); }
  });
  return {
    id: 'library', title: 'Library',
    // Opened from a press, focus goes to the open song's row.
    focusRoot: () => view?.el.querySelector<HTMLElement>('.lib-row.lit > .main') || view?.el.querySelector<HTMLElement>('.lib-row > .main') || null,
    mount(root, context) {
      ctx = context || null;
      if (!view) return;
      root.append(view.el);
      view.el.dataset.natural = '320';   // the list needs a few rows; the rest of the height may go to the song's shape
      ctx?.tools.prepend(view.undo);
      off = view.onChange(show);
      show(); drawn = ''; tick.start();
      view.refresh();
    },
    unmount() {
      tick.stop(); ctx?.display?.graphic(null);
      off?.(); off = null; ctx = null;
      view?.el.remove(); view?.undo.remove();
    },
  };
}
