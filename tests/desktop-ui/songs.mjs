// The Library's songs on the desktop UI (src/ui/panels/library-panel.ts, docked in the split view), headless
// (tests/lib/fake-desktop.mjs; muted headless Chrome, its own $TMPDIR profile, no app window). The song list on disk is
// rust/native-window/src/songs.rs's (its cargo tests); this walks the page's side: Library is the songs, New song keeps the open one, Open swaps the music, Rename in place, Delete with Undo
// (the hint's Undo key and ⌘Z; it outlives loop edits, ⌘Z then being the looper's, and other song actions, until the
// next deletion), Clear all undone with ⌘Z, Export there (tests/desktop-ui/export.mjs walks it), and New song and Open refused ("Stop
// recording first.") while a pass records, counts in or waits for its first note. The hint is the panel display's; the
// panel's page carries it as data-hint (data-said counts what it said).
//
//   node tests/desktop-ui/songs.mjs [--shots <dir>]     (needs a build: npm run build)
//
// --shots writes 01-songs-empty, 02-songs-three, 03-songs-renaming and 04-songs-deleted-undo PNGs into <dir>.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {SONG, TAKES, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shotsAt = args.indexOf('--shots'), shots = shotsAt >= 0 ? resolve(args[shotsAt + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify, META = 4;

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = expression => page.eval(expression);
  const shot = async name => {
    if (!shots) return;
    await sleep(500);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(shots, name + '.png'), Buffer.from(data, 'base64'));
  };
  const ROW = '#side-panel .lib-row', NEW = '#side-panel .lib-tools > button', UNDO = '#library-undo';
  const rows = () => read(`[...document.querySelectorAll(${J(ROW)})].map(r => ({id: r.dataset.songId, current: r.classList.contains('lit') && r.querySelector('.main').getAttribute('aria-pressed') === 'true',
    name: r.querySelector('.name')?.textContent ?? null, details: r.querySelector('.meta')?.textContent ?? null,
    exportReady: r.querySelector('[aria-label^="Export "]') ? r.querySelector('[aria-label^="Export "]').getAttribute('aria-disabled') !== 'true' : null}))`);
  // Rows as they stand once no song is opening (New song is disabled while one is).
  const waitRows = (test, what) => page.waitFor(`!document.querySelector(${J(NEW)})?.disabled && (rows => ${test})([...document.querySelectorAll(${J(ROW)})])`, {timeout: 10000, what});
  const line = () => read(`document.querySelector('.lib-page')?.dataset.hint ?? ''`);
  const lineIs = (text, what) => page.waitFor(`document.querySelector('.lib-page')?.dataset.hint === ${J(text)}`, {what});
  const saidCount = () => read(`+(document.querySelector('.lib-page')?.dataset.said ?? 0)`);
  const layers = () => read(`window.__fakeDesktop.state().publication?.layers ?? 0`);
  const firstMidi = () => read(`window.__fakeDesktop.looper.snapshot()?.layers?.[0]?.notes?.[0]?.midi ?? null`);
  // A control on screen and not under the panel's opening veil (a click there would be lost), then clicked.
  const onScreen = sel => page.waitFor(`(s => { const r = s?.getBoundingClientRect(); return !!r?.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelector(${J(sel)}))`, {what: sel + ' on screen'});
  const press = async sel => { await onScreen(sel); await page.clickOn(sel); };
  // The Library docked and in place (the casing slides in with the opening's edge: frame-motion.ts).
  const placed = () => page.waitFor(`(p => p && !p.hidden && Math.abs(p.getBoundingClientRect().left - 14) < 1)(document.getElementById('side-panel'))`, {what: 'the Library in place'});
  // Closed, and (the Library) gone from the page once its panel has left.
  const closed = id => page.waitFor(`document.getElementById(${J(id)}).getAttribute('aria-expanded') !== 'true' && (${J(id)} !== 'library-toggle' || !document.querySelector('.lib-page')?.isConnected)`, {what: id + ' closed'});
  const clickRow = async (index, sel) => {
    await page.eval(`document.querySelectorAll(${J(ROW)})[${index}].querySelector(${J(sel)}).setAttribute('data-test', 'here')`);
    // A row's keys show while it is pointed at: point at the row first.
    const r = await read(`(r => ({x: r.left + 40, y: r.top + r.height / 2}))(document.querySelectorAll(${J(ROW)})[${index}].getBoundingClientRect())`);
    await page.mouse('mouseMoved', r.x, r.y); await sleep(60);
    await onScreen('[data-test=here]'); await page.clickOn('[data-test=here]'); await page.eval(`document.querySelector('[data-test=here]')?.removeAttribute('data-test')`);
  };
  const OPEN = ':scope > .main', MORE = '[aria-label^="Options for "]';
  // A row's more key, then the item of its Menu (the kit Menu, in the top layer).
  const menuWord = async (index, text) => {
    await clickRow(index, MORE);
    await page.waitFor(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].some(b => b.textContent === ${J(text)})`, {what: 'the row menu'});
    await page.eval(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].find(b => b.textContent === ${J(text)}).setAttribute('data-test', 'here')`);
    await page.clickOn('[data-test=here]');
  };

  // ===== Library is the songs: one door, a side panel; the first launch's one song, open and empty.
  await press('#library-toggle'); // once the opening cover has lifted
  await page.waitFor(`document.querySelector('#library-toggle').getAttribute('aria-expanded') === 'true'`, {what: 'the Library'});
  await placed();
  assert.equal(await read(`__vizi.sidePanel.shows('library')`), 'docked', 'the Library docks in the split view');
  assert.equal(await read(`document.getElementById('panel-audio')`), null, 'no older card: it is gone');
  await waitRows(`rows.length === 1`, 'the first song');
  assert.equal(await read(`!document.getElementById('field-takes') && !document.querySelector('.session-setups') && !__vizi.sidePanel.panels().some(p => p.id === 'recordings')`), true, 'no Setups, no Recordings on desktop: the Library is the songs');
  let list = await rows();
  assert.equal(list.length, 1); assert.equal(list[0].current, true);
  assert.match(list[0].name, /^Song \S+/, 'a default name: Song and a date');
  assert.equal(list[0].details, 'Empty');
  assert.equal(list[0].exportReady, true, 'Export is there and connected');
  assert.equal(await read(`document.querySelector(${J(ROW)}).classList.contains('lit') && getComputedStyle(document.querySelector(${J(ROW)} + ' .lamp')).backgroundColor !== getComputedStyle(document.querySelector('#side-panel .lib-tools .kit-field')).backgroundColor`), true, 'the open song is the lit row, its lamp lit');
  assert.equal(await read(`document.querySelector(${J(NEW)}).disabled`), false);
  assert.match(await line(), /^New song keeps this one/, 'one song: the hint says what New song does');
  await shot('01-songs-empty');

  // New song on an untouched empty song keeps the one.
  await press(NEW);
  await lineIs('This song is new already.', 'New song to keep the untouched one');
  assert.equal((await rows()).length, 1);

  // ===== Three songs: music in the first, New song (kept), music in the second, New song again.
  await fake.set({loop: SONG}); await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 2`, {what: 'the page seeing the music'});
  await waitRows(`rows[0].querySelector('.meta').textContent !== 'Empty'`, 'the open song has music');
  await press(NEW);
  await waitRows(`rows.length === 2 && rows[0].classList.contains('lit')`, 'a second song');
  assert.equal(await layers(), 0, 'the new song opens empty');
  list = await rows();
  assert.equal(list[0].details, 'Empty'); assert.equal(list[0].current, true); assert.equal(list[1].current, false); assert.match(list[1].details, /^Changed /);
  const first = list[1].id;
  await fake.set({loop: TAKES}); await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 3`, {what: 'the page seeing the second song’s music'});
  await press(NEW);
  await waitRows(`rows.length === 3`, 'a third song');
  // Open the first: the open one is saved first, the first's music comes back.
  const index = (await rows()).findIndex(r => r.id === first);
  await clickRow(index, OPEN);
  await waitRows(`rows[0].dataset.songId === ${J(first)}`, 'the first song open');
  assert.equal(await layers(), 2, 'the first song’s two parts are back');
  assert.equal(await firstMidi(), SONG.layers[0].notes[0].midi);
  // One native call per open: the engine saves the open song, swaps, loads and commits (or rolls back) by itself.
  assert.deepEqual((await fake.commands()).filter(c => c.name === 'desktop_songs' && ['open', 'beginOpen', 'finishOpen', 'abortOpen'].includes(c.args.action.kind)).map(c => c.args.action.kind), ['open'], 'one open, one call');
  // The lit row shows the open song; no hint says it: the display reads it out (its words a live region).
  assert.equal(await line(), '', 'no “is open” hint');
  const openName = (await rows())[0].name;
  await page.mouse('mouseMoved', 1300, 200); await page.eval(`document.activeElement?.blur(), true`); await sleep(200);
  assert.ok((await read(`document.getElementById('side-panel-status').textContent`)).startsWith('song ' + openName), 'the display reads out the open song (its length, tempo and key follow)');
  assert.equal(await read(`document.getElementById('side-panel-status').closest('[role=status]')?.getAttribute('aria-live')`), 'polite', 'said for a screen reader');
  // Names: Song and the day it was begun, numbered when several begin the same day.
  list = await rows();
  assert.equal(new Set(list.map(r => r.name)).size, 3, 'three songs, three names');
  assert.ok(list.filter(r => / · \d$/.test(r.name)).length === 2, 'the later two of one day are numbered');
  // For the picture, as a week of songs reads: the other two begun on earlier days (the list's own times).
  const day = 86400000, store = (await fake.state()).songs;
  for (const [i, s] of store.songs.entries()) if (s.id !== store.current) Object.assign(s, {created: s.created - (i + 1) * 2 * day, modified: s.modified - (i + 1) * day, firstTake: s.document ? s.created - (i + 1) * 2 * day : null});
  await fake.set({songs: store});
  // Library reads the list again as it opens.
  await press('#library-toggle'); await closed('library-toggle');
  await press('#library-toggle'); await placed();
  await page.waitFor(`(m => /Changed /.test(m) && !/:/.test(m))(document.querySelectorAll(${J(ROW)})[1]?.querySelector('.meta')?.textContent ?? '')`, {what: 'the list read again on opening'});
  await shot('02-songs-three');
  // Three rows: the keys show on the open song's row and on the row under the pointer or holding focus (keeping their
  // room on the others); one lit row.
  const shown = () => read(`[...document.querySelectorAll(${J(ROW)})].map(r => getComputedStyle(r.querySelector('.row-keys')).visibility)`);
  await page.mouse('mouseMoved', 1300, 200); await page.eval(`document.activeElement?.blur(), true`);
  await page.waitFor(`[...document.querySelectorAll(${J(ROW + ' .row-keys')})].map(a => getComputedStyle(a).visibility).join() === 'visible,hidden,hidden'`, {what: 'keys on the open song’s row only'});
  assert.equal(await read(`new Set([...document.querySelectorAll(${J(ROW + ' .row-keys')})].map(k => Math.round(k.getBoundingClientRect().width))).size`), 1, 'quiet rows keep the keys\' room');
  // The keyboard: a row reached (its button focused) shows its keys, and Tab goes on to them.
  await page.eval(`document.body.classList.add('keyboard-navigation'), document.querySelectorAll(${J(ROW)})[2].querySelector('.main').focus(), true`);
  await page.waitFor(`getComputedStyle(document.querySelectorAll(${J(ROW + ' .row-keys')})[2]).visibility === 'visible'`, {what: 'a focused row’s keys'});
  assert.deepEqual(await shown(), ['visible', 'hidden', 'visible'], 'focus reveals a row’s keys (the keyboard reaches them)');
  await page.key('Tab');
  assert.equal(await read(`document.activeElement?.getAttribute('aria-label')`), 'Export ' + (await rows())[2].name, 'Tab reaches the row’s Export');
  await page.eval(`document.activeElement?.blur(), true`);
  const hover = await read(`(r => { const b = r.getBoundingClientRect(); return {x: b.x + 20, y: b.y + b.height / 2}; })(document.querySelectorAll(${J(ROW)})[1])`);
  await page.mouse('mouseMoved', hover.x, hover.y);
  await page.waitFor(`getComputedStyle(document.querySelectorAll(${J(ROW + ' .row-keys')})[1]).visibility === 'visible'`, {what: 'the hovered row’s keys'});
  assert.equal(await read(`document.querySelectorAll('#side-panel .kit-key.primary').length`), 1, 'one primary key: New song');
  assert.equal(await read(`document.querySelectorAll(${J(ROW + '.lit')}).length`), 1, 'one lit row');
  await page.mouse('mouseMoved', 1300, 200);

  // ===== Rename in place: Esc puts the name back; Return saves.
  await menuWord(0, 'Rename…');
  await page.waitFor(`!!document.activeElement?.closest('.lib-rename')`, {what: 'the name field in the row'});
  assert.equal(await read(`document.activeElement.value`), list[0].name === openName ? openName : (await rows())[0].name ?? '', 'the field holds the name');
  await page.eval(`document.activeElement.value = 'Not this'`); await page.key('Escape');
  await waitRows(`!document.querySelector('.lib-rename') && rows[0].querySelector('.name')?.textContent === ${J(openName)}`, 'Esc puts the name back');
  await menuWord(0, 'Rename…');
  await page.waitFor(`!!document.activeElement?.closest('.lib-rename')`, {what: 'the name field again'});
  await page.eval(`document.activeElement.value = 'Rain sketch'; document.activeElement.select()`);
  await shot('03-songs-renaming');
  await page.key('Enter');
  await waitRows(`rows[0].querySelector('.name')?.textContent === 'Rain sketch'`, 'the new name');
  assert.equal((await rows())[0].current, true);
  assert.equal(await read(`document.activeElement?.closest('.lib-row')?.dataset.songId`), (await rows())[0].id, 'focus back on the renamed row');

  // ===== Delete with undo: the line's Undo word, then ⌘Z.
  const victim = (await rows())[1];
  await menuWord(1, 'Delete song');
  await waitRows(`rows.length === 2 && !rows.some(r => r.dataset.songId === ${J(victim.id)})`, 'the song deleted');
  await lineIs('“' + victim.name + '” deleted.', 'the hint');
  assert.equal(await read(`(u => !u.hidden && !!u.closest('#side-panel .kit-shell > .head'))(document.querySelector(${J(UNDO)}))`), true, 'the Undo key in the head');
  assert.equal(await read(`document.querySelector(${J(UNDO)}).getAttribute('aria-keyshortcuts')`), 'Meta+Z');
  await page.mouse('mouseMoved', 1300, 200); await page.eval(`document.activeElement?.blur(), true`); await sleep(200);
  assert.ok((await read(`document.getElementById('side-panel-status').textContent`)).endsWith('“' + victim.name + '” deleted.'), 'the display says it');
  await page.eval(`document.activeElement?.blur()`);
  await shot('04-songs-deleted-undo');
  // A pending song undo never replaces the looper's states in the band's live region: play and stop are said in their words.
  const said = () => read(`document.querySelector('.tracks-status').textContent`);
  await read(`__vizi.looper.play(), true`); await page.waitFor(`/^Playing · /.test(document.querySelector('.tracks-status').textContent)`, {what: 'Playing said, not the undo'});
  await read(`__vizi.looper.stop(), true`); await page.waitFor(`/^Stopped · /.test(document.querySelector('.tracks-status').textContent)`, {what: 'Stopped said, not the undo'});
  assert.match(await said(), /^Stopped · \d+ bars?$/);
  assert.ok(await read(`!document.querySelector(${J(UNDO)}).hidden`), 'the Undo is still there');
  await press(UNDO);
  await waitRows(`rows.length === 3 && rows.some(r => r.dataset.songId === ${J(victim.id)})`, 'the song restored by Undo');
  await menuWord(1, 'Delete song');
  await waitRows(`rows.length === 2`, 'deleted again');
  await page.eval(`document.activeElement?.blur()`);
  await page.key('z', META);
  await waitRows(`rows.length === 3 && rows.some(r => r.dataset.songId === ${J(victim.id)})`, 'the song restored by ⌘Z');
  assert.deepEqual((await fake.state()).songs.trash, [], 'nothing left in the trash');

  // ===== A deleted song's Undo outlives changes to the open song's loop (its restore does not touch the loop). ⌘Z
  // follows the most recent change: after a loop edit it is the looper's; the line's Undo still brings the song back.
  await menuWord(1, 'Delete song');
  await waitRows(`rows.length === 2`, 'deleted a third time');
  await page.eval(`document.activeElement?.blur()`);
  const parts = await layers(), before = await read(`window.__fakeDesktop.state().publication?.revision ?? 0`);
  await fake.send({type: 'loop', action: 'clearTrack', track: 1});
  await page.waitFor(`(window.NoteDesktop.snapshot().audio?.loop?.revision ?? 0) > ${before}`, {what: 'the cleared track reaching the page'});
  assert.ok(await layers() < parts, 'the track is empty');
  await page.waitFor(`!document.querySelector(${J(UNDO)})?.hasAttribute('aria-keyshortcuts')`, {what: '⌘Z handed back to the looper'});
  assert.equal(await line(), '“' + victim.name + '” deleted.', 'the hint stays after an edit of the open song');
  assert.equal(await read(`!document.querySelector(${J(UNDO)}).hidden`), true, 'and its Undo');
  assert.equal(await read(`document.querySelector(${J(UNDO)}).hasAttribute('aria-keyshortcuts')`), false, '⌘Z is the looper’s now');
  await page.key('z', META);
  await page.waitFor(`(window.__fakeDesktop.state().publication?.layers ?? 0) === ${parts}`, {what: '⌘Z undoing the looper’s last step'});
  assert.equal((await rows()).length, 2, '⌘Z went to the looper, not over it to the deleted song');
  await press(UNDO);
  await waitRows(`rows.length === 3 && rows.some(r => r.dataset.songId === ${J(victim.id)})`, 'the song restored by Undo after a loop change');
  // Renaming, making and opening songs leave it standing, however long ago it was deleted, and it follows the Library
  // into a window opened since. The next deletion ends it: that song is offered instead, the earlier one is in the Trash.
  await menuWord(1, 'Delete song');
  await waitRows(`rows.length === 2`, 'deleted a fourth time');
  const kept = (await rows())[0];
  await menuWord(0, 'Rename…');
  await page.waitFor(`!!document.activeElement?.closest('.lib-rename')`, {what: 'the name field once more'});
  await page.key('Enter');
  await lineIs('Renamed.', 'the rename said');
  await press(NEW);
  await waitRows(`rows.length === 3 && rows[0].dataset.songId !== ${J(kept.id)}`, 'a new song made and opened');
  const extra = (await rows())[0];
  await clickRow((await rows()).findIndex(r => r.id === kept.id), OPEN);
  await waitRows(`rows[0].dataset.songId === ${J(kept.id)}`, 'the first song open again');
  assert.equal(await read(`(u => u.title + (u.hidden ? ' hidden' : ''))(document.querySelector(${J(UNDO)}))`), '“' + victim.name + '” deleted', 'Undo still stands, and names the song');
  await press('#side-panel-pop-out');
  await page.waitFor(`__vizi.sidePanel.shows('library') === 'floating'`, {what: 'the Library popped out'});
  const pop = await fake.openWindow(launched, 'library');
  await pop.waitFor(`document.querySelector(${J(UNDO)})?.hidden === false`, {what: 'Undo offered in the window too'});
  assert.equal(await pop.eval(`document.querySelector(${J(UNDO)}).title`), '“' + victim.name + '” deleted');
  await pop.clickOn('#side-panel-put-back');
  await page.waitFor(`__vizi.sidePanel.shows('library') === 'docked'`, {what: 'the Library docked again'});
  pop.close();
  await placed(); await waitRows(`rows.length === 3`, 'the same three songs');
  await menuWord((await rows()).findIndex(r => r.id === extra.id), 'Delete song');
  await waitRows(`rows.length === 2`, 'another song deleted');
  assert.equal(await read(`document.querySelector(${J(UNDO)}).title`), '“' + extra.name + '” deleted', 'the newest deletion is the one offered');
  const store2 = (await fake.state()).songs;
  assert.deepEqual([store2.macTrash.map(s => s.id), store2.trash.map(s => s.id)], [[victim.id], [extra.id]], 'the earlier one went to the Trash');
  // For what follows, the song put back in place of the new one.
  Object.assign(store2, {songs: [...store2.songs, store2.macTrash[0]], macTrash: [], trash: [], undoable: null});
  await fake.set({songs: store2}); await press('#library-toggle'); await closed('library-toggle');
  await press('#library-toggle'); await placed(); await waitRows(`rows.length === 3`, 'three songs again');

  // ===== Deleting the open song opens the most recent other first.
  const open = (await rows())[0];
  await menuWord(0, 'Delete song');
  await waitRows(`rows.length === 2 && rows[0].dataset.songId !== ${J(open.id)}`, 'another song open');
  await page.key('z', META);
  await waitRows(`rows.length === 3 && rows[0].dataset.songId === ${J(open.id)}`, 'the deleted open song back and open');
  assert.equal(await layers(), 2);

  // ===== Clear all (the band's Song Menu) empties the song, keeps it listed, and ⌘Z brings the music back.
  await press('#library-toggle'); await closed('library-toggle');
  await press('#tracks-toggle'); await page.waitFor(`document.querySelector('#tracks-toggle').getAttribute('aria-expanded') === 'true'`);
  await press('#tracks-band .tracks-song');
  await page.waitFor(`[...document.querySelectorAll('[role=menu] [role=menuitem]')].some(b => b.textContent.startsWith('Clear all'))`, {what: 'the Song Menu'});
  await page.eval(`[...document.querySelectorAll('[role=menu] [role=menuitem]')].find(b => b.textContent.startsWith('Clear all')).setAttribute('data-test', 'clear')`);
  await press('[data-test=clear]');
  await page.waitFor(`(window.__fakeDesktop.state().publication?.layers ?? 0) === 0`, {what: 'the song cleared'});
  await page.waitFor(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => /^Song cleared · (⌘Z|Ctrl\\+Z) to undo$/.test(t.textContent))`, {what: 'the page saying how to undo'});
  assert.equal((await fake.songs({kind: 'list'})).songs.length, 3, 'the cleared song stays in the list');
  await page.eval(`document.activeElement?.blur()`);
  await page.key('z', META);
  await page.waitFor(`window.__fakeDesktop.state().publication?.layers === 2`, {what: 'the music back after ⌘Z'});
  assert.equal(await firstMidi(), SONG.layers[0].notes[0].midi);
  assert.equal((await fake.songs({kind: 'list'})).current, open.id, 'the same song, still open');

  // ===== New song or another song while a pass records: refused before anything is made, in the same words.
  const refused = async (what, act) => {
    // On screen, not under the panel's opening veil.
    await page.waitFor(`(s => { const r = s?.getBoundingClientRect(); return !!r?.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelector(${J(NEW)}))`, {what: 'New song on screen'});
    const before = await saidCount();
    const count = (await fake.songs({kind: 'list'})).songs.length, current = (await fake.songs({kind: 'list'})).current;
    await act();
    await page.waitFor(`+document.querySelector('.lib-page').dataset.said > ${before} && document.querySelector('.lib-page').dataset.hint === 'Stop recording first.'`, {what: what + ' refused'});
    assert.equal((await fake.songs({kind: 'list'})).songs.length, count, what + ': no song made');
    assert.equal((await fake.songs({kind: 'list'})).current, current, what + ': the same song open');
  };
  await read(`__vizi.countIn = 0, true`);
  await read(`__vizi.looper.record(), true`);
  await page.waitFor(`['recording', 'overdubbing'].includes(__vizi.looper.state)`, {what: 'an overdub'});
  await press('#library-toggle'); await placed();
  await page.waitFor(`document.querySelector('#library-toggle').getAttribute('aria-expanded') === 'true'`, {what: 'the Library'});
  await waitRows(`rows.length === 3`, 'the rows, no song opening');
  await refused('New song while overdubbing', () => press(NEW));
  await refused('New song again', () => press(NEW));
  await refused('Open while overdubbing', () => clickRow(1, OPEN));
  await read(`__vizi.looper.stop(), true`);
  await page.waitFor(`!['recording', 'overdubbing'].includes(__vizi.looper.state)`, {what: 'stopped'});
  // During a count-in, and while an empty song waits for its first note: the same.
  await read(`__vizi.countIn = 2, true`); await read(`__vizi.looper.record(), true`);
  await page.waitFor(`__vizi.looper.countIn`, {what: 'a count-in'});
  await refused('New song during the count-in', () => press(NEW));
  await refused('Open during the count-in', () => clickRow(1, OPEN));
  await read(`__vizi.looper.stop(), true`);
  await page.waitFor(`!__vizi.looper.countIn && !['recording', 'overdubbing'].includes(__vizi.looper.state)`, {what: 'stopped'});
  await fake.send({type: 'loop', action: 'clear'}); await page.waitFor(`__vizi.looper.layerCount === 0`, {what: 'an empty song'});
  await read(`__vizi.countIn = 0, true`); await read(`__vizi.looper.record(), true`);
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.waiting === true`, {what: 'waiting for the first note'});
  await refused('New song while waiting for the first note', () => press(NEW));
  await refused('Open while waiting for the first note', () => clickRow(1, OPEN));
  await read(`__vizi.looper.stop(), true`);
  await page.waitFor(`!window.NoteDesktop.snapshot().audio?.loop?.state?.waiting`, {what: 'the wait ended'});

  // ===== The page keeps no copy of an open: it reads the engine's phase on the state lane. An open this page never
  // asked for (as after a reload mid-open) holds every song action, Export… and the transport, until it ends.
  await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.layerCount === 2`, {what: 'music in the open song'});
  const here = (await fake.songs({kind: 'list'})).current, there = (await rows()).find(r => !r.current).id;
  await fake.set({songsState: {opening: {from: here, to: there, step: 'loading'}}});
  await page.waitFor(`document.querySelector(${J(NEW)}).disabled && [...document.querySelectorAll(${J(ROW + ':not(.lit) > .main')})].every(b => b.disabled)`, {what: 'song actions waiting on the engine'});
  assert.equal(await read(`document.querySelector(${J(ROW + ' [aria-label^="Export "]')}).title`), 'One moment: a song is opening.');
  await read(`__vizi.looper.record(), true`); await sleep(300);
  assert.ok(!['recording', 'overdubbing'].includes(await read(`__vizi.looper.state`)) && !(await read(`window.NoteDesktop.snapshot().audio?.loop?.state?.waiting`)), 'record waits for the open (the songs’ one rule)');
  // Clear all refused meanwhile says nothing of an undo.
  await read(`__vizi.looper.clear(), true`); await sleep(300);
  assert.equal(await layers(), 2, 'the music is still there');
  assert.doesNotMatch(await read(`(document.querySelector('.tracks-status')?.textContent || '') + (document.querySelector('#note-toasts')?.textContent || '')`), /Song cleared · /, 'a refused clear offers no undo');
  await fake.set({songsState: {opening: null}});
  await waitRows(`rows.length === 3`, 'song actions back once the open ends');
  assert.equal(await read(`document.querySelector(${J(ROW + ' [aria-label^="Export "]')}).getAttribute('aria-disabled')`), null);

  // ===== An open that takes a while: the engine's phase holds New song until it ends, then the song is open.
  await fake.set({openMs: 900});
  const slow = (await rows()).findIndex(r => !r.current), slowId = (await rows())[slow].id;
  await clickRow(slow, OPEN);
  await page.waitFor(`document.querySelector(${J(NEW)}).disabled`, {what: 'New song waiting while the song opens'});
  await waitRows(`rows[0].dataset.songId === ${J(slowId)}`, 'the slow song open');
  await fake.set({openMs: 0});

  // ===== A song undo is used up only when it succeeds: a failed restore is said, and ⌘Z offers it again.
  const lost = (await rows())[1];
  await menuWord(1, 'Delete song');
  await waitRows(`rows.length === 2 && !rows.some(r => r.dataset.songId === ${J(lost.id)})`, 'deleted');
  await fake.set({songsFail: {kind: 'restore', error: 'The song list could not be written.'}});
  await page.eval(`document.activeElement?.blur()`);
  await page.key('z', META);
  await lineIs('The song list could not be written.', 'the failed undo said');
  assert.equal((await rows()).length, 2);
  await page.key('z', META);
  await waitRows(`rows.length === 3 && rows.some(r => r.dataset.songId === ${J(lost.id)})`, 'the undo kept and run again');

  // Duplicate either source without opening it or changing the arrangement.
  await fake.set({loop: SONG});
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 2`, {what: 'music before duplicating'});
  const original = (await rows())[0];
  await menuWord(0, 'Duplicate song');
  await waitRows(`rows.length === 4`, 'the new copy');
  const copy = (await rows()).find(r => r.name === original.name + ' copy');
  assert.ok(copy && !copy.current, 'a separate, named copy');
  assert.equal((await rows())[0].id, original.id);
  assert.equal(await layers(), 2);
  assert.ok((await line()).includes(copy.name));
  await fake.set({loop: TAKES});
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 3`, {what: 'a different open song edit'});
  await menuWord((await rows()).findIndex(r => r.id === copy.id), 'Duplicate song');
  await waitRows(`rows.length === 5`, 'a duplicate of the saved song');
  assert.equal((await rows())[0].id, original.id);
  assert.equal(await layers(), 3);
  const savedCopy = (await rows()).findIndex(r => r.name === copy.name + ' copy');
  assert.ok(savedCopy > 0);
  await clickRow(savedCopy, OPEN);
  await waitRows(`rows[0].querySelector('.name').textContent === ${J(copy.name + ' copy')}`, 'opened the copy');
  assert.equal(await layers(), 2, 'a saved duplicate kept its own music');

  // Older edits and interrupted saves restore as new entries. Keep the current song and its open edit until the
  // musician explicitly opens the restored copy.
  await menuWord(0, 'Version history…');
  await lineIs('No earlier versions yet. NOTE keeps them as you edit.', 'history empty');
  const historyStore = (await fake.state()).songs;
  const source = historyStore.songs.find(s => s.id === historyStore.current);
  source.versions = Array.from({length: 10}, (_, i) => ({
    id: String(90 - i), savedAt: Date.now() - i * 60000, recovered: i === 0, missingAudio: i === 0 ? 1 : 0,
    document: i === 0 ? TAKES : SONG,
  }));
  await fake.set({songs: historyStore});
  await menuWord(0, 'Version history…');
  const entries = "[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')]";
  const hasItem = name => page.waitFor(entries + '.some(b => b.textContent.includes(' + J(name) + '))', {what: name});
  await hasItem('Recovered');
  await hasItem('Older versions');
  await page.key('End'); await page.key('Enter');
  await hasItem('Newer versions');
  await page.key('End'); await page.key('Enter');
  await hasItem('Recovered');
  await page.key('Home'); await page.key('Enter');
  await waitRows('rows.length === 6', 'restored an earlier version as a separate song');
  assert.equal((await rows())[0].id, source.id);
  assert.equal(await layers(), 2);
  const restored = (await rows()).findIndex(r => r.name === source.name + ' restored');
  assert.ok(restored > 0);
  await page.waitFor(`window.__fakeDesktop.state().alerts.some(a => a.message === 'The restored copy is missing audio.')`, {what: 'missing audio notice'});
  await clickRow(restored, OPEN);
  await waitRows(`rows[0].querySelector('.name').textContent === ${J(source.name + ' restored')}`, 'opened the restored copy');
  assert.equal(await layers(), 3, 'the requested version was recovered');

  assert.deepEqual((await fake.state()).unsupported, [], 'the UI sent nothing the fake cannot run');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('desktop songs headless: ok' + (shots ? ' (shots in ' + shots + ')' : ''));
});
