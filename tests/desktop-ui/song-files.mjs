// Song files (.notesong; src/desktop/song-files.ts, src-tauri/src/song_file/) on the real desktop page and the fake host:
// muted headless Chrome, its own $TMPDIR profile, no app window, no sound.
//   - File → Save song as file… (menu id save-song-file) saves the open song under its name and says where it went; a
//     sound left out is said as an alert; a cancelled sheet says nothing; an empty song is refused in words.
//   - File → Open song file… (open-song-file): the same song again is "open already"; the song kept in the Library
//     opens; a new one becomes a song of its own, named by its title, open, in the Library and on Home.
//   - A refusal is one plain sentence (not a NOTE file; made by a newer NOTE).
//   - File → Import MIDI file… makes a new song at the file's tempo, saying what was left out.
//   - The Tracks band's Song Menu offers Save song as file… ⇧⌘S; Home's sixth key, Open a song file…, opens the sheet.
//   - ⌘O and ⇧⌘S are left to the menu bar (the page does not take them) and the shortcuts list names them.
//   - The scene travels with the song: reported as the page shows it (its own report, then a choice), and a song that
//     opens with a scene of its own is shown in it.
//   - Files from Finder wait on the state lane (songs.filesWaiting) and open by themselves, one at a time; one that comes
//     while the session still starts waits for it.
//   node tests/desktop-ui/song-files.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ok = t => console.log('ok', t);
let checks = 0;
const check = (cond, what) => { assert.ok(cond, what); checks++; };

const NAMES = ['Harbour lights', 'Slow chords for Ana', 'Bus home groove'];
const DOC = {version: 2, length: 8, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}]};
const songsOf = () => {
  const now = Date.now(), day = 864e5;
  return {current: 'song-1', next: 4, trash: [], songs: NAMES.map((name, i) => ({id: 'song-' + (i + 1), name, created: now - (i + 1) * day, modified: now - i * day, firstTake: null, document: i ? DOC : null}))};
};

