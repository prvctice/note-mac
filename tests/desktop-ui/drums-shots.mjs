// Stills of the drum machine panel for comparison with the approved pictures (docs/drums/mock/drums-*.png): the real
// desktop page on the fake desktop host (Night Passage, the night deal, the two-track song the mock rendered over, the
// mock's drum machine through the protocol), muted headless Chrome, no app window, no sound, no mic.
//   node tests/desktop-ui/drums-shots.mjs <out-dir> [pattern,song,hover,float]      (needs a build: npm run build)
// Writes drums-pattern.png, drums-song.png, drums-hover.png, drums-opening.png (early in the split opening; 1440 × 900)
// and drums-float.png (940 × 650), each at 1x. `keys` (not in the default set) writes keys-drums.png and
// keys-instrument.png: the docked panel with the "Keys play" switch on Drums, then on the instrument. Also not in the
// default set: `narrow` (drums-narrow.png, the docked panel 400 px wide), `menu` (drums-menu.png, the Kit picker's
// Menu open), `tracks` (drums-tracks.png, the Tracks band open) and `touch` (drums-touch.png, the pointer on a knob). DEAL=<id> pins the deal (night by default), e.g. DEAL=pink.
import {writeFileSync, mkdirSync} from 'node:fs';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {mockEdits} from '../fixtures/drums-mock-machine.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const OUT = resolve(process.argv[2] || '.');
const only = process.argv[3] ? process.argv[3].split(',') : ['pattern', 'song', 'hover', 'inspector', 'float', 'opening'];
const DEAL = process.env.DEAL || 'night';
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;
const notes = (list, at = 0) => list.map(([beat, duration, midi, velocity = .7]) => ({beat: beat + at, duration, midi, velocity}));
const SONG = {version: 2, length: 32, muted: [false, false], soloed: [false, false], quantize: [0, .25], instruments: ['note-electric-piano', 'note-bells'],
  layers: [
    {track: 0, notes: notes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15].map(i => [i * 2, 1.5, 60 + [0, 4, 7, 12, 7, 4, 2, 5][i % 8], .5 + (i % 8) * .05]))},
    {track: 1, notes: notes([0, 1, 2, 3, 4, 5, 6, 7].map(i => [i * 4, 3, 48 + [0, 5, 7, 3][i % 4]]))},
  ]};

async function loadDrums(page) {
  await page.eval(`(async () => { for (const e of ${J(mockEdits())}) await NoteDesktop.drum(e, 1); return true; })()`);
  await page.waitFor(`NoteDesktop.snapshot().drums?.machine?.patterns?.length === 4`, {what: 'the mock machine loaded'});
}
const capture = async (page, name) => {
  const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
  const file = resolve(OUT, name); writeFileSync(file, Buffer.from(data, 'base64')); console.log(file); return file;
};
// The picture's moment: Snare chosen, its step 15 selected.
async function chooseSnareStep(page) {
  await page.clickOn('#dm-cell-2-14'); await sleep(400);
}
/** Wait (in the page) for the playhead to reach a step, then shoot; again on a later pass if it moved meanwhile. */
async function shootAt(page, name, test) {
  // The moment the playhead arrives there (not already there), so the capture lands inside the step.
  const ok = await page.eval(`new Promise(ok => { const t0 = performance.now(); let was = true; const poll = () => {
    const loop = NoteDesktop.snapshot().audio?.loop, now = (${test})(loop?.state?.drums, loop);
    if (now && !was) { requestAnimationFrame(() => ok(true)); return; }
    was = now; if (performance.now() - t0 > 30000) ok(false); else setTimeout(poll, 1); }; poll(); })`);
  if (!ok) throw Error('the playhead never reached its moment for ' + name);
  return capture(page, name);
}

