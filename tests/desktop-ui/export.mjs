// Song export on the desktop UI, headless (tests/lib/fake-desktop.mjs; muted headless Chrome, its own $TMPDIR profile, no
// app window). The bounce and the MIDI file themselves are rust/native-audio/src/bounce.rs's (its cargo tests); this walks
// the page's side.
//   The Library row's Export key opens the kit Menu of WAV · AIFF · FLAC · M4A · MP3, a separator, MIDI, Universal folder (stems + MIDI)
// (its plain line of what you get on it: a folder of stems, "Rendering N of M" in the window), a lit dot on the
// audio format last used (remembered); opened from the keyboard, focus rests on it; it hangs under the key inside the
// 1440 px window; Esc puts focus back on Export. The row's more Menu's Export audio…, Export MIDI… and Export universal folder…
// export too, and so do the menu bar's File → Export audio…, Export MIDI… and Export universal folder… and the Tracks band's Song
// Menu. desktop_export is asked for the right song (the open one as the session holds it, another by id without opening it).
//   The Export window (src/ui/export-window.ts, its own native window: src-tauri/src/panels.rs, a dialog), driven as a second page on the fake (openExportWindow): nothing opens and nothing is said while
// the save sheet is open; the window is asked for (a dialog, its fixed 460 x 264) once it closes; the main window's
// docked panel and layout are the same before, during and after (the Mixer, the Library, none); the bar and the percent
// only go forward; Stop ends it stopped and frees the Library's Export keys; finished shows where the file went with Show
// in Finder and Done; a failure shows its sentence with the bar dark; a MIDI file opens it finished, with no running
// state seen; Done, Return and Escape close it (its ending dismissed); closed mid-export, the export goes on and the main
// window's voice carries it, then says how it ended; a second export is refused and brings the window back; no line is
// said in the main window while the window is open; Show in Finder reveals the file. A refusal before the sheet (nothing
// to play, recording, MP3 without its add-on) is said where it was asked and opens nothing; a cancelled save says
// nothing.
//   node tests/desktop-ui/export.mjs [--shots <dir>]     (needs a build: npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {SONG, TAKES, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shotsAt = args.indexOf('--shots'), shots = shotsAt >= 0 ? resolve(args[shotsAt + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify;
/** A name as a regular expression matches it literally (the export's line ends in the file's own name). */
const esc = t => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const WORDS = ['WAV', 'AIFF', 'FLAC', 'M4A', 'MP3', 'Finish: As is ▶', 'MIDI', 'Universal folder (stems + MIDI)', 'Editable project (.dawproject)', 'Video…'];
const STEMS_LINE = 'WAV stems, MIDI, mix and import guide for Ableton Live, Logic Pro and Reason.';

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = expression => page.eval(expression);
  const shot = async name => {
    if (!shots) return;
    await sleep(500);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(shots, name + '.png'), Buffer.from(data, 'base64'));
  };
  /** The Export window as it is now (its own 460 x 264 page). */
  const winShot = async name => {
    if (!shots || !win) return;
    const {data} = await win.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(shots, name + '.png'), Buffer.from(data, 'base64'));
  };
  const ROW = '#side-panel .lib-row', NEW = '#side-panel .lib-tools > button', EXPORT = '[aria-label^="Export "]';
  const rows = () => read(`[...document.querySelectorAll(${J(ROW)})].map(r => ({id: r.dataset.songId, current: r.classList.contains('lit'), name: r.querySelector('.name')?.textContent ?? null}))`);
  const waitRows = (test, what) => page.waitFor(`!document.querySelector(${J(NEW)})?.disabled && (rows => ${test})([...document.querySelectorAll(${J(ROW)})])`, {timeout: 10000, what});
  const line = () => read(`document.querySelector('.lib-page')?.dataset.hint ?? ''`);
  const hint = (test, what) => page.waitFor(`(t => ${test})(document.querySelector('.lib-page')?.dataset.hint ?? '')`, {what});
  const exports = async () => (await fake.commands()).filter(c => c.name === 'desktop_export').map(c => c.args.request);
  const clickIn = async (index, sel) => {
    // The row pointed at (its keys show), then its key on screen and not under the panel's opening veil.
    const r = await read(`(r => ({x: r.left + 40, y: r.top + r.height / 2}))(document.querySelectorAll(${J(ROW)})[${index}].getBoundingClientRect())`);
    await page.mouse('mouseMoved', r.x, r.y); await sleep(60);
    await page.waitFor(`(s => { const r = s?.getBoundingClientRect(); return !!r?.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelectorAll(${J(ROW)})[${index}]?.querySelector(${J(sel)}))`, {what: 'the row on screen'});
    await page.eval(`document.querySelectorAll(${J(ROW)})[${index}].querySelector(${J(sel)}).setAttribute('data-test', 'here')`);
    await page.clickOn('[data-test=here]'); await page.eval(`document.querySelector('[data-test=here]')?.removeAttribute('data-test')`);
  };
  const menu = () => read(`(m => m ? {label: m.getAttribute('aria-label'), items: [...m.querySelectorAll('[role^=menuitem]')].map(i => i.textContent), checked: [...m.querySelectorAll('[aria-checked=true]')].map(i => i.textContent)} : null)(document.querySelector('.kit-pop [role=menu]'))`);
  const item = async text => {
    await page.waitFor(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].some(b => b.textContent === ${J(text)})`, {what: 'the Menu item ' + text});
    await page.eval(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].find(b => b.textContent === ${J(text)}).setAttribute('data-test', 'item')`);
    await page.clickOn('[data-test=item]');
  };
  const acceptSong = async () => {
    await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'export range'});
    await page.clickOn('.export-presets button[value=song]');
    await page.clickOn('dialog.export-range button.primary');
  };
  // Export on row `index`: its Menu of the formats and MIDI; then its item `text`.
  const exportRow = async (index, text, words = WORDS) => {
    await clickIn(index, EXPORT);
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the export Menu'});
    assert.deepEqual((await menu()).items, words, 'Export opens the formats, then MIDI and Stems');
    await shot('01-export-menu');
    await item(text);
    if (index === 0 && /^(WAV|AIFF|FLAC|MP3|M4A)$/.test(text) &&
        await read("((s) => s?.playable && !['recording','overdubbing'].includes(s.state))(window.NoteDesktop.snapshot().audio?.loop?.state)")) await acceptSong();
  };

  // ===== The Export window: its own page, opened as the native side would once the main page asks for it.
  const dialog = async () => (await fake.state()).dialogs.export ?? {asked: 0, open: false};
  let win = null, winErrors = [];
  /** The main window as an export must leave it: what is docked, the panel's and the scene's place, the open band. */
  const mainLayout = () => read(`(() => { const r = e => { const b = e?.getBoundingClientRect(); return b ? [Math.round(b.left), Math.round(b.top), Math.round(b.width), Math.round(b.height)] : null; };
    return {docked: __vizi.sidePanel.state.docked?.panel ?? null, open: document.body.classList.contains('side-open'), panel: r(document.getElementById('side-panel')),
      scene: getComputedStyle(document.body).getPropertyValue('--scene-l').trim(), band: document.body.classList.contains('tracks-open'),
      content: document.querySelector('#side-panel .kit-shell')?.dataset.panel ?? document.getElementById('side-panel')?.dataset.panel ?? null}; })()`);
  /** The window is asked for (the `asked`-th time) and opens: a dialog at its fixed size. */
  const opens = async (asked, what = 'the Export window asked for') => {
    await page.waitFor(`(d => !!d && d.asked >= ${asked} && d.open)(__fakeDesktop.state().dialogs.export)`, {what, timeout: 10000});
    const d = await dialog();
    assert.deepEqual([d.width, d.height, d.title], [460, 264, 'Export'], 'a dialog at its own fixed size, titled Export');
    const ask = (await fake.commands()).filter(c => c.name === 'desktop_panel' && c.args.request.action === 'open').at(-1).args.request;
    assert.deepEqual(ask, {action: 'open', panel: 'export', title: 'Export', bounds: null, kind: 'dialog'}, 'asked as a dialog, not a panel');
    if (win) await win.close();
    win = await fake.exportWindow(launched); winErrors = [];
    win.on(m => { if (m.method === 'Runtime.exceptionThrown') winErrors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0]); });
    assert.deepEqual(await win.eval(`[innerWidth, innerHeight]`), [460, 264]);
    return win;
  };
  const SCREEN = '#export-screen';
  const screen = () => win.eval(`(e => ({state: e.dataset.state, phase: e.dataset.phase, percent: e.dataset.percent, hint: e.dataset.hint,
    keys: [...e.querySelectorAll('.export-keys > .kit-key')].filter(k => !k.hidden).map(k => k.textContent)}))(document.querySelector(${J(SCREEN)}))`);
  const screenIs = (state, what) => win.waitFor(`document.querySelector(${J(SCREEN)})?.dataset.state === ${J(state)}`, {what: what || 'the Export window ' + state, timeout: 10000});
  const seenStates = () => win.eval(`({states: window.__exportStates, percents: window.__exportPercents})`);
  const graphic = `document.querySelector(${J(SCREEN)} + ' .kit-display')?.dataset.graphic`;
  /** The window closes itself (Done, Return or Escape: `how`), and its ending is dismissed; its tab goes as the native
      window does. */
  const closes = async (how = 'done') => {
    if (how === 'done') await win.clickOn('#export-done');
    else await win.key(how === 'return' ? 'Enter' : 'Escape');
    await page.waitFor(`!__fakeDesktop.state().dialogs.export.open`, {what: how + ' closes the Export window'});
    assert.deepEqual(winErrors, [], 'no errors in the Export window');
    await win.close(); win = null;
  };
  /** An export from row 0 that ends in the window: its hint (where it went); Done; the Library as it was. */
  const exported = async (text, words) => {
    const before = await mainLayout(), asked = (await dialog()).asked;
    await exportRow(0, text, words);
    await opens(asked + 1);
    await screenIs('finished');
    const s = await screen();
    await closes();
    assert.deepEqual(await mainLayout(), before, 'the main window is as it was');
    await waitRows(`rows.length >= 1`, 'the Library');
    return s.hint;
  };

  // Once the opening cover has lifted (a click under it would be lost).
  await page.waitFor(`(s => { const r = s.getBoundingClientRect(); return !!r.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.getElementById('library-toggle'))`, {what: 'Library on screen'});
  await page.clickOn('#library-toggle');
  await page.waitFor(`document.querySelector('#library-toggle').getAttribute('aria-expanded') === 'true'`, {what: 'the Library'});
  await page.waitFor(`(p => Math.abs(p.getBoundingClientRect().left - 14) < 1)(document.getElementById('side-panel'))`, {what: 'the Library in place'});
  await waitRows(`rows.length === 1`, 'the first song');
  assert.equal(await read(`document.querySelector(${J(ROW + ' ' + EXPORT)}).getAttribute('aria-disabled')`), null, 'Export is connected');
  // The Menu hangs under the Export key, clear of New song and the tools, inside the 1440 px window; opened from the
  // keyboard, focus rests on the format used last (WAV at first); Esc closes it, focus back on Export.
  await read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(ROW + ' ' + EXPORT)}).focus(), true`);
  for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' ? {text: '\r', unmodifiedText: '\r'} : {})});
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the export Menu from the keyboard'});
  const placed = await read(`(() => { const m = document.querySelector('.kit-pop [role=menu]').getBoundingClientRect(), k = document.querySelector(${J(ROW + ' ' + EXPORT)}).getBoundingClientRect(), n = document.querySelector(${J(NEW)}).getBoundingClientRect();
    return {under: m.top >= k.bottom - .5, overNew: !(m.right < n.left || m.left > n.right || m.bottom < n.top || m.top > n.bottom), inside: m.left >= 0 && m.right <= innerWidth && m.bottom <= innerHeight, width: innerWidth,
      focus: document.activeElement?.textContent, expanded: document.querySelector(${J(ROW + ' ' + EXPORT)}).getAttribute('aria-expanded')}; })()`);
  assert.deepEqual(placed, {under: true, overNew: false, inside: true, width: 1440, focus: 'WAV', expanded: 'true'}, 'under the key, clear of New song, inside the window: ' + J(placed));
  assert.deepEqual(await menu(), {label: 'Export ' + (await rows())[0].name + ' as', items: WORDS, checked: ['WAV']}, 'the formats, MIDI, a lit dot on WAV');
  await shot('00-export-menu-open-song');
  await page.key('Escape');
  assert.equal(await read(`!document.querySelector('.kit-pop [role=menu]') && document.activeElement?.getAttribute('aria-label')?.startsWith('Export ')`), true, 'Esc closes it, focus back on Export');

  // ===== The open song, empty: refused in words, no file.
  await exportRow(0, 'WAV');
  await hint(`t === 'Record something before exporting.'`, 'the refusal');
  // From the menu bar too (src-tauri/src/menu.rs disables its items then; desktop_export refuses besides): on the scene.
  await read(`window.NoteDesktop.menu('export-audio'), true`);
  await page.waitFor(`(window.__noteAlerts || []).some(a => (a.message + ' ' + a.detail).startsWith('Record something before exporting.'))`, {what: 'the menu bar’s refusal'});
  // File → Export universal folder… of a song with nothing in it: refused the same way, before any chooser, and no folder.
  {
    const refused = `(window.__noteAlerts || []).filter(a => (a.message + ' ' + a.detail).startsWith('Record something before exporting.')).length`;
    const before = await read(refused), asked = (await dialog()).asked;
    await read(`window.NoteDesktop.menu('export-stems'), true`);
    await page.waitFor(`${refused} > ${before}`, {what: 'the stems refusal for an empty song'});
    assert.equal((await exports()).at(-1).kind, 'stems');
    assert.equal((await dialog()).asked, asked, 'no window for an empty song');
  }

  // ===== The open song with music: a WAV, then a MIDI file, each ending in the Export window (Done closes it; the
  // Library stays docked throughout).
  await fake.set({loop: SONG}); await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 2`, {what: 'the page seeing the music'});
  let [open] = await rows();
  let said = await exported('WAV');
  assert.match(said, new RegExp('^Bounced “' + open.name + '” as WAV · 0:11 · Desktop/' + esc(open.name) + '\\.wav$'));
  assert.doesNotMatch(await line(), /Bounc|xport/, 'the Library says nothing of it (the window did)');
  // The open song is asked for as the open song (no id), so it exports even while the song list is unavailable.
  assert.deepEqual((await exports()).at(-1), {kind: 'wav', name: open.name});
  await shot('02-export-bounced');
  // A take the song plays has lost its file: the bounce has silence there, and the window says so.
  await fake.set({exportMissing: 1});
  assert.match(await exported('WAV'), new RegExp('^Bounced “' + open.name + '” as WAV · 0:11 · Desktop/' + esc(open.name) + '\\.wav · 1 missing take is silent$'));
  await fake.set({exportMissing: 2});
  assert.match(await exported('WAV'), /takes are silent$/);
  await fake.set({exportMissing: 0});
  // A MIDI file is near instant: the window opens straight in its finished state, no running state seen.
  {
    const asked = (await dialog()).asked;
    await exportRow(0, 'MIDI');
    await opens(asked + 1, 'the MIDI file’s window');
    await screenIs('finished');
    assert.match((await screen()).hint, new RegExp('^Exported the MIDI of “' + open.name + '” · 0:10 · Desktop/' + esc(open.name) + '\\.mid$'));
    assert.deepEqual((await seenStates()).states.filter(s => s !== 'none'), ['finished'], 'MIDI opens finished, with no flash of running');
    assert.deepEqual((await exports()).at(-1), {kind: 'midi', name: open.name});
    await closes();
  }

  // ===== Every audio format: the request names it, the window says it, and Export… comes back to it next time (stored).
  for (const [word, kind, seconds] of [['AIFF', 'aiff', '0:11'], ['FLAC', 'flac', '0:11'], ['M4A', 'm4a', '0:11'], ['MP3', 'mp3', '0:11']]) {
    assert.match(await exported(word), new RegExp('^Bounced “' + open.name + '” as ' + word + ' · ' + seconds + ' · Desktop/' + esc(open.name) + '\\.\\w+$'));
    assert.deepEqual((await exports()).at(-1), {kind, name: open.name});
    assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), kind, 'the format is remembered');
    await clickIn(0, EXPORT);
    assert.deepEqual((await menu()).checked, [word], 'Export lights the format last used');
    await page.key('Escape');
  }
  // The editable project follows the same save flow and keeps the current audio format.
  const projectResult = await exported('Editable project (.dawproject)');
  assert.ok(projectResult.startsWith('Exported “' + open.name + '” as DAWproject'));
  assert.ok(projectResult.endsWith('/' + open.name + '.dawproject'));
  assert.deepEqual((await exports()).at(-1), {kind: 'dawproject', name: open.name});
  assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), 'mp3');

  // MIDI leaves the audio format as it was.
  await exported('MIDI');
  assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), 'mp3');

  // ===== Universal folder (stems + MIDI): beside the formats, its plain line on it; a folder of stems, "Rendering N of M" while it runs,
  // where the folder went once done (Show in Finder reveals the folder); the audio format used last stays as it was.
  {
    await fake.set({exportMs: 2500, exportHold: .2});
    let asked = (await dialog()).asked;
    await clickIn(0, EXPORT);
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the export Menu'});
    const STEMS_ITEM = `[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].find(b => b.textContent === 'Universal folder (stems + MIDI)')`;
    assert.equal(await read(`${STEMS_ITEM}.getAttribute('aria-description')`), STEMS_LINE, 'its plain line of what you get');
    const at = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${STEMS_ITEM}.getBoundingClientRect())`);
    await page.mouse('mouseMoved', at.x, at.y);
    await hint(`t === ${J(STEMS_LINE)}`, 'the Library’s display says what stems make');
    await shot('10-export-menu-stems');
    await item('Universal folder (stems + MIDI)');
    await hint(`t !== ${J(STEMS_LINE)}`, 'the line let go once chosen');
    await opens(++asked, 'the stems export in the window');
    await screenIs('running');
    await win.waitFor(`/^Rendering \\d+ of \\d+$/.test(document.querySelector(${J(SCREEN)})?.dataset.hint || '')`, {what: 'render N of M'});
    const rendering = await screen();
    assert.equal(rendering.phase, 'rendering');
    await win.waitFor(`/^export running rendering \\d+%/.test(${graphic} || '')`, {what: 'the display painted rendering'});
    await sleep(300); await winShot('11-export-stems-rendering');
    await fake.set({exportHold: null});
    await screenIs('finished');
    assert.match((await screen()).hint, new RegExp('^Exported a universal folder for “' + esc(open.name) + '” · 0:11 · Desktop/' + esc(open.name) + ' stems$'));
    assert.deepEqual((await exports()).at(-1), {kind: 'stems', name: open.name}, 'stems asked for by kind, the open song');
    await win.waitFor(`/^export finished /.test(${graphic} || '')`, {what: 'the finished paint'});
    await winShot('12-export-stems-finished');
    await win.clickOn('#export-reveal'); await sleep(300);
    assert.equal((await fake.state()).settings.revealed.at(-1), '/Users/you/Desktop/' + open.name + ' stems', 'Show in Finder reveals the stems folder');
    await closes();
    assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), 'mp3', 'stems leave the audio format as it was');
    // File → Export universal folder… (no key): the open song's stems, in the window.
    await read(`window.NoteDesktop.menu('export-stems'), true`);
    await opens(++asked, 'the menu bar’s stems in the window');
    await screenIs('finished', 'the menu bar’s stems finished');
    assert.deepEqual((await exports()).at(-1), {kind: 'stems', name: open.name});
    await closes();
    await fake.set({exportMs: 0});
  }

  // ===== The row's more Menu: Export audio… (the format used last, MP3 now) and Export MIDI…, their keys shown.
  await clickIn(0, '[aria-label^="Options for "]');
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the more Menu'});
  assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].map(i => [i.textContent, i.getAttribute('aria-keyshortcuts')])`),
    [['Rename…', null], ['Duplicate song', null], ['Version history…', null], ['Export audio…', '⇧⌘E'], ['Finish: As is ▶', null], ['Export MIDI…', '⌥⇧⌘E'], ['Export universal folder…', null], ['Export DAWproject…', null], ['Export video…', null], ['Delete song', null]], 'Rename, the exports (stems and video with no key), Delete');
  let asked = (await dialog()).asked;
  await item('Export audio…'); await acceptSong();
  await opens(++asked, 'Export audio… in the window');
  await screenIs('finished');
  assert.match((await screen()).hint, / as MP3 · /);
  assert.deepEqual((await exports()).at(-1), {kind: 'mp3', name: open.name});
  await closes();
  await clickIn(0, '[aria-label^="Options for "]'); await item('Export MIDI…');
  await opens(++asked, 'Export MIDI… in the window');
  await screenIs('finished');
  assert.match((await screen()).hint, /^Exported the MIDI/);
  assert.deepEqual((await exports()).at(-1), {kind: 'midi', name: open.name});
  await closes();

  // ===== The menu bar: File → Export audio… (⇧⌘E) and Export MIDI… (⌥⇧⌘E). src-tauri/src/menu.rs calls NoteDesktop.menu
  // in the main window: the open song, audio in the format last used (MP3 now), in the window; the main window says
  // nothing of it while the window is open. Return closes it once it is over; Escape too.
  const scene = () => read(`(window.__noteLast?.() ?? '')`);
  /** A line about the export under way or how it ended (not a refusal said earlier). */
  const ABOUT = /^Exporting|Bounced|Exported the MIDI|Rendering|Preparing|Finishing|Saved|Stopped/;
  await read(`window.NoteDesktop.menu('export-audio'), true`); await acceptSong();
  await opens(++asked, 'the menu bar’s bounce in the window');
  await screenIs('finished');
  assert.match((await screen()).hint, new RegExp('^Bounced “' + open.name + '” as MP3 · 0:11 · Desktop/' + esc(open.name) + '\\.mp3$'));
  assert.doesNotMatch(await scene(), ABOUT, 'the scene says nothing of it while the window is open');
  assert.deepEqual((await exports()).at(-1), {kind: 'mp3', name: open.name});
  await closes('return');
  assert.equal((await fake.state()).songsState.ended, null, 'its Done dismissed how it ended');
  await read(`window.NoteDesktop.menu('export-midi'), true`);
  await opens(++asked, 'the menu bar’s MIDI file in the window');
  await screenIs('finished');
  assert.deepEqual((await exports()).at(-1), {kind: 'midi', name: open.name});
  await closes('escape');
  assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), 'mp3', 'MIDI leaves the audio format');
  let count = (await exports()).length;
  await read(`window.NoteDesktop.menu('quit'), true`); await sleep(300);
  assert.equal((await exports()).length, count, 'an item that is not an export does nothing');
  // A cancelled save sheet says nothing and opens nothing.
  await fake.set({exportSheet: 'cancel'});
  await read(`window.NoteDesktop.menu('export-audio'), true`); await acceptSong();
  await page.waitFor(`!window.NoteDesktop.snapshot().songs?.exporting`, {what: 'the cancelled export over'}); await sleep(400);
  assert.deepEqual([ABOUT.test(await scene()), (await dialog()).asked], [false, asked], 'nothing said of it, no window');
  await fake.set({exportSheet: 'save'});

  // ===== Nothing while the save sheet is open; the window when it closes; the bar and the percent only go forward; the
  // main window (the Library docked) the same before, during and after.
  await fake.set({exportSheetMs: 1200, exportMs: 2500, exportHold: .2});
  let before = await mainLayout();
  await exportRow(0, 'WAV');
  await page.waitFor(`window.NoteDesktop.snapshot().songs?.export?.phase === 'choosing'`, {what: 'the sheet open'});
  await sleep(600);
  assert.deepEqual([/Bounc|xport|Render|Prepar/.test(await line()), ABOUT.test(await scene()), (await dialog()).asked], [false, false, asked], 'nothing is said of it or opened while the sheet is open');
  await opens(++asked, 'the window once the file is chosen');
  await screenIs('running');
  assert.deepEqual((await screen()).keys, ['Stop'], 'Stop while it runs');
  await win.waitFor(`document.querySelector(${J(SCREEN)})?.dataset.phase === 'rendering'`, {what: 'rendering'});
  assert.deepEqual(await mainLayout(), before, 'the main window does not change during the export (the Library)');
  await shot('05-export-rendering');
  await fake.set({exportHold: null});
  await screenIs('finished');
  const {states, percents} = await seenStates();
  const numbers = percents.map(p => parseInt(p));
  assert.deepEqual(states.filter(s => s !== 'none'), ['running', 'finished'], 'running, then finished');
  assert.ok(numbers.length >= 5 && numbers.every((n, i) => !i || n >= numbers[i - 1]) && numbers.at(-1) === 100, 'the percent advances, never back, to 100: ' + percents.join(' '));
  // The display paints once a frame, so its graphic follows the window's state by a frame: wait for that paint.
  await win.waitFor(`/^export finished /.test(${graphic} || '')`, {what: 'the display painted in its finished state'});
  const bar = await win.eval(graphic);
  assert.match(bar, /^export finished 100% bar (\d+)\/\1 /, 'the bar full: ' + bar);
  assert.deepEqual((await screen()).keys, ['Show in Finder', 'Done'], 'Show in Finder and Done once it is over');
  // Show in Finder: the file the export wrote, by the native side's id (no path from the page).
  await win.clickOn('#export-reveal'); await sleep(300);
  assert.equal((await fake.state()).settings.revealed.at(-1), '/Users/you/Desktop/' + open.name + '.wav', 'Show in Finder reveals the file');
  await shot('06-export-finished');
  await closes();
  assert.deepEqual(await mainLayout(), before, 'the main window as it was after the export');
  await fake.set({exportSheetMs: 0, exportHold: .25});

  // ===== Stop: stopped, nothing saved, and the Export keys free again.
  await exportRow(0, 'WAV');
  await opens(++asked);
  await screenIs('running');
  await win.waitFor(`document.querySelector(${J(SCREEN)})?.dataset.phase === 'rendering'`, {what: 'rendering before Stop'});
  await win.clickOn('#export-stop');
  await screenIs('stopped');
  await fake.set({exportHold: null});
  assert.ok((await fake.commands()).some(c => c.name === 'desktop_export_cancel'), 'Stop is desktop_export_cancel, answered by the one native side');
  assert.equal((await screen()).hint, 'Stopped. Nothing was saved.');
  assert.deepEqual((await screen()).keys, ['Done']);
  await win.waitFor(`/^export stopped /.test(${graphic} || '')`, {what: 'the stopped paint'});
  assert.match(await win.eval(graphic), /^export stopped - bar 0\//, 'the bar dark once stopped');
  await page.waitFor(`!document.querySelector(${J(ROW + ' ' + EXPORT + '[aria-disabled=true]')})`, {what: 'Export free after Stop'});
  await shot('07-export-stopped');
  await closes();

  // ===== A failure once the file is chosen: its sentence and what to do next, the bar dark, and Done.
  await fake.set({exportFail: 'The file could not be written: the disk is full.'});
  await exportRow(0, 'WAV');
  await opens(++asked);
  await screenIs('failed');
  assert.equal((await screen()).hint, 'The file could not be written: the disk is full. Try exporting again.');
  assert.deepEqual((await screen()).keys, ['Done']);
  await win.waitFor(`/^export failed /.test(${graphic} || '')`, {what: 'the failed paint'});
  assert.match(await win.eval(graphic), /^export failed - bar 0\/\d+ said [1-3] lamps$/, 'the bar dark once failed (not lit where it stopped), its sentence said on the screen');
  await shot('08-export-failed');
  await closes();

  // ===== The main window does not change: with the Mixer docked, and with nothing docked.
  for (const docked of ['mixer', null]) {
    // Keep rendering while the separate window starts up, even on a busy machine.
    await fake.set({exportMs: 1500, exportHold: .5});
    if (docked) { await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'mixer'`); }
    else { await read(`__vizi.sidePanel.close(), true`); await page.waitFor(`!__vizi.sidePanel.state.docked`); }
    await sleep(800);
    before = await mainLayout();
    assert.equal(before.docked, docked);
    await read(`window.NoteDesktop.menu('export-audio'), true`); await acceptSong();
    await opens(++asked, 'the window with ' + (docked || 'nothing') + ' docked');
    await screenIs('running');
    assert.deepEqual(await mainLayout(), before, 'during the export, ' + (docked || 'nothing') + ' docked as before');
    await fake.set({exportHold: null});
    await screenIs('finished');
    assert.deepEqual(await mainLayout(), before, 'once it is over, ' + (docked || 'nothing') + ' docked as before');
    await closes();
    assert.deepEqual(await mainLayout(), before, 'after Done, ' + (docked || 'nothing') + ' docked as before');
  }
  assert.equal(await read(`document.body.classList.contains('side-open')`), false, 'no panel area opened for the export');
  await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'mixer'`); await sleep(500);

  // ===== The window closed mid-export (its close button): the export goes on and the main window's voice carries it
  // (the phase and percent, then the result). A second export asked for meanwhile is refused and brings the window back.
  await fake.set({exportMs: 4000, exportHold: .25});
  await read(`window.NoteDesktop.menu('export-audio'), true`); await acceptSong();
  await opens(++asked);
  await screenIs('running');
  await win.waitFor(`document.querySelector(${J(SCREEN)})?.dataset.phase === 'rendering'`, {what: 'rendering before the close'});
  assert.doesNotMatch(await scene(), ABOUT, 'nothing of it in the main window while the window is open');
  await fake.panelWindow('export', 'closed'); await win.close(); win = null;
  await page.waitFor(`/^Exporting /.test((window.__noteLast?.() ?? ''))`, {what: 'the voice carries the export'});
  await page.waitFor(`/[0-9]+%/.test((window.__noteLast?.() ?? ''))`, {what: 'its percent in the voice'});
  assert.equal((await fake.state()).songsState.exporting, true, 'closing the window does not stop the export');
  await shot('09-export-in-the-voice');
  await read(`window.NoteDesktop.menu('export-midi'), true`);
  await opens(++asked, 'a second export brings the window back');
  await screenIs('running');
  assert.equal(await scene(), 'One export at a time: this one is still going.', 'refused in words, as before');
  await page.waitFor(`!/^Exporting /.test((window.__noteLast?.() ?? ''))`, {what: 'the voice lets go once the window is back'});
  // Closed again: the voice carries it to the end, and says how it ended.
  await fake.panelWindow('export', 'closed'); await win.close(); win = null;
  await fake.set({exportHold: null});
  await page.waitFor(`/^Bounced /.test((window.__noteLast?.() ?? ''))`, {what: 'the result in the voice', timeout: 10000});
  assert.equal((await dialog()).asked, asked, 'the window did not come back on its own');
  assert.equal((await mainLayout()).docked, 'mixer', 'the Mixer still docked');
  await fake.set({exportMs: 0});
  // While the window is open, no line in the main window: the voice is quiet the whole export (the band open too).
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band'}); await sleep(800);
  // Everything said outside a panel from here (notify.ts logs it: toasts, alerts, states).
  await read(`(() => { window.__noteSaid = []; window.__voiced = { get length() { return (window.__noteSaid || []).filter(e => e.text).length; }, map: f => (window.__noteSaid || []).filter(e => e.text).map(e => e.text).map(f), join: s => (window.__noteSaid || []).filter(e => e.text).map(e => e.text).join(s), filter: f => (window.__noteSaid || []).filter(e => e.text).map(e => e.text).filter(f) }; return true; })()`);
  await fake.set({exportMs: 1500});

  // ===== The Tracks band's Song Menu: the same two, under Undo, with the menu bar's keys; they open the window too.
  await page.clickOn('#tracks-band .tracks-song');
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu][aria-label="Song"]')`, {what: 'the band’s Song Menu (a kit Menu)'});
  const bandItems = () => read(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].filter(i => /^Export/.test(i.dataset.label))
    .map(i => ({label: i.dataset.label, hint: i.getAttribute('aria-keyshortcuts'), disabled: i.getAttribute('aria-disabled') === 'true'}))`);
  assert.deepEqual(await bandItems(), [{label: 'Export audio…', hint: '⇧⌘E', disabled: false}, {label: 'Export MIDI…', hint: '⌥⇧⌘E', disabled: false}, {label: 'Export video…', hint: null, disabled: false}, {label: 'Export universal folder…', hint: null, disabled: false}, {label: 'Export DAWproject…', hint: null, disabled: false}]);
  await shot('03-band-export');
  await item('Export universal folder…');
  await opens(++asked, 'universal folder from the Song menu');
  await screenIs('finished');
  assert.deepEqual((await exports()).at(-1), {kind: 'stems', name: open.name});
  await closes();
  await page.clickOn('#tracks-band .tracks-song');
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu][aria-label="Song"]')`);
  count = (await exports()).length;
  before = await mainLayout();
  await fake.set({exportHold: .5});
  await page.clickOn('.kit-pop [role=menu] [data-label="Export audio…"]');
  await acceptSong();
  await opens(++asked, 'the band’s export in the window');
  await screenIs('running');
  await fake.set({exportHold: null});
  await screenIs('finished');
  assert.equal((await exports()).length, count + 1);
  assert.deepEqual((await exports()).at(-1), {kind: 'wav', name: open.name}, 'the format used last (WAV, from the row)');
  assert.deepEqual(await read(`(__voiced.filter(t => /xport|Bounced|Render|Prepar/.test(t)))`), [], 'the band’s voice said nothing while the window was open');
  await closes();
  assert.deepEqual(await mainLayout(), before, 'the band and the Mixer as they were');
  await fake.set({exportMs: 0});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`!document.body.classList.contains('tracks-open')`, {what: 'the band closed'}); await sleep(800);
  await read(`__vizi.sidePanel.show('library'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'library'`); await sleep(500);

  // ===== Without the MP3 add-on (a copy of NOTE whose Frameworks lacks libnote_mp3.dylib): the row's Export Menu asks
  // the native side as it opens (desktop_settings exports) and offers no MP3; File → Export audio… in the format last
  // used (MP3) is refused in words, before the save sheet (no window); the other formats still export.
  const MISSING = 'MP3 export needs the MP3 add-on, which is missing from this copy of NOTE.';
  await read(`localStorage.setItem('note.export-format.v1', 'mp3'), true`);
  await fake.set({mp3Addon: false});
  count = (await exports()).length;
  await clickIn(0, EXPORT);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the export Menu'});
  assert.deepEqual((await menu()).items, WORDS.filter(w => w !== 'MP3'), 'no MP3 without the add-on');
  await shot('04-mp3-missing');
  await page.key('Escape'); await sleep(200);
  await read(`window.NoteDesktop.menu('export-audio'), true`); await acceptSong();
  await page.waitFor(`(window.__noteAlerts || []).some(a => (a.message + ' ' + a.detail).startsWith(${J(MISSING)}))`, {what: 'the missing add-on said on the scene'});
  assert.equal((await dialog()).asked, asked, 'a refusal opens no window');
  assert.match(await exported('FLAC', WORDS.filter(w => w !== 'MP3')), / as FLAC · /);
  assert.deepEqual((await exports()).slice(count).map(e => e.kind), ['mp3', 'flac'], 'asked and refused, and FLAC went through');
  await fake.set({mp3Addon: true});
  assert.match(await exported('WAV'), / as WAV · /);
  asked = (await dialog()).asked;

  // ===== Another song: exported by id from its file; the open song stays open.
  await page.waitFor(`(s => { const r = s.getBoundingClientRect(); return !!r.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelector(${J(NEW)}))`, {what: 'New song on screen'});
  await page.clickOn(NEW);
  await waitRows(`rows.length === 2 && rows[0].classList.contains('lit')`, 'a second song');
  await fake.set({loop: TAKES}); await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 3`, {what: 'the second song’s music'});
  let list = await rows();
  const other = list.find(r => r.id === open.id), now = list.find(r => r.current);
  const openings = async () => (await fake.commands()).filter(c => c.name === 'desktop_songs' && c.args.action.kind === 'open').length;
  const opened = await openings();
  await exportRow(list.indexOf(other), 'WAV');
  await opens(++asked, 'the other song’s window');
  await screenIs('finished');
  assert.match((await screen()).hint, new RegExp('^Bounced “' + other.name + '”'));
  assert.deepEqual((await exports()).at(-1), {kind: 'wav', name: other.name, song: other.id});
  await closes();
  list = await rows();
  assert.equal(list.find(r => r.current).id, now.id, 'exporting another song does not open it');
  assert.equal(await read(`window.NoteDesktop.snapshot().audio.loop.document.layers.length`), 3, 'the open song’s music is as it was');
  assert.equal(await openings(), opened, 'no song opened');

  // ===== While an export runs, the Library's Export keys wait and say why (the Library docked all along).
  await fake.set({exportMs: 2500, exportHold: .2});
  await exportRow(0, 'WAV');
  await opens(++asked);
  await screenIs('running');
  await page.waitFor(`document.querySelectorAll(${J(ROW + ' ' + EXPORT + '[aria-disabled=true]')}).length === 2`, {what: 'Export disabled while the bounce runs'});
  assert.equal(await read(`document.querySelectorAll(${J(ROW)})[1].querySelector(${J(EXPORT)}).title`), 'One export at a time: this one is still going.');
  await page.eval(`document.querySelectorAll(${J(ROW)})[1].querySelector(${J(EXPORT)}).click(), true`);
  assert.equal(await read(`!!document.querySelector('.kit-pop [role=menu]')`), false, 'no Menu while it runs');
  await hint(`t === 'One export at a time: this one is still going.'`, 'the reason said');
  await fake.set({exportHold: null});
  await page.waitFor(`!document.querySelector(${J(ROW + ' ' + EXPORT + '[aria-disabled=true]')})`, {what: 'Export back once it is done', timeout: 8000});
  await screenIs('finished');
  await closes();
  await fake.set({exportMs: 0});

  // ===== A cancelled save says nothing.
  await fake.set({exportSheet: 'cancel'});
  await exportRow(0, 'MIDI');
  await page.waitFor(`!window.NoteDesktop.snapshot().songs?.exporting`, {what: 'the cancelled export over'}); await sleep(400);
  assert.deepEqual([/Bounc|xport/.test(await line()), (await dialog()).asked], [false, asked], 'the hint says nothing of it, no window');
  await fake.set({exportSheet: 'save'});

  // ===== While recording: refused in words (from the menu bar too, on the scene), and no window.
  await fake.send({type: 'loop', action: 'record'});
  await exportRow(0, 'WAV');
  await hint(`t === 'Stop recording before exporting.'`, 'the refusal while recording');
  await read(`window.NoteDesktop.menu('export-audio'), true`);
  await page.waitFor(`(window.__noteAlerts || []).some(a => (a.message + ' ' + a.detail).startsWith('Stop recording before exporting.'))`, {what: 'the menu bar’s refusal while recording'});
  assert.equal((await dialog()).asked, asked, 'no window for a refusal');
  await fake.send({type: 'loop', action: 'stop'});

  // ===== Finish: As is until chosen (every request above went without one). Its Menu opens in the export Menu's place,
  // choosing comes back, and the export carries it, named in the window. Listen… opens the window on the loudest
  // stretch: three finishes, Play/Stop, Export.
  const finishMenu = async (label, checked) => {
    await item(label);
    await page.waitFor(`!!document.querySelector('.kit-pop [data-label="Listen…"]')`, {what: 'the Finish Menu'});
    assert.deepEqual(await menu(), {label: 'Finish for ' + (await rows())[0].name, items: ['As is', 'Warm', 'Loud', 'Listen…'], checked: [checked]});
  };
  const words = finish => WORDS.map(w => w.startsWith('Finish:') ? 'Finish: ' + finish + ' ▶' : w);
  count = (await exports()).length;
  await clickIn(0, EXPORT);
  await finishMenu('Finish: As is ▶', 'As is');
  await shot('05-finish-menu');
  await item('Warm');
  await page.waitFor(`!!document.querySelector('.kit-pop [data-label="Finish: Warm ▶"]')`, {what: 'back in the export Menu, Warm'});
  await shot('06-export-menu-warm');
  await page.key('Escape'); await sleep(200);
  asked = (await dialog()).asked;
  await exportRow(0, 'WAV', words('Warm'));
  await opens(++asked, 'the finished export’s window');
  await screenIs('finished');
  assert.equal((await exports()).at(-1).finish, 'warm', 'the export carries the finish');
  await winShot('07-window-finished-warm');
  await closes();
  await waitRows(`rows.length >= 1`, 'the Library');

  const listens = async () => (await fake.commands()).filter(c => c.name === 'desktop_finish_listen').map(c => c.args.request);
  await fake.set({listenMs: 1200, listenHold: true});
  await clickIn(0, EXPORT);
  await finishMenu('Finish: Warm ▶', 'Warm');
  await item('Listen…');
  await acceptSong();
  await opens(++asked, 'Listen’s window');
  await screenIs('preparing');
  await winShot('08-listen-preparing');
  await fake.set({listenHold: false});
  await screenIs('listen');
  const opened1 = (await listens()).find(r => r.action === 'open').request;
  assert.deepEqual([opened1.kind, opened1.finish], ['wav', 'warm'], 'on the format and finish last used');
  const feels = () => win.eval(`[...document.querySelectorAll('#export-feels [role=radio]')].map(b => b.textContent + (b.getAttribute('aria-checked') === 'true' ? '*' : ''))`);
  assert.deepEqual(await feels(), ['As is', 'Warm*', 'Loud']);
  assert.deepEqual((await screen()).keys, ['Play', 'Export']);
  await winShot('09-listen-ready');
  await win.clickOn('#export-play');
  await win.waitFor(`document.querySelector('#export-play').textContent === 'Stop'`, {what: 'Stop while it plays'});
  await win.clickOn('#export-feels [role=radio]:nth-of-type(3)');
  await win.waitFor(`document.querySelector('#export-feels [role=radio]:nth-of-type(3)').getAttribute('aria-checked') === 'true'`, {what: 'Loud chosen'});
  await winShot('10-listen-playing-loud');
  await win.clickOn('#export-play');
  await win.waitFor(`document.querySelector('#export-play').textContent === 'Play'`, {what: 'stopped'});
  assert.deepEqual((await listens()).slice(1), [{action: 'play'}, {action: 'choose', finish: 'loud'}, {action: 'stop'}]);
  await fake.set({exportMs: 800, exportHold: .5});
  await win.clickOn('#export-write');
  await screenIs('running', 'Listen’s Export runs in the same window');
  await winShot('11-window-running-loud');
  await fake.set({exportHold: null});
  await screenIs('finished');
  assert.deepEqual([(await exports()).at(-1).finish, (await exports()).at(-1).kind], ['loud', 'wav']);
  await closes();
  await fake.set({exportMs: 0});
  await waitRows(`rows.length >= 1`, 'the Library');
  // Closing the window ends Listen; the choice made there is remembered.
  await clickIn(0, EXPORT);
  await finishMenu('Finish: Loud ▶', 'Loud');
  await item('Listen…');
  await acceptSong();
  await opens(++asked);
  await screenIs('listen');
  await closes('escape');
  await page.waitFor(`!window.NoteDesktop.snapshot().songs?.listen`, {what: 'Listen over'});
  // Back to As is: the request says nothing of a finish again.
  await clickIn(0, EXPORT);
  await finishMenu('Finish: Loud ▶', 'Loud');
  await item('As is');
  await page.waitFor(`!!document.querySelector('.kit-pop [data-label="Finish: As is ▶"]')`, {what: 'As is again'});
  await page.key('Escape'); await sleep(200);
  await exportRow(0, 'WAV');
  await opens(++asked);
  await screenIs('finished');
  assert.equal((await exports()).at(-1).finish, undefined);
  await closes();

  assert.deepEqual(errors, [], 'no page errors');
  console.log('desktop export UI: every format and stems from a row, the menu bar and the band, ending in the Export window (its own window, asked for when the sheet closes; the main window unchanged with the Library, the Mixer or nothing docked; the bar and percent forward; Stop; a failure with the bar dark; MIDI finished at once; Done, Return and Escape close it; closed mid-export, the voice carries it; a second export brings it back; Show in Finder); refusals said where asked; cancel says nothing: ok');
}, {height: 900});   // the packaged app's page: the 1440 x 900 window, its own title strip at the top
