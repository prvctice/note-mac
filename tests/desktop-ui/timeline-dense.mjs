// Muted timeline cost and pixel-equivalence fixture. Run with an emitted desktop page and WASM core.
// node tests/desktop-ui/timeline-dense.mjs
// On one machine compare the same six-track score, viewport and deal before and after editing the renderer.
// Only time a timeline frame that actually drew. Browser scheduling and scene rendering are outside this number.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const root = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const length = 720, tracks = 6, layers = [];
for (let t = 0; t < tracks; t++) {
  const step = [.25, .5, 1, .25, .5, 2][t], chord = [1, 1, 4, 1, 2, 3][t];
  for (let start = 0; start < length; start += 48) {
    const notes = [];
    for (let beat = start; beat < start + 48; beat += step) {
      for (let i = 0; i < chord; i++) notes.push({
        beat, duration: step * ((beat / step) % 8 === 7 ? 1.2 : .8),
        midi: 60 - t * 3 + (Math.floor(beat * 4) % (t === 0 ? 8 : 19)) + [0, 4, 7, 12][i],
        velocity: .5 + (beat % 4) * .1,
      });
    }
    layers.push({track: t, span: [start, start + 48], notes});
  }
}
const song = {version: 6, length, tracks, muted: Array(tracks).fill(false), soloed: Array(tracks).fill(false),
  quantize: Array(tracks).fill(0), instruments: Array(tracks).fill('note-electric-piano'), layers};
const count = layers.reduce((sum, part) => sum + part.notes.length, 0);
const {page, close} = await launch({root, width: 1440, height: 900});
const read = code => page.eval(code), errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.text); });
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', query: 'deal=sky', mute: true});
  await page.waitFor(`!document.documentElement.classList.contains('note-loading')`);
  await fake.set({tempo: 120, loop: song});
  await page.waitFor(`__vizi.looper.notes(false).length === ${count}`, {what: 'all notes loaded'});
  if (!await read(`document.body.classList.contains('tracks-open')`)) await page.clickOn('#tracks-toggle');
  await page.waitFor(`__vizi.timeline.lanes.heights.length === 6`, {what: 'six tracks open'});
  await sleep(900);
  console.log(length, 'beats,', count, 'notes,', layers.length, 'parts');
  await read(`(() => {
    const c = document.querySelector('.note-timeline-canvas'), ctx = c.getContext('2d'), clear = ctx.clearRect;
    const request = window.requestAnimationFrame.bind(window);
    let drawn = 0;
    ctx.clearRect = function (...args) { drawn++; return clear.apply(this, args); };
    window.framesMs = [];
    window.requestAnimationFrame = f => !String(f).includes('edgeScroll') ? request(f) : request(t => {
      const before = drawn, start = performance.now();
      f(t);
      if (drawn !== before) framesMs.push(performance.now() - start);
    });
  })()`);
  async function measure(label) {
    await read('framesMs.length = 0');
    await page.waitFor('framesMs.length >= 84', {what: label + ' drew 84 timeline frames', timeout: 14000});
    const times = (await read('framesMs.slice(12, 84)')).sort((a, b) => a - b);
    const pct = p => +times[Math.floor(times.length * p)].toFixed(2);
    console.log(label, {median: pct(.5), p95: pct(.95), max: +times.at(-1).toFixed(2), above8ms: times.filter(n => n > 8).length});
  }
  async function pixels(label) {
    await sleep(250);
    const png = await read(`document.querySelector('.note-timeline-canvas').toDataURL()`);
    const hash = createHash('sha256').update(png).digest('hex').slice(0, 20);
    console.log(label, hash);
    return hash;
  }
  async function play(label) {
    await fake.send({type: 'loop', action: 'play'});
    await page.waitFor(`__vizi.looper.state === 'playing'`);
    await measure(label);
    await fake.send({type: 'loop', action: 'stop'});
    await fake.send({type: 'loop', action: 'locate', value: 0});
    await page.waitFor(`__vizi.looper.state === 'paused' && __vizi.looper.position === 0`);
  }
  const id = await read(`__vizi.looper.notes(false).find(n => n.track === 0 && n.beat === 4).id`);
  const rect = () => read(`__vizi.timeline.noteRect(${id})`);
  const detail = await pixels('detail');
  await play('detail playback');
  const r = await rect(), x = r.left + 2, y = (r.top + r.bottom) / 2;
  await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y);
  await page.mouse('mouseMoved', x + 130, y, {held: true, button: 'left'});
  await page.waitFor(`__vizi.timeline.noteRect(${id})?.left > ${r.left + 100}`, {what: 'the pressed note moves'});
  await measure('single note preview');
  assert.notEqual(await pixels('preview'), detail, 'moving a note changes the canvas');
  await page.key('Escape'); await page.mouse('mouseReleased', x + 130, y);
  await page.waitFor(`Math.abs(__vizi.timeline.noteRect(${id})?.left - ${r.left}) < 1e-6`, {what: 'Escape restores the note'});
  await page.key('Escape');
  assert.equal(await pixels('restored'), detail, 'cancelling and clearing selection restores the canvas');
  await page.key('0', 4);
  await page.waitFor(`__vizi.timeline.beatAt(document.querySelector('.note-timeline-canvas').clientWidth - 2) >= ${length}`);
  await pixels('overview');
  await play('overview playback');
  // Dragging can pan the original onset offscreen. Its projected position must remain painted.
  await read('__vizi.timeline.zoomTo(1, 2), true');
  await page.waitFor(`Math.abs(__vizi.timeline.noteRect(${id})?.left - ${r.left}) < 1`);
  await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y);
  await page.mouse('mouseMoved', x + 130, y, {held: true, button: 'left'});
  await page.waitFor(`__vizi.timeline.noteRect(${id})?.left > ${r.left + 100}`);
  await read('__vizi.timeline.scrollBy(1200), true');
  await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
  await page.waitFor(`__vizi.timeline.beatAt(2) > 16 && __vizi.timeline.noteRect(${id})?.left > ${r.left + 100}`,
    {timeout: 4000, what: 'a drag starting offscreen follows the scrolled view'});
  await page.key('Escape'); await page.mouse('mouseReleased', x + 130, y);
  await page.waitFor(`__vizi.timeline.noteRect(${id}) === null`, {timeout: 4000, what: 'the cancelled note returns offscreen'});
  assert.equal(await read(`__vizi.looper.notes(false).find(n => n.id === ${id}).beat`), 4);
  assert.deepEqual(errors, []);
} finally { await close(); }
