// Parts on one to four tracks, headless (resizing on Track 1 must not fail with "Rust region gestures returned invalid
// values"): the real desktop page on the fake desktop host (tests/lib/fake-desktop.mjs), muted
// headless Chrome with its own $TMPDIR profile. No app window, no sound. Trusted pointer and key events only.
//   For a song of N = 1, 2, 3 and 4 tracks, a part on every track (Tracks 3 and 4 included):
//   - its left and right edges trim, its loop grip loops it, and it moves up and down past the first and the last lane
//     (to far above the band and far below the page): never the error screen or a page error, every part stays on a
//     lane shown (0 … N − 1), none is lost;
//   - at N = 3 and 4 a part moves onto Tracks 3 and 4, and the parts there move back up;
//   - at N = 2 the split divider drags (and far past either end).
//   At N = 4, Track 4: record-arm, mute, solo, the Quantize Menu, Copy / Paste / Duplicate / Split on its part, Clear
//   Track 4, ⌘Z, Remove Track 4 and Undo (the toast's key): never the error screen.
//   node tests/desktop-ui/tracks-regions.mjs [--track4]       (needs a build: node scripts/build-ts.mjs; --track4: only
//   the Track 4 part)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, META = 4;
const ok = text => console.log('ok', text);
// A song of n tracks: one part per track, beats 4 to 12 (version 6 states its count; two tracks is the old shape).
const song = n => ({version: n === 2 ? 2 : 6, length: 16, ...(n === 2 ? {} : {tracks: n}), muted: Array(n).fill(false), soloed: Array(n).fill(false),
  quantize: Array(n).fill(0), instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'].slice(0, n),
  layers: Array.from({length: n}, (_, t) => ({track: t, span: [4, 12], notes: Array.from({length: 4}, (_, i) => ({id: t * 100 + i + 1, beat: 5 + i * 2, duration: 1, midi: 60 + i - t * 5, velocity: .7}))}))});

