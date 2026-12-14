// The instrument window (src/ui/instrument-window.ts; DIRECTION.md, the desktop rule: progress screens are pop-up
// windows): making an instrument from a recording, on the real desktop page and the fake host (headless, muted, no app
// window). Its page is a second page on a peer of the main page's fake (one native side behind both), at the dialog's
// 460 x 264.
//   - Sound → Custom → New instrument… asks for the file chooser at once (no Menu); a chosen recording is captured and
//     the main window asks for the instrument window (a dialog, panel-instrument); a recording dropped on the main window
//     does the same.
//   - The window shows the recording's name, the step in words, a travelling lamp and the time; made: the instrument's
//     name, the bar lit, Done (and the instrument is chosen in Sound → Custom); failed: make.rs's sentence and Done.
//   - While it is open the main window says nothing of the capture; closed mid-capture, the main window's voice carries
//     it, then says how it ended. A drop that is no recording opens nothing and is said in the main window.
//   node tests/desktop-ui/instrument-window.mjs [--shots <dir>]     (needs npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const args = process.argv.slice(2), at = args.indexOf('--shots');
const shots = resolve(at >= 0 ? args[at + 1] : resolve(ROOT, 'artifacts/usability/final/instrument-window'));
mkdirSync(shots, {recursive: true});
const ok = t => console.log('ok', t);

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = e => page.eval(e);
  const shoot = async (p, name) => { await sleep(400); const {data} = await p.send('Page.captureScreenshot', {format: 'png'}); writeFileSync(resolve(shots, name + '.png'), Buffer.from(data, 'base64')); };
  /** Every line the main window shows outside a panel now (the scene's and the band's voice, and any toast). */
  const voice = () => read(`[...document.querySelectorAll('#scene-status, .tracks-held, .note-toast')].filter(e => !e.hidden && getComputedStyle(e).visibility !== 'hidden').map(e => e.textContent.trim()).filter(Boolean).join(' | ')`);
  const dialog = async () => (await fake.state()).dialogs.instrument ?? null;
  const open = () => openPanelWindow(launched, 'instrument', {width: 460, height: 264}, {}, `!!document.getElementById('instrument-screen')`);
  await fake.set({make: {chosen: true, name: 'Porch guitar', ms: 1000, hold: 'fitting', fail: null}});
  await read(`__vizi.sidePanel.show('sound'), true`); await sleep(900);

  // ---- New instrument…: the chooser at once, the capture, the window asked for.
  assert.equal(await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-add')?.textContent.trim()`), 'New instrument…');
  await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-add').click(), true`);
  await page.waitFor(`!!window.NoteDesktop.snapshot().instrumentCapture?.working`, {what: 'the capture running'});
  assert.equal(await read(`!!document.querySelector('.kit-pop [role=menu]')`), false, 'no Menu');
  await page.waitFor(`__fakeDesktop.state().dialogs.instrument?.open === true`, {what: 'the instrument window asked for'});
  assert.deepEqual(await dialog(), {width: 460, height: 264, asked: 1, open: true, title: 'New instrument'}, 'a dialog, its fixed size');
  assert.equal(await read(`__vizi.sidePanel.state.docked?.panel`), 'sound', 'the main window keeps what it docked');
  let win = await open();
  await win.waitFor(`document.getElementById('instrument-screen').dataset.step === 'fitting' && /fitting/.test(document.querySelector('#instrument-screen .kit-display')?.dataset.graphic || '')`, {what: 'the window at Building, painted'});
  const running = await win.eval(`(e => ({state: e.dataset.state, hint: e.dataset.hint, graphic: e.querySelector('.kit-display')?.dataset.graphic || '', done: document.getElementById('instrument-done').hidden}))(document.getElementById('instrument-screen'))`);
  assert.equal(running.state, 'running'); assert.equal(running.hint, 'Building the instrument'); assert.equal(running.done, true, 'no Done while it works');
  assert.match(running.graphic, /^instrument running fitting bar 0\/\d+ runner \d+/, 'a travelling lamp on the bar: ' + running.graphic);
  assert.equal(await voice(), '', 'the main window says nothing of it while the window is open');
  await shoot(win, 'running');
  ok('New instrument… opens the chooser at once; the capture runs in its own window (dialog 460 x 264), its step and a travelling lamp; the main window quiet');

  // ---- Made: the instrument's name, Done; chosen in Custom.
  await fake.set({make: {hold: null}});
  await win.waitFor(`document.getElementById('instrument-screen').dataset.state === 'made'`, {what: 'made'});
  assert.equal(await win.eval(`document.getElementById('instrument-done').hidden`), false, 'Done');
  assert.match(await win.eval(`document.getElementById('instrument-screen').dataset.hint`), /^Made Porch guitar/);
  await page.waitFor(`document.querySelector('#instrument-buttons .kit-row.lit button.main')?.getAttribute('aria-label') === 'Porch guitar'`, {what: 'the new instrument chosen in Custom'});
  assert.equal(await voice(), '', 'still nothing said in the main window');
  await shoot(win, 'made');
  await win.eval(`document.getElementById('instrument-done').click(), true`);
  await page.waitFor(`__fakeDesktop.state().dialogs.instrument.open === false`, {what: 'Done closes it'});
  win.close();
  ok('made: the instrument\'s name and Done; it is chosen in Sound → Custom; Done closes the window');

  // ---- A drop that fails: the same window, the sentence, Done.
  await fake.set({make: {fail: 'Porch take is silent.', hold: null}});
  await fake.drop('Porch take');
  await page.waitFor(`__fakeDesktop.state().dialogs.instrument.asked === 2 && __fakeDesktop.state().dialogs.instrument.open`, {what: 'a dropped recording opens the window too'});
  win = await open();
  await win.waitFor(`document.getElementById('instrument-screen').dataset.state === 'failed'`, {what: 'failed'});
  assert.equal(await win.eval(`document.getElementById('instrument-screen').dataset.hint`), 'Porch take is silent.');
  await win.waitFor(`/^instrument failed bar 0\\//.test(document.querySelector('#instrument-screen .kit-display').dataset.graphic || '')`, {what: 'the bar dark (its paint follows a frame later)'});
  await shoot(win, 'failed');
  await win.key('Escape');
  await page.waitFor(`__fakeDesktop.state().dialogs.instrument.open === false`, {what: 'Escape closes it'});
  win.close();
  ok('a dropped recording opens the same window; a failure says make.rs\'s sentence with Done; Escape closes it');

  // ---- Closed mid-capture: the main window's voice carries it, then says how it ended.
  await fake.set({make: {fail: null, hold: 'analysing'}});
  await fake.drop('Attic harp');
  await page.waitFor(`(c => c?.name === 'Attic harp' && c.working && c.window)(window.NoteDesktop.snapshot().instrumentCapture)`, {what: 'the window open again (the main window has seen it)'});
  await fake.panelWindow('instrument', 'closed');
  await page.waitFor(`[...document.querySelectorAll('#scene-status, .tracks-held, .note-toast')].some(e => /Capturing Attic harp/.test(e.textContent))`, {what: 'the voice carries the capture'});
  ok('closed mid-capture: the main window says ' + JSON.stringify(await voice()));
  await fake.set({make: {hold: null}});
  await page.waitFor(`[...document.querySelectorAll('#scene-status, .tracks-held, .note-toast')].some(e => /Captured · Attic harp/.test(e.textContent))`, {what: 'and how it ended'});
  ok('then how it ended: ' + JSON.stringify(await voice()));

  // ---- A file that is no recording: no window; said in the main window.
  const asked = (await dialog()).asked;
  await sleep(3500);
  await fake.drop(null);
  await page.waitFor(`[...document.querySelectorAll('#scene-status, .tracks-held, .note-toast, .note-alert')].some(e => /WAV, AIFF or FLAC/.test(e.textContent)) || (window.__noteAlerts || []).some(a => /WAV, AIFF or FLAC/.test(a.message))`, {what: 'the refusal said'});
  assert.equal((await dialog()).asked, asked, 'no window for it');
  ok('a file that is no recording opens nothing and is said in the main window');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS instrument window: New instrument…, a drop, running, made, failed, closed mid-capture, refusals; pictures in ' + shots);
});
