// The Mixer's live levels (the owner, 2026-11-14: "Right now you can see where the EQ is, but you can't see what's
// playing"; DIRECTION.md, The Mixer's live levels), headless on the real desktop page and the fake desktop host (its
// synthetic signal: tests/lib/fake-desktop.mjs `signal`), muted, no app window:
//   1. Silent: the display is as it was (the curve, the readout without a level), and the engine is asked for the
//      shown strip's spectrum (Master at rest) only while the Mixer shows.
//   2. A bass-heavy signal on Track 1 (chosen by a press on its knob): lamps stand in the low bands' columns, not the
//      high; a bright one: the other way round. The lamps are the strip's ink a step dimmer than the curve (pixels).
//   3. The readout names the level (the peak) and holds it 1.5 s after the signal stops; then the display is exactly as
//      it was before any signal.
//   4. Another strip chosen (Track 2, Master): the engine is asked for that one and the display draws it.
//   5. The panel closed: nothing asked, nothing drawn. Popped out: the window asks and draws the same.
//   node tests/desktop-ui/mixer-live.mjs   (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';
import {pageOf} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ok = t => console.log('ok', t);
const P = pageOf('1440x900');
const SONG = {version: 6, length: 32, tracks: 2, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'],
  layers: [0, 1].map(t => ({track: t, notes: Array.from({length: 8}, (_, i) => ({id: t * 100 + i + 1, beat: i * 4, duration: 3, midi: 60 + i % 7 - t * 5, velocity: .7}))}))};