if (!process.argv.includes('--band')) await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const {regions, parts, ppbOf, drag} = arrangeKit(page);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const H = await read('innerHeight');
  // Never the error screen, never a page error, every part on a lane shown.
  const sound = async (n, what, count = n) => {
    await sleep(350);
    const fatal = await read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`);
    assert.equal(fatal, null, `${n} tracks, ${what}: the error screen`);
    assert.deepEqual(errors, [], `${n} tracks, ${what}: page errors`);
    const rs = await regions();
    assert.ok(rs.every(r => Number.isInteger(r.track) && r.track >= 0 && r.track < n), `${n} tracks, ${what}: every part on a lane shown: ${J(rs)}`);
    if (count != null) assert.equal(rs.length, count, `${n} tracks, ${what}: no part lost or made: ${J(rs)}`);
    assert.equal(await read(`__vizi.looper.tracksInUse`), n, `${n} tracks, ${what}: still ${n} tracks`);
    return rs;
  };
  const load = async n => {
    await fake.set({tempo: 100, loop: song(n)});
    await page.waitFor(`__vizi.looper.tracksInUse === ${n} && __vizi.timeline.lanes.heights.length === ${n} && __vizi.looper.regions().filter(r => !r.live).length === ${n}`, {what: n + ' tracks loaded'});
    await read(`__vizi.timeline.zoomFit(), true`); await sleep(700);
  };
  // The part on track t now (its drawn box), and the middle of lane t (from that track's part).
  const partOn = async t => {
    const r = (await regions()).find(q => q.track === t); assert.ok(r, 'a part on Track ' + (t + 1));
    const p = (await parts())[r.layer]; assert.ok(p, 'the part on Track ' + (t + 1) + ' is drawn'); return {r, p};
  };

  await sleep(800);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1000);

  for (let n = 1; n <= (process.argv.includes('--track4') ? 0 : 4); n++) {
    for (let t = 0; t < n; t++) {
      const gestures = [
        ['the left edge in', async p => drag(p.x0 + 2, p.y0 + 20, (await ppbOf((await partOn(t)).r.layer)) * 1)],
        ['the left edge out', async p => drag(p.x0 + 2, p.y0 + 20, -(await ppbOf((await partOn(t)).r.layer)) * 2)],
        ['the right edge in', async p => drag(p.x1 - 2, p.y1 - 6, -(await ppbOf((await partOn(t)).r.layer)) * 1)],
        ['the right edge out, far down', async p => drag(p.x1 - 2, p.y1 - 6, (await ppbOf((await partOn(t)).r.layer)) * 2, H * 3)],
        ['the loop grip', async p => drag(p.x2 - 6, p.y0 + 6, (p.x1 - p.x0) * 1.5)],
        ['the loop grip, far up', async p => drag(p.x2 - 6, p.y0 + 6, (p.x1 - p.x0) * 1.5, -H * 3)],
        ['a move far up', async p => drag(p.x0 + 20, p.y0 + 6, 10, -H * 3)],
        ['a move far down', async p => drag(p.x0 + 20, p.y0 + 6, 10, H * 3)],
        ['a move to just below the page', async p => drag(p.x0 + 20, p.y0 + 6, 10, H - 1 - (p.y0 + 6))],
        ['a move to the top of the page', async p => drag(p.x0 + 20, p.y0 + 6, 10, 1 - (p.y0 + 6))],
      ];
      for (const [what, gesture] of gestures) {
        await load(n);
        const {p} = await partOn(t);
        await gesture(p);
        await sound(n, `Track ${t + 1}: ${what}`);
      }
    }
    ok(`${n} track${n > 1 ? 's' : ''}: each track's part trims at both edges, loops and moves past either end of the lanes; never the error screen, every part on a lane shown`);

    // Onto every lane and back: the first track's part to each later lane, the last lane's part to the first.
    if (n > 1) {
      for (let to = 1; to < n; to++) {
        await load(n);
        const {r, p} = await partOn(0), {p: q} = await partOn(to);
        await drag(p.x0 + 20, p.y0 + 6, 0, ((q.y0 + q.y1) / 2) - (p.y0 + 6));
        await page.waitFor(`__vizi.looper.regions().filter(r => !r.live).find(q => q.key === ${r.key})?.track === ${to}`, {timeout: 8000, what: `Track 1's part onto Track ${to + 1}`});
        await sound(n, `Track 1's part onto Track ${to + 1}`);
      }
      await load(n);
      const {r, p} = await partOn(n - 1), {p: q} = await partOn(0);
      await drag(p.x0 + 20, p.y0 + 6, 0, ((q.y0 + q.y1) / 2) - (p.y0 + 6));
      await page.waitFor(`__vizi.looper.regions().filter(r => !r.live).find(q => q.key === ${r.key})?.track === 0`, {timeout: 8000, what: `Track ${n}'s part onto Track 1`});
      await sound(n, `Track ${n}'s part onto Track 1`);
      ok(`${n} tracks: Track 1's part moves onto every later track, Track ${n}'s onto Track 1`);
    }

    // The split divider (two lanes only), dragged a little and far past either end.
    if (n === 2) {
      await load(2);
      const y = await read(`(() => { const t = __vizi.timeline, w = document.querySelector('#tracks-band .tracks-well').getBoundingClientRect(); for (let v = 36; v < w.height; v++) if (t.hit(w.width / 2, v)?.divider) return w.top + v + 1; return null; })()`);
      assert.ok(y != null, 'two tracks: the divider is there');
      const x = await read(`(w => w.left + w.width / 2)(document.querySelector('#tracks-band .tracks-well').getBoundingClientRect())`);
      for (const dy of [30, -30, H * 3, -H * 3]) {
        const at = await read(`(() => { const t = __vizi.timeline, w = document.querySelector('#tracks-band .tracks-well').getBoundingClientRect(); for (let v = 36; v < w.height; v++) if (t.hit(w.width / 2, v)?.divider) return w.top + v + 1; return null; })()`);
        await drag(x, at ?? y, 0, dy);
        await sound(2, 'the divider dragged ' + Math.round(dy));
      }
      ok('2 tracks: the split divider drags, and far past either end');
    }
  }

  // ---- Track 4 of four: its header's controls, its part's edit commands, Clear, Remove and Undo.
  await load(4);
  const t = 3, menu = async () => page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'a Menu open'});
  const choose = async label => { await page.clickOn(`.kit-pop [role=menu] [data-label=${J(label)}]`); await page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu closed'}); await sleep(300); };
  const moreOn = async () => {
    const sel = head(t) + ' .tracks-more';
    const seen = await read(`(() => { const v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect(), r = document.querySelector(${J(sel)}).getBoundingClientRect(); return r.top >= v.top && r.bottom <= v.bottom; })()`);
    if (seen) await page.clickOn(sel); else await read(`document.querySelector(${J(sel)}).click(), true`);
    await menu();
  };
  const press = async sel => { await read(`document.querySelector(${J(head(t) + ' ' + sel)}).click(), true`); await sleep(300); };
  // Arm another track, then Track 4 again from its header.
  await read(`__vizi.looper.arm(0), true`); await sleep(200);
  await read(`document.querySelector(${J(head(t) + ' .tracks-name')}).click(), true`);
  await page.waitFor(`__vizi.looper.armed === ${t}`, {what: 'Track 4 armed from its header'}); await sound(4, 'Track 4 armed');
  await press('.tracks-mute'); await page.waitFor(`__vizi.looper.muted(${t}) === true`, {what: 'Track 4 muted'}); await sound(4, 'Track 4 muted');
  await press('.tracks-mute'); await page.waitFor(`__vizi.looper.muted(${t}) === false`, {what: 'Track 4 unmuted'});
  await press('.tracks-solo'); await page.waitFor(`__vizi.looper.soloed(${t}) === true`, {what: 'Track 4 soloed'}); await sound(4, 'Track 4 soloed');
  await press('.tracks-solo'); await page.waitFor(`__vizi.looper.soloed(${t}) === false`, {what: 'Track 4 unsoloed'}); await sound(4, 'Track 4 unsoloed');
  await press('.tracks-quantize'); await menu(); await choose('1/8');
  await page.waitFor(`__vizi.looper.quantized(${t}) === .5`, {what: 'Track 4 quantized to 1/8'}); await sound(4, 'Track 4 quantized');
  ok('Track 4 of four: armed from its header, muted, soloed, quantized from its Menu');
  // Its part selected: Copy and Paste from its ⋯, Duplicate and Split by their keys, Duplicate from its ⋯.
  const select = async () => { const {p} = await partOn(t); await page.click(p.x0 + 20, p.y0 + 6); await sleep(300); return p; };
  await select();
  assert.deepEqual(await read(`(s => s && s.kind)(__vizi.timeline.selection())`), 'region', 'Track 4\'s part selected');
  await moreOn(); await choose('Copy');
  await read(`__vizi.looper.locate(12), true`); await sleep(300); // paste after the part (the playhead's place)
  await select(); await page.waitFor(`__vizi.timeline.can('paste')`, {what: 'the part copied (the host\'s clipboard back)'});
  const onTrack4 = (count, what) => page.waitFor(`__vizi.looper.regions().filter(r => !r.live && r.track === ${t}).length === ${count}`, {timeout: 8000, what});
  await moreOn(); await choose('Paste'); await onTrack4(2, 'pasted on Track 4');
  await sound(4, 'pasted on Track 4', 5);
  await page.key('d', META); await page.waitFor(`__vizi.looper.regions().filter(r => !r.live && r.track === ${t}).length === 3`, {timeout: 8000, what: 'duplicated on Track 4'});
  await sound(4, 'duplicated on Track 4', 6);
  await read(`__vizi.looper.locate(8), true`); await sleep(300); await select();
  await page.key('e', META); await onTrack4(4, 'split on Track 4 (⌘E)'); await sound(4, 'Split (⌘E) on Track 4', 7);
  await select(); await moreOn(); await choose('Duplicate'); await onTrack4(5, 'duplicated from Track 4\'s ⋯'); await sound(4, 'Duplicate from Track 4\'s ⋯', 8);
  ok('Track 4 of four: its part copies, pastes, duplicates and splits on Track 4');
  // Clear Track 4, ⌘Z; Remove Track 4, Undo from its toast.
  const before = (await regions()).filter(r => r.track === t).length;
  await moreOn(); await choose('Clear Track 4');
  await page.waitFor(`__vizi.looper.regions().filter(r => !r.live && r.track === ${t}).length === 0`, {timeout: 8000, what: 'Track 4 cleared'});
  await sound(4, 'Track 4 cleared', null);
  await page.key('z', META);
  await page.waitFor(`__vizi.looper.regions().filter(r => !r.live && r.track === ${t}).length === ${before}`, {timeout: 8000, what: 'Track 4 back by ⌘Z'});
  await sound(4, 'Track 4 back by ⌘Z', null);
  await moreOn(); await choose('Remove Track 4');
  await page.waitFor(`__vizi.looper.tracksInUse === 3`, {what: 'Track 4 removed'}); await sound(3, 'Track 4 removed', null);
  await page.clickOn('#note-toasts .note-toast[data-key="track-removed"] .note-toast-key');
  await page.waitFor(`__vizi.looper.tracksInUse === 4 && __vizi.looper.regions().filter(r => !r.live && r.track === ${t}).length === ${before}`, {timeout: 8000, what: 'Track 4 back by Undo'});
  await sound(4, 'Track 4 back by Undo', null);
  // And its part moved and trimmed once more after all that.
  { const {p} = await partOn(t); await drag(p.x0 + 20, p.y0 + 6, 10, H * 3); await sound(4, 'Track 4\'s part moved far down after Undo', null); }
  ok('Track 4 of four: Clear Track 4 and ⌘Z, Remove Track 4 and Undo; never the error screen');
  console.log('PASS parts on one to four tracks: trims, loops, moves past the lanes, the divider, Track 4\'s controls and commands');
});

