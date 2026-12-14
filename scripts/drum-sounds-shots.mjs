#!/usr/bin/env node
// Pictures of your own drum sounds as built (src/ui/drum-machine.ts), for comparison with the approved stills
// (docs/ui-pass/drum-sampler-mock/README.md; artifacts/drum-sampler/ on the mock's branch). The real desktop page on the
// fake host in muted headless Chrome (its own profile, removed after), reached through the panel's own controls and the
// page's drag entry point. Device scale 2.
//   node scripts/drum-sounds-shots.mjs [out-dir]      (default artifacts/drum-sampler/build; needs npm run build:ts)
import {execFileSync} from 'node:child_process';
import {mkdirSync, rmSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../tests/lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../tests/lib/fake-desktop.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/\/$/, '');
const OUT = resolve(process.argv[2] || resolve(ROOT, 'artifacts/drum-sampler/build'));
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;
const BEAT = [[0, [0, 6, 8]], [2, [4, 12]], [3, [12]], [4, [0, 2, 4, 6, 8, 10, 12, 14]], [5, [14]], [10, [0, 8]], [11, [3, 7, 11, 15]]];

async function shot(p, file) {
  await sleep(700);
  const {data} = await p.send('Page.captureScreenshot', {format: 'jpeg', quality: 95});
  const jpg = resolve(process.env.TMPDIR || '/tmp', `dss-${process.pid}.jpg`); writeFileSync(jpg, Buffer.from(data, 'base64'));
  execFileSync('sips', ['-s', 'format', 'png', jpg, '--out', resolve(OUT, file + '.png')], {stdio: 'ignore'}); rmSync(jpg, {force: true});
  console.log('·', resolve(OUT, file + '.png'));
}
const rest = async p => { await p.mouse('mouseMoved', 5, 5); await p.eval(`document.activeElement?.blur?.(), true`); await sleep(200); };
const scroll = (p, to) => p.eval(`(s => { if (s) s.scrollTop = ${to === 'end' ? 's.scrollHeight' : 0}; return true; })(document.querySelector('#side-panel .kit-scroller > .scroll'))`);
const select = (p, v) => p.eval(`document.querySelectorAll('#side-panel .dm-vname')[${v}].click(), true`);
const rowTop = (p, v) => p.eval(`(s => { const n = document.querySelectorAll('#side-panel .dm-vname')[${v}]; s.scrollTop += n.getBoundingClientRect().top - s.getBoundingClientRect().top - 4; return true; })(document.querySelector('#side-panel .kit-scroller > .scroll'))`);

for (const [width, height, tag] of [[1440, 868, '1440x900'], [960, 648, '960x680']]) {
  const launched = await launch({root: ROOT, width, height}), {page} = launched;
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 2, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud', mute: false}); await sleep(1200);
    for (const k of ['a', 'd', 'g']) await page.key(k, 0, 140);
    await page.clickOn('#drums-toggle'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'docked'`); await sleep(900);
    for (const [v, steps] of BEAT) await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: v, steps, on: true}, gesture: null});
    // Your sounds on Ride and Perc; a kit of yours saved before, and this one saved as "Garage tape" (in the panel).
    await fake.send({type: 'drumSample', action: {kind: 'setPadSample', voice: 10, path: '/Users/me/Sounds/ride-tape-loop.wav'}});
    await fake.send({type: 'drumSample', action: {kind: 'saveKit', name: 'Basement with claps'}});
    await fake.send({type: 'drumSample', action: {kind: 'setPadSample', voice: 11, path: '/Users/me/Sounds/shaker-room-long-tail.wav'}});
    await sleep(900);
    await page.clickOn('#side-panel .kit-picker'); await page.waitFor(`[...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].some(r => r.dataset.label === 'Save kit as…')`, {what: 'the kit Menu'});
    await page.eval(`[...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].find(r => r.dataset.label === 'Save kit as…').click(), true`); await sleep(300);
    await page.eval(`(i => { i.value = 'Garage tape'; return true; })(document.querySelector('#side-panel .dm-kit-name input'))`);
    await page.key('Enter'); await sleep(900);
    // A change since it was saved: the lamp.
    await fake.send({type: 'drum', edit: {kind: 'setVoice', voice: 4, change: {level: .6}}, gesture: null});
    // The saved line has its say (6 s), then the display reads the panel again.
    await sleep(6600);

    // 1. Perc chosen, the inspector in view.
    await select(page, 11); await sleep(500);
    if (width >= 1280) await scroll(page, 'end'); else await rowTop(page, 10);
    await rest(page); await shot(page, `${tag}-1-own-sounds`);
    // 2. A file held over Kick.
    await scroll(page, 0); await sleep(300); await rest(page);
    const k = await page.eval(`(n => { const r = n.getBoundingClientRect(), c = document.getElementById('dm-cell-0-9').getBoundingClientRect(); return {x: c.left + 4, y: r.top + r.height / 2}; })(document.querySelectorAll('#side-panel .dm-vname')[0])`);
    await fake.nativeDrag('enter', k.x, k.y, ['/Users/me/Sounds/clap-07.wav']); await sleep(300);
    await shot(page, `${tag}-2-drag`);
    await fake.nativeDrag('leave'); await sleep(300);
    if (width < 1280) continue;
    // 3. The kit Menu; 3b. your kit's own Menu.
    await page.clickOn('#side-panel .kit-picker'); await sleep(500);
    await shot(page, `${tag}-3-kit-menu`);
    const at = await page.eval(`(r => { const b = r.getBoundingClientRect(); return {x: b.left + b.width * .6, y: b.top + b.height / 2}; })([...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].find(r => r.dataset.label === 'Garage tape'))`);
    await page.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: at.x, y: at.y});
    await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: at.x, y: at.y, button: 'right', clickCount: 1});
    await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: at.x, y: at.y, button: 'right', clickCount: 1}); await sleep(400);
    await shot(page, `${tag}-3b-your-kit-menu`);
    await page.key('Escape'); await sleep(300);
    // 4. Perc's sound missing.
    await fake.samples({missing: ['shaker-room-long-tail.wav']});
    await page.eval(`__fakeDesktop.set({drumNotice: 'shaker-room-long-tail.wav can\\u2019t be found, so its pad plays the kit\\u2019s sound.'})`);
    await sleep(900); await select(page, 11); await sleep(400); await scroll(page, 'end'); await rest(page);
    await shot(page, `${tag}-4-missing`);
    await fake.samples({missing: []}); await page.eval(`__fakeDesktop.set({drumNotice: null})`); await sleep(600);
    // 5. Popped out, showing 1.
    await scroll(page, 0); await sleep(200);
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'floating'`);
    const w = await openPanelWindow(launched, 'drums', {width: 1100, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .dm-grid')`);
    await w.send('Emulation.setDeviceMetricsOverride', {width: 1100, height: 760, deviceScaleFactor: 2, mobile: false}); await sleep(1400);
    await select(w, 11); await sleep(500); await rest(w);
    await shot(w, `${tag}-5-popped-out`);
    w.close();
  } finally { launched.close(); }
}
