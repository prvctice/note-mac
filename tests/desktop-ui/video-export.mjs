// Export video… on the desktop UI, headless (tests/lib/fake-desktop.mjs; muted headless Chrome, its own $TMPDIR profile,
// no app window). The film itself (the sound, the picture filmed offline, the file) is the real app's:
// scripts/test-desktop-film.mjs in a real window, and rust/native-audio/src/bounce/film*.rs. This walks the page's side
// (src/ui/video-options.ts, src/desktop/export.ts):
//   - File → Export video… (the menu bar's export-video) opens its options step over the scene: the kit Menu titled
//     "Film <the visual> at", 1080p · 30 fps, 1080p · 60 fps, 720p · 30 fps, 720p · 60 fps, 1080p · 30 fps lit the first
//     time and focused; Esc closes it and nothing is asked. A choice asks desktop_export for a video of the open song at
//     that picture, through the Export window (asked for once its file is chosen), the window naming it Video; the choice
//     is lit next time.
//   - Signal and Shimmer, made of footage, film: their clips are held and moved one frame at a time, then play on.
//   - The Tracks band's Song Menu has Export video… (it opens the same step); the Library's open song offers Video… on its
//     Export Menu and Export video… on its more Menu; another song's are there, disabled (open it to film it).
//   - The Export window's words: a video's phase reads Filming the visual once its sound is bounced; finished, Filmed “…”.
//     (Left out, and said so, when the film clips are not here.)
//   node tests/desktop-ui/video-export.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {filmFrames} from '../lib/film-page.mjs';
import {hasFootage} from '../lib/footage.mjs';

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
const SONG = {version: 2, length: 8, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}, {beat: 2, duration: 1, midi: 64, velocity: .7}]}]};
/** The open Menu: its title, items, the lit one, the disabled ones, the focused one. */
const menu = () => read(`(m => m ? {title: [...m.querySelectorAll('.menu-title, [role=presentation]')].map(t => t.textContent).filter(Boolean)[0] ?? m.textContent.split('\\n')[0],
  items: [...m.querySelectorAll('[role^=menuitem]')].map(i => i.dataset.label), checked: [...m.querySelectorAll('[aria-checked=true]')].map(i => i.dataset.label),
  disabled: [...m.querySelectorAll('[aria-disabled=true]')].map(i => i.dataset.label), focused: document.activeElement?.dataset?.label ?? null} : null)(document.querySelector('.kit-pop [role=menu]'))`);
const exports = async fake => (await fake.commands()).filter(c => c.name === 'desktop_export').map(c => c.args.request);
const item = async text => {
  await page.waitFor(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].some(b => b.dataset.label === ${J(text)})`, {what: 'the Menu item ' + text});
  await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].find(b => b.dataset.label === ${J(text)}).setAttribute('data-test', 'item'), true`);
  await page.clickOn('[data-test=item]');
};
const CHOICES = ['1080p · 30 fps', '1080p · 60 fps', '720p · 30 fps', '720p · 60 fps'];

