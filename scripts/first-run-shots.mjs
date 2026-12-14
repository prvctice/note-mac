#!/usr/bin/env node
// Pictures of the first-run guide as built (src/ui/first-run-guide.ts), for comparison with the approved mock stills
// (artifacts/first-run/*.png, docs/ui-pass/first-run-mock/). The real desktop page on the fake host in muted headless
// Chrome (its own profile, removed after), reached by the real actions a first-time user takes. Device scale 2.
//   node scripts/first-run-shots.mjs [out-dir]      (default artifacts/first-run/build; needs npm run build:ts)
// Also the website's page (no fake host): what its guide shows (web-*.png).
import {execFileSync} from 'node:child_process';
import {mkdirSync, rmSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../tests/lib/browser.mjs';
import {installFakeDesktop} from '../tests/lib/fake-desktop.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/\/$/, '');
const OUT = resolve(process.argv[2] || resolve(ROOT, 'artifacts/first-run/build'));
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;

async function session({width, height, web = false}, fn) {
  const {page, close} = await launch({root: ROOT, width, height});
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 2, mobile: false});
    if (web) { await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0&guide=1')); await page.waitFor(`!!window.__vizi?.sidePanel`, {timeout: 30000}); await sleep(1500); }
    else { const fake = await installFakeDesktop(page); await fake.boot({scene: 'cloud', mute: false, query: 'guide=1'}); await sleep(1500); }
    const shoot = async name => {
      await sleep(700);
      const {data} = await page.send('Page.captureScreenshot', {format: 'jpeg', quality: 95});
      const jpg = resolve(process.env.TMPDIR || '/tmp', `first-run-shot-${process.pid}.jpg`);
      writeFileSync(jpg, Buffer.from(data, 'base64'));
      const file = resolve(OUT, `${web ? 'web' : width + 'x' + (height + 32)}-${name}.png`);
      execFileSync('sips', ['-s', 'format', 'png', jpg, '--out', file], {stdio: 'ignore'}); rmSync(jpg, {force: true});
      console.log('·', file);
    };
    const waitStep = (s, stage) => page.waitFor(`(g => g && g.dataset.step === ${J(s)}${stage != null ? ` && g.dataset.stage === ${J(stage)}` : ''})(document.getElementById('guide'))`, {timeout: 15000, what: s + ' ' + (stage ?? '')});
    await fn({page, shoot, waitStep, read: e => page.eval(e)});
  } finally { close(); }
}

// The 1440 × 900 window: the whole guide by its real actions.
await session({width: 1440, height: 900}, async ({page, shoot, waitStep, read}) => {
  await shoot('1-play');
  for (const k of ['a', 'd', 'g', 'k', 'g', 'd']) await page.key(k, 0, 140);
  await waitStep('sound'); await sleep(800); await shoot('2-sound');
  await page.clickOn('#audio-toggle'); await waitStep('sound', 'open'); await shoot('2-sound-open');
  const row = await read(`(r => ({x: r.left + 24, y: r.top + r.height / 2}))([...document.querySelectorAll('#side-panel .kit-row')].find(e => e.textContent.trim() === 'Piano').getBoundingClientRect())`);
  await page.click(row.x, row.y); await waitStep('record');
  await page.clickOn('#side-panel-close'); await sleep(800); await shoot('3-record');
  await page.clickOn('#display-record');
  await page.waitFor(`(p => p && p.state === 'recording' && !p.countIn)(__fakeDesktop.state().publication)`, {timeout: 15000, what: 'recording'});
  for (const k of ['a', 'd', 'g', 'h', 'g', 'd']) await page.key(k, 0, 220);
  await page.keyDown('k'); await shoot('3-recording'); await page.keyUp('k');
  await page.clickOn('#display-record'); await waitStep('record', 'kept'); await shoot('3-kept');
  await page.clickOn('#display-play'); await waitStep('drums'); await sleep(4500); await shoot('4-drums');
  await page.clickOn('#drums-toggle'); await waitStep('drums', 'open'); await shoot('4-drums-open');
  for (const c of [0, 4, 8, 12]) { const b = await page.box(`#dm-cell-0-${c}`); await page.click(b.x, b.y); await sleep(200); }
  await waitStep('done');
  await page.clickOn('#side-panel-close'); await sleep(800); await shoot('5-done');
  await page.clickOn('#guide button'); await sleep(400);
  await read(`window.NoteDesktop.menu('help'), true`); await page.waitFor(`__vizi.sidePanel.shows('help') === 'docked'`); await shoot('6-help');
});
// The 960 × 680 window, the smallest: steps 1 and 3; and step 1 with the Tracks band open.
await session({width: 960, height: 680}, async ({page, shoot, waitStep, read}) => {
  await shoot('1-play');
  for (const k of ['a', 'd', 'g']) await page.key(k, 0, 140);
  await waitStep('sound'); await read(`__noteGuide.goTo('record'), true`); await waitStep('record'); await shoot('3-record');
  await page.clickOn('#tracks-toggle'); await sleep(1200); await shoot('3-record-band');
});
// The website: no drums, no Help.
await session({width: 1440, height: 900, web: true}, async ({page, shoot, waitStep, read}) => {
  await shoot('1-play');
  await read(`__noteGuide.goTo('done'), true`); await waitStep('done'); await shoot('5-done');
  console.log('web steps:', await read(`[...document.querySelectorAll('#guide .guide-lamps .lamp')].filter(l => !l.hidden).length`), await read(`document.querySelector('#guide [role=status]').textContent`));
});
