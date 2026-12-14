// The band's height (docs/ui-pass/DIRECTION.md, The band's height; src/ui/tracks-height.ts; styles/instrument-tokens.css),
// headless on the real desktop page and the fake desktop host (muted, no app window), at every real page
// (tests/lib/page-sizes.mjs), with a four-track song and its Drums lane:
//   - The handle: the band's top edge, a separator in the rail's air over the ruler (at least 8 px to hit, none of the
//     lanes' room), focusable; shown while the band is open, gone while it is closed and under 960 wide.
//   - Untouched, the band is the automatic height (nothing stored).
//   - Dragged up past the top: the band stops at its most (the scene keeps 160; with the Mixer docked the row keeps 280,
//     the panel's body 150 with its short form and More cue); the keys keep their height; every lane at least 64, whole,
//     the headers aligned with the lanes (during the drag too).
//   - Dragged down past the bottom: the larger of the ruler, one lane and the Drums lane (148 on the desktop) and what the
//     right column's four keys need with the band's air (162 on the desktop: 4 − 8 + 4 × 40 + 6), so 162 with or without
//     the Drums lane; the four lanes scroll a whole lane at a time under the wheel, the headers with them; the armed lane
//     is scrolled into view.
//   - Kept: note.tracks-height.v1 holds the height; a reload shows it from the first frame (no jump).
//   - The keys: arrows step it only while the handle has focus (8, ⇧ a lane), Home its least, End its most.
//   - A double-click goes back to the automatic height, easing (between the two halfway), and forgets the stored one.
//   - The window resized: the height is held to the new limits live, and given back when the window grows again.
//   - The band closed and opened again keeps the height; the Drums lane off leaves the least at the keys' 162 (the ruler
//     and one lane alone would be 110); two tracks keep their divider.
//   - At the 1440 × 900 window: the website's page (two tracks) drags too.
//   - No page errors.
//   node tests/desktop-ui/band-resize.mjs [--only 1440x900]      (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName, under} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2), only = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const KEY = 'note.tracks-height.v1', SHIFT = 8;
const four = {version: 6, length: 16, tracks: 4, muted: [false, false, false, false], soloed: [false, false, false, false], quantize: [0, 0, 0, 0],
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'],
  layers: [0, 1, 2, 3].map(t => ({track: t, notes: Array.from({length: 8}, (_, i) => ({id: t * 100 + i + 1, beat: i * 2, duration: 1.5, midi: 60 + i - t * 5, velocity: .7}))}))};

// The limits and the frame as they stand.
const STATE = `(() => { const s = getComputedStyle(document.body), n = v => Math.round(parseFloat(s.getPropertyValue(v)) * 10) / 10;
  const r = sel => { const e = document.querySelector(sel); if (!e) return null; const b = e.getBoundingClientRect(); return b.width || b.height ? {x: b.left, y: b.top, w: b.width, h: b.height, b: b.bottom} : null; };
  const handle = document.getElementById('tracks-resize');
  return {least: n('--tracks-least'), most: n('--tracks-most'), auto: n('--tracks-auto-h'), now: n('--tracks-band-h'), sized: document.body.classList.contains('tracks-sized'),
    band: r('#tracks-band'), rail: r('#instrument-rail'), keys: r('#keyboard'), rim: r('#instrument-rim'), body: document.body.classList.contains('side-open') ? r('#side-panel .kit-shell > .body') : null,
    short: !!document.querySelector('#side-panel .kit-shell.short'), more: !!document.querySelector('#side-panel .kit-shell .kit-more:not([hidden])'),
    handle: r('#tracks-resize'), hidden: handle.hidden, role: handle.getAttribute('role'), tab: handle.tabIndex, aria: [handle.getAttribute('aria-valuemin'), handle.getAttribute('aria-valuemax'), handle.getAttribute('aria-valuenow')].map(Number),
    ruler: r('#tracks-band .tracks-well'), stored: localStorage.getItem(${J(KEY)}), lanes: __vizi.timeline.lanes};
})()`;
// The headers stand on the lanes: each shown header's top and height against the lanes' own (the model's), the offset applied.
const ALIGN = `(() => { const L = __vizi.timeline.lanes, view = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect();
  const heads = [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(h => h.getBoundingClientRect());
  let top = 0, worst = 0;
  heads.forEach((b, i) => { worst = Math.max(worst, Math.abs(b.top - view.top - (top - L.offset)), Math.abs(b.height - L.heights[i])); top += L.heights[i] + 8; });
  return {worst: Math.round(worst * 10) / 10, n: heads.length, L}; })()`;