const launched = await launch({root: ROOT, width: 1440, height: 868}), {page} = launched;
const errors = [];
page.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 868, deviceScaleFactor: 1, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', strip: true});
  await fake.set({songs: songsOf()});
  await sleep(600);
  const read = e => page.eval(e);
  /** Everything said outside a panel (toasts and alerts), newest last. */
  const said = () => read(`[...(window.__noteSaid || []).map(e => e.text), ...(window.__noteAlerts || []).map(a => (a.message + ' ' + (a.detail || '')).trim())]`);
  const saidNow = async (test, what) => page.waitFor(`[...(window.__noteSaid || []).map(e => e.text), ...(window.__noteAlerts || []).map(a => (a.message + ' ' + (a.detail || '')).trim())].some(t => ${test})`, {what, timeout: 10000});
  const alerted = test => read(`(window.__noteAlerts || []).some(a => (t => ${test})((a.message + ' ' + (a.detail || '')).trim()))`);
  const calls = async name => (await fake.commands()).filter(c => c.name === name).map(c => c.args);
  const menu = id => read(`window.NoteDesktop.menu(${J(id)}), true`);
  const current = async () => (await fake.state()).songs.current;
  const menuApart = () => sleep(650); // the menu's own repeat guard (menu-actions.ts REPEAT_MS)

  // ===== Save: an empty song is refused in words; with music, saved under its name, where it went said.
  await menu('save-song-file');
  await saidNow(`t === 'This song is empty: record something first.'`, 'the empty song refused');
  check(await alerted(`t === 'This song is empty: record something first.'`), 'the refusal is an alert');
  await fake.set({loop: SONG});
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 2`, {what: 'the page seeing the music'});
  await menuApart(); await menu('save-song-file');
  await saidNow(`t === 'Saved “Harbour lights” as Desktop/Harbour lights.notesong.'`, 'the save said');
  check((await calls('desktop_song_file_save')).at(-1).name === 'Harbour lights', 'saved under the open song\'s name');
  check(!!(await fake.state()).songFiles.files['/Users/me/Desktop/Harbour lights.notesong'], 'the file is there');
  ok('Save song as file…: an empty song refused; the song saved under its name, where it went said');

  // A sound left out: said as an alert, with its name.
  await fake.set({songFiles: {leftOut: ['my-guitar']}});
  await menuApart(); await menu('save-song-file');
  await saidNow(`t.endsWith('1 sound was left out because it doesn’t play: my-guitar.')`, 'the left-out sound said');
  check(await alerted(`t.includes('left out') && t.includes('my-guitar')`), 'a left-out sound is an alert');
  await fake.set({songFiles: {leftOut: [], saveSheet: 'cancel'}});
  const before = (await said()).length;
  await menuApart(); await menu('save-song-file'); await sleep(500);
  check((await said()).length === before, 'a cancelled save sheet says nothing');
  await fake.set({songFiles: {saveSheet: 'save'}});
  ok('a left-out sound is named in an alert; a cancelled sheet says nothing');

  // ===== Open: the same song again; the song the Library keeps; a new one.
  const path = '/Users/me/Desktop/Harbour lights.notesong';
  await fake.set({songFiles: {openSheet: path}});
  await menu('open-song-file');
  await saidNow(`t === '“Harbour lights” is open already.'`, 'the open song again');
  check((await calls('desktop_song_file_open')).at(-1).source === 'choose', 'the menu asks for a file');
  // Another song opens; the file's song is the Library's song-1: it opens again, nothing added.
  await read(`(async () => { const m = await import(new URL('src/desktop/songs.js', location.href).href); await m.desktopSongs().open('song-2'); return true; })()`);
  check(await current() === 'song-2', 'another song is open');
  const count = (await fake.state()).songs.songs.length;
  await menuApart(); await menu('open-song-file');
  await page.waitFor(`__fakeDesktop.state().songs.current === 'song-1'`, {what: 'the kept song opened', timeout: 10000});
  await saidNow(`t === 'Opened “Harbour lights” from your songs: it was there already.'`, 'the kept song said');
  check((await fake.state()).songs.songs.length === count, 'nothing added');
  // A song from someone else: a new song, named by its title, open, in the Library.
  const other = {...SONG, layers: [SONG.layers[0]], length: 8};
  await fake.set({songFiles: {files: {'/Users/me/Downloads/Bus to the sea.notesong': {title: 'Bus to the sea', document: other}}, openSheet: '/Users/me/Downloads/Bus to the sea.notesong'}});
  await menuApart(); await menu('open-song-file');
  await saidNow(`t === 'Opened “Bus to the sea”. It’s in your songs now.'`, 'the new song said');
  const songs = (await fake.state()).songs;
  const made = songs.songs.find(s => s.name === 'Bus to the sea');
  check(made && songs.current === made.id && songs.songs.length === count + 1, 'a new song, open ' + J(songs.songs.map(s => s.name)));
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.document?.layers?.length === 1`, {what: 'its music in the view'});
  await read(`__vizi.sidePanel.show('library'), true`);
  await page.waitFor(`[...document.querySelectorAll('#side-panel .lib-row .name')].some(n => n.textContent === 'Bus to the sea')`, {what: 'the Library lists it', timeout: 10000});
  check(await read(`document.querySelector('#side-panel .lib-row.lit .name')?.textContent`) === 'Bus to the sea', 'the Library shows it open');
  await page.clickOn('#side-panel-close'); await sleep(500);
  ok('Open song file…: the open song "open already"; the kept song opens; a new one becomes a song, open, in the Library');

  // ===== Refusals: one plain sentence each.
  await fake.set({songFiles: {openSheet: '/Users/me/Desktop/not-a-song.notesong'}});
  await menuApart(); await menu('open-song-file');
  await saidNow(`t === "This file can't be opened: it is not a ZIP file."`, 'not a NOTE file');
  check(await alerted(`t === "This file can't be opened: it is not a ZIP file."`), 'as an alert');
  await fake.set({songFiles: {openSheet: path, fail: 'This song was made with a newer NOTE. Update NOTE to open it.'}});
  await menuApart(); await menu('open-song-file');
  await saidNow(`t === 'This song was made with a newer NOTE. Update NOTE to open it.'`, 'a newer NOTE');
  // A cancelled sheet: nothing.
  await fake.set({songFiles: {openSheet: null}});
  const quiet = (await said()).length;
  await menuApart(); await menu('open-song-file'); await sleep(500);
  check((await said()).length === quiet, 'a cancelled open sheet says nothing');
  ok('refusals in one sentence (not a NOTE file, a newer NOTE); a cancelled sheet says nothing');

  // ===== The Song Menu's Save song as file… ⇧⌘S; Home's sixth key.
  if (!(await read(`document.body.classList.contains('tracks-open')`))) { await menu('view-tracks'); await sleep(600); }
  await page.clickOn('#tracks-band .tracks-song');
  await page.waitFor(`document.querySelector('.kit-pop [role=menu]')?.getAttribute('aria-label') === 'Song'`, {what: 'the Song Menu'});
  const item = await read(`(i => i && {sc: i.getAttribute('aria-keyshortcuts'), off: i.getAttribute('aria-disabled') === 'true'})(document.querySelector('.kit-pop [role=menu] [data-label="Save song as file…"]'))`);
  check(item && item.sc === '⇧⌘S' && !item.off, 'the Song Menu offers Save song as file… ⇧⌘S ' + J(item));
  const saves = (await calls('desktop_song_file_save')).length;
  await page.clickOn('.kit-pop [role=menu] [data-label="Save song as file…"]');
  await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_song_file_save').length === ${saves + 1}`, {what: 'the Song Menu saves'});
  await saidNow(`t === 'Saved “Bus to the sea” as Desktop/Bus to the sea.notesong.'`, 'its save said');
  await menu('view-tracks'); await sleep(500);
  const opens = (await calls('desktop_song_file_open')).length;
  await page.clickOn('#home-key');
  await page.waitFor(`__noteHome.isOpen && !document.getElementById('home').hidden`, {what: 'Home open'}); await sleep(300);
  check(await read(`document.querySelector('#home .home-keys').dataset.count`) === '6', 'Home has six keys');
  await page.clickOn('#home .home-fkey[data-action="song-file"]');
  await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_song_file_open').length === ${opens + 1}`, {what: 'Home\'s key asks for a file'});
  check((await calls('desktop_song_file_open')).at(-1).source === 'choose', 'Home\'s key opens the sheet');
  ok('the Song Menu saves (⇧⌘S shown); Home\'s sixth key opens the sheet');

  // ===== ⌘O and ⇧⌘S reach the menu bar: the page leaves them alone. The shortcuts list names them.
  await read(`(() => { window.__keys = []; window.addEventListener('keydown', e => { if (e.metaKey) window.__keys.push({key: e.key, taken: e.defaultPrevented}); }); return true; })()`);
  for (const [key, code, modifiers] of [['o', 'KeyO', 4], ['S', 'KeyS', 12]]) {
    for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key, code, modifiers, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0)});
  }
  await sleep(200);
  const keys = await read(`window.__keys`);
  check(keys.length === 2 && keys.every(k => !k.taken), 'the page leaves ⌘O and ⇧⌘S to the menu bar ' + J(keys));
  const listed = await read(`import(new URL('src/ui/shortcuts.js', location.href).href).then(m => m.MENU_SHORTCUTS.map(s => s[0] + ' ' + s[1]))`);
  check(listed.includes('⌘O Open a song file') && listed.includes('⇧⌘S Save the song as a file'), 'the shortcuts list names them ' + J(listed));
  ok('⌘O and ⇧⌘S are the menu bar\'s; the shortcuts list names them');

  // ===== File → Import MIDI file…: a new song at the file's tempo; what was left out is said as an alert.
  await fake.set({midiImport: {title: 'Ballad', bpm: 92, document: {...other, length: 8}, leftOut: ['Strings (channel 5)', 'the drums (channel 10)']}});
  const before2 = (await fake.state()).songs.songs.length;
  await menuApart(); await menu('import-midi-file');
  await saidNow(`t === 'Imported “Ballad” as a new song at 92 BPM. Left out: Strings (channel 5), the drums (channel 10).'`, 'the import said');
  check(await alerted(`t.startsWith('Imported “Ballad”')`), 'with something left out, it is an alert');
  const afterImport = (await fake.state()).songs;
  check(afterImport.songs.length === before2 + 1 && afterImport.songs.find(s => s.id === afterImport.current)?.name === 'Ballad', 'a new song, open');
  await fake.set({midiImport: {error: 'This MIDI file is damaged or unsupported.'}});
  await menuApart(); await menu('import-midi-file');
  await saidNow(`t === 'This MIDI file is damaged or unsupported.'`, 'the import refused');
  ok('Import MIDI file…: a new song at the file\'s tempo, what was left out said; a damaged file refused');

  // ===== Files from Finder: they wait and open by themselves, one at a time.
  await fake.set({songFiles: {files: {'/Users/me/Music/Two.notesong': {title: 'Two', document: {...other, length: 12}}}, waiting: ['/Users/me/Music/Two.notesong']}});
  await page.waitFor(`__fakeDesktop.state().songs.songs.some(s => s.name === 'Two') && __fakeDesktop.state().songFiles.waiting.length === 0`, {what: 'the waiting file opened', timeout: 10000});
  await saidNow(`t === 'Opened “Two”. It’s in your songs now.'`, 'the Finder file said');
  check((await calls('desktop_song_file_open')).at(-1).source === 'waiting', 'it opened the waiting file');
  check((await fake.state()).songs.current === (await fake.state()).songs.songs.find(s => s.name === 'Two').id, 'it is open');
  ok('a file from Finder opens by itself');
  check(!errors.length, 'no page errors: ' + errors.join('; '));
} finally { launched.close(); }

