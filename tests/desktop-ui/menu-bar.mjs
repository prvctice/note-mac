// The menu bar's items in the page (src/ui/menu-actions.ts; the ids: src-tauri/src/menu.rs) and the Help panel
// (src/ui/panels/help-panel.ts), on the real desktop page and the fake desktop host: muted headless Chrome, its own
// $TMPDIR profile, no window, no sound. The native menu calls NoteDesktop.menu(<id>); so does this test.
//   - Every id has its effect: Settings, Help at either page, the panels' toggles, the old card's groups, Tracks, the
//     keys, New song, both exports, the transport, the click,
//     the loop, the count-in, undo and redo (the song's, the band closed), and the band's edits (only while it is open).
//   - A repeat of a toggle while its key is held, or within its repeat window, is ignored; undo repeats. Unknown ids
//     are harmless.
//   - Help: the Tracks band's ⋯ → Shortcuts opens its Keyboard shortcuts page; the list holds every key the band's
//     table (src/ui/shortcuts.ts bandShortcuts) holds, on key faces.
//   - Cut, Copy and Paste: the page asks for them over music (beforecut, beforecopy, beforepaste), not in a text field, and
//     runs them when they come. The events here are the page's own, so no system clipboard is read or written: that the
//     menu's items then turn active is WebKit's part, seen only in a real window.
//   - Select All, Duplicate, Delete and the clipboard act on the drum steps while the Drums panel has the focus, docked or
//     in its own window; and each page tells the menu which edits apply (desktop_edit_menu).
//   - A floating window: Undo reaches the drum panel's own undo there; elsewhere it goes to the main window.
//   node tests/desktop-ui/menu-bar.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = text => console.log('ok', text);
const J = JSON.stringify;
const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
const errors = [];
page.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
const read = expression => page.eval(expression);
const settle = () => sleep(600);   // past the repeat window (REPEAT_MS 500)
const menu = async id => { await read(`window.NoteDesktop.menu(${J(id)}), true`); await settle(); };
const shows = id => read(`__vizi.sidePanel.shows(${J(id)})`);
const pageOf = id => read(`__vizi.sidePanel.page(${J(id)})`);
const loops = async fake => (await fake.messages('loop')).map(m => m.action);
const SONG = {version: 2, length: 8, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}, {beat: 2, duration: 1, midi: 64, velocity: .7}]}]};

/** The system's Cut, Copy or Paste as WebKit asks and sends it: [the page asked for it, the page took it]. */
const clipboard = name => read(`(() => { const send = type => { const e = new Event(type, {bubbles: true, cancelable: true}); (document.activeElement ?? document.body).dispatchEvent(e); return e.defaultPrevented; };
  return [send('before${name}'), send('${name}')]; })()`);
const edits = window => read(`window.__fakeDesktop.state().editMenus[${J(window)}] ?? null`);
const editsAre = async (window, want, what) => { await page.waitFor(`JSON.stringify(window.__fakeDesktop.state().editMenus[${J(window)}] ?? null) === ${J(J(want))}`, {timeout: 3000, what}).catch(async () => assert.deepEqual(await edits(window), want, what)); };
const steps = voice => read(`(window.NoteDesktop.snapshot().drums?.machine.patterns.find(p => p.slot === 0)?.lanes[${voice}]?.steps ?? []).map(s => s.at)`);

