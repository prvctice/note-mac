// The scene's opening in motion (src/ui/frame-motion.ts, instrument-frame.css, side-panel.css), on the real desktop page
// and the fake desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound, no mic.
//   - The side panel opening: the opening's edge travels over 400 ms (never a snap), the casing rides in with it from the
//     left, its contents fade in and rise; every frame the scene canvas's visible part is the rim's opening.
//   - Closing: the contents fade out first (120 ms), then the casing and the opening travel back; then it unmounts.
//   - The Tracks band: the canvas follows the rim as it slides (the old clip-path smoothness, back).
//   - No WebGL thrash: the canvas's drawing buffer is resized at most twice a transition, no context is lost or made.
//   node tests/desktop-ui/frame-motion.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const CANVAS = '#passage-canvas';
await withDesktopPage(async ({page, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const rest = () => page.waitFor(`(s => s.getPropertyValue('--scene-l-now') === s.getPropertyValue('--scene-l-to') && s.getPropertyValue('--visual-bottom-now') === s.getPropertyValue('--visual-bottom-to'))(getComputedStyle(document.body)) && !document.querySelector('#side-panel.side-leaving') && !document.body.style.getPropertyValue('--canvas-l') && !document.body.style.getPropertyValue('--canvas-b')`, {what: 'the opening at rest', timeout: 4000});
  await page.waitFor(`document.querySelector(${JSON.stringify(CANVAS)})?.getBoundingClientRect().width > 0`, {what: 'the scene on screen'});
  await sleep(1500);
  // Count every resize of the scene canvas's drawing buffer and every lost or new WebGL context from here on.
  await read(`(() => {
    const c = document.querySelector(${JSON.stringify(CANVAS)}); window.__sizes = 0; window.__lost = 0; window.__made = 0;
    for (const name of ['width', 'height']) { const d = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, name);
      Object.defineProperty(c, name, {get() { return d.get.call(this); }, set(v) { if (d.get.call(this) !== v) window.__sizes++; d.set.call(this, v); }, configurable: true}); }
    for (const x of document.querySelectorAll('canvas')) x.addEventListener('webglcontextlost', () => window.__lost++);
    const seen = new WeakSet(), get = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (...a) { const g = get.apply(this, a); if (g && /webgl/.test(a[0]) && !seen.has(g) && this.__counted) window.__made++; if (g) { seen.add(g); this.__counted = true; } return g; };
    return true; })()`);
  /** Run `action` and record, each frame for `ms`: the rim, the canvas's visible part, the casing and its contents. */
  const film = (action, ms = 900) => read(`new Promise(done => {
    const frames = [], t0 = performance.now(), c = document.querySelector(${JSON.stringify(CANVAS)});
    const box = r => [r.left, r.top, r.right, r.bottom].map(v => Math.round(v * 10) / 10);
    // A length may print in exponent form (1.42109e-14px: a calc's rounding under the title strip).
    const visible = () => { const r = c.getBoundingClientRect(), s = getComputedStyle(c), x = parseFloat(s.getPropertyValue('--hold-x')) || 0, y = parseFloat(s.getPropertyValue('--hold-y')) || 0;
      const m = /inset\\(([-\\d.e+]+)px(?: ([-\\d.e+]+)px)?/.exec(s.clipPath), top = m ? +m[1] : 0, side = m ? +(m[2] ?? m[1]) : 0;
      return box({left: r.left + side, top: r.top + top, right: r.right - side, bottom: r.bottom - top}); };
    const tick = () => { const t = performance.now() - t0, p = document.getElementById('side-panel'), body = document.querySelector('#side-panel .kit-shell > .body');   // the casing's contents (the kit shell's body)
      frames.push({t: Math.round(t), rim: box(document.getElementById('instrument-rim').getBoundingClientRect()), canvas: visible(),
        panel: p && !p.hidden ? box(p.getBoundingClientRect()) : null, contents: body ? +getComputedStyle(body).opacity : null, mounted: !!document.querySelector('#side-panel .dm')});
      if (t < ${ms}) requestAnimationFrame(tick); else done(frames); };
    (${action})(); requestAnimationFrame(tick); })`);
  const near = (a, b, d = 2) => a.every((v, i) => Math.abs(v - b[i]) <= d);
  const follows = (frames, what) => {
    for (const f of frames) assert.ok(near(f.canvas, f.rim), `${what}: at ${f.t} ms the canvas shows ${f.canvas} where the opening is ${f.rim}`);
  };

  // ---- Opening the side panel: the edge travels, the casing rides in, the contents fade in.
  const sizes0 = await read('window.__sizes');
  const open = await film(`() => document.getElementById('drums-toggle').click()`);
  const lefts = [...new Set(open.map(f => f.rim[0]))];
  assert.ok(lefts.length >= 6, 'the opening\'s edge travels over several frames, never a snap: ' + lefts.length + ' positions');
  const end = open.at(-1).rim[0], mid = open.find(f => f.t >= 150 && f.t <= 300);
  assert.ok(mid && mid.rim[0] > 14 + 2 && mid.rim[0] < end - 2, 'halfway, the edge is between: ' + mid?.rim[0]);
  assert.ok(open.filter(f => f.t > 250 && f.t < 380).every(f => f.rim[0] < end - .5), 'still travelling at 380 ms (400 ms in all)');
  assert.ok(mid.panel && Math.abs(mid.panel[2] - (mid.rim[0] - 14)) <= 2, 'the casing\'s right edge rides with the opening, a gutter before it');
  const early = open.find(f => f.t > 30 && f.t < 120);
  assert.ok(early && early.contents < .2, 'the contents wait (160 ms) before they fade in: ' + early?.contents);
  assert.equal(open.at(-1).contents, 1);
  follows(open, 'opening');
  await rest();
  const sizesOpen = (await read('window.__sizes')) - sizes0;
  assert.ok(sizesOpen <= 4, 'the canvas resized ' + sizesOpen + ' times (width and height once each at most), not every frame');
  ok(`the panel opens over 400 ms (${lefts.length} edge positions); the casing rides in; contents fade in from 160 ms; the canvas follows the rim with ${sizesOpen} buffer writes`);

  // ---- Closing: contents first, then the travel; unmounted after.
  const sizes1 = await read('window.__sizes');
  const close = await film(`() => document.getElementById('drums-toggle').click()`);
  const fade = close.find(f => f.t >= 60 && f.t <= 110);
  assert.ok(fade && fade.rim[0] === close[0].rim[0], 'for the first 120 ms the opening stays: the contents fade first');
  assert.ok(fade.contents < 1 && fade.mounted, 'the contents are fading, the panel still mounted');
  const travel = [...new Set(close.map(f => f.rim[0]))];
  assert.ok(travel.length >= 6, 'then the opening travels back: ' + travel.length + ' positions');
  assert.equal(close.at(-1).rim[0], 14, 'whole again');
  assert.equal(close.at(-1).mounted, false, 'and the panel unmounted at the end');
  follows(close, 'closing');
  await rest();
  assert.ok((await read('window.__sizes')) - sizes1 <= 4, 'closing resizes the canvas at most once');
  ok('closing: the contents fade out, then the casing and the opening travel back together, then it unmounts');

  // ---- Tracks: the canvas follows the rim as the band slides (a regression of the split view: it jumped).
  const sizes2 = await read('window.__sizes');
  const tracks = await film(`() => document.getElementById('tracks-toggle').click()`);
  const bottoms = [...new Set(tracks.map(f => f.rim[3]))];
  assert.ok(bottoms.length >= 6, 'the band slides: ' + bottoms.length + ' positions');
  follows(tracks, 'Tracks opening');
  await rest();
  const back = await film(`() => document.getElementById('tracks-toggle').click()`);
  follows(back, 'Tracks closing');
  await rest();
  assert.ok((await read('window.__sizes')) - sizes2 <= 8, 'Tracks open and closed: a resize or two each');
  ok('Tracks opens and closes with the scene canvas following the rim every frame');

  // ---- A panel swapped away cannot handle input during the 120 ms fade.
  await read(`__vizi.sidePanel.show('sound'), true`);
  await rest();
  const swap = await read(`(() => {
    const p = document.getElementById('side-panel');
    __vizi.sidePanel.show('play');
    const leaving = [p.dataset.panel, p.inert];
    __vizi.sidePanel.show('sound');
    return [...leaving, p.dataset.panel, p.inert];
  })()`);
  assert.deepEqual(swap, ['sound', true, 'sound', false]);
  await sleep(180);
  assert.deepEqual(await read(`(p => [p.dataset.panel, p.inert])(document.getElementById('side-panel'))`), ['sound', false]);
  await read(`__vizi.sidePanel.show('play'), true`);
  await rest();
  assert.deepEqual(await read(`(p => [p.dataset.panel, p.inert, p.contains(document.activeElement)])(document.getElementById('side-panel'))`), ['play', false, true]);
  await read(`__vizi.sidePanel.close('play'), true`);
  await rest();
  ok('an outgoing panel is inert immediately and an interrupted swap releases the intended controls');

  // ---- Toggling quickly: reversed mid-travel, it ends whole and at rest; no context lost or made.
  for (let i = 0; i < 6; i++) { await read(`document.getElementById('drums-toggle').click(), true`); await sleep(90); }
  await sleep(200); await rest();
  const st = await read(`(s => s.docked ? 'docked' : s.floating.length ? 'floating' : 'closed')(__vizi.sidePanel.state)`);
  const rim = await read(`(r => [r.left, r.right])(document.getElementById('instrument-rim').getBoundingClientRect())`);
  const cv = await read(`(r => [r.left, r.right])(document.querySelector(${JSON.stringify(CANVAS)}).getBoundingClientRect())`);
  assert.equal(st, 'closed'); assert.deepEqual(cv, rim, 'at rest the canvas is the opening');
  assert.deepEqual(await read(`[window.__lost, window.__made]`), [0, 0], 'no WebGL context lost or made');
  ok('six quick toggles end at rest, the canvas the opening; no WebGL context lost or made');
  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS frame motion: the side panel and Tracks travel, the canvas follows the rim, no WebGL thrash');