// Whole lanes: every track lane wholly in the lanes' view or wholly out of it, at least one seen.
const WHOLE = `(() => { const v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect();
  return [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(h => { const r = h.getBoundingClientRect(); const inside = r.top >= v.top - 1 && r.bottom <= v.bottom + 1, outside = r.bottom <= v.top + 1 || r.top >= v.bottom - 1;
    return {track: +h.dataset.track, whole: inside || outside, seen: inside}; }); })()`;
const near = (a, b, d = 1.5) => Math.abs(a - b) <= d;
// The band's least (instrument-tokens.css --tracks-least): the ruler (36), one lane (64) and the Drums lane (38) with the
// band's air, or the right column of four 40 px keys from 8 above the top air with the foot air, whichever is larger.
const leastOf = (padT, padB, drums) => Math.max(padT + padB + 36 + 64 + (drums ? 38 : 0), padT - 8 + 4 * 40 + padB);

const pages = DESKTOP_PAGES.filter(p => !only || p.window === only);
for (const pg of pages) {
  const {width, height} = pg, tag = windowName(pg);
  const launched = await launch({root: ROOT, width, height}), {page, close} = launched;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e), state = () => read(STATE);
  // A drag on the handle by a person's pointer: pressed at its middle, moved in steps (one a frame), let go.
  const drag = async (dy, {release = true, x = null} = {}) => {
    const h = await page.box('#tracks-resize'), px = x ?? h.x + 120;
    await page.mouse('mouseMoved', px, h.y); await page.mouse('mousePressed', px, h.y);
    const steps = Math.max(1, Math.ceil(Math.abs(dy) / 24));
    for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', px, h.y + dy * i / steps, {held: true}); await sleep(20); }
    await sleep(120);
    if (release) { await page.mouse('mouseReleased', px, h.y + dy); await sleep(150); await page.mouse('mouseMoved', 4, 4); await sleep(450); }
    return {x: px, y: h.y + dy};
  };
  const aligned = async what => { const a = await read(ALIGN); assert.ok(a.worst <= 1.5, `${tag} ${what}: the headers stand on the lanes: ${J(a)}`); return a; };
  const wholeLanes = async what => {
    const w = await read(WHOLE), s = await state();
    assert.ok(w.every(l => l.whole) && w.some(l => l.seen), `${tag} ${what}: whole lanes only: ${J(w)}`);
    assert.ok(s.lanes.heights.every(h => h >= 63.5), `${tag} ${what}: no lane under --lane-min: ${J(s.lanes)}`);
  };
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    // Every frame from the page's first: the band's height while it is open (a kept height must show from the start).
    await page.send('Page.addScriptToEvaluateOnNewDocument', {source: `window.__bandFrames = []; (function f() { const b = document.getElementById('tracks-band');
      if (b && document.body.classList.contains('tracks-open') && __bandFrames.length < 600) __bandFrames.push(Math.round(b.getBoundingClientRect().height)); requestAnimationFrame(f); })();`});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(900);
    await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem('note.side-panel-width.v1'), localStorage.removeItem(${J(KEY)}), true)`); await sleep(500);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    await fake.set({tempo: 100, loop: four}); await page.waitFor(`__vizi.timeline.lanes.heights.length === 4`, {what: tag + ' four lanes'}); await sleep(400);
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await page.waitFor(`document.body.classList.contains('tracks-drums')`, {what: tag + ' the Drums lane'}); await sleep(1100);

    // ---- The handle, untouched.
    const s0 = await state();
    assert.ok(!s0.sized && s0.stored == null && near(s0.now, s0.auto, .2) && near(s0.band.h, s0.auto), `${tag}: untouched, the automatic height: ${J(s0)}`);
    assert.equal(s0.least, leastOf(4, 6, true), `${tag}: the least is the ruler, one lane and the Drums lane, or the right column's keys, with the band's air`);
    const wantMost = Math.max(s0.auto, under(pg) - 6 - 64 - s0.keys.h - 160);
    assert.ok(near(s0.most, wantMost), `${tag}: the most leaves the scene 160 (${Math.round(wantMost)}): ${s0.most}`);
    assert.ok(!s0.hidden && s0.handle && s0.handle.h >= 8 && s0.role === 'separator' && s0.tab === 0, `${tag}: the handle is shown, a focusable separator, at least 8 px to hit: ${J(s0.handle)}`);
    assert.ok(s0.handle.y < s0.band.y && s0.handle.b <= s0.band.y + 4.5 && s0.handle.b <= s0.ruler.y + .5, `${tag}: the handle sits on the band's top edge, in the air over the ruler: ${J({handle: s0.handle, band: s0.band, well: s0.ruler})}`);
    assert.ok([s0.least, s0.most, s0.now].every((v, i) => near(s0.aria[i], v, 1)), `${tag}: the handle's values: ${J(s0.aria)}`);

    // ---- Dragged up past the top: the most; the keys stay; whole lanes, aligned (mid-drag too).
    const mid = await drag(-60, {release: false});
    await aligned('mid-drag');
    const sm = await state();
    assert.ok(near(sm.now, Math.min(s0.most, s0.now + 60), 2) && sm.handle && (sm.now >= s0.most - 1 || near(sm.handle.y + sm.handle.h / 2, mid.y, 3)), `${tag} mid-drag: the band follows the pointer at once: ${J({now: sm.now, was: s0.now, handle: sm.handle, pointer: mid.y})}`);
    for (let y = mid.y; y > -40; y -= 24) { await page.mouse('mouseMoved', mid.x, y, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', mid.x, -40); await sleep(150); await page.mouse('mouseMoved', 4, 4); await sleep(450);
    const s1 = await state();
    assert.ok(s1.sized && near(s1.now, s0.most, 1) && near(s1.band.h, s0.most, 1), `${tag} dragged to the top: the band stops at its most (${s0.most}): ${s1.now}`);
    assert.ok(s1.rim.h >= 160 - 1, `${tag} dragged to the top: the scene keeps 160: ${J(s1.rim)}`);
    assert.ok(near(s1.keys.h, s0.keys.h, .5), `${tag} dragged: the keys keep their height`);
    assert.ok(near(+s1.stored, s0.most, 1), `${tag}: the height is kept: ${s1.stored}`);
    await aligned('tall'); await wholeLanes('tall');

    // ---- Dragged down past the bottom: the ruler, one lane and the Drums lane; the lanes scroll whole.
    await drag(height);
    const s2 = await state();
    assert.ok(near(s2.now, s0.least, .5) && near(s2.band.h, s0.least, 1), `${tag} dragged to the bottom: ${s0.least}: ${s2.now}`);
    assert.ok(s2.lanes.max > 0 && s2.lanes.heights.every(h => h >= 63.5), `${tag} short: the four lanes scroll, none under 64: ${J(s2.lanes)}`);
    assert.equal((await read(WHOLE)).filter(l => l.seen).length, 1, `${tag} short: one whole lane in view`);
    assert.equal(s2.stored, String(s0.least), `${tag} short: kept`);
    await aligned('short'); await wholeLanes('short');
    const lanesBox = await read(`(r => ({x: r.left + r.width / 2, y: r.top + 36 + 20}))(document.querySelector('#tracks-band .tracks-well').getBoundingClientRect())`);
    await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: lanesBox.x, y: lanesBox.y, deltaX: 0, deltaY: 60}); await sleep(450);
    const s3 = await state();
    assert.ok(near(s3.lanes.offset, s2.lanes.offset + s2.lanes.heights[0] + 8, 1), `${tag} short: a wheel scrolls one lane: ${J([s2.lanes, s3.lanes])}`);
    await aligned('short, scrolled'); await wholeLanes('short, scrolled');
    await read(`__vizi.looper.arm(3), true`); await page.waitFor(`__vizi.looper.armed === 3`); await sleep(600);
    assert.ok((await read(WHOLE)).find(l => l.track === 3)?.seen, `${tag} short: Track 4 armed is scrolled into view`);
    await aligned('short, Track 4 armed');
    await read(`__vizi.looper.arm(0), true`); await sleep(500);

    // ---- The keys: only while the handle has focus.
    await read(`document.activeElement?.blur?.(), document.body.focus(), true`);
    await page.key('ArrowUp'); await sleep(450);
    assert.ok(near((await state()).now, s0.least, .5), `${tag}: ↑ with the handle not focused does nothing to the height`);
    await read(`document.getElementById('tracks-resize').focus(), true`);
    await page.key('ArrowUp'); await page.key('ArrowUp'); await sleep(600);
    assert.ok(near((await state()).now, s0.least + 16, .5), `${tag}: ↑ ↑ on the focused handle: 8 px each`);
    await page.key('ArrowUp', SHIFT); await sleep(600);
    assert.ok(near((await state()).now, Math.min(s0.most, s0.least + 16 + 72), .5), `${tag}: ⇧↑: a lane`);
    await page.key('End'); await sleep(600);
    assert.ok(near((await state()).now, s0.most, 1), `${tag}: End: the most`);
    await page.key('Home'); await sleep(600);
    assert.ok(near((await state()).now, s0.least, .5), `${tag}: Home: the least`);
    await page.key('ArrowDown'); await sleep(500);
    assert.ok(near((await state()).now, s0.least, .5), `${tag}: ↓ at the least stays`);
    assert.equal(await read(`__vizi.looper.notes().length`), 32, `${tag}: the keys stepped the height, never the notes`);

    // ---- Kept across a reload: shown from the first frame.
    await page.key('End'); await sleep(600);
    const kept = (await state()).now;
    await fake.boot({scene: 'cloud'}); await sleep(1200);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) throw Error(tag + ': the band reopens on launch (its kept state)');
    const r0 = await state(), frames = await read(`__bandFrames`);
    assert.ok(r0.sized && r0.stored === String(Math.round(kept)), `${tag} reloaded: the kept height is given back: ${J(r0)}`);
    // A new song (one track, no drums) on launch: the height held to its limits (the same most less nothing; the least without drums).
    assert.ok(near(r0.now, Math.min(Math.max(kept, r0.least), r0.most), 1), `${tag} reloaded: the band at the kept height held to the limits: ${J({now: r0.now, kept, least: r0.least, most: r0.most})}`);
    assert.ok(frames.length > 3 && frames.every(f => near(f, frames.at(-1), 1)), `${tag} reloaded: no jump from the first frame: ${J(frames.slice(0, 12))} … ${frames.length}`);
    await fake.set({tempo: 100, loop: four}); await page.waitFor(`__vizi.timeline.lanes.heights.length === 4`); await sleep(300);
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await page.waitFor(`document.body.classList.contains('tracks-drums')`); await sleep(900);

    // ---- The window resized: held to the new limits live, given back after.
    await page.send('Emulation.setDeviceMetricsOverride', {width, height: height - 140, deviceScaleFactor: 1, mobile: false}); await sleep(900);
    const w1 = await state();
    assert.ok(w1.now <= w1.most + .5 && w1.now >= w1.least - .5 && (w1.rim.h >= 160 - 1 || w1.now <= w1.auto + .5) && near(w1.band.h, w1.now, 1), `${tag} the window 140 shorter: held to its limits, the scene keeps 160 (or the band is no taller than the automatic one): ${J({now: w1.now, least: w1.least, most: w1.most, auto: w1.auto, rim: w1.rim})}`);
    assert.equal(w1.stored, String(Math.round(kept)), `${tag} the window shorter: the kept height is not overwritten`);
    await aligned('window shorter'); await wholeLanes('window shorter');
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false}); await sleep(900);
    assert.ok(near((await state()).now, kept, 1), `${tag} the window back: the kept height again`);
    // Under 960 wide (the website's narrow pages): the rule does not apply, the handle is gone.
    await page.send('Emulation.setDeviceMetricsOverride', {width: 900, height, deviceScaleFactor: 1, mobile: false}); await sleep(900);
    const narrow = await state();
    assert.ok(narrow.hidden && !narrow.handle && near(narrow.now, narrow.auto, .5), `${tag} 900 wide: no handle, the automatic height: ${J({now: narrow.now, auto: narrow.auto, hidden: narrow.hidden})}`);
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false}); await sleep(900);

    // ---- A double-click: back to the automatic height, easing; the kept height forgotten.
    const from = (await state()).now, hb = await page.box('#tracks-resize');
    await page.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: hb.x + 120, y: hb.y, button: 'none'});
    for (const clickCount of [1, 2]) {
      await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: hb.x + 120, y: hb.y, button: 'left', buttons: 1, clickCount});
      await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: hb.x + 120, y: hb.y, button: 'left', buttons: 0, clickCount});
    }
    await sleep(140);
    const midway = await read(`Math.round(document.getElementById('tracks-band').getBoundingClientRect().height)`);
    await sleep(800);
    const d1 = await state();
    assert.ok(!d1.sized && d1.stored == null && near(d1.band.h, d1.auto, 1), `${tag} double-click: the automatic height, nothing kept: ${J({sized: d1.sized, stored: d1.stored, band: d1.band.h, auto: d1.auto})}`);
    if (Math.abs(from - d1.auto) > 16) assert.ok(Math.min(from, d1.auto) + 2 < midway && midway < Math.max(from, d1.auto) - 2, `${tag} double-click: the band eases (${from} → ${d1.auto}, ${midway} on the way)`);
    await aligned('reset');

    // ---- The Mixer docked: the panel keeps its body of 150, short, with its More cue; the scene beside it its row.
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`); await sleep(1300);
    const m0 = await state();
    assert.ok(near(m0.now, m0.auto, .5) && near(m0.most, Math.max(m0.auto, under(pg) - 6 - 64 - m0.keys.h - 280)), `${tag} the Mixer docked: automatic, the most leaves the row 280: ${J({now: m0.now, most: m0.most, auto: m0.auto})}`);
    await drag(-height);
    const m1 = await state();
    assert.ok(near(m1.now, m0.most, 1) && m1.body.h >= 150 - 1 && m1.rim.h >= 280 - 1, `${tag} the Mixer docked, dragged to the top: the panel's body keeps 150, the row 280: ${J({now: m1.now, body: m1.body, rim: m1.rim})}`);
    assert.ok(near(m1.keys.h, m0.keys.h, .5), `${tag} the Mixer docked: the keys keep their height`);
    if (m1.now > m0.auto + 1) assert.ok(m1.short, `${tag} the Mixer docked, tall band: the panel takes its short form`);
    assert.ok(await read(`(() => { const b = document.querySelector('#side-panel .kit-shell > .body'); return b.scrollHeight <= b.clientHeight + 1 || !!document.querySelector('#side-panel .kit-shell .kit-more:not([hidden])') || !!document.querySelector('#side-panel .kit-scroller .kit-more:not([hidden])'); })()`),
      `${tag} the Mixer docked, tall band: what the body cannot show is cued (More)`);
    await aligned('Mixer docked, tall'); await wholeLanes('Mixer docked, tall');
    await drag(height);
    const m2 = await state();
    assert.ok(near(m2.now, m2.least, .5), `${tag} the Mixer docked, dragged to the bottom: ${m2.now}`);
    await aligned('Mixer docked, short'); await wholeLanes('Mixer docked, short');
    await drag(-100);
    const keptM = (await state()).now;

    // ---- The band closed and opened again: the height stays; the handle only while open.
    await page.clickOn('#tracks-toggle'); await page.waitFor(`!document.body.classList.contains('tracks-open')`); await sleep(900);
    const c1 = await state();
    assert.ok(!c1.handle && c1.sized, `${tag} the band closed: no handle, the height kept: ${J({handle: c1.handle, sized: c1.sized})}`);
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
    const c2 = await state();
    assert.ok(c2.handle && near(c2.now, keptM, .5) && near(c2.band.h, keptM, 1), `${tag} the band opened again: the same height (${keptM}): ${c2.now}`);
    await aligned('reopened');
    await read(`__vizi.sidePanel.close(), true`); await sleep(1100);

    // ---- The Drums lane off: the least is the ruler and one lane; two tracks keep their divider.
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: false}, gesture: null});
    await page.waitFor(`!document.body.classList.contains('tracks-drums')`); await sleep(900);
    assert.equal((await state()).least, leastOf(4, 6, false), `${tag} no Drums lane: the least is the ruler and one lane, or the keys' column`);
    await drag(height); assert.ok(near((await state()).now, leastOf(4, 6, false), .5), `${tag} no Drums lane: dragged down to ${leastOf(4, 6, false)}`);
    await fake.set({tempo: 100, loop: SONG}); await page.waitFor(`__vizi.timeline.lanes.heights.length === 2`); await sleep(500);
    await drag(-height); await sleep(300);
    const divider = await read(`(() => { const t = __vizi.timeline, w = document.querySelector('#tracks-band .tracks-well').getBoundingClientRect(); for (let y = 36; y < w.height; y++) if (t.hit(w.width / 2, y)?.divider) return y; return null; })()`);
    assert.ok(divider != null, `${tag} two tracks, a tall band: the split divider is there`);
    await aligned('two tracks, tall'); await wholeLanes('two tracks, tall');

    assert.deepEqual(errors, [], tag + ': no page errors');
    console.log('ok', tag, J({least: s0.least, most: s0.most, auto: s0.auto, mixerMost: m0.most, mixerAuto: m0.auto}));
  } finally { close(); }
}