// ===== The scene travels with the song: the page reports what it shows (its own report, then the player's choice),
// and a song that opens with a scene of its own is shown in it.
{
  const third = await launch({root: ROOT, width: 1440, height: 868}), {page} = third;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  try {
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud', strip: true});
    const songs = songsOf();
    const night = {id: 'pool', look: 'night-swim', subject: 'ball'};
    const rain = {id: 'pool', look: 'drizzle', subject: 'none'};
    const glitter = {id: 'halation', look: 'hot', subject: 'spray'};
    const ocean = {id: 'blue-hour'};
    songs.songs[1].document = {...DOC, mix: {scene: night}};
    songs.songs[2].document = {...DOC, mix: {scene: rain}};
    for (const scene of [glitter, {id: 'open-water'}, {...ocean, subject: 'night'}, {...glitter, subject: 'foil'}]) {
      const id = 'song-' + songs.next++;
      songs.songs.push({...songs.songs[1], id, name: id, document: {...DOC, mix: {scene}}});
    }
    await fake.set({songs, loop: SONG});
    const read = e => page.eval(e);
    await page.waitFor(`__fakeDesktop.state().sceneReports.length >= 1`, {what: 'the page reports its scene', timeout: 10000});
    const first = (await fake.state()).sceneReports[0];
    check(first.scene.id === 'cloud' && first.chosen === false, 'the first report is the page\'s own, not a choice ' + J(first));
    const press = async selector => {
      await page.waitFor(`(e => { const r = e?.getBoundingClientRect(); return !!r?.width && e.contains(document.elementFromPoint(r.x + r.width/2, r.y + r.height/2)); })(document.querySelector(${J(selector)}))`, {what: selector + ' ready to click'});
      await page.clickOn(selector);
    };
    await press('#scene-browse');
    await press('#side-panel .vis-row[data-scene-id=aquarium] > button.main');
    await page.waitFor(`__fakeDesktop.state().sceneReports.some(r => r.scene.id === 'aquarium')`, {what: 'the chosen scene reported', timeout: 10000});
    check((await fake.state()).sceneReports.at(-1).chosen === true, 'a scene the player chose is a choice (the song is due)');
    // Changing scenes updates the shell asynchronously. Also try another song that keeps the scene but changes both choices.
    const open = id => read(`import('/src/desktop/songs.js').then(m => m.desktopSongs().open(${J(id)})).then(() => true)`);
    const openVisual = async (id, expected) => {
      const before = (await fake.state()).sceneReports.length;
      await open(id);
      await page.waitFor(`__fakeDesktop.state().sceneReports.length > ${before}`, {what: id + ' reported back', timeout: 10000});
      const visual = await read('__vizi.shell.visual.state()');
      assert.deepEqual([visual.scene, visual.look, visual.subjectValue], [expected.id, expected.look ?? null, expected.subject ?? null], id + ' shows the saved visual');
      assert.deepEqual((await fake.state()).sceneReports.slice(before), [{scene: expected, chosen: false}], id + ' reports one complete restore as the page’s own');
    };
    await openVisual('song-2', night);
    await openVisual('song-3', rain);
    await openVisual('song-2', night);

    // Even with a slow command bridge, an immediate song change must save the choice with the outgoing song.
    const duck = '#side-panel .vis-subject [role=radio]:nth-of-type(2)';
    await page.waitFor(`document.querySelector('${duck}')?.textContent.trim() === 'Duck'`, {what: 'the Pool controls'});
    await read(`document.querySelector('${duck}').scrollIntoView({block: 'nearest'}), true`);
    await fake.set({commandDelay: 100});
    const before = (await fake.state()).sceneReports.length, edited = {...night, subject: 'ducks'};
    await press(duck);
    assert.equal(await read('__vizi.shell.visual.state().subjectValue'), 'ducks');
    await open('song-3');
    assert.deepEqual((await fake.state()).songs.songs.find(s => s.id === 'song-2').document.mix.scene, edited, 'the outgoing song saved the last click');
    await page.waitFor(`__fakeDesktop.state().sceneReports.at(-1)?.scene.look === 'drizzle'`, {what: 'the incoming song restored'});
    await fake.set({commandDelay: 0});
    assert.deepEqual((await fake.state()).sceneReports.slice(before), [{scene: edited, chosen: true}, {scene: rain, chosen: false}], 'one edit on the outgoing song, one restore on the incoming song');
    await openVisual('song-2', edited);

    await openVisual('song-4', glitter);
    const choices = () => read(`[...document.querySelectorAll('#side-panel .vis-choices [aria-checked=true]')].map(b => b.textContent.trim())`);
    assert.deepEqual(await choices(), ['High', 'Glitter'], 'Halation restores both selected controls from Pool');
    const halation = await read(`__vizi.getSceneSettings('halation')`);
    assert.deepEqual([halation.halationHeat, halation.halationLights], [1.3, 'spray'], 'the controls reach the renderer');
    await openVisual('song-5', ocean);
    assert.deepEqual(await choices(), [], 'Open Water restores Blue Hour without the retired Sky picker');
    await openVisual('song-6', ocean); // Already on Blue Hour, but this song still stores the old Sky.
    await openVisual('song-7', {...glitter, subject: 'shuffle'}); // A retired light follows the same migration as settings.
    assert.deepEqual(await choices(), ['High', 'Shuffle'], 'retired Halation light keeps the intensity and clears the previous light');
    // Back to song 1: it kept the scene it showed (aquarium).
    await open('song-1');
    await page.waitFor(`__vizi.shell.visual.state().scene === 'aquarium'`, {what: 'the first song\'s scene again', timeout: 10000});
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok('the scene is reported (the page\'s own, then the player\'s choice) and each song restores its scene, look and subject');
  } finally { third.close(); }
}

// ===== A file that came before the session was up waits until it runs.
{
  const second = await launch({root: ROOT, width: 1440, height: 868}), {page} = second;
  try {
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud', strip: true});
    await fake.set({health: {phase: 'starting'}, songFiles: {files: {'/x/Early.notesong': {title: 'Early', document: DOC}}, waiting: ['/x/Early.notesong']}});
    await sleep(1200);
    const asked = (await fake.commands()).filter(c => c.name === 'desktop_song_file_open').length;
    check(asked === 0 && (await fake.state()).songFiles.waiting.length === 1, 'while the session starts, the file waits');
    await fake.set({health: {phase: 'ready'}});
    await page.waitFor(`__fakeDesktop.state().songs.songs.some(s => s.name === 'Early')`, {what: 'it opens once the session runs', timeout: 10000});
    ok('a file from before the session was up opens once it runs');
  } finally { second.close(); }
}
console.log(`song files: save, open (open already, kept, new), refusals, the Song Menu, Home's key, ⌘O / ⇧⌘S, files from Finder: ok (${checks} checks)`);
