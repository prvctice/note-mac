// The Drums lane in the Tracks band, headless: the real desktop page on the fake desktop host (tests/lib/fake-desktop.mjs),
// in muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic. Trusted pointer events only.
// The lane shows the drum patterns in the tracks view.
//   1. No drums (or none with a beat): no lane, no label, the band as it was.
//   2. Pattern mode: the selected pattern in every bar to the song's end, in its ink, labelled; the band grows by the lane
//      (38px at 900 tall) and the tracks keep their height; the label says Drums and the kit.
//   3. Song mode: one block per chain bar, each the chain's pattern; an empty bar has none.
//   4. Fill: auto-fill every 4 bars shows "Fill" in the fill's ink on bars 4 and 8.
//   5. While it plays, the bar the playhead is in pops to cream; the others keep their ink.
//   6. A click on a block opens the drum panel (docked) at that bar (Song view) or that pattern (Pattern view); a hover
//      says "Bar 5 · A2".
//   7. The lane follows the lanes' zoom and scroll, fit-song included.
//   9. Mute and Solo on the lane's header, the same as the other tracks: the track headers' caps, in their columns (x compared), within the lane's row (the band and the
//      lane no taller); a click sets the engine's drums strip and lights the key; the Mixer's Drums strip follows, docked
//      and popped out, and the lane follows a click there; a soloed track and soloed drums play together; each press is one
//      step of ⌘Z, as a track's Mute is. Then at every real page, one and four tracks, the band
//      automatic and at its least: aligned, inside the lane's row, whole and on top.
//
//   node tests/desktop-ui/drums-lane.mjs [--shots dir]   (needs a build: npm run build)
import assert from 'node:assert/strict';
import {writeFileSync, mkdirSync} from 'node:fs';
import {join} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {SLOW} from '../lib/slow.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shots = args.includes('--shots') ? args[args.indexOf('--shots') + 1] : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify, META = 4;
const INK = {grass: '#3e9b41', skyblue: '#8fc7e8', magenta: '#b01e9b', cream: '#f2e9d8'};
const failures = [];
const check = async (name, fn) => {
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
// Eight bars on two tracks: Track 1 a part over the whole song, Track 2 one over its second half.
const notes = (from, to, every, midi) => { const out = []; for (let b = from; b < to; b += every) out.push({beat: b, duration: every * .8, midi: midi + (b % 7), velocity: .7}); return out; };
const SONG = {version: 3, length: 32, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'], kinds: ['midi', 'midi'],
  layers: [{track: 0, span: [0, 32], notes: notes(0, 32, 2, 60)}, {track: 1, span: [0, 32], notes: notes(0, 32, 4, 64)}]};

// The lane's Mute and Solo beside the track headers' (page px): x edges, y edges, pressed.
const KEYS = `(() => { const R = e => (r => ({x0: r.left, x1: r.right, y0: r.top, y1: r.bottom}))(e.getBoundingClientRect());
  const head = document.querySelector('.tracks-drums-head'), lane = R(head), canvas = R(document.querySelector('.note-timeline-canvas'));
  const keys = [...head.querySelectorAll('.tracks-drums-caps .tracks-cap')].map(b => { const r = R(b), f = R(b.querySelector('.note-icon'));
    const pts = [[.5, .5], [.2, .25], [.8, .25], [.2, .8], [.8, .8]], hits = pts.every(([fx, fy]) => b.contains(document.elementFromPoint(r.x0 + (r.x1 - r.x0) * fx, r.y0 + (r.y1 - r.y0) * fy)));
    return {label: b.getAttribute('aria-label'), pressed: b.getAttribute('aria-pressed'), ...r, face: f, hits}; });
  const tracks = [...document.querySelectorAll('.tracks-head')].filter(h => !h.hidden && h.getBoundingClientRect().height > 0).map(h => [...h.querySelectorAll('.tracks-caps-top :is(.tracks-mute,.tracks-solo)')].map(b => ({label: b.getAttribute('aria-label'), ...R(b), face: R(b.querySelector('.note-icon'))})));
  return {lane, canvas, keys, tracks, band: R(document.getElementById('tracks-band')), drums: document.documentElement.style.getPropertyValue('--tracks-drums') || getComputedStyle(document.body).getPropertyValue('--tracks-drums')}; })()`;
const aligns = (k, what) => {
  assert.equal(k.keys.length, 2, what + ': Mute and Solo: ' + J(k.keys));
  assert.deepEqual(k.keys.map(b => b.label), ['Mute Drums', 'Solo Drums'], what);
  for (const t of k.tracks) for (const i of [0, 1]) for (const e of ['x0', 'x1'])
    assert.ok(Math.abs(k.keys[i][e] - t[i][e]) <= .5 && Math.abs(k.keys[i].face[e] - t[i].face[e]) <= .5, `${what}: ${k.keys[i].label} in ${t[i].label}'s column (${e}): ${J({drums: k.keys[i], track: t[i]})}`);
  for (const b of k.keys) {
    assert.ok(b.x1 - b.x0 >= 44 - .5 && b.y1 - b.y0 >= 32, what + ': a 44 × 32 target at least: ' + J(b));
    assert.ok(b.face.y0 >= k.lane.y0 - .5 && b.face.y1 <= k.lane.y1 + .5, what + ': its face within the lane\'s row: ' + J({b, lane: k.lane}));
    assert.ok(b.y1 <= k.band.y1 + .5, what + ': within the band: ' + J({b, band: k.band}));
    assert.ok(b.hits, what + ': on top and taking the pointer at its middle and corners: ' + J(b));
  }
};

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = expression => page.eval(expression);
  const edit = e => fake.send({type: 'drum', edit: e, gesture: null});
  const box = () => read(`(b => ({left: b.left, top: b.top, width: b.width, height: b.height}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
  // The lane's blocks as drawn: scanned through the view's own hit test along the canvas's last 15 px.
  const blocks = () => read(`(() => { const v = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), out = [];
    if (!v.footSpace) return null;
    for (let x = 0; x < c.width; x += 1) { const h = v.hit(x, c.height - 15); const b = h && h.foot; if (b && (!out.length || out[out.length - 1].title !== b.title)) out.push({title: b.title, label: b.label, start: b.start, end: b.end, ink: b.ink, x}); }
    return out; })()`);
  // The colour drawn at a canvas point (CSS px), as #rrggbb.
  const pixel = (x, y) => read(`(() => { const c = document.querySelector('.note-timeline-canvas'), d = devicePixelRatio || 1, p = c.getContext('2d').getImageData(Math.round(${x} * d), Math.round(${y} * d), 1, 1).data;
    return '#' + [p[0], p[1], p[2]].map(v => v.toString(16).padStart(2, '0')).join(''); })()`);
  const near = (a, b, tol = 10) => { const n = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16)); const [x, y] = [n(a), n(b)]; return x.every((v, i) => Math.abs(v - y[i]) <= tol); };
  const lanes = () => read(`(() => { const t = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), out = [];
    for (let y = 0; y < c.height; y++) { const h = t.hit(40, y); if (h && h.track != null && !h.foot) out[h.track] = (out[h.track] || 0) + 1; } return out; })()`);
  const shot = async name => {
    if (!shots) return;
    writeFileSync(join(shots, name), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
  };

  await sleep(800);
  await fake.set({tempo: 92, loop: SONG});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
  const bandBefore = await read(`document.getElementById('tracks-band').getBoundingClientRect().height`), lanesBefore = await lanes();

  await check('1. no drums: no lane, no label, the band as it was', async () => {
    assert.equal(await blocks(), null, 'no lane');
    assert.equal(await read(`document.body.classList.contains('tracks-drums')`), false);
    assert.equal(await read(`document.querySelector('.tracks-drums-head')?.hidden`), true, 'no label');
    // A pattern with no steps is no beat either.
    await edit({kind: 'select', pattern: 1}); await sleep(400);
    assert.equal(await blocks(), null, 'an empty pattern: still no lane');
    assert.equal(await read(`document.getElementById('tracks-band').getBoundingClientRect().height`), bandBefore);
  });

  await check('2. Pattern mode: the selected pattern in every bar; the band grows by the lane and the tracks keep their height', async () => {
    await edit({kind: 'select', pattern: 0});
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true});
    await page.waitFor(`__vizi.timeline.footSpace > 0`, {what: 'the lane'}); await sleep(500);
    await page.key('0', META); await sleep(400);
    const b = await blocks();
    assert.deepEqual(b.map(q => q.title), Array.from({length: 8}, (_, i) => 'Bar ' + (i + 1) + ' · A1'), 'A1 in all eight bars: ' + J(b.map(q => q.title)));
    assert.ok(b.every(q => q.label === 'A1' && q.ink === INK.grass), 'labelled A1 in its ink (grass)');
    const c = await box();
    assert.ok(near(await pixel(b[2].x + 30, c.height - 6), INK.grass), 'drawn in its ink');
    assert.equal(await read(`document.getElementById('tracks-band').getBoundingClientRect().height`), bandBefore + 38, 'the band grows by the lane');
    assert.deepEqual(await lanes(), lanesBefore, 'the tracks keep their height');
    const head = await read(`(() => { const h = document.querySelector('.tracks-drums-head'); return {hidden: h.hidden, text: h.querySelector('.tracks-drums-name').textContent + h.querySelector('.tracks-drums-kit').textContent, bottom: h.getBoundingClientRect().bottom}; })()`);
    assert.equal(head.hidden, false);
    assert.equal(head.text, 'DrumsBasement', 'the label: Drums and the kit');
    assert.ok(Math.abs(head.bottom - (c.top + c.height)) <= 1, 'beside the lane');
    await shot('drums-lane-pattern.png');
  });

  await check('3. Song mode: a block per chain bar, each the chain\'s pattern', async () => {
    await edit({kind: 'paint', pattern: 1, voice: 2, steps: [4, 12], on: true});
    await edit({kind: 'setMode', mode: 'song'});
    await edit({kind: 'setChain', bar: 0, bars: 3, pattern: 1});
    await edit({kind: 'setChain', bar: 3, bars: 1, pattern: 0});
    await edit({kind: 'setChain', bar: 4, bars: 3, pattern: 1});
    await edit({kind: 'setChain', bar: 7, bars: 1, pattern: 2});
    await sleep(500);
    const chain = await read(`NoteDesktop.snapshot().drums.machine.chain`);
    const want = chain.map((s, i) => s == null ? null : 'Bar ' + (i + 1) + ' · ' + ['A1', 'A2', 'A3'][s]).filter(Boolean);
    const b = await blocks();
    assert.deepEqual(b.map(q => q.title), want, 'the chain: ' + J(chain));
    assert.equal(b[0].ink, INK.skyblue, 'A2 in its ink (sky blue)');
    // An empty bar has no block.
    await edit({kind: 'setChain', bar: 5, bars: 1}); await sleep(400);
    assert.ok(!(await blocks()).some(q => q.title.startsWith('Bar 6 ')), 'bar 6 emptied: no block');
    await edit({kind: 'setChain', bar: 5, bars: 1, pattern: 1}); await sleep(300);
  });

  await check('4. Fill: auto-fill every 4 bars shows Fill in its own ink on bars 4 and 8', async () => {
    await edit({kind: 'setFillEvery', bars: 4}); await sleep(400);
    const b = await blocks(), fills = b.filter(q => q.label === 'Fill').map(q => q.title);
    assert.deepEqual(fills, ['Bar 4 · A1 · Fill', 'Bar 8 · A3 · Fill'], J(b.map(q => q.title)));
    const c = await box(), four = b.find(q => q.title.startsWith('Bar 4 '));
    assert.equal(four.ink, INK.magenta);
    assert.ok(near(await pixel(four.x + 30, c.height - 6), INK.magenta), 'drawn magenta');
    await shot('drums-lane-song.png');
  });

  await check('5. while it plays, the bar the playhead is in pops to cream', async () => {
    const c = await box();
    await fake.send({type: 'loop', action: 'play'});
    await page.waitFor(`(NoteDesktop.snapshot().audio?.loop?.position ?? 0) > 5`, {timeout: 8000, what: 'the playhead in bar 2'});
    await read(`NoteDesktop.snapshot().audio.loop.position`);
    await sleep(300); // past the pop's ease
    const pos = await read(`NoteDesktop.snapshot().audio.loop.position`), bar = Math.floor(pos / 4);
    const b = await blocks(), now = b.find(q => q.start === bar * 4), other = b.find(q => q.start === ((bar + 3) % 8) * 4);
    if (shots) await shot('drums-lane-playing.png');
    const p = await pixel(now.x + 30, c.height - 6), q = await pixel(other.x + 30, c.height - 6);
    await fake.send({type: 'loop', action: 'stop'});
    // The playhead may have crossed into the next bar since: the bar it was in, or the one after.
    const then = Math.floor((await read(`NoteDesktop.snapshot().audio.loop.position`)) / 4);
    assert.ok(near(p, INK.cream) || then !== bar, 'the playing bar is cream: ' + p + ' (bar ' + (bar + 1) + ')');
    assert.ok(!near(q, INK.cream), 'another bar keeps its ink: ' + q);
    await sleep(500);
    const back = await pixel(now.x + 30, c.height - 6);
    assert.ok(!near(back, INK.cream), 'stopped, it eases back to its ink: ' + back);
    await read(`__vizi.looper.locate(0), true`); await sleep(200);
  });

  await check('6. a click opens the drum panel at that bar (Song view) or that pattern (Pattern view); a hover says its bar', async () => {
    const c = await box(), b = await blocks(), five = b.find(q => q.title.startsWith('Bar 5 '));
    await page.mouse('mouseMoved', c.left + five.x + 20, c.top + c.height - 12); await sleep(150);
    assert.equal(await read(`document.querySelector('.note-timeline-canvas').title`), 'Bar 5 · A2', 'the hover title');
    await page.click(c.left + five.x + 20, c.top + c.height - 12);
    await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-bars') && document.body.classList.contains('side-open')`, {what: 'the drum panel, Song view'});
    await sleep(300);
    assert.equal(await read(`window.__drumsPanel.ui.bar`), 4, 'bar 5 chosen');
    await read(`__vizi.sidePanel?.close?.(), true`);
    // Pattern view: the pattern shows (its bank).
    await edit({kind: 'setMode', mode: 'pattern'}); await edit({kind: 'select', pattern: 0}); await sleep(400);
    await page.waitFor(`!document.body.classList.contains('side-open')`, {what: 'the panel closed'}).catch(async () => { await page.clickOn('#drums-toggle'); await sleep(600); });
    const p = (await blocks())[1];
    await page.click(c.left + p.x + 20, c.top + c.height - 12);
    await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid')`, {what: 'the drum panel, Pattern view'});
    assert.equal(await read(`window.__drumsPanel.ui.bank`), 0, 'its bank (A)');
    assert.equal(await read(`NoteDesktop.snapshot().drums.machine.selected`), 0, 'the pattern the lane showed');
  });

  await check('7. the lane follows the lanes\' zoom and scroll, fit-song included', async () => {
    const aligned = async what => {
      for (const q of await blocks()) {
        const beat = await read(`__vizi.timeline.hit(${q.x + 1}, 20)?.beat`);
        assert.ok(Math.abs(beat - q.start) < .15 || q.x <= 1, what + ': ' + q.title + ' starts at its bar (' + beat + ' vs ' + q.start + ')');
      }
    };
    await read(`__vizi.timeline.zoomTo(2, 0), true`); await sleep(300); await aligned('zoomed in');
    const before = (await blocks())[0].title;
    const c = await box();
    await page.mouse('mouseWheel', c.left + c.width / 2, c.top + 80, {deltaX: 600, deltaY: 0, button: 'none', clickCount: 0}); await sleep(300);
    assert.notEqual((await blocks())[0].title, before, 'scrolled: other bars in view');
    await aligned('scrolled');
    await read(`document.activeElement?.blur?.(), true`); await page.key('0', META); await sleep(400);
    const b = await blocks();
    assert.equal(b.length, 8, 'fit: every bar in view');
    await aligned('fit');
  });

  await check('8. a 5-minute song of dense notes with its drums, all in view, plays at 60 fps (the band\'s frame)', async () => {
    const a = [], b = [];
    for (let i = 0; i < 2400; i++) a.push({beat: i / 4, duration: .2, midi: 60 + (i * 5) % 24, velocity: .7});
    for (let i = 0; i < 600; i++) for (const m of [48, 52, 55, 59]) b.push({beat: i, duration: .9, midi: m + (i % 4), velocity: .6});
    await read(`__vizi.sidePanel?.close?.(), true`);
    // The song the next checks expect goes back whether this one passes or not.
    try {
    await fake.set({tempo: 120, loop: {...SONG, length: 600, layers: [{track: 0, span: [0, 600], notes: a}, {track: 1, span: [0, 600], notes: b}]}}); await sleep(900);
    // A new song brings its own drums (none): a beat again.
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}); await sleep(400);
    await read(`document.activeElement?.blur?.(), true`); await page.key('0', META); await sleep(400);
    assert.equal((await blocks())?.length, 150, 'a block for each of the 150 bars');
    await read(`(() => { const raf = window.requestAnimationFrame.bind(window); window.__frames = [];
      window.requestAnimationFrame = cb => raf(t => { const s = performance.now(); try { cb(t); } finally { if (String(cb).includes('edgeScroll')) window.__frames.push(performance.now() - s); } });
      return true; })()`);
    await fake.send({type: 'loop', action: 'play'}); await sleep(2500); await fake.send({type: 'loop', action: 'stop'});
    const frames = (await read(`window.__frames.slice()`)).sort((x, y) => x - y);
    assert.ok(frames.length > 30, 'the band drew while it played: ' + frames.length);
    const p95 = frames[Math.floor(frames.length * .95)];
    console.log('   frame ms (band + drums lane, ' + frames.length + ' frames): p50 ' + frames[frames.length >> 1].toFixed(2) + ' · p95 ' + p95.toFixed(2) + ' · max ' + frames[frames.length - 1].toFixed(2));
    assert.ok(p95 < 8 * SLOW, 'p95 under half a 60 fps frame' + (SLOW > 1 ? ', times ' + SLOW : '') + ': ' + p95.toFixed(2) + ' ms');
    } finally {
    await fake.set({tempo: 92, loop: SONG}); await sleep(600);
    for (const [bar, slot] of [[0, 1], [1, 1], [2, 1], [3, 0], [4, 1], [5, 1], [6, 1], [7, 2]]) await edit({kind: 'setChain', bar, bars: 1, pattern: slot});
    await edit({kind: 'paint', pattern: 1, voice: 2, steps: [4, 12], on: true}); await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 8], on: true});
    await edit({kind: 'setFillEvery', bars: 4});
    }
  });

  await check('9. Mute and Solo on the lane\'s header: the tracks\' columns, the lane no taller, the engine\'s strip, the Mixer both ways, ⌘Z as a track\'s', async () => {
    await read(`__vizi.sidePanel?.close?.(), true`); await sleep(500);
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}); await page.waitFor(`document.body.classList.contains('tracks-drums')`); await sleep(500);
    const strip = () => read(`(m => ({mute: !!m?.strip?.mute, solo: !!m?.strip?.solo}))(NoteDesktop.snapshot().drums?.machine)`);
    const pressed = () => read(`[...document.querySelectorAll('.tracks-drums-caps .tracks-cap')].map(b => b.getAttribute('aria-pressed')).join(' ')`);
    const k0 = await read(KEYS);
    aligns(k0, 'two tracks');
    const bandH = k0.band.y1 - k0.band.y0, laneH = k0.lane.y1 - k0.lane.y0;
    assert.deepEqual(await strip(), {mute: false, solo: false});
    // A real click on Mute: the engine's strip, the key lit, the lane's height as it was.
    const click = async b => { const x = (b.x0 + b.x1) / 2, y = (b.y0 + b.y1) / 2; await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y); await page.mouse('mouseReleased', x, y); await sleep(500); };
    await click(k0.keys[0]);
    await page.waitFor(`NoteDesktop.snapshot().drums.machine.strip?.mute === true`, {what: 'the drums muted by the lane\'s key'});
    assert.equal(await pressed(), 'true false', 'Mute lit');
    const k1 = await read(KEYS);
    assert.equal(k1.band.y1 - k1.band.y0, bandH, 'the band no taller'); assert.equal(k1.lane.y1 - k1.lane.y0, laneH, 'the lane no taller');
    assert.equal(laneH, 30, 'the lane\'s row');
    // The Mixer docked follows; its Drums Solo lights the lane's.
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(800);
    const S = '#side-panel [data-channel=drums]';
    assert.equal(await read(`document.querySelector('${S} button[aria-label="Drums mute"]').getAttribute('aria-pressed')`), 'true', 'the Mixer\'s Drums Mute follows the lane');
    await page.clickOn(`${S} button[aria-label="Drums solo"]`); await sleep(600);
    await page.waitFor(`NoteDesktop.snapshot().drums.machine.strip?.solo === true`, {what: 'the drums soloed in the Mixer'});
    assert.equal(await pressed(), 'true true', 'the lane\'s Solo follows the Mixer');
    aligns(await read(KEYS), 'the Mixer docked');
    // Each press is one step of its own, a track's alike: ⌘Z takes back the newest, ⇧⌘Z brings it back (settings_undo.rs).
    const undo = async () => { await read(`document.activeElement?.blur?.(), true`); await page.key('z', META); await sleep(500); };
    const redo = async () => { await page.key('z', META | 8); await sleep(500); };
    const trackMuted = () => read(`__vizi.looper.muted(0)`);
    await read(`__vizi.looper.mute(0, true), true`); await sleep(400);
    await read(`__vizi.looper.mute(0, true), true`); await sleep(400);   // muted already: no step
    await undo();
    assert.deepEqual([await trackMuted(), await strip()], [false, {mute: true, solo: true}], 'the track\'s Mute back first');
    await undo();
    assert.deepEqual(await strip(), {mute: true, solo: false}, 'then the drums\' Solo');
    assert.equal(await pressed(), 'true false', 'the lane follows');
    await undo();
    assert.deepEqual(await strip(), {mute: false, solo: false}, 'then the drums\' Mute');
    await redo(); await redo();
    assert.deepEqual([await trackMuted(), await strip()], [false, {mute: true, solo: true}], 'both brought back in turn');
    await redo();
    assert.equal(await trackMuted(), true, 'and the track\'s Mute');
    await undo();
    // A soloed track and the soloed drums: both soloed (the engine plays both; drum_tests.rs); unsoloed, the lane's key.
    await read(`__vizi.looper.solo(0, true), true`); await sleep(300);
    assert.equal(await pressed(), 'true true', 'a soloed track leaves the drums\' Solo as it is');
    await read(`__vizi.looper.solo(0, false), true`); await sleep(300);
    await click((await read(KEYS)).keys[1]);
    await page.waitFor(`!NoteDesktop.snapshot().drums.machine.strip?.solo`, {what: 'unsoloed by the lane\'s key'});
    assert.equal(await read(`document.querySelector('${S} button[aria-label="Drums solo"]').getAttribute('aria-pressed')`), 'false', 'the Mixer follows the lane');
    // Popped out: the window's Drums strip follows the lane, and the lane a click in the window.
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'the Mixer floating'});
    const w = await openPanelWindow(launched, 'mixer', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) [data-channel=drums]:not([hidden])')`); await sleep(900);
    try {
      const W = '[data-channel=drums]';
      await w.waitFor(`document.querySelector('${W} button[aria-label="Drums mute"]').getAttribute('aria-pressed') === 'true'`, {what: 'the window\'s Drums Mute lit'});
      await click((await read(KEYS)).keys[0]);
      await page.waitFor(`!NoteDesktop.snapshot().drums.machine.strip?.mute`, {what: 'unmuted by the lane\'s key'});
      await w.waitFor(`document.querySelector('${W} button[aria-label="Drums mute"]').getAttribute('aria-pressed') === 'false'`, {what: 'the window follows the lane'});
      await w.clickOn(`${W} button[aria-label="Drums solo"]`);
      await page.waitFor(`NoteDesktop.snapshot().drums.machine.strip?.solo === true`, {what: 'soloed in the window'});
      await page.waitFor(`document.querySelector('.tracks-drums-caps .tracks-solo').getAttribute('aria-pressed') === 'true'`, {what: 'the lane follows the window'});
      await w.clickOn(`${W} button[aria-label="Drums solo"]`);
      await page.waitFor(`!NoteDesktop.snapshot().drums.machine.strip?.solo`, {what: 'unsoloed in the window'});
      await w.clickOn('#side-panel-put-back');
      await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'put back'});
    } finally { w.close(); }
    await read(`__vizi.sidePanel?.close?.(), true`); await sleep(500);
    assert.equal(await pressed(), 'false false');
    await shot('drums-lane-keys.png');
  });

  if (shots) {
    // Song mode, the chain A2 A2 A2 A1 A2 A2 A2 + a fill, playing in bar 3.
    await read(`__vizi.sidePanel?.close?.(), true`); await sleep(500);
    // The chain has no auto-fill: its last bar plays A3, a pattern named Fill. The keys hidden.
    await edit({kind: 'setFillEvery'}); await edit({kind: 'paint', pattern: 2, voice: 3, steps: [0, 2, 4, 6, 8, 10, 12, 14], on: true}); await edit({kind: 'setName', pattern: 2, name: 'Fill'});
    await edit({kind: 'setMode', mode: 'song'}); await sleep(300); await page.key('0', META); await sleep(300);
    if (await read(`!document.body.classList.contains('kb-min')`)) { await page.clickOn('#kb-collapse'); await sleep(700); }
    await read(`__vizi.looper.locate(9), true`); await fake.send({type: 'loop', action: 'play'}); await sleep(600);
    await shot('drums-lane-as-mock.png');
    await fake.send({type: 'loop', action: 'stop'});
  }

  if (errors.length) failures.push('page errors: ' + errors.join('; '));
  if (failures.length) { console.log(J({accepted: false, failures})); process.exitCode = 1; }
  else console.log(J({accepted: true}));
}, {height: 900});

