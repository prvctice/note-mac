// Pictures of the Mixer's racks (src/ui/panels/mixer-rack.ts) from the real page on the fake desktop host: muted headless
// Chrome (a private copy, tests/lib/test-chrome.mjs), no app window, no sound. 1440×868 page (the 1440×900 window), 2x.
//   [SHOT_WINDOW=1728x1117] node scripts/mixer-rack-shots.mjs [out-dir] [only-prefix]      (needs node scripts/build-ts.mjs first)
// The slim rack's pictures need room for its units under the strips: Phased seventies' five fit the 1728×1117 window's
// Mixer; at 1440×900 the Mix page shows the strips only (the rule: never squeezed) and the shots that need it are skipped.
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {mkdirSync, writeFileSync} from 'node:fs';
import {launch, sleep} from '../tests/lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../tests/lib/fake-desktop.mjs';
import {pageOf} from '../tests/lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../', import.meta.url)));
const OUT = resolve(process.argv[2] || (process.env.NOTE_SCRATCH || 'artifacts') + '/mixer-rack-shots');
const ONLY = process.argv[3] || '';
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;
const P = pageOf(process.env.SHOT_WINDOW || '1440x900');
const TAG = process.env.SHOT_WINDOW ? '-' + process.env.SHOT_WINDOW : '';
const DEAL = process.env.SHOT_DEAL || 'sunny';

const notes = (list, base) => list.map(([beat, duration, midi, velocity = .7], i) => ({id: base + i + 1, beat, duration, midi, velocity}));
const SONG = {version: 6, length: 16, tracks: 3, muted: [false, false, false], soloed: [false, false, false], quantize: [0, 0, 0],
  instruments: ['note-electric-piano', 'note-organ', 'note-bells'], names: ['Keys', 'Organ', 'Bells'],
  layers: [
    {track: 0, notes: notes([0, 1, 2, 3, 4, 5, 6, 7].map(i => [i * 2, 1.5, 60 + [0, 4, 7, 12, 7, 4, 2, 5][i], .5 + i * .05]), 0)},
    {track: 1, notes: notes([0, 1, 2, 3].map(i => [i * 4, 3.5, 48 + [0, 5, 7, 3][i]]), 100)},
    {track: 2, notes: notes([0, 1, 2, 3, 4, 5].map(i => [1 + i * 2.5, .5, 76 + [0, 3, 7, 5, 3, 0][i]]), 200)},
  ]};

const launched = await launch({root: ROOT, width: P.width, height: P.height});
const {page, close} = launched;
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
const shot = async (p, name) => {
  if (ONLY && !name.startsWith(ONLY)) return;
  await sleep(400);
  const {data} = await p.send('Page.captureScreenshot', {format: 'png'});
  writeFileSync(resolve(OUT, name + TAG + '.png'), Buffer.from(data, 'base64'));
  console.log('·', resolve(OUT, name + TAG + '.png'));
};
const quiet = async (p = page, w = P.width) => { await p.eval(`document.activeElement?.blur?.(), true`); await p.mouse('mouseMoved', w - 40, 60); await sleep(250); };
const band = async open => { if (await page.eval(`document.body.classList.contains('tracks-open')`) !== open) { await page.clickOn('#tracks-toggle'); await sleep(1100); } };
const rack = (action, p = page) => p.eval(`NoteDesktop.rack(${J(action)})`);
const T0 = {kind: 'track', track: 0};
const toPage = async (id, p = page) => {
  await p.eval(`[...document.querySelectorAll('#side-panel .kit-shell > .head [role=radio]')].forEach(b => b.dataset.shot = b.textContent.trim().toLowerCase()), true`);
  await p.clickOn(`#side-panel .kit-shell > .head [role=radio][data-shot=${id}]`); await sleep(500);
};