const launched = await launch({root: ROOT, width: P.width, height: P.height}), {page, close} = launched;
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: P.width, height: P.height, deviceScaleFactor: 2, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny'}); await sleep(900);
  await fake.set({tempo: 100, loop: SONG}); await sleep(400);
  if (await page.eval(`document.body.classList.contains('tracks-open')`)) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  const D = '#side-panel .kit-display';
  const display = (p = page) => p.eval(`(e => ({g: e.dataset.graphic || '', t: e.getAttribute('aria-label') || e.textContent || ''}))(document.querySelector(${J(D)}))`);
  const asked = async () => (await fake.state()).spectrumStrip;
  const heights = g => { const m = / live ([\d,]+)/.exec(g); return m ? m[1].split(',').map(Number) : null; };
  const sum = (h, a, b) => h.slice(a, b).reduce((x, y) => x + y, 0);
  const quiet = async p => { await p.eval(`document.activeElement?.blur?.(), true`); await p.mouse('mouseMoved', 2, 2); await sleep(250); };

  // 1. Silent.
  assert.equal(await asked(), null, 'nothing asked before the Mixer shows');
  await page.eval(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(1200);
  await page.clickOn('#side-panel [data-channel=master] .mx-title');
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === 6`, {what: 'Master spectrum after selecting the channel header'});
  await quiet(page);
  const silent = await display();
  assert.ok(/^strip Master /.test(silent.g) && !/ live /.test(silent.g), 'the curve alone: ' + J(silent));
  assert.ok(!/level/.test(silent.t), 'no level: ' + J(silent));
  ok('1. silent: the curve alone, no level; Master asked for while the Mixer shows');

  // 2. Track 1 chosen; a bass-heavy, then a bright signal.
  await page.eval(`__vizi.mixer.set('track0', {low: -4.5, mid: 2, high: 3}), true`);
  await page.clickOn('#mixer-track0-high'); await quiet(page);
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === 0`, {what: 'Track 1\'s spectrum asked for'});
  const silentTrack = await display();
  await fake.set({signal: {peak: -8, shape: 'low', reduction: 1.4}});
  const masterNumbers = `[...document.querySelectorAll('#side-panel .mx-reading strong')].map(e => e.textContent).join(',')`;
  await page.waitFor(masterNumbers + ' === "−8.0,−1.4"', {what: 'the Master peak and actual final limiter reduction while another track is selected'});
  await fake.set({signal: {peak: -8, shape: 'low', reduction: 0}});
  await page.waitFor(masterNumbers + ' === "−8.0,0.0"', {what: 'limiter recovers independently of the input peak'});
  await page.waitFor(`/ live /.test(document.querySelector(${J(D)}).dataset.graphic || '')`, {what: 'the live lamps'}); await sleep(400);
  const low = await display(), hl = heights(low.g);
  assert.ok(/^strip Track 1 /.test(low.g), J(low));
  assert.ok(sum(hl, 0, 9) > 100 && sum(hl, 22, 29) === 0, 'bass-heavy: the low bands lit, the high dark: ' + J(hl));
  // The lamps: the strip's ink a step dimmer than the curve, in pixels (the display's canvas is clear under its dots: a
  // dot's alpha is its strength; the curve's at full, the lamps' about a third).
  const ink = await page.eval(`getComputedStyle(document.querySelector('[data-channel=track0]')).getPropertyValue('--mx-ink').trim()`);
  const px = await page.eval(`(() => { const c = document.querySelector(${J(D)} + ' canvas'), x = c.getContext('2d'), d = x.getImageData(0, 0, c.width, c.height).data;
    const h = ${J(ink)}.replace('#', ''), ink = [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16)); let full = 0, dim = 0;
    for (let i = 0; i < d.length; i += 4) { const p = [d[i], d[i + 1], d[i + 2]]; const near = (q, t) => q.every((v, k) => Math.abs(v - t[k]) <= t[k] * .12 + 10);
      if (!near(p, ink)) continue; const a = d[i + 3]; if (a > 235) full++; else if (a > 60 && a < 120) dim++; } return {full, dim}; })()`);
  assert.ok(px.full > 50 && px.dim > 4 * px.full, 'the curve at full ink over many dimmer lamps: ' + J({ink, ...px}));
  await fake.set({signal: {peak: -8, shape: 'high'}}); await sleep(2200);
  const hh = heights((await display()).g);
  assert.ok(sum(hh, 20, 29) > 100 && sum(hh, 0, 9) === 0, 'bright: the high bands lit, the low dark (the low fallen away): ' + J(hh));
  ok('2. bass-heavy and bright land in their columns; the lamps a step dimmer than the curve ' + J(px));

  // 2b. Motion, frame by frame (the display's own record each animation frame): bass to bright, the high bands rise
  // within a meter's beat and the low ones fall back a little each frame, never jumping up, never a blank frame.
  await fake.set({signal: {peak: -8, shape: 'low'}}); await sleep(1200);
  await page.eval(`(() => { window.__liveFrames = []; const e = document.querySelector(${J(D)}); const t0 = performance.now();
    const tick = () => { __liveFrames.push([performance.now() - t0, e.dataset.graphic || '']); if (performance.now() - t0 < 2200) requestAnimationFrame(tick); }; requestAnimationFrame(tick); return true; })()`);
  await fake.set({signal: {peak: -8, shape: 'high'}}); await sleep(2400);
  const frames = (await page.eval(`__liveFrames`)).map(([t, g]) => ({t, h: heights(g), g}));
  assert.ok(frames.length > 60, 'frames recorded: ' + frames.length);
  assert.ok(frames.every(f => /^strip Track 1 /.test(f.g)), 'the curve in every frame');
  const lit = frames.filter(f => f.h);
  assert.ok(lit.length === frames.length, 'lamps in every frame (no blank frame) while the sound changes: ' + (frames.length - lit.length) + ' blank');
  let steps = 0;
  for (let i = 1; i < lit.length; i++) for (let b = 0; b < 9; b++) {
    const d = lit[i].h[b] - lit[i - 1].h[b];
    assert.ok(d <= 0, `band ${b} rose while it fell (frame ${i}): ${J([lit[i - 1].h, lit[i].h])}`);
    assert.ok(d >= -2, `band ${b} fell ${-d} rows in one frame (frame ${i})`);
    if (d < 0) steps++;
  }
  const risen = lit.find(f => sum(f.h, 22, 29) > 100);
  assert.ok(risen && risen.t < 400, 'the high bands up within 400 ms: ' + (risen?.t | 0));
  const gone = lit.find(f => sum(f.h, 0, 9) === 0);
  assert.ok(gone && gone.t > 900 && gone.t < 2200, 'the low bands fall away over about a second and a half (30 dB/s): ' + (gone?.t | 0));
  ok(`2b. motion: the bright bands up in ${risen.t | 0} ms, the bass falling in ${steps} row steps over ${gone.t | 0} ms, no blank frame (${frames.length} frames)`);

  // 3. The level, held after the signal stops; then exactly as before.
  assert.ok(/peak −8\.0/.test((await display()).t), J(await display()));
  await fake.set({signal: null}); await sleep(700);
  assert.ok(/peak −8\.0/.test((await display()).t), 'the level held: ' + J(await display()));
  await sleep(2600);
  assert.deepEqual(await display(), silentTrack, 'silent again: the display exactly as it was');
  ok('3. the level reads the peak, holds 1.5 s, and the display is as it was once silent');

  // 4. Another strip chosen: Track 2, then Master.
  await fake.set({signal: {peak: -10, shape: 'low'}});
  await page.clickOn('#mixer-track1-high'); await quiet(page);
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === 1`, {what: 'Track 2 asked for'});
  await page.waitFor(`/^strip Track 2 .* live /.test(document.querySelector(${J(D)}).dataset.graphic || '')`, {what: 'Track 2 drawn live'});
  await page.clickOn('#mixer-master-high'); await quiet(page);
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === 6`, {what: 'Master asked for'});
  await page.waitFor(`/^strip Master .* live /.test(document.querySelector(${J(D)}).dataset.graphic || '')`, {what: 'Master drawn live'});
  ok('4. the strip chosen is the one asked for and drawn (Track 2, Master)');

  // 5. Closed: nothing asked. Popped out: the window asks and draws.
  await page.eval(`__vizi.sidePanel.close('mixer'), true`); await sleep(400);
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === null`, {what: 'nothing asked once closed'});
  await page.eval(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`); await sleep(600);
  await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'popped out'});
  const w = await openPanelWindow(launched, 'mixer', {query: 'deal=sunny'}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-display')`);
  try {
    await w.clickOn('#side-panel [data-channel=master] .mx-title'); await quiet(w);
    await w.waitFor(`/^strip Master .* live /.test(document.querySelector(${J(D)}).dataset.graphic || '')`, {what: 'the window draws Master live'});
    await w.clickOn('#mixer-track0-high'); await quiet(w);
    await page.waitFor(`__fakeDesktop.state().spectrumStrip === 0`, {what: 'the window asks for Track 1'});
    await w.waitFor(`/^strip Track 1 .* live /.test(document.querySelector(${J(D)}).dataset.graphic || '')`, {what: 'the window draws Track 1 live'});
    assert.ok(/peak −10\.0/.test((await display(w)).t), J(await display(w)));
    ok('5. closed: nothing asked; popped out: the window asks for its strip and draws it, with its level');
    await w.clickOn('#side-panel-put-back');
    await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'put back'});
  } finally { w.close(); }
  await page.waitFor(`__fakeDesktop.state().spectrumStrip === 6 || __fakeDesktop.state().spectrumStrip === 0`, {what: 'the docked Mixer asks again', timeout: 4000});
  await fake.set({signal: null});
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS mixer live: the shown strip\'s spectrum under its curve and its level, from the engine\'s analyser, only while the Mixer shows');
} finally { close(); }
