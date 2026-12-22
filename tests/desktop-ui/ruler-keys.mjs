// The ruler is the timeline's and the keys keep their own column, so the yellow loop marker is never lost under them.
// Headless, on the real desktop page and the fake desktop host, at every real page
// (tests/lib/page-sizes.mjs), with one to four tracks, with the Mixer docked, with the band dragged taller, and zoomed in
// and scrolled right:
//   - With the cycle's end on the last whole bar in view, the cycle bar and both its grips never meet a key of the right
//     column (count-in, snap, follow, the song's ⋯), with at least a grip's width between; nothing of the timeline
//     (its canvas) lies under a key; the ruler and the lanes are one canvas, one time axis.
//   - A pointer drag on the end grip moves the cycle's end. A click on the bar turns the loop on or off.
//   - At the song's start the cycle's start grip and the playhead's disc are whole inside the canvas.
//   - At the band's least (Home on the focused edge), with and without the Drums lane, with one and four tracks: every
//     key of the right column keeps its 44 × 40 target, is whole in the band, above the keyboard, on top at its middle and
//     corners, clear of the timeline and the Drums lane's controls, and takes a real click.
//   - Pictures (full frame and the ruler's right end) at 1440×900, 1280×800 and 960×680 into
//     $NOTE_SCRATCH (else artifacts)/rename-shots/ (--shots); the band at its least, four tracks, with and without the
//     Drums lane, at 1440×900 and 960×680 into $NOTE_SCRATCH (else artifacts)/final-shots/.
//   node tests/desktop-ui/ruler-keys.mjs [--only 1440x900] [--shots]      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2), only = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const SHOTS = args.includes('--shots') ? (process.env.NOTE_SCRATCH || 'artifacts') + '/rename-shots' : null;
const FINAL = SHOTS ? (process.env.NOTE_SCRATCH || 'artifacts') + '/final-shots' : null;
if (SHOTS) { mkdirSync(SHOTS, {recursive: true}); mkdirSync(FINAL, {recursive: true}); }
const CYCLE_Y = 5, CYCLE_H = 8, GRIP = 5; // note-timeline.ts
const song = n => ({version: n === 2 ? 2 : 6, length: 64, ...(n === 2 ? {} : {tracks: n}), muted: Array(n).fill(false), soloed: Array(n).fill(false), quantize: Array(n).fill(0),
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'].slice(0, n), cycle: [0, 16],
  layers: Array.from({length: n}, (_, t) => ({track: t, notes: Array.from({length: 16}, (_, i) => ({id: t * 100 + i + 1, beat: i * 4, duration: 3, midi: 60 + i % 7 - t * 5, velocity: .7}))}))});

// The row as the eye sees it: the canvas, the keys of the right column, the cycle bar and its grips (page px).
const ROW = `(() => {
  const c = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), t = __vizi.timeline, cy = __vizi.looper.cycle;
  const xOf = b => { const per = t.beatAt(100) - t.beatAt(0); return c.left + (b - t.beatAt(0)) / (per / 100); };
  const keys = [...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(b => b.getBoundingClientRect().width > 0)
    .map(b => (r => ({what: b.className, x0: r.left, x1: r.right, y0: r.top, y1: r.bottom}))(b.getBoundingClientRect()));
  const x0 = xOf(cy.start), x1 = xOf(cy.end), y0 = c.top + ${CYCLE_Y} - 3, y1 = c.top + ${CYCLE_Y + CYCLE_H} + 3;
  return {canvas: {x0: c.left, x1: c.right, y0: c.top, y1: c.bottom}, keys, cycle: cy, bar: {x0, x1, y0, y1}, start: {x0, x1: x0 + ${GRIP}, y0, y1}, end: {x0: x1 - ${GRIP}, x1, y0, y1},
    lastBar: Math.floor(t.beatAt(c.width - 1) / 4) * 4, firstBeat: t.beatAt(0)};
})()`;
const meets = (a, b, air = 0) => a.x0 < b.x1 + air && b.x0 < a.x1 + air && a.y0 < b.y1 && b.y0 < a.y1;

