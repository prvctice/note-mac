// Getting round a long song in the Tracks band, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), in muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic.
// Trusted pointer and key events only. The owner's report: "When I'm trying to drag something, the timeline doesn't drag
// with it ... And the most zoomed-out it goes only shows me about 15 bars. I never get to see the full song."
//   1. A clip dragged to the lanes' right edge and held there scrolls the view; let go, it lands where the pointer is in
//      the song (bars later than the pointer's travel alone), on the grid. The same at the left edge, back towards bar 1.
//   2. Esc during an edge scroll stops it and leaves the clip where it was.
//   3. A selection box held at the right edge scrolls and selects notes past the first screen.
//   4. Zoom out (⌘−, the slider, ⌘/ctrl-wheel or a trackpad pinch) reaches the whole of a 3-minute song, the song in
//      about 90% of the width; zoom in keeps its maximum.
//   5. "Fit whole song" in the band's ⋯ menu (⌘0 beside it), ⌘0 and a double-click on the slider fit the song.
//   6. All the way out, the ruler's bar numbers stand apart (thinned to every 2, 4, 8… bars) and every one is a bar's.
//   7. Frame time with a 5-minute song of dense notes, all in view, while it plays: the band's frame stays well under a
//      60 fps frame.
//   8. The band's canvas is its box on screen, never more than a webview can hold: a band forced 60,000 px wide (or
//      tall) keeps its backing store within the cap (16,384 device px a side, 16.7 Mpx in all) and still draws.
//
//   node tests/desktop-ui/timeline-nav.mjs [--shots dir]   (needs a build: npm run build)
import assert from 'node:assert/strict';
import {writeFileSync, mkdirSync} from 'node:fs';
import {join} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shots = args.includes('--shots') ? args[args.indexOf('--shots') + 1] : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify, META = 4, CTRL = 2;
const failures = [];
const check = async (name, fn) => {
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
// A 3-minute song at 120 (360 beats, 90 bars): Track 1 one long part of notes on every beat, rising through an octave
// (pitch 60 + beat mod 12), Track 2 two short parts.
const notes = (from, to, every = 1, dur = .5) => { const out = []; for (let b = from; b < to; b += every) out.push({beat: b, duration: dur, midi: 60 + (Math.round(b) % 12), velocity: .7}); return out; };
const SONG = {version: 3, length: 360, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'], kinds: ['midi', 'midi'],
  layers: [{track: 0, span: [0, 360], notes: notes(0, 360)}, {track: 1, span: [8, 16], notes: notes(8, 16, 2, 1)}, {track: 1, span: [48, 56], notes: notes(48, 56, 2, 1)}]};
// A 5-minute song of dense notes (600 beats): sixteenths on Track 1, four-note chords every beat on Track 2.
const DENSE = (() => {
  const a = [], b = [];
  for (let i = 0; i < 2400; i++) a.push({beat: i / 4, duration: .2, midi: 60 + (i * 5) % 24, velocity: .7});
  for (let i = 0; i < 600; i++) for (const m of [48, 52, 55, 59]) b.push({beat: i, duration: .9, midi: m + (i % 4), velocity: .6});
  return {version: 3, length: 600, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'], kinds: ['midi', 'midi'],
    layers: [{track: 0, span: [0, 600], notes: a}, {track: 1, span: [0, 600], notes: b}]};
})();

await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const {regions, parts} = arrangeKit(page);
  const box = () => read(`(b => ({left: b.left, top: b.top, width: b.width, height: b.height}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
  const beatAt = x => read(`__vizi.timeline.hit(${x}, 20)?.beat ?? null`); // canvas px → the song's beat (the ruler's)
  const view = async () => { const c = await box(); return {left: await beatAt(1), right: await beatAt(c.width - 1), width: c.width}; };
  const settled = (test, what) => page.waitFor(`(rs => ${test})(__vizi.looper.regions().filter(r => !r.live))`, {timeout: 8000, what});
  const shot = async name => {
    if (!shots) return;
    const r = await read(`(()=>{const b=document.getElementById('tracks-band').getBoundingClientRect();return {x:0,y:Math.round(b.top),width:innerWidth,height:Math.round(b.height),scale:1}})()`);
    writeFileSync(join(shots, name), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png', clip: r})).data, 'base64'));
  };
  // Press at (x, y), travel to (tx, ty) in steps, hold there `ms` (the pointer still), then `before` (still held) and
  // release.
  async function hold(x, y, tx, ty, ms, before = null, steps = 10) {
    await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y);
    for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', x + (tx - x) * i / steps, y + (ty - y) * i / steps, {held: true}); await sleep(16); }
    const t0 = Date.now(); while (Date.now() - t0 < ms) { await sleep(100); }
    const result = before ? await before() : null;
    await page.mouse('mouseReleased', tx, ty); await sleep(120);
    return result;
  }
  const reset = async (song = SONG) => {
    await fake.send({type: 'loop', action: 'clear'}); await fake.set({tempo: 120, loop: song}); await sleep(900);
    await read(`__vizi.timeline.select(null), __vizi.timeline.zoomTo(1, 0), document.activeElement?.blur?.(), true`); await sleep(100);
    await page.mouse('mouseMoved', 5, 5); // the pointer off the band
  };
  // Scroll the view so `beat` is at the left edge (a wheel on the lanes).
  const scrollTo = async beat => {
    const c = await box();
    for (let i = 0; i < 60; i++) {
      const left = await beatAt(1); if (Math.abs(left - beat) < .3) break;
      const ppb = 200 / ((await beatAt(201)) - left);
      await page.mouse('mouseWheel', c.left + c.width / 2, c.top + c.height - 30, {deltaX: (beat - left) * ppb, deltaY: 0, button: 'none', clickCount: 0}); await sleep(60);
    }
  };

  await sleep(800);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);

  await check('0. a held drag grows a short timeline beyond two additional bars', async () => {
    await reset({...SONG, length: 16, layers: [{track: 1, span: [0, 8], notes: notes(0, 8, 2, 1)}]});
    const c = await box(), [clip] = await regions(), p = (await parts())[clip.layer];
    const before = await view(), y = p.y0 + 6;
    const during = await hold(p.x0 + 30, y, c.left + c.width - 8, y, 1400, view);
    assert.ok(during.right > Math.max(24, before.right + 2), J({before, during}));
    await settled('rs.some(r => r.end > 24)', 'the dropped part extends the song');
    await scrollTo(0);
  });

  await check('1a. a clip held at the right edge scrolls the view and lands where the pointer is in the song', async () => {
    await reset();
    const c = await box(), [clip] = (await regions()).filter(r => r.track === 1), p = (await parts())[clip.layer];
    const before = await view();
    const x = p.x0 + 30, y = p.y0 + 6, grab = (await beatAt(x - c.left)) - clip.start, tx = c.left + c.width - 12;
    const at = await hold(x, y, tx, y, 1800, async () => ({view: await view(), beat: await beatAt(tx - c.left)}));
    assert.ok(at.view.left > before.left + 4, 'the view scrolled right while held: ' + J([before, at.view]));
    const travel = (tx - x) / (c.width / (before.right - before.left)); // beats the pointer's travel alone gives
    await settled(`rs.some(r => r.key === ${clip.key} && r.start !== ${clip.start})`, 'the clip moved');
    const moved = (await regions()).find(r => r.key === clip.key), want = at.beat - grab;
    assert.ok(Math.abs(moved.start - want) <= .5 + 1e-9, 'it lands where the pointer is in the song: ' + moved.start + ' vs ' + want);
    assert.ok(moved.start - clip.start > travel + 3, 'bars later than the travel alone: ' + (moved.start - clip.start) + ' > ' + travel);
    assert.equal(moved.end - moved.start, clip.end - clip.start, 'the same length');
    assert.equal(moved.start, Math.round(moved.start * 4) / 4, 'on the grid');
    await page.key('z', META); await settled(`rs.some(r => r.key === ${clip.key} && r.start === ${clip.start})`, '⌘Z puts it back');
  });

  await check('1b. at the left edge it scrolls back towards bar 1 and lands earlier', async () => {
    await reset();
    await scrollTo(40);
    const c = await box(), clip = (await regions()).find(r => r.track === 1 && r.start === 48), all = await parts(), p = all[clip.layer];
    assert.ok(p, 'the clip at bar 13 is drawn: ' + J({clip, all, view: await view()}));
    const before = await view();
    const x = p.x0 + 30, y = p.y0 + 6, grab = (await beatAt(x - c.left)) - clip.start, tx = c.left + 10;
    const at = await hold(x, y, tx, y, 1500, async () => ({view: await view(), beat: await beatAt(tx - c.left)}));
    assert.ok(at.view.left < before.left - 4, 'the view scrolled left while held: ' + J([before, at.view]));
    await settled(`rs.some(r => r.key === ${clip.key} && r.start !== ${clip.start})`, 'the clip moved');
    const moved = (await regions()).find(r => r.key === clip.key), want = Math.max(0, at.beat - grab);
    assert.ok(Math.abs(moved.start - want) <= .5 + 1e-9, 'it lands where the pointer is in the song: ' + moved.start + ' vs ' + want);
    assert.ok(moved.start < clip.start - 8, 'bars earlier: ' + moved.start);
    // All the way at the start the view stops: held long enough, the left edge reaches bar 1 and stays there.
    await reset(); await scrollTo(4);
    const q = (await parts())[(await regions()).find(r => r.track === 1 && r.start === 8).layer];
    const end = await hold(q.x0 + 30, q.y0 + 6, c.left - 60, q.y0 + 6, 2200, () => view(), 6);
    assert.ok(Math.abs(await beatAt(2)) < 1e-6, 'it stops at the song\'s start: ' + end.left);
    await page.key('z', META); await sleep(300);
  });

  await check('2. Esc during an edge scroll stops it and drops the drag', async () => {
    await reset();
    const c = await box(), [clip] = (await regions()).filter(r => r.track === 1), p = (await parts())[clip.layer];
    const x = p.x0 + 30, y = p.y0 + 6, tx = c.left + c.width - 6;
    await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y);
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', x + (tx - x) * i / 8, y, {held: true}); await sleep(16); }
    await sleep(700);
    await page.key('Escape'); await sleep(100);
    const a = (await view()).left; await sleep(500); const b = (await view()).left;
    assert.ok(a > 1, 'it had scrolled: ' + a);
    assert.equal(b, a, 'Esc stopped the scroll');
    await page.mouse('mouseReleased', tx, y); await sleep(300);
    const after = (await regions()).find(r => r.key === clip.key);
    assert.deepEqual([after.start, after.end], [clip.start, clip.end], 'the clip stays where it was');
  });

  await check('3. a selection box held at the right edge scrolls and selects notes past the first screen', async () => {
    await reset();
    const c = await box(), first = await view();
    // A point on Track 1's part body, clear of notes, strip and edges, near the lane's top (above the high rows' notes).
    const start = await read(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
      for (let y = 40; y < c.height / 2; y += 1) for (let x = 60; x < 200; x += 2) { const h = view.hit(x, y);
        if (h && h.region != null && h.track === 0 && !h.strip && !h.note && !h.edge && !h.loop) return {x: c.left + x, y: c.top + y}; }
      return null; })()`);
    assert.ok(start, 'a press point on the part body');
    const lane = await read(`(() => { const r = __vizi.timeline.rows(0); return r ? {lo: r.y(Math.min(...r.pitches)), hi: r.y(Math.max(...r.pitches))} : null; })()`);
    const bottom = c.top + lane.lo + 6;
    const at = await hold(start.x, start.y, c.left + c.width - 8, bottom, 1600, () => view());
    assert.ok(at.left > first.left + 4, 'the view scrolled while the box was held: ' + J([first, at]));
    const s = await read(`__vizi.timeline.selection()`);
    const beats = await read(`(ids => __vizi.looper.notes(false).filter(n => ids.includes(n.id)).map(n => n.beat))(${J(s.ids)})`);
    assert.equal(s.kind, 'notes', 'notes are selected: ' + J(s.kind));
    assert.ok(Math.max(...beats) > first.right + 2, 'notes past the first screen: up to beat ' + Math.max(...beats) + ' (first screen ended at ' + first.right + ')');
    assert.ok(Math.min(...beats) <= first.left + 3, 'and the ones the box passed stay selected: from beat ' + Math.min(...beats));
    await page.key('Escape');
  });

  await check('4. zoom out reaches the whole 3-minute song (⌘−, the slider, ⌘-wheel, a pinch); zoom in keeps its maximum', async () => {
    await reset();
    const whole = async what => {
      const v = await view(), ppb = v.width / (v.right - v.left), songPx = 360 * ppb;
      assert.ok(v.left === 0 || v.left < 1e-6, what + ': from bar 1 (' + v.left + ')');
      assert.ok(v.right >= 360, what + ': the whole song in view (to beat ' + v.right + ')');
      assert.ok(songPx >= .85 * v.width && songPx <= .95 * v.width, what + ': the song fills about 90% of the width (' + Math.round(songPx / v.width * 100) + '%)');
    };
    for (let i = 0; i < 30; i++) { await page.key('-', META); await sleep(40); }
    await sleep(200); await whole('⌘−');
    const range = await read(`__vizi.timeline.zoomRange`);
    assert.ok(range.min < .25, 'past the old limit of 16 bars: ' + range.min);
    assert.equal(await read(`document.querySelector('.tracks-zoom-slider').value`), '0', 'the slider at its end');
    // The slider: the middle of its travel is between (log), its end the whole song.
    await read(`__vizi.timeline.zoomTo(1, 0), true`); await sleep(100);
    await read(`(s => { s.value = '500'; s.dispatchEvent(new Event('input', {bubbles: true})); return true; })(document.querySelector('.tracks-zoom-slider'))`); await sleep(100);
    const mid = await read(`__vizi.timeline.zoom`), {min, max} = range;
    assert.ok(Math.abs(Math.log(mid / min) / Math.log(max / min) - .5) < .01, 'the slider\'s middle is the log middle: ' + mid);
    await read(`(s => { s.value = '0'; s.dispatchEvent(new Event('input', {bubbles: true})); return true; })(document.querySelector('.tracks-zoom-slider'))`); await sleep(150);
    await whole('the slider');
    // ⌘-wheel (and a trackpad pinch, which arrives as a ctrl-wheel), anchored at the pointer.
    await read(`__vizi.timeline.zoomTo(1, 0), true`); await sleep(100);
    const c = await box();
    for (let i = 0; i < 40; i++) { await page.mouse('mouseWheel', c.left + 20, c.top + c.height - 30, {deltaX: 0, deltaY: 60, modifiers: i % 2 ? META : CTRL, button: 'none', clickCount: 0}); await sleep(15); }
    await sleep(150); await whole('⌘/ctrl-wheel');
    // Safari's pinch (gesture events, as the app's WebKit sends them).
    await read(`__vizi.timeline.zoomTo(1, 0), true`); await sleep(100);
    await read(`(() => { const c = document.querySelector('.note-timeline-canvas'); const g = (type, scale) => { const e = new Event(type, {cancelable: true}); e.scale = scale; c.dispatchEvent(e); };
      g('gesturestart', 1); for (let s = 1; s > .002; s *= .8) g('gesturechange', s); g('gestureend', .002); return true; })()`);
    await sleep(150); await whole('a pinch');
    for (let i = 0; i < 40; i++) { await page.key('=', META); await sleep(20); }
    assert.equal(await read(`__vizi.timeline.zoom`), 4, 'zoom in keeps its maximum');
    if (shots) { for (let i = 0; i < 30; i++) { await page.key('-', META); await sleep(20); } await sleep(400); await shot('full-zoom-out-3min.png'); }
  });

  await check('5. Fit whole song: the ⋯ menu item (⌘0 beside it), ⌘0, and a double-click on the zoom slider', async () => {
    const fits = async what => {
      const v = await view();
      assert.ok(v.left < 1e-6 && v.right >= 360 && v.right < 400, what + ': the song fits (' + J(v) + ')');
    };
    await reset();
    await page.clickOn('#tracks-band .tracks-song'); await sleep(250);
    const item = await read(`(() => { const b = document.querySelector('.kit-pop [role=menu] [role=menuitem][data-label="Fit whole song"]');
      if (!b) return null; const r = b.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2, hint: b.getAttribute('aria-keyshortcuts')}; })()`);
    assert.ok(item, 'the band\'s Song Menu has Fit whole song');
    assert.equal(item.hint, '⌘0', 'with its shortcut beside it');
    await page.click(item.x, item.y); await sleep(250);
    await fits('the menu item');
    await reset(); await page.key('0', META); await sleep(250); await fits('⌘0');
    await reset();
    const s = await page.box('.tracks-zoom-slider');
    await page.mouse('mouseMoved', s.x, s.y);
    await page.mouse('mousePressed', s.x, s.y, {clickCount: 1}); await page.mouse('mouseReleased', s.x, s.y, {clickCount: 1});
    await page.mouse('mousePressed', s.x, s.y, {clickCount: 2}); await page.mouse('mouseReleased', s.x, s.y, {clickCount: 2});
    await sleep(250); await fits('a double-click on the slider');
    assert.equal(await read(`document.querySelector('.tracks-zoom-slider').value`), await read(`(() => { const {min, max} = __vizi.timeline.zoomRange; return String(Math.round(Math.log(__vizi.timeline.zoom / min) / Math.log(max / min) * 1000)); })()`), 'the slider shows the fit');
  });

  await check('6. all the way out, the ruler\'s bar numbers stand apart, each on a bar', async () => {
    // What the band's canvas writes in the ruler's row (bar numbers sit at RULER − 8 = 28), in its last frame (each
    // frame starts with a clearRect of the whole canvas).
    await read(`(() => { const C = CanvasRenderingContext2D.prototype, fill = C.fillText, clear = C.clearRect; window.__labels = null;
      C.clearRect = function (...a) { if (window.__labels && this.canvas.classList.contains('note-timeline-canvas')) window.__labels = []; return clear.apply(this, a); };
      C.fillText = function (text, x, y, ...rest) { if (window.__labels && this.canvas.classList.contains('note-timeline-canvas') && Math.abs(y - 28) < .5) window.__labels.push({text: String(text), x, w: this.measureText(String(text)).width}); return fill.call(this, text, x, y, ...rest); };
      return true; })()`);
    for (const [song, what] of [[SONG, '3 minutes'], [{...SONG, length: 4096, layers: [{track: 0, span: [0, 4096], notes: notes(0, 4096, 16)}]}, 'the longest song (4,096 beats: an hour at 68)']]) {
      await reset(song);
      for (let i = 0; i < 40; i++) { await page.key('-', META); await sleep(15); }
      await sleep(200);
      await read(`(window.__labels = [], __vizi.timeline.zoomBy(1.000001), true)`); await sleep(150);
      const labels = await read(`(() => { const l = window.__labels; window.__labels = null; return l; })()`);
      const end = song.length;
      assert.ok(labels.length >= 4, what + ': bar numbers are drawn: ' + labels.length);
      labels.sort((a, b) => a.x - b.x);
      for (let i = 1; i < labels.length; i++) assert.ok(labels[i].x >= labels[i - 1].x + labels[i - 1].w + 6, what + ': ' + labels[i - 1].text + ' and ' + labels[i].text + ' overlap');
      const v = await view();
      assert.ok(v.right >= end, what + ': the whole song in view');
      // Every 1, 2, 4… bars: the numbers step evenly by a power of two.
      const steps = new Set(labels.slice(1).map((l, i) => +l.text - +labels[i].text));
      assert.equal(steps.size, 1, what + ': an even step: ' + [...steps]);
      const step = [...steps][0]; assert.ok((step & (step - 1)) === 0, what + ': a power of two: ' + step);
    }
  });

  await check('7. a 5-minute song of dense notes, all in view, plays at 60 fps (the band\'s frame)', async () => {
    await reset(DENSE);
    for (let i = 0; i < 30; i++) { await page.key('-', META); await sleep(10); }
    await sleep(200);
    const v = await view();
    assert.ok(v.right >= 600, 'the whole song in view: ' + J({v, zoom: await read(`__vizi.timeline.zoom`), range: await read(`__vizi.timeline.zoomRange`), length: await read(`__vizi.looper.length`)}));
    // Time the band's own frame callbacks (the timeline's frame loop: the one that runs edgeScroll).
    await read(`(() => { const raf = window.requestAnimationFrame.bind(window); window.__frames = [];
      window.requestAnimationFrame = cb => raf(t => { const s = performance.now(); try { cb(t); } finally { if (String(cb).includes('edgeScroll')) window.__frames.push(performance.now() - s); } });
      return true; })()`);
    await read(`document.activeElement && document.activeElement.blur(), true`);
    await fake.send({type: 'loop', action: 'play'}); await sleep(2500);
    await fake.send({type: 'loop', action: 'stop'});
    const frames = await read(`window.__frames.slice()`);
    assert.ok(frames.length > 30, 'the band drew while it played: ' + frames.length + ' frames');
    frames.sort((a, b) => a - b);
    const p50 = frames[frames.length >> 1], p95 = frames[Math.floor(frames.length * .95)], max = frames[frames.length - 1];
    console.log('   frame ms (band, ' + frames.length + ' frames, 4,800 notes): p50 ' + p50.toFixed(2) + ' · p95 ' + p95.toFixed(2) + ' · max ' + max.toFixed(2));
    assert.ok(p95 < 8, 'p95 under half a 60 fps frame: ' + p95.toFixed(2) + ' ms');
  });

  await check('8. the band\'s canvas stays within the backing-store cap however big its box is', async () => {
    const size = () => read(`(c => ({w: c.width, h: c.height, css: c.getBoundingClientRect().width}))(document.querySelector('.note-timeline-canvas'))`);
    const before = await size();
    assert.ok(before.w > 0 && before.h > 0, 'drawn before: ' + J(before));
    for (const [w, h] of [['60000px', null], [null, '60000px'], ['30000px', '30000px']]) {
      await read(`(h => { h.style.position = 'fixed'; h.style.left = '0'; h.style.top = '0'; h.style.width = ${J(w || '')}; h.style.height = ${J(h || '')}; return true; })(document.querySelector('.note-timeline-canvas').parentElement)`);
      await sleep(400);
      const big = await size();
      assert.ok(big.w <= 16384 && big.h <= 16384 && big.w * big.h <= 16777216, 'capped: ' + J({w, h, big}));
      assert.ok(big.w > 0 && big.h > 0, 'still a canvas: ' + J(big));
    }
    await read(`(h => { for (const k of ['position', 'left', 'top', 'width', 'height']) h.style[k] = ''; return true; })(document.querySelector('.note-timeline-canvas').parentElement)`);
    await sleep(400);
    assert.deepEqual(await size(), before, 'back to its box');
  });

  if (shots) {
    // Mid-drag at the right edge: a clip held there, the view scrolling under it.
    await reset();
    const c = await box(), [clip] = (await regions()).filter(r => r.track === 1), p = (await parts())[clip.layer];
    await hold(p.x0 + 30, p.y0 + 6, c.left + c.width - 12, p.y0 + 6, 1200, () => shot('mid-drag-at-edge.png'));
    await page.key('Escape');
  }

  if (errors.length) failures.push('page errors: ' + errors.join('; '));
  if (failures.length) { console.log(J({accepted: false, failures})); process.exitCode = 1; }
  else console.log(J({accepted: true}));
});