// ---- Parts on four tracks with the band's height set by hand (#tracks-resize, note.tracks-height.v1), at the 1440 × 900
// and 1280 × 800 windows' pages: dragged SHORT (the ruler and one lane, the four lanes scrolling) and dragged TALL.
//   Short: each track's lane scrolled into view (armed), its part trims at both edges, loops, moves along its lane and
//   far up and down, and a wheel during a move: never the error screen; the part lands on the lane under the pointer
//   at the release (the one shown), or stays on its own when the pointer left the lanes.
//   Tall: the same on every track, and a part moved onto every other lane (Tracks 3 and 4 included) lands on the lane
//   under the pointer.
//   node tests/desktop-ui/tracks-regions.mjs --band       (only this part)
//   … --band --window=1440x900                               (at one page size)
const only = process.argv.find(a => a.startsWith('--window='))?.slice(9);
if (!process.argv.includes('--track4')) for (const pg of [{window: '1440x900', width: 1440, height: 900}, {window: '1280x800', width: 1280, height: 800}].filter(p => !only || p.window === only)) {
  const tag = `${pg.window} window`, H = pg.height;
  await withDesktopPage(async ({page, fake, errors}) => {
    await page.send('Emulation.setDeviceMetricsOverride', {width: pg.width, height: pg.height, deviceScaleFactor: 1, mobile: false});
    const read = expression => page.eval(expression);
    const {regions, parts, ppbOf, drag} = arrangeKit(page);
    await read(`(localStorage.removeItem('note.tracks-height.v1'), true)`); await sleep(800);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); }
    await sleep(1000);
    const load = async () => {
      await fake.set({tempo: 100, loop: song(4)});
      await page.waitFor(`__vizi.looper.tracksInUse === 4 && __vizi.timeline.lanes.heights.length === 4 && __vizi.looper.regions().filter(r => !r.live).length === 4`, {what: tag + ' four tracks loaded'});
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(700);
    };
    // The band's top edge dragged by dy, as a person's pointer.
    const band = async dy => {
      const h = await page.box('#tracks-resize'); assert.ok(h, tag + ': the band\'s handle is shown');
      const px = h.x + 120;
      await page.mouse('mouseMoved', px, h.y); await page.mouse('mousePressed', px, h.y);
      const steps = Math.max(1, Math.ceil(Math.abs(dy) / 24));
      for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', px, h.y + dy * i / steps, {held: true}); await sleep(20); }
      await sleep(120); await page.mouse('mouseReleased', px, h.y + dy); await sleep(150); await page.mouse('mouseMoved', 4, 4); await sleep(600);
    };
    // The lane under a page point, as the timeline sees it (null off the lanes).
    const laneUnder = (x, y) => read(`(() => { const r = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), h = __vizi.timeline.hit(${x} - r.left, ${y} - r.top); return h && Number.isInteger(h.track) && h.foot === undefined ? h.track : null; })()`);
    const shown = () => read(`(() => { const v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect();
      return [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).filter(h => { const r = h.getBoundingClientRect(); return r.top >= v.top - 1 && r.bottom <= v.bottom + 1; }).map(h => +h.dataset.track); })()`);
    const sound = async what => {
      await sleep(350);
      const fatal = await read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`);
      assert.equal(fatal, null, `${tag} ${what}: the error screen`);
      assert.deepEqual(errors, [], `${tag} ${what}: page errors`);
      const rs = await regions();
      assert.ok(rs.length === 4 && rs.every(r => Number.isInteger(r.track) && r.track >= 0 && r.track < 4), `${tag} ${what}: four parts, each on a lane: ${J(rs)}`);
      assert.equal(await read(`__vizi.looper.tracksInUse`), 4, `${tag} ${what}: still four tracks`);
      return rs;
    };
    // Track t's part, its lane scrolled into view (arming the track scrolls it there).
    const partOn = async t => {
      if (!(await shown()).includes(t)) {
        // A part carried to the edge scrolls the lanes away from the armed track; arming that one again scrolls nothing.
        if (await read(`__vizi.looper.armed === ${t}`)) { const other = (t + 1) % 4; await read(`__vizi.looper.arm(${other}), true`); await page.waitFor(`__vizi.looper.armed === ${other}`); await sleep(400); }
        await read(`__vizi.looper.arm(${t}), true`); await page.waitFor(`__vizi.looper.armed === ${t}`); await sleep(700); }
      assert.ok((await shown()).includes(t), `${tag}: Track ${t + 1}'s lane in view`);
      const r = (await regions()).find(q => q.track === t); assert.ok(r, `${tag}: a part on Track ${t + 1}`);
      const p = (await parts())[r.layer]; assert.ok(p, `${tag}: the part on Track ${t + 1} is drawn`); return {r, p};
    };
    // A move of track t's part from (x, y) by (dx, dy): it lands on the lane under the pointer at the release; let go off
    // the lanes, on the last one the pointer crossed (where it was shown), or stays when it crossed none.
    const move = async (t, what, dx, dy, {wheel = false} = {}) => {
      await load();
      const {r, p} = await partOn(t), x = p.x0 + 20, y = p.y0 + 6;
      const STEPS = 8; let under = null, crossed = t;
      for (let i = 1; i <= STEPS; i++) crossed = await laneUnder(x + dx * i / STEPS, y + dy * i / STEPS) ?? crossed;
      await drag(x, y, dx, dy, 0, STEPS, async () => {
        under = await laneUnder(x + dx, y + dy);
        if (wheel) { await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: x + dx, y: y + dy, deltaX: 0, deltaY: 60, buttons: 1}); await sleep(250); }
      });
      const rs = await sound(`Track ${t + 1}: ${what}`);
      const landed = rs.find(q => q.key === r.key)?.track;
      if (!wheel) assert.equal(landed, under ?? crossed, `${tag} Track ${t + 1}: ${what}: lands on the lane under the pointer (${under}), else the last one crossed (${crossed}): on ${landed}`);
      return {under, landed};
    };
    const edges = async (t, state) => {
      const gestures = [
        ['the left edge in', async p => drag(p.x0 + 2, p.y0 + 20, (await ppbOf((await partOn(t)).r.layer)) * 1)],
        ['the left edge out', async p => drag(p.x0 + 2, p.y0 + 20, -(await ppbOf((await partOn(t)).r.layer)) * 2)],
        ['the right edge in', async p => drag(p.x1 - 2, p.y1 - 6, -(await ppbOf((await partOn(t)).r.layer)) * 1)],
        ['the right edge out, far down', async p => drag(p.x1 - 2, p.y1 - 6, (await ppbOf((await partOn(t)).r.layer)) * 2, H * 3)],
        ['the loop grip', async p => drag(p.x2 - 6, p.y0 + 6, (p.x1 - p.x0) * 1.5)],
        ['the loop grip, far up', async p => drag(p.x2 - 6, p.y0 + 6, (p.x1 - p.x0) * 1.5, -H * 3)],
      ];
      for (const [what, gesture] of gestures) {
        await load(); const {r, p} = await partOn(t); await gesture(p);
        const rs = await sound(`${state}, Track ${t + 1}: ${what}`);
        assert.equal(rs.find(q => q.key === r.key)?.track, t, `${tag} ${state}, Track ${t + 1}: ${what}: the part stays on its track`);
      }
      await move(t, `${state}: a move along its lane`, 40, 2);
      await move(t, `${state}: a move far up`, 10, -H * 3);
      await move(t, `${state}: a move far down`, 10, H * 3);
      await load();   // (the part back on its track, to measure from)
      await move(t, `${state}: a move to the top of the page`, 10, 1 - ((await partOn(t)).p.y0 + 6));
      await move(t, `${state}: a wheel during a move`, 30, 4, {wheel: true});
    };

    // ---- Short: the ruler and one lane; the four lanes scroll.
    await load();
    await band(H);
    const short = await read(`({lanes: __vizi.timeline.lanes, now: parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-band-h')), least: parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-least')), stored: localStorage.getItem('note.tracks-height.v1')})`);
    assert.ok(Math.abs(short.now - short.least) <= 1 && short.stored != null && short.lanes.max > 0, `${tag}: dragged short, the lanes scroll: ${J(short)}`);
    assert.equal((await shown()).length, 1, `${tag} short: one lane in view`);
    for (let t = 0; t < 4; t++) await edges(t, 'short');
    ok(`${tag} short (${Math.round(short.now)} px, one lane of four in view): every track's part trims, loops, moves along its lane and past the lanes, a wheel mid-move; never the error screen, each lands on the lane under the pointer or stays`);

    // ---- Tall: the band at its most.
    await load();
    await band(-H);
    const tall = await read(`({lanes: __vizi.timeline.lanes, now: parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-band-h')), most: parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-most'))})`);
    assert.ok(Math.abs(tall.now - tall.most) <= 1, `${tag}: dragged tall: ${J(tall)}`);
    const all = await shown();
    for (let t = 0; t < 4; t++) await edges(t, 'tall');
    // Onto every other lane, each to the middle of the target lane (both in view).
    const moved = [];
    for (let from = 0; from < 4; from++) for (let to = 0; to < 4; to++) {
      if (from === to) continue;
      await load();
      const view = await shown(); if (!view.includes(from) || !view.includes(to)) continue;
      const {p} = await partOn(from), {p: q} = await partOn(to);
      const {under, landed} = await move(from, `tall: onto Track ${to + 1}`, 0, (q.y0 + q.y1) / 2 - (p.y0 + 6));
      assert.equal(under, to, `${tag} tall: the pointer over Track ${to + 1}'s lane`); assert.equal(landed, to, `${tag} tall: Track ${from + 1}'s part onto Track ${to + 1}`);
      moved.push(`${from + 1}→${to + 1}`);
    }
    assert.ok(moved.length >= 3, `${tag} tall: parts moved between lanes: ${J(moved)}`);
    ok(`${tag} tall (${Math.round(tall.now)} px, lanes in view ${J(all.map(t => t + 1))}): every track's part trims, loops, moves; between lanes ${moved.join(' ')}; each lands on the lane under the pointer`);
  }, {width: pg.width, height: pg.height});
}
console.log('PASS parts with the band\'s height set by hand: short (lanes scrolling) and tall, at the 1440 × 900 and 1280 × 800 pages');