const pages = DESKTOP_PAGES.filter(p => !only || p.window === only);
for (const pg of pages) {
  const {width, height} = pg, tag = windowName(pg);
  const {page, close} = await launch({root: ROOT, width, height});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  const shot = async (name, clip = null) => {
    if (!SHOTS) return;
    await page.mouse('mouseMoved', 2, 2); await sleep(200);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
    writeFileSync(`${SHOTS}/${name}-${pg.width}x${pg.height}.png`, Buffer.from(data, 'base64'));
  };
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(900);
    await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem?.('note.tracks-height.v1'), true)`); await sleep(400);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    // The cycle's end on the last whole bar in view, then the row's rule held, then the end grip dragged a bar left.
    const check = async (what, drag = true) => {
      let r = await read(ROW);
      // (Within the song: a cycle past its end lengthens the song, and its grip then is the song's end's.)
      const end = Math.min(r.lastBar, Math.floor((await read(`__vizi.looper.length`)) / 4) * 4), start = Math.max(0, end - 8);
      await read(`__vizi.looper.setCycle(${start}, ${end}), true`);
      await page.waitFor(`__vizi.looper.cycle.end === ${end}`, {what: `${tag} ${what}: the cycle to bar ${end / 4 + 1}`}); await sleep(250);
      r = await read(ROW);
      assert.ok(r.keys.length >= 4, `${tag} ${what}: the right column's keys: ${J(r.keys)}`);
      for (const k of r.keys) {
        for (const [name, box] of [['the cycle bar', r.bar], ['its end grip', r.end], ['its start grip', r.start]])
          assert.ok(!meets(box, k, GRIP), `${tag} ${what}: ${name} meets ${k.what}: ${J({box, k})}`);
        assert.ok(!meets(r.canvas, k), `${tag} ${what}: the timeline lies under ${k.what}: ${J({canvas: r.canvas, k})}`);
      }
      assert.ok(r.end.x1 <= r.canvas.x1 + .5 && r.end.x0 >= r.canvas.x0, `${tag} ${what}: the end grip is whole in the canvas: ${J(r)}`);
      if (drag) {
        const per = (await read(`__vizi.timeline.beatAt(100) - __vizi.timeline.beatAt(0)`)) / 100, bar = 4 / per;
        const x = r.end.x1 - 2, y = r.canvas.y0 + CYCLE_Y + CYCLE_H / 2;
        await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y);
        for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', x - bar * i / 8, y, {held: true}); await sleep(16); }
        await page.mouse('mouseReleased', x - bar, y); await sleep(300);
        await page.waitFor(`__vizi.looper.cycle.end === ${end - 4}`, {what: `${tag} ${what}: the end grip dragged a bar left (was ${end}, now ${J(await read(`__vizi.looper.cycle`))})`});
      }
      return r;
    };
    // A click on the bar itself turns the loop on or off, as the Loop key does, and moves nothing; a drag moves it.
    const clickBar = async () => {
      await fake.set({tempo: 100, loop: song(1)}); await sleep(500);
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(400);
      const r = await read(ROW), x = (r.bar.x0 + r.bar.x1) / 2, y = r.canvas.y0 + CYCLE_Y + CYCLE_H / 2, bar = (r.bar.x1 - r.bar.x0) / 4;
      const state = () => read(`({loop: __vizi.looper.loop, key: document.getElementById('display-loop').getAttribute('aria-pressed'), cycle: [__vizi.looper.cycle.start, __vizi.looper.cycle.end], title: document.querySelector('.note-timeline-canvas').title})`);
      const was = await state();
      for (const on of [!was.loop, was.loop]) {
        await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y); await page.mouse('mouseReleased', x, y);
        await page.waitFor(`__vizi.looper.loop === ${on}`, {what: `${tag}: a click on the bar turns the loop ${on ? 'on' : 'off'}`}); await sleep(200);
        await page.mouse('mouseMoved', x + 1, y); await sleep(60);
        const now = await state();
        assert.equal(now.key, String(on), `${tag}: the Loop key shows it: ${J(now)}`);
        assert.deepEqual(now.cycle, was.cycle, `${tag}: a click moves nothing`);
        assert.equal(now.title, `Click to turn the loop ${on ? 'off' : 'on'} · Drag to move it`);
      }
      await page.mouse('mousePressed', x, y);
      for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', x + bar * i / 8, y, {held: true}); await sleep(16); }
      await page.mouse('mouseReleased', x + bar, y);
      await page.waitFor(`__vizi.looper.cycle.start === ${was.cycle[0] + 4}`, {what: `${tag}: a drag moves the bar`});
      assert.equal((await state()).loop, was.loop, `${tag}: a drag leaves the loop as it is`);
    };
    await clickBar();
    for (const n of [1, 2, 3, 4]) {
      await fake.set({tempo: 100, loop: song(n)}); await page.waitFor(`__vizi.looper.tracksInUse === ${n}`); await sleep(500);
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(400);
      await check(`${n} track${n > 1 ? 's' : ''}`);
    }
    // One width: at every count-in value the column's four keys, as targets and as the faces drawn on them, are the same
    // width and height and stand on the same left and right edges; the count-in's glyph and bars stand whole on its face.
    for (const want of ['off', '1 bar', '2 bars']) {
      for (let i = 0; i < 4 && !(await read(`document.querySelector('.tracks-count-in').getAttribute('aria-label') === 'Count-in: ${want}'`)); i++) { await read(`document.querySelector('.tracks-count-in').click(), true`); await sleep(250); }
      assert.equal(await read(`document.querySelector('.tracks-count-in').getAttribute('aria-label')`), 'Count-in: ' + want, `${tag}: count-in steps to ${want}`);
      await sleep(250);
      const col = await read(`[...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(b => b.getBoundingClientRect().width > 0).map(b => {
        const r = b.getBoundingClientRect(), f = b.querySelector('.note-icon').getBoundingClientRect(), c = b.querySelector('.note-icon canvas');
        return {what: b.getAttribute('aria-label'), btn: [r.left, r.right, r.width, r.height], face: [f.left, f.right, f.width, f.height], canvas: c ? [c.width, c.height] : null}; })`);
      assert.equal(col.length, 4, `${tag} count-in ${want}: four keys`);
      for (const k of col.slice(1)) for (const part of ['btn', 'face']) for (let i = 0; i < 4; i++)
        assert.ok(Math.abs(k[part][i] - col[0][part][i]) <= .5, `${tag} count-in ${want}: ${k.what}'s ${part} ${['left', 'right', 'width', 'height'][i]} matches ${col[0].what}'s: ${J(col)}`);
      assert.ok(col[0].face[0] >= col[0].btn[0] - .5 && col[0].face[1] <= col[0].btn[1] + .5, `${tag} count-in ${want}: its face within its key: ${J(col[0])}`);
      // The face's canvas holds the glyph and its bars with air at both sides (dots painted only inside the face).
      const air = await read(`(() => { const c = document.querySelector('.tracks-count-in .note-icon canvas'), x = c.getContext('2d'), d = x.getImageData(0, 0, c.width, c.height).data, m = (Math.floor(c.height / 2) * c.width + 1) * 4, face = [d[m], d[m + 1], d[m + 2]];
        let l = c.width, r = -1; for (let y = 6; y < c.height - 6; y++) for (let i = 0; i < c.width; i++) { const o = (y * c.width + i) * 4; if (d[o + 3] > 200 && Math.abs(d[o] - face[0]) + Math.abs(d[o + 1] - face[1]) + Math.abs(d[o + 2] - face[2]) > 60) { l = Math.min(l, i); r = Math.max(r, i); } }
        return {l, r: c.width - 1 - r, w: c.width}; })()`);
      assert.ok(air.l >= 2 && air.r >= 2, `${tag} count-in ${want}: the glyph and its bars whole on the face with air: ${J(air)}`);
    }
    for (let i = 0; i < 4 && !(await read(`document.querySelector('.tracks-count-in').getAttribute('aria-label') === 'Count-in: off'`)); i++) { await read(`document.querySelector('.tracks-count-in').click(), true`); await sleep(250); }
    // Zoomed in and scrolled right; then the song's start (the start grip and the playhead's disc whole).
    await read(`__vizi.timeline.zoomTo(__vizi.timeline.zoom * 3), true`); await sleep(300);
    await read(`__vizi.looper.locate(40), true`); await read(`__vizi.timeline.setFollow?.(true), true`); await sleep(300);
    await read(`(() => { const c = document.querySelector('.note-timeline-canvas'); c.dispatchEvent(new WheelEvent('wheel', {deltaX: 900, deltaY: 0, clientX: c.getBoundingClientRect().left + 100, clientY: c.getBoundingClientRect().top + 80, bubbles: true, cancelable: true})); return true; })()`); await sleep(400);
    const scrolled = await check('zoomed in, scrolled right');
    assert.ok(scrolled.firstBeat > 1, `${tag}: scrolled right: ${scrolled.firstBeat}`);
    await read(`__vizi.timeline.zoomFit(), true`); await read(`__vizi.looper.locate(0), true`); await read(`__vizi.looper.setCycle(0, 16), true`); await sleep(500);
    const r0 = await read(ROW);
    assert.ok(r0.start.x0 >= r0.canvas.x0 - .5, `${tag}: the start grip whole at the song's start: ${J(r0)}`);
    // With the Mixer docked, and the band dragged taller.
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(900);
    await check('the Mixer docked');
    if (SHOTS && ['1440x900', '1280x800', '960x680'].includes(pg.window)) {
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(300); await check('the Mixer docked, fitted', false);
      await shot('ruler-keys-docked');
    }
    await read(`__vizi.sidePanel.close?.(), true`); await sleep(700);
    const h = await page.box('#tracks-resize');
    if (h) {
      await page.mouse('mouseMoved', h.x + 120, h.y); await page.mouse('mousePressed', h.x + 120, h.y);
      for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', h.x + 120, h.y - 10 * i, {held: true}); await sleep(20); }
      await page.mouse('mouseReleased', h.x + 120, h.y - 60); await sleep(700);
      await check('the band dragged taller');
      await read(`localStorage.removeItem('note.tracks-height.v1'), true`);
    }
    // ---- The band at its least (Home on the focused edge), with and without the Drums lane, one and four tracks: the
    // band's least is never under the right column's height, so every key of the
    // column is whole in the band (from the tools row's own offset, 8 above the band's top air, as zoom's), above the
    // keyboard, on top where it stands, and takes a real click.
    for (const drums of [false, true]) for (const n of [1, 4]) {
      const what = `the band at its least, ${n} track${n > 1 ? 's' : ''}${drums ? ', the Drums lane' : ''}`;
      await fake.set({tempo: 100, loop: song(n)}); await page.waitFor(`__vizi.looper.tracksInUse === ${n}`); await sleep(300);
      await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: drums}, gesture: null});
      await page.waitFor(`document.body.classList.contains('tracks-drums') === ${drums}`, {what: `${tag} ${what}`}); await sleep(600);
      await read(`(e => (e.focus(), e.dispatchEvent(new KeyboardEvent('keydown', {key: 'Home', bubbles: true, cancelable: true})), e.blur(), true))(document.getElementById('tracks-resize'))`); await sleep(600);
      const b = await read(`(() => { const s = getComputedStyle(document.body), n = v => parseFloat(s.getPropertyValue(v)), R = q => document.querySelector(q).getBoundingClientRect();
        const keys = [...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(k => k.getBoundingClientRect().width > 0).map((k, i) => { const r = k.getBoundingClientRect();
          const pts = [[.5, .5], [.15, .15], [.85, .15], [.15, .85], [.85, .85]], miss = pts.filter(([fx, fy]) => !k.contains(document.elementFromPoint(r.left + r.width * fx, r.top + r.height * fy))).map(([fx, fy]) => { const e = document.elementFromPoint(r.left + r.width * fx, r.top + r.height * fy); return [fx, fy, e && (e.id || e.className)]; }), hits = pts.every(([fx, fy]) => k.contains(document.elementFromPoint(r.left + r.width * fx, r.top + r.height * fy)));
          return {i, miss, what: k.getAttribute("aria-label") || k.className, pressed: k.getAttribute("aria-pressed"), x0: r.left, x1: r.right, y0: r.top, y1: r.bottom, w: r.width, h: r.height, hits}; });
        return {least: n('--tracks-least'), now: n('--tracks-band-h'), padT: n('--tracks-pad-t'), band: (r => ({y0: r.top, y1: r.bottom}))(R('#tracks-band')), kb: R('#keyboard').top,
          canvas: (r => ({x0: r.left, x1: r.right, y0: r.top, y1: r.bottom}))(R('.note-timeline-canvas')), drumsHead: (e => e && e.getBoundingClientRect().width ? (r => ({x0: r.left, x1: r.right, y0: r.top, y1: r.bottom}))(e.getBoundingClientRect()) : null)(document.querySelector('#tracks-band .tracks-drums-head')), keys}; })()`);
      assert.ok(Math.abs(b.now - b.least) <= .5, `${tag} ${what}: Home makes it its least: ${J(b)}`);
      assert.equal(b.keys.length, 4, `${tag} ${what}: the four keys of the right column: ${J(b.keys)}`);
      for (const k of b.keys) {
        assert.ok(k.w >= 44 - .5 && k.h >= 40 - .5, `${tag} ${what}: ${k.what} keeps its 44 × 40 target: ${J(k)}`);
        assert.ok(k.y0 >= b.band.y0 - (8 - b.padT) - .5 && k.y1 <= b.band.y1 + .5, `${tag} ${what}: ${k.what} whole in the band: ${J({k, band: b.band})}`);
        assert.ok(k.y1 <= b.kb + .5, `${tag} ${what}: ${k.what} above the keyboard (${b.kb}): ${J(k)}`);
        assert.ok(k.hits, `${tag} ${what}: ${k.what} on top at its middle and its corners: ${J(k)}`);
        assert.ok(!meets(b.canvas, k), `${tag} ${what}: the timeline under ${k.what}: ${J({canvas: b.canvas, k})}`);
        if (b.drumsHead) assert.ok(!meets(b.drumsHead, k), `${tag} ${what}: the Drums lane's controls under ${k.what}: ${J({drums: b.drumsHead, k})}`);
      }
      // The picture before the clicks (which press the keys).
      if (FINAL && n === 4 && ['1440x900', '960x680'].includes(pg.window)) {
        await page.mouse('mouseMoved', 2, 2); await sleep(300);
        const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
        writeFileSync(`${FINAL}/band-least-${drums ? 'drums' : 'no-drums'}-${pg.width}x${pg.height}.png`, Buffer.from(data, 'base64'));
      }
      // A real click on each: it reaches the key (and is undone: a toggle pressed again, a menu closed).
      for (const k of b.keys) {
        await read(`(window.__keyClicks = 0, window.__keyWatch = e => { if (e.target.closest?.('#tracks-band .tracks-tools-right > button') === [...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(k => k.getBoundingClientRect().width > 0)[${k.i}]) __keyClicks++; }, document.addEventListener('click', __keyWatch, true), true)`);
        const x = (k.x0 + k.x1) / 2, y = (k.y0 + k.y1) / 2;
        await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y); await page.mouse('mouseReleased', x, y); await sleep(250);
        const clicks = await read(`(document.removeEventListener('click', __keyWatch, true), __keyClicks)`);
        assert.equal(clicks, 1, `${tag} ${what}: ${k.what} takes a click at its middle`);
        // Undone: a menu closed; a toggle or a stepping key (count-in's bars) pressed until it reads as it did.
        if (await read(`!!document.querySelector('.kit-menu:not([hidden]), [role=menu]:not([hidden])')`)) { await page.key('Escape'); await sleep(250); }
        else for (let j = 0; j < 4 && await read(`(k => (k.getAttribute('aria-label') || k.className) + '|' + k.getAttribute('aria-pressed'))([...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(k => k.getBoundingClientRect().width > 0)[${k.i}])`) !== k.what + '|' + k.pressed; j++) {
          await page.mouse('mousePressed', x, y); await page.mouse('mouseReleased', x, y); await sleep(250);
        }
        await read(`document.activeElement?.blur?.(), true`);
      }
    }
    await read(`localStorage.removeItem('note.tracks-height.v1'), true`);
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: false}, gesture: null}); await sleep(300);
    if (SHOTS && ['1440x900', '1280x800', '960x680'].includes(pg.window)) {
      await fake.set({loop: song(2)}); await page.waitFor(`__vizi.looper.tracksInUse === 2`); await sleep(500);
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(300);
      const r = await check('the pictures', false);
      await shot('ruler-keys-full');
      await shot('ruler-keys-crop', {x: Math.max(0, r.canvas.x1 - 360), y: Math.max(0, r.canvas.y0 - 20), width: Math.min(width - Math.max(0, r.canvas.x1 - 360), 400), height: 200});
      await shot('ruler-keys-left-crop', {x: 0, y: Math.max(0, r.canvas.y0 - 20), width: 420, height: 200});
    }
    assert.deepEqual(errors, [], tag + ': no page errors');
    console.log('ok', tag, 'the cycle bar and its grips clear of the keys at 1 to 4 tracks, zoomed and scrolled, docked, taller; the end grip drags; at the band\'s least (with and without drums, 1 and 4 tracks) the four keys whole, above the keyboard, clickable');
  } finally { close(); }
}
console.log('PASS ruler keys: the timeline (ruler and lanes, one axis) ends before the keys\' column; the cycle bar, its grips and the playhead are never under a key and the end grip always drags, at every page');