// ---- 9, at every real page: one and four tracks, the band automatic and at its least (the compact headers).
const SONG_N = n => ({version: 6, length: 32, tracks: n, muted: Array(n).fill(false), soloed: Array(n).fill(false), quantize: Array(n).fill(0),
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'].slice(0, n), cycle: [0, 16],
  layers: Array.from({length: n}, (_, t) => ({track: t, notes: Array.from({length: 8}, (_, i) => ({id: t * 100 + i + 1, beat: i * 4, duration: 3, midi: 60 + i % 7 - t * 5, velocity: .7}))}))});
const pageFailures = [];
for (const pg of DESKTOP_PAGES) {
  await withDesktopPage(async ({page, fake, errors}) => {
    const read = e => page.eval(e), tag = windowName(pg);
    try {
      await sleep(600); await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem('note.tracks-height.v1'), true)`);
      if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      for (const n of [1, 4]) {
        await fake.set({tempo: 100, loop: SONG_N(n)}); await page.waitFor(`__vizi.looper.tracksInUse === ${n}`); await sleep(300);
        await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
        await page.waitFor(`document.body.classList.contains('tracks-drums')`); await sleep(700);
        aligns(await read(KEYS), `${tag}, ${n} track(s)`);
        await read(`(e => (e.focus(), e.dispatchEvent(new KeyboardEvent('keydown', {key: 'Home', bubbles: true, cancelable: true})), e.blur(), true))(document.getElementById('tracks-resize'))`); await sleep(600);
        aligns(await read(KEYS), `${tag}, ${n} track(s), the band at its least`);
        await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(900);
        aligns(await read(KEYS), `${tag}, ${n} track(s), the band at its least, the Mixer docked`);
        await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem('note.tracks-height.v1'), true)`); await sleep(300);
        await read(`(e => (e.dispatchEvent(new MouseEvent('dblclick', {bubbles: true})), true))(document.getElementById('tracks-resize'))`); await sleep(700);
      }
      if (errors.length) throw Error('page errors: ' + errors.join('; '));
      console.log('ok 9.', tag, 'the lane\'s Mute and Solo in the tracks\' columns, inside the lane, on top: 1 and 4 tracks, automatic, at its least, docked');
    } catch (error) { pageFailures.push(tag); console.log('FAIL 9.', tag + ':', error.message.split('\n')[0]); }
  }, {width: pg.width, height: pg.height});
}
if (pageFailures.length) { console.log(J({accepted: false, pages: pageFailures})); process.exitCode = 1; }
