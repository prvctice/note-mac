// The playhead follows the snap key (the owner, 2026-11-13: "the white bar… the time marker, it stays to grid even with
// the snap to grid option turned off"). Headless, on the real desktop page and the fake desktop host (muted, no app
// window), at the 1440 × 900 window, at two zooms:
//   - Snap off: a click in the ruler, and a drag along it, put the playhead exactly under the pointer (within a pixel's
//     worth of beats), off the grid.
//   - Snap on: on the nearest beat, as before; ⌥ held reverses it (exactly under the pointer), as it does for parts.
//   - Play from an off-grid playhead starts there, and the Display's time says it.
//   node tests/desktop-ui/playhead-snap.mjs      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ALT = 1, RULER_Y = 28; // the ruler's numbers' row (under the cycle zone's 20 px, above 36)
const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
const read = e => page.eval(e);
try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud'}); await sleep(900);
  if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  await fake.set({tempo: 100, loop: {...SONG, cycle: undefined}}); await sleep(800);
  await read(`__vizi.looper.setLoop?.(false), true`); await sleep(200);
  const canvas = await read(`(r => ({x: r.left, y: r.top}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
  // The page x of beat b, and the beats one pixel spans, as the timeline reads them.
  const view = () => read(`({b0: __vizi.timeline.beatAt(0), per: __vizi.timeline.beatAt(100) - __vizi.timeline.beatAt(0)})`);
  const xOf = (v, b) => canvas.x + (b - v.b0) / (v.per / 100);
  const position = () => read(`__vizi.looper.position`);
  const snapTo = async on => {
    if ((await read(`__vizi.timeline.snap`)) !== on) await page.clickOn('#tracks-band .tracks-snap');
    await page.waitFor(`__vizi.timeline.snap === ${on}`, {what: 'snap ' + (on ? 'on' : 'off')});
  };
  const settle = want => page.waitFor(`Math.abs(__vizi.looper.position - ${want}) < 1e-6 || ${Number.isNaN(want)}`, {timeout: 3000, what: 'the playhead at ' + want}).catch(() => {});
  const click = async (x, mods = 0) => { await page.mouse('mouseMoved', x, canvas.y + RULER_Y, {modifiers: mods}); await page.mouse('mousePressed', x, canvas.y + RULER_Y, {modifiers: mods}); await page.mouse('mouseReleased', x, canvas.y + RULER_Y, {modifiers: mods}); await sleep(250); };
  const drag = async (x0, x1, mods = 0) => {
    await page.mouse('mouseMoved', x0, canvas.y + RULER_Y, {modifiers: mods}); await page.mouse('mousePressed', x0, canvas.y + RULER_Y, {modifiers: mods});
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', x0 + (x1 - x0) * i / 8, canvas.y + RULER_Y, {modifiers: mods, held: true}); await sleep(16); }
    await page.mouse('mouseReleased', x1, canvas.y + RULER_Y, {modifiers: mods}); await sleep(250);
  };
  for (const [zoom, label] of [[null, 'the whole song'], [3, 'zoomed in 3×']]) {
    await read(`__vizi.timeline.zoomFit(), true`); await sleep(400);
    if (zoom) { await read(`__vizi.timeline.zoomTo(__vizi.timeline.zoom * ${zoom}), true`); await sleep(400); }
    const v = await view(), pixel = Math.abs(v.per / 100);
    const at = (b) => Math.round(xOf(v, v.b0 + b)) + .5; // b beats into the view
    // Snap off: exactly under the pointer.
    await snapTo(false);
    let x = at(2.37), want = v.b0 + (x - canvas.x) * v.per / 100;
    await click(x); await settle(want);
    let got = await position();
    assert.ok(Math.abs(got - want) <= pixel && Math.abs(got - Math.round(got)) > pixel, `${label}, snap off: a click puts the playhead under the pointer: ${J({got, want, pixel})}`);
    const x1 = at(3.61), want1 = v.b0 + (x1 - canvas.x) * v.per / 100;
    await drag(at(1.2), x1); await settle(want1);
    got = await position();
    assert.ok(Math.abs(got - want1) <= pixel, `${label}, snap off: a drag ends under the pointer: ${J({got, want1, pixel})}`);
    // Snap on: the nearest beat; ⌥ reverses it.
    await snapTo(true);
    await click(x); await settle(Math.round(want));
    got = await position();
    assert.equal(got, Math.round(want), `${label}, snap on: the nearest beat`);
    await drag(at(1.2), x1); await settle(Math.round(want1));
    assert.equal(await position(), Math.round(want1), `${label}, snap on: a drag ends on the nearest beat`);
    await click(x, ALT); await settle(want);
    got = await position();
    assert.ok(Math.abs(got - want) <= pixel, `${label}, snap on with ⌥: under the pointer: ${J({got, want})}`);
    console.log('ok', label + ':', J({off: want.toFixed(3), on: Math.round(want), pixel: pixel.toFixed(4)}));
  }
  // Play from an off-grid playhead: it starts there, and the Display's time says it.
  await snapTo(false);
  await read(`__vizi.timeline.zoomFit(), true`); await sleep(400);
  const v = await view(), x = Math.round(xOf(v, 2.37)) + .5, want = v.b0 + (x - canvas.x) * v.per / 100;
  await click(x); await settle(want);
  const seconds = want * 60 / 100;
  const label = await read(`document.querySelector('#rail-display .note-display')?.getAttribute('aria-label') || ''`);
  assert.ok(label.includes(`0:0${seconds.toFixed(1)}`) || label.includes(seconds.toFixed(1)), `the Display's time at ${seconds.toFixed(2)} s: ${label}`);
  // The looper starts a pass its lead ahead (rust/src/looper.rs restart: beat = at - lead / seconds-per-beat; the fake
  // host's looper has lead .05 s, the native one 12 ms), so for that long after Play the position reads up to the lead
  // behind the start before it runs on from it. Sample until it is under way, then judge where it started from.
  const LEAD = .05 * 100 / 60; // beats at 100 bpm
  await read(`__vizi.looper.play(), true`);
  const seen = [];
  for (let i = 0; i < 40 && !(seen.length && seen.at(-1) > want); i++) { await sleep(15); seen.push(await position()); }
  await read(`__vizi.looper.stop(), true`);
  const moving = seen.filter(p => p !== want), started = moving.length ? Math.min(...moving) : want;
  assert.ok(seen.at(-1) > want, `Play runs on from the playhead: ${J({seen, want})}`);
  assert.ok(started >= want - LEAD - 1e-6 && started < want + 0.5, `Play starts from the playhead (within the looper's lead): ${J({started, want, seen})}`);
  // A seek rebuilds the held notes and starts drum hits at the destination.
  // Even a drag that crosses many beats must send just one transport request.
  await snapTo(true);
  await read(`__vizi.looper.locate(1), true`); await sleep(200);
  await read(`__vizi.looper.play(), true`);
  await page.waitFor(`__vizi.looper.state === 'playing'`, {what: 'playback for ruler drags'});
  const seeks = async () => (await fake.messages('loop')).filter(m => m.action === 'locate').map(m => m.value);
  for (const [from, to, cancel] of [[2, 10, false], [10, 0, false], [2, 7, true]]) {
    const frame = await view(), y = canvas.y + RULER_Y;
    const before = await seeks();
    await page.mouse('mouseMoved', xOf(frame, from), y);
    await page.mouse('mousePressed', xOf(frame, from), y);
    for (let i = 1; i <= 32; i++) {
      await page.mouse('mouseMoved', xOf(frame, from + (to - from) * i / 40), y, {held: true});
    }
    await sleep(120);
    assert.deepEqual(await seeks(), before, 'no transport jumps during a drag');
    if (cancel) await page.key('Escape');
    // The final position differs from the last pointermove, as on a fast release.
    await page.mouse('mouseReleased', xOf(frame, to) + 2, y); await sleep(250);
    assert.deepEqual(await seeks(), cancel ? before : [...before, to], 'commit only the release, discard a cancelled drag');
    assert.equal(await read(`__vizi.looper.state`), 'playing', 'the gesture does not stop the transport');
  }
  await read(`__vizi.looper.stop(), true`);
  console.log('ok live ruler: one seek on release, none on Escape');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS playhead snap: snap off, a click or drag in the ruler puts the playhead exactly under the pointer; snap on, on the nearest beat (⌥ reverses it); at two zooms; Play starts there and the Display says it');
} finally { close(); }