// ---- The website's page (two tracks, no Add): the same edge.
if (!only || only === '1440x900') {
  const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
    await page.goto(page.url('index.html?mute=1&test&scene=cloud&welcome=0'));
    await page.waitFor(`window.__vizi?.inputReady && !document.documentElement.classList.contains('note-loading')`, {timeout: 30000, what: 'the website'});
    await sleep(900);
    if (!(await page.eval(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    const w0 = await page.eval(STATE);
    assert.ok(!w0.hidden && w0.handle && near(w0.now, w0.auto, .5), `the website: the handle, the automatic height: ${J(w0)}`);
    assert.equal(w0.least, leastOf(8, 14, w0.band && (await page.eval(`document.body.classList.contains('tracks-drums')`))), 'the website: its least, with its own air');
    const h = await page.box('#tracks-resize');
    await page.mouse('mouseMoved', h.x + 120, h.y); await page.mouse('mousePressed', h.x + 120, h.y);
    for (let y = h.y; y > h.y - 120; y -= 20) { await page.mouse('mouseMoved', h.x + 120, y, {held: true}); await sleep(20); }
    await page.mouse('mouseReleased', h.x + 120, h.y - 120); await sleep(600);
    const w1 = await page.eval(STATE);
    assert.ok(near(w1.now, Math.min(w1.most, w0.now + 120), 1.5) && w1.stored, `the website: dragged 120 up: ${J({now: w1.now, was: w0.now, most: w1.most})}`);
    const a = await page.eval(ALIGN); assert.ok(a.worst <= 1.5, `the website: aligned: ${J(a)}`);
    assert.deepEqual(errors, [], 'the website: no page errors');
    console.log('ok the website at 1440 × 900:', J({least: w0.least, most: w0.most, auto: w0.auto, dragged: w1.now}));
  } finally { close(); }
}
console.log('PASS band resize: the band\'s top edge sets its height between the ruler with one lane (and the Drums lane) and what leaves the scene 160 or a docked panel\'s row 280; whole lanes, headers aligned while dragging; kept, given back from the first frame, held to a resized window; keys only while focused; double-click eases back to automatic; closed and reopened; the website too');