async function mainWindow(view) {
  const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
  try {
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'passage', mute: false, query: 'deal=' + DEAL});
    await sleep(1500);
    await page.clickOn('#kb-collapse'); await sleep(700);
    await fake.set({tempo: 92, loop: SONG});
    await page.waitFor(`window.__fakeDesktop.state().publication?.layers === 2`, {what: 'the song loaded'});
    await loadDrums(page);
    if (view === 'opening') {
      // The split opening, early in its travel (MOTION.md: the opening and the casing travel over 400 ms; the contents rise from 160 ms).
      await page.eval(`document.fonts.ready`); await sleep(300);
      await page.eval(`new Promise(ok => { document.getElementById('drums-toggle').click(); const t0 = performance.now(); const f = () => performance.now() - t0 >= 60 ? ok(true) : requestAnimationFrame(f); requestAnimationFrame(f); })`);
      return await capture(page, 'drums-opening.png');
    }
    await page.clickOn('#drums-toggle'); await sleep(900);
    await page.eval(`document.fonts.ready`);
    if (view === 'song') {
      await page.clickOn('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(2)'); await sleep(700);
      await page.eval(`(() => { const chips = [...document.querySelectorAll('.dm-chips .dm-block')]; chips.find(c => c.dataset.slot === '2')?.click(); return true; })()`);
      await sleep(300);
      const bar = await page.box('[data-bar="7"]');
      await page.mouse('mouseMoved', bar.x, bar.y);
      await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: bar.x, y: bar.y, button: 'right', buttons: 2, clickCount: 1});
      await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: bar.x, y: bar.y, button: 'right', buttons: 0, clickCount: 1});
      await page.mouse('mouseMoved', 1300, 300);
      await sleep(400);
      await page.clickOn('#display-play');
      return await shootAt(page, 'drums-song.png', `(v, loop) => !!loop && Math.floor(loop.position / 4) === 5 && v?.steps?.[0] % 16 === 7`);
    }
    await chooseSnareStep(page);
    if (view === 'keys') {
      // The "Keys play" switch: on Drums as the panel opened (its pattern's ink, the rows' keys), then on the instrument.
      await page.mouse('mouseMoved', 1300, 300); await sleep(500);
      await capture(page, 'keys-drums.png');
      await page.clickOn('#side-panel .keys-play-word[data-target=instrument]');   // the panel's switch: the rail has none
      await page.mouse('mouseMoved', 1300, 300); await sleep(700);
      return await capture(page, 'keys-instrument.png');
    }
    if (view === 'tracks') {
      // The Tracks band open: the panel is short; its body scrolls and ends on a whole row.
      await page.clickOn('#tracks-toggle'); await sleep(1200);
      await page.mouse('mouseMoved', 1300, 300); await sleep(300);
      return await capture(page, 'drums-tracks.png');
    }
    if (view === 'touch') {
      // The pointer on a knob: the display names it and reads its value large.
      const k = await page.box('.dm-voice [role=slider][aria-label="Decay"]');
      await page.mouse('mouseMoved', k.x, k.y); await sleep(400);
      return await capture(page, 'drums-touch.png');
    }
    if (view === 'narrow') {
      await page.eval(`__vizi.sidePanel.setWidth(400), true`); await sleep(900);
      await page.mouse('mouseMoved', 1300, 300); await sleep(300);
      return await capture(page, 'drums-narrow.png');
    }
    if (view === 'menu') {
      await page.mouse('mouseMoved', 1300, 300);
      await page.eval(`document.querySelector('.dm [data-kit=picker][aria-label^="Kit"]').click(), true`); await sleep(300);
      await page.eval(`(r => r && r.focus())([...document.querySelectorAll('[role=menu][aria-label="Kit"] [role=menuitemradio]')][1]), true`); await sleep(200);
      return await capture(page, 'drums-menu.png');
    }
    if (view === 'inspector') {
      await page.eval(`document.querySelector('.dm-step-parts [data-kit=picker][aria-label^="Ratchet"]').scrollIntoView({block: 'nearest'}), true`); await sleep(200);
      await page.clickOn('.dm-step-parts [data-kit=picker][aria-label^="Ratchet"]'); await sleep(500);
      return await capture(page, 'drums-inspector.png');
    }
    if (view === 'hover') {
      const kick = await page.box('#dm-cell-0-10');
      await page.mouse('mouseMoved', kick.x, kick.y); await sleep(400);
      return await capture(page, 'drums-hover.png');
    }
    await page.mouse('mouseMoved', 1300, 300);
    await page.clickOn('#display-play');
    return await shootAt(page, 'drums-pattern.png', `v => v?.steps?.[0] === 6`);
  } finally { close(); }
}

async function floating() {
  const {page, close} = await launch({root: ROOT, width: 940, height: 650});
  try {
    const fake = await installFakeDesktop(page);
    await page.goto(page.url('panel.html?desktop=1&panel=drums&test&deal=' + DEAL));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm')`, {what: 'the floating panel'});
    // The main window's Night Passage accent, as scene-shell.ts shares it (note.scene-accent.v1).
    await page.eval(`localStorage.setItem('note.scene-accent.v1', '#ffb347'); window.dispatchEvent(new StorageEvent('storage', {key: 'note.scene-accent.v1', newValue: '#ffb347'})); true`);
    await sleep(800);
    await loadDrums(page);
    await page.eval(`document.fonts.ready`); await sleep(500);
    await chooseSnareStep(page);
    await page.mouse('mouseMoved', 900, 620);
    await fake.send({type: 'tempo', bpm: 92});
    await fake.send({type: 'loop', action: 'play'});
    return await shootAt(page, 'drums-float.png', `v => v?.steps?.[0] === 6`);
  } finally { close(); }
}

for (const view of only) await (view === 'float' ? floating() : mainWindow(view));