try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: P.width, height: P.height, deviceScaleFactor: +(process.env.SHOT_SCALE || 2), mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=' + DEAL, scene: 'constellation', mute: false}); await sleep(900);
  await fake.set({tempo: 92, loop: SONG}); await sleep(500);
  for (const s of [0, 4, 8, 12]) await page.eval(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: ${s === 8 ? 1 : 0}, step: ${s}})`);
  await sleep(400);
  await page.eval(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(900);
  await page.eval(`__vizi.mixer.set('track0', {low: -2, mid: 1.5, high: 2.5, pan: -.2, level: -3}), __vizi.mixer.set('track1', {low: 1, high: -1.5, pan: .3, level: -6}), __vizi.mixer.set('track2', {high: 1, pan: .45, level: -9}), true`);
  await rack({kind: 'load', strip: T0, chain: 'phased-seventies'});
  await rack({kind: 'load', strip: {kind: 'master'}, chain: 'master-tape-glue'});
  await rack({kind: 'add', strip: {kind: 'track', track: 1}, type: 'chorus'});
  await rack({kind: 'add', strip: {kind: 'drums'}, type: 'saturation'});
  await fake.set({signal: {peak: -9, shape: 'low'}}); await sleep(600);
  await toPage('mix');
  await page.clickOn('#mixer-track0-high'); await quiet();

  await shot(page, 'A-mix-slim-rack');
  let slim = await page.eval(`!!document.querySelector('#side-panel .rk-slim:not([hidden])')`);
  console.log('Keys (Phased seventies): slim rack shown:', slim);
  // Where Phased seventies' five do not fit under the strips (1440×900), the slim rack's pictures are Organ's three.
  let ch = 'track0', strip = T0;
  if (!slim) {
    ch = 'track1'; strip = {kind: 'track', track: 1};
    for (const type of ['phaser', 'plate']) await rack({kind: 'add', strip, type});
    await page.clickOn('#mixer-track1-high'); await quiet();
    slim = await page.eval(`!!document.querySelector('#side-panel .rk-slim:not([hidden])')`);
    console.log('Organ (three units): slim rack shown:', slim);
    await shot(page, 'A2-mix-slim-rack-organ');
  }
  if (slim) {
  const ids = await page.eval(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit')].map(u => u.dataset.unit)`);
  // ⋯ on the phaser.
  await page.clickOn('#side-panel .rk-slim .rk-unit[data-unit=phaser] .rk-more'); await sleep(300);
  await page.mouse('mouseMoved', P.width - 40, 60);
  await shot(page, 'F-more-sheet');
  await page.eval(`document.querySelector('.rk-sheet')?.querySelector('[aria-label=Close]')?.click(), true`); await sleep(200);
  // Add menu.
  await page.clickOn('#side-panel .rk-slim .rk-add'); await sleep(300);
  await shot(page, 'E-add-menu');
  await page.key('Escape'); await sleep(200);
  // Mid-drag: the last unit taken up to the top.
  {
    const b = await page.box(`#side-panel .rk-slim .rk-unit:nth-child(${ids.length}) .rk-name`);
    await page.mouse('mouseMoved', b.x, b.y); await page.mouse('mousePressed', b.x, b.y);
    const up = (ids.length - 1) * 45 + 6;
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', b.x + 6, b.y - up * i / 8, {held: true}); await sleep(20); }
    await shot(page, 'G-mid-drag');
    await page.mouse('mouseMoved', b.x, b.y, {held: true}); await page.mouse('mouseReleased', b.x, b.y); await sleep(300);
  }
  // Bypassed: the second unit switched off.
  await rack({kind: 'setOn', strip, unit: ids[1], on: false}); await quiet();
  await shot(page, 'H-bypassed');
  await rack({kind: 'setOn', strip, unit: ids[1], on: true});
  // Empty: Bells' rack.
  await page.clickOn('#mixer-track2-high'); await quiet();
  await shot(page, 'J-empty-rack');
  await page.clickOn('#mixer-track0-high'); await quiet();
  }
  void ch;
  // The Effects page.
  await toPage('effects'); await quiet();
  await shot(page, 'C-effects-tall');
  await page.clickOn('#side-panel .rk-strips .kit-row[data-strip=master] .main'); await quiet();
  await shot(page, 'I-master-tape-glue');
  await page.clickOn('#side-panel .rk-strips .kit-row[data-strip=track0] .main'); await quiet();
  // Short: the Tracks band open.
  await band(true); await quiet();
  await shot(page, 'D-effects-short');
  await toPage('mix'); await quiet();
  await shot(page, 'B-mix-short');
  await band(false);
  // A chain longer than fits: Keys with six units (the slim rack's whole rows and its More tab; the Effects page's list).
  if (!ONLY || 'LM'.includes(ONLY[0])) {
    for (const type of ['tape', 'chorus', 'delay']) await rack({kind: 'add', strip: T0, type});
    await toPage('mix'); await page.clickOn('#mixer-track0-high'); await quiet();
    await shot(page, 'L-mix-long-chain');
    await toPage('effects'); await quiet();
    await shot(page, 'M-effects-long-chain');
    await rack({kind: 'load', strip: T0, chain: 'phased-seventies'});
  }
  // Popped out.
  if (!ONLY || 'K'.startsWith(ONLY[0])) {
    await toPage('effects');
    await page.eval(`__vizi.sidePanel.popOut('mixer'), true`); await sleep(800);
    const win = await openPanelWindow(launched, 'mixer', {width: 720, height: 760}, {query: 'deal=' + DEAL});
    await win.send('Emulation.setDeviceMetricsOverride', {width: 720, height: 760, deviceScaleFactor: 2, mobile: false});
    await sleep(1500); await quiet(win, 720);
    await shot(win, 'K-popped-out');
  }
  if (errors.length) console.log('page errors:', errors);
} finally { await close(); }