try {
  const fake = await installFakeDesktop(page);
  await fake.boot(); await sleep(800);
  await page.clickOn('#kb-collapse'); await sleep(400);

  // ---- Panels and pages.
  await menu('settings');
  assert.equal(await shows('settings'), 'floating', 'settings opens Settings, in its own window');
  assert.equal(await read(`__vizi.sidePanel.state.docked`), null, 'nothing docked for it');
  await menu('help');
  assert.deepEqual([await shows('help'), await pageOf('help')], ['docked', 'playing'], 'help opens Help at Playing');
  await page.clickOn('#side-panel .help-tutorials .kit-key'); await sleep(300);
  assert.deepEqual(await read(`__fakeDesktop.state().menuForwarded`), ['tutorials'], 'its key asks the app for the website\'s tutorials');
  await menu('shortcuts');
  assert.deepEqual([await shows('help'), await pageOf('help')], ['docked', 'shortcuts'], 'shortcuts opens it at Keyboard shortcuts');
  await menu('view-play'); assert.equal(await shows('play'), 'docked', 'view-play opens Play');
  await menu('view-play'); assert.equal(await shows('play'), null, 'and closes it');
  await menu('view-drums'); assert.equal(await shows('drums'), 'docked', 'view-drums opens the drums');
  await menu('view-drums'); assert.equal(await shows('drums'), null, 'and closes them');
  await menu('view-sound'); assert.equal(await shows('sound'), 'docked', 'view-sound opens the Sound panel');
  await menu('view-sound'); assert.equal(await shows('sound'), null, 'and closes it');
  await menu('view-visual'); assert.equal(await shows('visual'), 'docked', 'view-visual opens the Visual panel');
  await menu('view-visual'); assert.equal(await shows('visual'), null, 'and closes it');
  // The Mixer and the Library: their panels once registered on the host, else the old card's group through the rail door.
  for (const [id, panel, door] of [['view-mixer', 'mixer', 'mixer-toggle'], ['view-library', 'library', 'library-toggle']]) {
    const onHost = await read(`__vizi.sidePanel.has(${J(panel)})`);
    const open = () => onHost ? shows(panel) : read(`document.getElementById(${J(door)}).getAttribute('aria-expanded')`);
    await menu(id); assert.equal(await open(), onHost ? 'docked' : 'true', id + (onHost ? ' opens its panel' : ' opens its group, as its rail door does'));
    await menu(id); assert.equal(await open(), onHost ? null : 'false', id + ' again closes it');
  }
  await menu('view-tracks'); assert.equal(await read(`document.body.classList.contains('tracks-open')`), true, 'view-tracks opens the band');
  await menu('view-tracks'); assert.equal(await read(`document.body.classList.contains('tracks-open')`), false, 'and closes it');
  const keysHidden = () => read(`getComputedStyle(document.getElementById('kb-restore')).display !== 'none'`);
  const hidden = await keysHidden();
  await menu('view-keys'); assert.equal(await keysHidden(), !hidden, 'view-keys shows or hides the keys');
  await menu('view-keys'); assert.equal(await keysHidden(), hidden, 'and back');
  ok('settings, help, shortcuts, view-play, view-drums, view-sound, view-visual, view-mixer, view-library, view-tracks, view-keys');

  // ---- Songs, exports.
  await read(`__vizi.sidePanel.close(), true`); await sleep(900);
  await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.layerCount === 1`, {what: 'a song'});
  await fake.clearCommands();
  await menu('export-audio');
  await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'export range'});
  await page.clickOn('.export-presets button[value=song]');
  await page.clickOn('dialog.export-range button.primary');
  await page.waitFor(`__fakeDesktop.commands().some(c => c.name === 'desktop_export' && c.args.request.kind === 'wav')`, {what: 'song WAV export'});
  await sleep(400); await menu('export-midi'); await sleep(400); await menu('export-stems'); await sleep(400);
  await menu('export-dawproject'); await sleep(400);
  assert.deepEqual((await fake.commands()).filter(c => c.name === 'desktop_export').map(c => c.args.request.kind), ['wav', 'midi', 'stems', 'dawproject'], 'the File menu exports each format');
  await sleep(600);
  await menu('new-song');
  await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_songs' && c.args.action.kind === 'new').length === 1`, {what: 'new-song: a new song (the last one kept)'});
  ok('new-song, export-audio, export-midi, export-stems');

  // ---- The transport (on a song with something to play).
  await sleep(600); await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.layerCount === 1`, {what: 'a song to play'});
  await fake.clearCommands();
  await menu('play-stop'); assert.ok((await loops(fake)).includes('play'), 'play-stop plays');
  await menu('play-stop'); assert.ok((await loops(fake)).includes('stop'), 'and stops');
  await menu('to-start'); assert.ok((await loops(fake)).includes('locate'), 'to-start');
  await menu('record'); assert.ok((await loops(fake)).includes('record'), 'record');
  await menu('record'); await sleep(300);
  const clickWas = await read(`window.NoteDesktop.snapshot().audio.click.enabled`);
  await menu('click'); await page.waitFor(`window.NoteDesktop.snapshot().audio.click.enabled === ${!clickWas}`, {what: 'click toggles the click'});
  const loopWas = await read(`__vizi.looper.loop`);
  await menu('loop'); await page.waitFor(`__vizi.looper.loop === ${!loopWas}`, {what: 'loop toggles the loop'});
  for (const [id, bars] of [['count-in-2', 2], ['count-in-1', 1], ['count-in-off', 0]]) { await menu(id); await page.waitFor(`__vizi.countIn === ${bars}`, {what: id}); }
  ok('play-stop, to-start, record, click, loop, count-in-off|1|2');

  // ---- Undo and redo with the band closed (the song's, as ⌘Z); the band's edits only while it is open.
  await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.layerCount === 1 && !__vizi.looper.recording`, {what: 'the song again'});
  await sleep(1000); await page.waitFor(`window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'in sync'});
  const id = await read(`__vizi.looper.notes()[0].id`);
  await read(`__vizi.looper.editNote(${id}, {velocity: .3}), true`);
  await page.waitFor(`Math.abs(__vizi.looper.notes()[0].velocity - .3) < .02 && __vizi.looper.canUndo`, {what: 'an edit to undo'});
  await fake.clearCommands();
  await menu('undo'); assert.deepEqual(await loops(fake), ['undo'], 'undo with the band closed undoes the song');
  await page.waitFor(`Math.abs(__vizi.looper.notes()[0].velocity - .7) < .02 && __vizi.looper.canRedo`, {what: 'undone, something to redo'});
  await menu('redo'); assert.deepEqual(await loops(fake), ['undo', 'redo'], 'redo');
  await page.waitFor(`Math.abs(__vizi.looper.notes()[0].velocity - .3) < .02`, {what: 'redone'});
  await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.notes().length === 2`, {what: 'two notes'});
  await fake.clearCommands();
  for (const id of ['select-all', 'duplicate', 'split', 'delete']) await menu(id);
  assert.deepEqual(await fake.messages('edit'), [], 'with the band closed, the edits do nothing');
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band open'});
  await sleep(600);
  await menu('select-all');
  await page.waitFor(`J(__vizi.timeline.selection().ids) === '[1,2]'`.replace('J(', 'JSON.stringify('), {what: 'select-all selects the notes'});
  await menu('duplicate');
  await page.waitFor(`__vizi.looper.notes().length === 4`, {what: 'duplicate duplicates them'});
  await menu('delete');
  await page.waitFor(`__vizi.looper.notes().length === 2`, {what: 'delete deletes the selection'});

  // ---- Cut, Copy and Paste from the menu bar, over the notes.
  await editsAre('main', {duplicate: false, split: false, delete: false}, 'nothing selected: Duplicate, Split and Delete are grey');
  assert.deepEqual(await clipboard('copy'), [false, false], 'nothing to copy: the system keeps Copy');
  await menu('select-all');
  await editsAre('main', {duplicate: true, split: false, delete: true}, 'notes selected: Duplicate and Delete are active');
  await fake.clearCommands();
  assert.deepEqual(await clipboard('cut'), [true, true], 'the page asks for Cut and takes it');
  await page.waitFor(`__vizi.looper.notes().length === 0`, {what: 'Cut deletes the notes'});
  await page.waitFor(`(window.__noteLast?.() ?? '') === '2 notes cut · ⌘Z to undo'`, {timeout: 4000, what: 'Cut says so'});
  assert.equal((await fake.messages('edit')).length, 1, 'Cut is one edit, so one Undo');
  await menu('undo'); await page.waitFor(`__vizi.looper.notes().length === 2`, {what: 'one Undo brings them back'});
  assert.deepEqual(await clipboard('paste'), [true, true], 'and Paste');
  await page.waitFor(`__vizi.looper.notes().length === 4`, {what: 'Paste adds what was cut'});
  await menu('undo'); await page.waitFor(`__vizi.looper.notes().length === 2`, {what: 'undone'});
  await menu('select-all'); await fake.clearCommands();
  await page.key('x', 4);
  await page.waitFor(`__vizi.looper.notes().length === 0`, {what: '⌘X cuts too'});
  assert.equal((await fake.messages('edit')).length, 1, 'once');
  await menu('undo'); await page.waitFor(`__vizi.looper.notes().length === 2`, {what: 'undone'});
  // Text keeps the system's own.
  await menu('select-all');
  await read(`(() => { const i = document.createElement('input'); i.id = 'a-field'; i.value = 'words'; document.body.append(i); i.focus(); i.select(); return true; })()`);
  for (const name of ['cut', 'copy', 'paste']) assert.deepEqual(await clipboard(name), [false, false], name + ' in a text field is the system\'s');
  await read(`document.getElementById('a-field').remove(), true`);
  assert.equal(await read(`__vizi.looper.notes().length`), 2, 'the notes are untouched');
  ok('Cut, Copy and Paste: asked for over the notes, Cut as one edit, ⌘X once, the system\'s own in a text field');

  // ---- The Drums panel docked beside the band: the menu's edits go to the one that has the focus.
  await menu('view-drums'); await page.waitFor(`!!document.querySelector('#dm-cell-2-0')`, {what: 'the drum grid'});
  await fake.send({type: 'drum', edit: {kind: 'clearVoice', pattern: 0, voice: 2}, gesture: null});
  await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 2, steps: [0, 2], on: true}, gesture: null}); await sleep(400);
  await page.clickOn('#dm-cell-2-0'); await sleep(300);
  await editsAre('main', {duplicate: true, split: false, delete: true}, 'a step selected');
  await fake.clearCommands();
  await menu('delete');
  assert.deepEqual([await steps(2), await read(`__vizi.looper.notes().length`)], [[2], 2], 'Delete takes the drum step and leaves the notes');
  await editsAre('main', {duplicate: true, split: false, delete: false}, 'no step selected: Delete is grey');
  await menu('select-all');
  const all = await read(`__drumsPanel.ui.selection.reduce((n, r) => n + r.steps.length, 0)`);
  assert.equal(all, await read(`window.NoteDesktop.snapshot().drums.machine.patterns.find(p => p.slot === 0).lanes.reduce((n, l) => n + (l.steps?.length ?? 0), 0)`), 'Select All selects every step');
  await page.key('Escape'); await page.clickOn('#dm-cell-2-2'); await sleep(300);
  await menu('duplicate'); assert.deepEqual(await steps(2), [2, 3], 'Duplicate repeats the step');
  assert.deepEqual(await clipboard('cut'), [true, true]); await sleep(300);
  assert.deepEqual(await steps(2), [2], 'Cut takes the selected step');
  await menu('undo'); await sleep(300); assert.deepEqual(await steps(2), [2, 3], 'one Undo brings it back');
  await page.clickOn('#dm-cell-2-8'); await sleep(300);
  assert.deepEqual(await clipboard('paste'), [true, true]); await sleep(300);
  assert.ok((await steps(2)).includes(8), 'Paste puts it at the chosen step');
  assert.deepEqual(await fake.messages('edit'), [], 'nothing of it reached the notes');
  await menu('view-drums'); await sleep(400);
  ok('the drum steps take Select All, Duplicate, Delete, Cut and Paste while the docked Drums panel has the focus');
  await page.clickOn('#tracks-toggle'); await sleep(400);
  ok('undo and redo act on the song with the band closed; select-all, duplicate and delete act on the band\'s selection, only while it is open');

  // ---- Repeats and unknown ids.
  await read(`__vizi.sidePanel.close(), true`); await sleep(900);
  // Another window in front (a floating panel's: this page sees none of its keys): a repeat within the window is ignored.
  await read(`document.hasFocus = () => false, window.NoteDesktop.menu('view-play'), window.NoteDesktop.menu('view-play'), true`); await settle();
  assert.equal(await shows('play'), 'docked', 'a repeat within the window is ignored: Play opened once, not opened and closed');
  await read(`delete document.hasFocus, true`);
  // This window in front, no key held (two choices with the pointer): each runs.
  await read(`window.NoteDesktop.menu('view-play'), window.NoteDesktop.menu('view-play'), true`); await settle();
  assert.equal(await shows('play'), 'docked', 'closed and opened again');
  // A key held (a menu key the page left alone, repeating) and its repeats spaced wider than the window. (⌥⌘B: a chord
  // no page handler takes, so only the press is seen.)
  await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'b', code: 'KeyB', windowsVirtualKeyCode: 66, modifiers: 5});
  await read(`window.NoteDesktop.menu('view-play'), true`); await sleep(700);
  await read(`window.NoteDesktop.menu('view-play'), true`); await sleep(700);
  assert.equal(await shows('play'), null, 'held: the first closes it, the repeat does nothing');
  await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'b', code: 'KeyB', windowsVirtualKeyCode: 66, modifiers: 5});
  await read(`window.NoteDesktop.menu('view-play'), true`); await settle();
  assert.equal(await shows('play'), 'docked', 'a new press runs again');
  await read(`__vizi.looper.clear(), true`); await page.waitFor(`__vizi.looper.canUndo`, {what: 'something to undo'});
  await read(`window.NoteDesktop.menu('view-play'), true`); await settle();
  await fake.clearCommands();
  for (const id of ['nope', 'eval(1)', '', 'note-undo', '__proto__', 'constructor']) await read(`window.NoteDesktop.menu(${J(id)}), true`);
  await read(`window.NoteDesktop.menu(42), window.NoteDesktop.menu(null), true`); await sleep(300);
  // The Sound panel reads the assistant's state every ten seconds by itself.
  const own = c => /^desktop_(events|state|meters)$/.test(c.name) || c.args?.request?.action === 'assistant';
  assert.deepEqual((await fake.commands()).filter(c => !own(c)), [], 'unknown ids do nothing');
  ok('a repeat of a toggle (in its window, or while its key is held) is ignored; unknown ids are harmless');

  // ---- Help: the band's Song Menu → Keyboard shortcuts (the song's items are not in the track's ⋯).
  await read(`__vizi.sidePanel.close(), true`); await sleep(900);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band open'});
  await sleep(800);
  await page.clickOn('#tracks-band .tracks-song'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the band\'s Song Menu'});
  await page.clickOn('.kit-pop [role=menu] [role=menuitem][data-label="Keyboard shortcuts"]'); await settle();
  assert.deepEqual([await shows('help'), await pageOf('help')], ['docked', 'shortcuts'], 'Song Menu → Keyboard shortcuts opens Help\'s Keyboard shortcuts');
  assert.equal(await read(`!document.querySelector('.tracks-sheet') && !document.querySelector('.kit-pop [role=menu]')`), true, 'not the band\'s own sheet; the Menu closed');
  const help = await read(`[...document.querySelectorAll('#side-panel .help-shortcuts .help-row')].map(r => [[...r.querySelectorAll('[data-kit=keycap]')].map(k => k.textContent).join(' '), r.querySelector('dd').textContent])`);
  const band = await read(`import('/src/ui/shortcuts.js').then(m => m.bandShortcuts(true, true).map(([k, w]) => [m.printKeys(k), w]))`);
  for (const [k, w] of band) assert.ok(help.some(([hk, hw]) => hk === k && hw === w), 'Help lists ' + k + ' ' + w);
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .help-shortcuts [data-group]')].map(s => s.dataset.group)`), ['Transport', 'Tracks', 'Drums', 'Panels', 'Menus']);
  assert.equal(await read(`document.querySelectorAll('#side-panel [data-kit=keycap]').length > 40 && [...document.querySelectorAll('#side-panel [data-kit=keycap]')].every(k => k.tagName === 'KBD' && !k.closest('button'))`), true, 'each key on a key face, never a button');
  // Playing has no link to the web's help page (help.html) in the app: this panel is the app's help.
  await read(`__vizi.sidePanel.setPage('help', 'playing'), true`); await sleep(300);
  assert.equal(await read(`document.querySelector('#side-panel .help-playing .help-credits') === null && !document.querySelector('#side-panel .help-playing a[href="help.html"]')`), true, 'Help → Playing does not link to the web help page');
  assert.match(await read(`document.querySelector('#side-panel .help-playing').innerText`), /Marco Arment.*FLAME/, 'Playing credits the instrument comparison tools');
  ok('Help: Tracks ⋯ → Shortcuts opens Keyboard shortcuts; every key of the band\'s table is listed, grouped, on key faces; Playing has no link to the web help page');
  assert.deepEqual(errors, [], 'no page errors');

  // ---- A floating window: Undo reaches the drum panel's own undo; another panel's goes to the main window.
  await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
  await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm')`, {what: 'the floating drums'});
  await page.waitFor(`!!__fakeDesktop.state().loop && !!document.querySelector('#dm-cell-2-0')`, {what: 'its song'});
  await read(`__fakeDesktop.clearCommands(), true`);
  await read(`window.NoteDesktop.menu('undo'), true`); await sleep(300);
  assert.deepEqual(await read(`__fakeDesktop.messages('loop').map(m => m.action)`), ['undo'], 'the drum panel\'s own undo');
  assert.deepEqual(await read(`__fakeDesktop.state().menuForwarded`), [], 'not handed on');
  // The Drums window's own edits; Split is the Tracks band's, so the menu hands it to the main window itself.
  await read(`__fakeDesktop.send({type: 'drum', edit: {kind: 'clearVoice', pattern: 0, voice: 2}, gesture: null}), __fakeDesktop.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 2, steps: [0, 2], on: true}, gesture: null}), true`); await sleep(400);
  await page.clickOn('#dm-cell-2-0'); await sleep(300);
  await editsAre('main', {duplicate: true, delete: true}, 'the Drums window says its own two');
  await read(`window.NoteDesktop.menu('delete'), true`); await sleep(400);
  assert.deepEqual(await steps(2), [2], 'Delete in the Drums window');
  await read(`window.NoteDesktop.menu('select-all'), true`); await sleep(200);
  assert.ok(await read(`__drumsPanel.ui.selection.length > 0`), 'Select All');
  await page.key('Escape'); await page.clickOn('#dm-cell-2-2'); await sleep(300);
  await read(`window.NoteDesktop.menu('duplicate'), true`); await sleep(400);
  assert.deepEqual(await steps(2), [2, 3], 'Duplicate');
  assert.deepEqual(await clipboard('copy'), [true, true], 'Copy is asked for and taken');
  assert.deepEqual(await read(`__fakeDesktop.state().menuForwarded`), [], 'none of it handed on');
  await page.goto(page.url('panel.html?desktop=1&panel=settings&test&mute=1'));
  await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .settings-view')`, {what: 'the floating Settings'});
  await read(`window.NoteDesktop.menu('undo'), window.NoteDesktop.menu('select-all'), true`); await sleep(300);
  assert.deepEqual(await read(`__fakeDesktop.state().menuForwarded.filter(a => a !== 'tutorials')`), ['undo', 'select-all'], 'Settings has no undo: handed to the main window (desktop_menu)');
  ok('a floating window: Undo reaches the drum panel\'s own undo; from Settings it is handed to the main window');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS menu bar: every action id, repeats, unknown ids, Help and its shortcuts, floating undo');
} finally { close(); }