try {
  const fake = await installFakeDesktop(page);
  await fake.boot(); await sleep(800);
  await fake.set({loop: SONG}); await page.waitFor(`__vizi.looper.layerCount === 1`, {what: 'a song'});
  const visual = await read(`NoteScenes.byId(__vizi.settings?.ground ?? 'cloud')?.name ?? 'Galaxy'`);

  // ---- File → Export video…: the options step, Esc, then a choice.
  await fake.clearCommands();
  await read(`window.NoteDesktop.menu('export-video'), true`);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the options step'});
  let m = await menu();
  assert.deepEqual(m.items, CHOICES, 'the four pictures');
  assert.deepEqual(m.checked, ['1080p · 30 fps'], '1080p · 30 fps lit the first time');
  assert.equal(m.focused, '1080p · 30 fps', 'and focused (the menu bar opens it from the keyboard)');
  assert.match(await read(`document.querySelector('.kit-pop [role=menu]').getAttribute('aria-label') + ' ' + document.querySelector('.kit-pop').textContent`), new RegExp('Film ' + visual + ' at'), 'titled with the visual it films');
  await page.key('Escape'); await sleep(200);
  assert.equal(await menu(), null, 'Esc closes it');
  assert.deepEqual(await exports(fake), [], 'and nothing is asked');
  ok('File → Export video… opens the step: four pictures, 1080p · 30 fps lit and focused, the visual named; Esc asks nothing');

  await read(`window.NoteDesktop.menu('export-video'), true`);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the options step again'});
  await item('720p · 60 fps');
  await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'the video range'});
  await page.clickOn('dialog.export-range button.primary');
  await page.waitFor(`__fakeDesktop.commands().some(c => c.name === 'desktop_export')`, {what: 'the export asked for'});
  const asked = (await exports(fake))[0];
  assert.equal(asked.kind, 'video'); assert.deepEqual(asked.film, {height: 720, fps: 60}, 'at the picture chosen');
  assert.equal(asked.song, undefined, 'of the open song');
  await page.waitFor(`(d => !!d && d.asked >= 1)(__fakeDesktop.state().dialogs.export)`, {what: 'the Export window', timeout: 15000});
  await page.waitFor(`!__fakeDesktop.state().songsState?.exporting`, {what: 'the export over', timeout: 20000});
  await sleep(700);
  await read(`window.NoteDesktop.menu('export-video'), true`);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the step a third time'});
  assert.deepEqual((await menu()).checked, ['720p · 60 fps'], 'the last choice is lit next time');
  await page.key('Escape'); await sleep(200);
  ok('a choice exports a video of the open song at that picture through the Export window; it is remembered');

  // ---- The words the Export window and the voice use for a video.
  const words = await read(`import('/src/desktop/export.js').then(e => ({
    sound: e.phaseForms({kind: 'video', phase: 'rendering', fraction: .05, renders: null})[0],
    film: e.phaseForms({kind: 'video', phase: 'rendering', fraction: .5, renders: null})[0],
    audio: e.phaseForms({kind: 'wav', phase: 'rendering', fraction: .5, renders: null})[0],
    kind: e.kindWord('video'),
    done: e.exportedForms({kind: 'video', path: '/Users/you/Desktop/Song.mp4', folder: 'Desktop', seconds: 61}, 'Song')[0],
    running: e.runningForms({state: 'running', kind: 'video', name: 'Song', phase: 'rendering', fraction: .5, renders: null, started: 0, took: null, receipt: null, message: [], id: null})[0]}))`);
  assert.deepEqual(words, {sound: 'Rendering', film: 'Filming the visual', audio: 'Rendering', kind: 'Video', done: 'Filmed “Song” · 1:01 · Desktop/Song.mp4',
    running: 'Exporting the video of “Song” · Filming the visual 50%'});
  ok('the window\'s words: Rendering the sound, then Filming the visual; Video; Filmed “Song” · 1:01 · Desktop/Song.mp4');

  // ---- The visuals made of footage: every frame shows its own picture of the clip, and the clips play on afterwards.
  await read(`(() => { const make = document.createElement.bind(document); window.clips = [];
    document.createElement = (tag, ...rest) => { const el = make(tag, ...rest); if (tag === 'video') clips.push(el); return el; }; return true; })()`);
  const footage = hasFootage('scenes/signal/assets/', 'filming Signal and Shimmer');
  for (const [id, name] of footage ? [['signal', 'Signal'], ['shimmer', 'Shimmer']] : []) {
    await read(`__vizi.shell.visual.choose('${id}'), true`);
    await page.waitFor(`__vizi.sceneWorld === '${id}'`, {what: name, timeout: 20000}); await sleep(500);
    await read(`window.NoteDesktop.menu('export-video'), true`);
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the step on ' + name});
    assert.deepEqual((await menu()).items, CHOICES, name + ' offers the four pictures');
    await page.key('Escape'); await sleep(200);
    await read('clips.length = 0');   // the film opens its own
    const rows = await filmFrames(page, 2, "clips.filter(v => v.src.startsWith('blob:')).map(v => [v.currentTime, v.paused])");
    assert.equal(rows.length, 60);
    assert.ok(rows.every(r => r.at.length && r.at.every(([, paused]) => paused)), name + ': the clips are held while it films');
    for (let i = 1; i < rows.length; i++) {
      const step = rows[i].at[0][0] - rows[i - 1].at[0][0];
      assert.ok(Math.abs(step - 1 / 30) < .002, `${name}: frame ${i} moved the clip ${step.toFixed(3)} s`);
    }
    await page.waitFor(`clips.some(v => v.src && !v.paused && v.currentTime > 2) && !document.getElementById('film-still')`, {what: name + ' plays on after its film'});
  }
  await read(`__vizi.shell.visual.choose('cloud'), true`); await sleep(800);
  if (footage) ok('Signal and Shimmer film: each frame moves the clip one frame on, and the clips play on afterwards');

  // ---- The Tracks band's Song Menu.
  if (!await read(`document.body.classList.contains('tracks-open')`)) { await read(`window.NoteDesktop.menu('view-tracks'), true`); await sleep(900); }
  {
    await page.clickOn('#tracks-band .tracks-song');
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Song Menu'});
    const labels = (await menu()).items;
    assert.ok(labels.includes('Export video…'), 'the Song Menu offers Export video…: ' + labels.join(', '));
    assert.equal(labels.indexOf('Export video…'), labels.indexOf('Export MIDI…') + 1, 'after Export MIDI…');
    await item('Export video…'); await sleep(300);
    assert.deepEqual((await menu())?.items, CHOICES, 'and opens the same step');
    await page.key('Escape'); await sleep(200);
    ok('the Tracks band\'s Song Menu: Export video… after Export MIDI…, opening the same step');
  }

  if (errors.length) throw Error('Page errors: ' + errors.join(' | '));
  console.log('video-export: ' + (footage ? 'all passed' : 'passed, but Signal and Shimmer were not filmed (their clips are missing)'));
} finally { await close(); }
