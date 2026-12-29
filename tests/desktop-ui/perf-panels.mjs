// The panels' cost (they must not make the app lag or the graphics flicker): on the real desktop page and
// the fake desktop host, muted headless Chrome with the CPU throttled 4× (a stand-in for WKWebView being slower than
// Chrome), each docked panel in turn, three times, on the real pages (tests/lib/page-sizes.mjs: the whole window, its own
// title strip at the top): the 1440x900 window with the Tracks band closed, then with the band open (two tracks and the
// Drums lane: the panels' short mode) at the 1280x800 window and the 1440x900 window. Phases: idle 2 s, drag a knob 2 s; on Sound drag the pad 2 s; on Visual
// the scene switched every 400 ms for 2 s (three scenes loaded before); on Drums the
// transport playing 2 s with steps on several voices (the playhead moving through the grid), and a paint drag across
// the grid. Per phase: frames per second, the longest frame, the dot painter's paints (count, ms), the display's full
// repaints, canvas resizes, the shell's expensive measurements (kit.ts shell: the short decision, the air, the head,
// the content's end), layouts and style recalcs (CDP Performance metrics) and long tasks. The kit counts into
// window.__kitPerf when a page sets it (test only). Fails when a drag has a long task over LIMIT.long ms, the display
// repaints more than once per frame, a drag runs under LIMIT.minFps; and, Drums playing: a long task over 50 ms, under 30
// fps, or the shell measuring at all while only the playhead moves. Then the Export window (its own page) while its
// fraction steps for 2 s: no long task over 50 ms, one display paint a frame at most, and no shell measurement in the
// main window.
//   node tests/desktop-ui/perf-panels.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {pageOf, windowName} from '../lib/page-sizes.mjs';
import {SLOW} from '../lib/slow.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const LIMIT = {long: Number(process.env.PERF_LONG || 120 * SLOW), displayPerFrame: 1.05, minFps: Number(process.env.PERF_FPS || 20 / SLOW),
  playLong: 50 * SLOW, playFps: 30 / SLOW};
const PHASE_MS = 2000;
/** The scenes the Visual panel switches between while docked. */
const SWITCH = ['pool', 'passage', 'cloud'];
const P1440 = pageOf('1440x900'), P1280 = pageOf('1280x800');
const launched = await launch({root: ROOT, width: P1440.width, height: P1440.height}), {page, close} = launched;
/** The page measured: the main window's, or the Export window's for its own case. */
let on = page;
const read = e => on.eval(e);
const J = JSON.stringify;
const rows = [];
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny', mute: false}); await sleep(1200);
  const instrument = () => read(`(() => {
    window.__kitPerf = {paints: 0, paintMs: 0, display: 0, resizes: 0, dots: 0, shell: 0};
    window.__perfLong = []; new PerformanceObserver(l => { for (const e of l.getEntries()) __perfLong.push(e.duration); }).observe({type: 'longtask', buffered: false});
    window.__perfFrames = []; let last = performance.now();
    const tick = t => { __perfFrames.push(t - last); last = t; requestAnimationFrame(tick); }; requestAnimationFrame(tick);
    // The pad's values as this page's pad takes them (its press and each held move, as sound-pad.ts does), and the frames
    // they fell in (the frame count when each arrived).
    if (!window.__padSeen) {
      window.__padSeen = {events: 0, frames: new Set()};
      for (const type of ['pointerdown', 'pointermove']) document.addEventListener(type, e => {
        if (!e.target.closest?.('#sound-pad') || (type === 'pointerdown' ? e.button !== 0 : !(e.buttons & 1))) return;
        __padSeen.events++; __padSeen.frames.add(__perfFrames.length);
      }, true);
    }
    return true; })()`);
  await page.send('Performance.enable', {});
  await instrument();
  const metrics = async () => Object.fromEntries((await on.send('Performance.getMetrics', {})).metrics.map(m => [m.name, m.value]));
  let where = '';
  async function phase(panel, name, act) {
    await read(`(Object.assign(__kitPerf, {paints: 0, paintMs: 0, display: 0, resizes: 0, dots: 0, shell: 0}), __perfLong.length = 0, __perfFrames.length = 0, __padSeen.events = 0, __padSeen.frames.clear(), true)`);
    const m0 = await metrics(), t0 = Date.now();
    if (await act() === false) return null;
    const ms = Date.now() - t0, m1 = await metrics();
    const s = await read(`({frames: __perfFrames.length, longest: Math.max(0, ...__perfFrames), long: __perfLong.slice(), padEvents: __padSeen.events, padFrames: __padSeen.frames.size, ...__kitPerf})`);
    const row = {at: where, panel, phase: name, fps: +(s.frames / ms * 1000).toFixed(1), maxFrame: Math.round(s.longest), paints: s.paints, paintMs: Math.round(s.paintMs),
      dotsK: Math.round(s.dots / 1000), display: s.display, dispPerFrame: +(s.display / Math.max(1, s.frames)).toFixed(2), resizes: s.resizes, shell: s.shell,
      layouts: m1.LayoutCount - m0.LayoutCount, styles: m1.RecalcStyleCount - m0.RecalcStyleCount, longN: s.long.length, longMax: Math.round(Math.max(0, ...s.long)),
      padEvents: s.padEvents, padFrames: s.padFrames};
    rows.push(row); return row;
  }
  const rect = sel => read(`(r => r && r.width ? {x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height, l: r.left, t: r.top} : null)(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
  async function drag(sel, path, to = null) {
    const r = await rect(sel); if (!r) return false;
    const start = to ? [to.x0, to.y0] : [r.x, r.y];
    await on.mouse('mouseMoved', ...start); await on.mouse('mousePressed', ...start);
    const t0 = Date.now();
    // A held move names its button, as a real drag's do (else Chrome lets a pointer capture go).
    while (Date.now() - t0 < PHASE_MS) { const k = (Date.now() - t0) / PHASE_MS; const [dx, dy] = path(k, r); await on.mouse('mouseMoved', start[0] + dx, start[1] + dy, {held: true, button: 'left'}); await sleep(8); }
    await on.mouse('mouseReleased', start[0] + path(1, r)[0], start[1] + path(1, r)[1]);
    return true;
  }
  const knobSel = `#side-panel .kit-shell [role=slider]:not([hidden])`;
  // A knob is turned by its dial: a press on its number types one, and nothing would move. `turned`: the values it took.
  async function turn(panel) {
    const dial = await read(`(k => { window.__turned = 0; window.__turns?.disconnect(); (window.__turns = new MutationObserver(m => { __turned += m.length; })).observe(k, {attributes: true, attributeFilter: ['aria-valuenow']}); return !!k.querySelector('.dial'); })(document.querySelector(${J(knobSel)}))`);
    const row = await phase(panel, 'knob', () => drag(knobSel + (dial ? ' .dial' : ''), k => [0, -60 * Math.sin(k * Math.PI * 3)]));
    if (row) row.turned = await read(`__turned`);
  }
  const playing = () => read(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'playing'`);
  async function drums() {
    // A beat on several voices (kick, snare, two hats), written by clicking the steps.
    await page.waitFor(`!!document.getElementById('dm-cell-0-15')`, {what: 'the step grid', timeout: 8000});
    const want = [[0, [0, 4, 8, 12]], [1, [4, 12]], [2, [0, 2, 4, 6, 8, 10, 12, 14]], [3, [3, 11]]];
    const steps = await read(`NoteDesktop.snapshot().audio?.loop?.state?.drums?.steps || []`);
    for (const [v, cols] of want) if (!steps[v]) for (const c of cols) {
      await read(`document.getElementById('dm-cell-${v}-${c}')?.scrollIntoView({block: 'nearest'}), true`);
      await page.clickOn(`#dm-cell-${v}-${c}`); await sleep(60);
    }
    await sleep(400);
    await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 5, 5);
    // Playing before the phase starts (the press itself restyles the head's Play): the phase is the playhead alone,
    // which must move (counted: the grid's cells taking and leaving "now").
    for (let i = 0; i < 3 && !await playing(); i++) { await page.clickOn('#display-play'); await sleep(700); }
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'playing'`, {what: 'playing'}); await sleep(600);
    await read(`(() => { window.__nowMoves = 0; const g = document.querySelector('#side-panel .dm'); window.__nowWatch?.disconnect();
      window.__nowWatch = new MutationObserver(r => { for (const m of r) if (m.target.classList?.contains('now') !== m.oldValue?.split(' ').includes('now')) __nowMoves++; });
      __nowWatch.observe(g, {subtree: true, attributes: true, attributeFilter: ['class'], attributeOldValue: true}); return true; })()`);
    const row = await phase('drums', 'play', () => sleep(PHASE_MS));
    if (row) row.moves = await read(`(__nowWatch.disconnect(), __nowMoves)`);
    if (await playing()) { await page.clickOn('#display-play'); await sleep(300); }
    // A paint drag along the last visible row, step 0 to step 15.
    const a = await rect('#dm-cell-1-0'), b = await rect('#dm-cell-1-15');
    if (a && b) await phase('drums', 'paint', () => drag('#dm-cell-1-0', k => [(b.x - a.x) * k, 0], {x0: a.x, y0: a.y}));
    await read(`window.__vizi?.undo?.(), true`).catch(() => {});
  }
  async function round(label) {
    where = label;
    // Settings is a window of its own (never docked): not in the main window's rounds.
    for (const id of ['play', 'sound', 'visual', 'mixer', 'library', 'drums']) {
      await read(`__vizi.sidePanel.show(${J(id)}), true`);
      await page.waitFor(`__vizi.sidePanel.state.docked?.panel === ${J(id)}`, {what: id + ' docked'});
      await sleep(900);
      await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 300, 300); await sleep(300);
      await phase(id, 'idle', () => sleep(PHASE_MS));
      const hasKnob = await read(`!!(r => r && r.width)(document.querySelector(${J(knobSel)})?.getBoundingClientRect())`);
      if (hasKnob && id !== 'drums') await turn(id);
      if (id === 'sound') await phase(id, 'pad', () => drag('#sound-pad', (k, r) => [r.w * .35 * Math.sin(k * Math.PI * 4), r.h * .35 * Math.cos(k * Math.PI * 3)]));
      if (id === 'drums') await drums();
      // The Mixer's live display with music playing: the shown strip's spectrum
      // and level moving (the fake's signal turning from bass to bright every 250 ms, so lamps rise and fall every
      // frame): it keeps the drums' bar, prints at most once a frame and the shell measures nothing.
      if (id === 'mixer') {
        await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 300, 300); await sleep(300);
        const row = await phase(id, 'live', async () => { const t0 = Date.now(); for (let i = 0; Date.now() - t0 < PHASE_MS; i++) { await fake.set({signal: {peak: -8 - (i % 3) * 4, shape: i % 2 ? 'high' : 'low'}}); await sleep(250); } });
        if (row) row.lit = await read(`/ live /.test(document.querySelector('#side-panel .kit-display')?.dataset.graphic || '') || /level/.test(document.querySelector('#side-panel .kit-display')?.getAttribute('aria-label') || document.querySelector('#side-panel .kit-display')?.textContent || '')`);
        await fake.set({signal: null}); await sleep(1800);
      }
      // The Visual panel docked while the scene switches (three scenes loaded before the rounds, in turn every 400 ms):
      // the scene beside it follows and the panel keeps up, with no stall.
      if (id === 'visual') {
        await phase(id, 'switch', async () => { const t0 = Date.now(); for (let i = 0; Date.now() - t0 < PHASE_MS; i++) { await read(`__vizi.shell.visual.choose(${J(SWITCH)}[${i} % 3]), true`); await sleep(400); } });
        // The later panels are measured beside one same scene: another's drawing would be counted as theirs.
        await read(`__vizi.shell.visual.choose(${J(SWITCH[0])}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(SWITCH[0])}`, {what: SWITCH[0]}); await sleep(600);
      }
    }
    await read(`__vizi.sidePanel.close?.(), true`).catch(() => {}); await sleep(600);
  }
  await page.send('Emulation.setDeviceMetricsOverride', {width: P1440.width, height: P1440.height, deviceScaleFactor: 1, mobile: false}); await sleep(400);
  // The scenes the Visual panel switches between, loaded once first (a scene's first load is the scene's own cost).
  for (const id of [...SWITCH, SWITCH[0]]) { await read(`__vizi.shell.visual.choose(${J(id)}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(id)}`, {what: id}); await sleep(1500); }
  await page.send('Emulation.setCPUThrottlingRate', {rate: 4});
  await round(windowName(P1440) + ' band closed');
  // The short mode: the band open with two tracks and the Drums lane (the song has a beat).
  await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
  await fake.set({loop: SONG}); await sleep(900);
  await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null}); await sleep(400);
  for (let i = 0; i < 3 && !await read(`document.body.classList.contains('tracks-open')`); i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  for (const pg of [P1280, P1440]) {
    await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
    await page.send('Emulation.setDeviceMetricsOverride', {width: pg.width, height: pg.height, deviceScaleFactor: 1, mobile: false}); await sleep(900);
    await page.send('Emulation.setCPUThrottlingRate', {rate: 4});
    await round(windowName(pg) + ' band open');
  }
  // The Export window (its own page, as the native side opens it at 460 x 264) while the fraction steps (about every
  // 100 ms, as the state lane polls) for 2 s, throttled 4×: one paint a frame at most, no long task over 50 ms, and the
  // main window's shell measures nothing (it does not change for an export).
  {
    where = 'Export window 460x264';
    await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
    await fake.set({exportMs: 8000, exportSheetMs: 0});
    await read(`window.NoteDesktop.menu('export-audio'), true`);
    await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'export range'});
    await page.clickOn('.export-presets button[value=song]');
    await page.clickOn('dialog.export-range button.primary');
    await page.waitFor(`!!__fakeDesktop.state().dialogs.export?.open`, {what: 'the Export window asked for', timeout: 10000});
    const win = await fake.exportWindow(launched);
    on = win;
    await win.send('Performance.enable', {});
    await instrument();
    await win.waitFor(`document.getElementById('export-screen')?.dataset.phase === 'rendering'`, {what: 'the Export window rendering', timeout: 10000});
    await win.send('Emulation.setCPUThrottlingRate', {rate: 4});
    const p0 = await read(`document.getElementById('export-screen').dataset.percent`);
    await page.eval(`(__kitPerf.shell = 0, true)`);
    const row = await phase('export', 'progress', () => sleep(PHASE_MS));
    const p1 = await read(`document.getElementById('export-screen').dataset.percent`);
    if (row) { row.moves = parseInt(p1) - parseInt(p0); row.shell = await page.eval(`__kitPerf.shell`); }
    await win.send('Emulation.setCPUThrottlingRate', {rate: 1});
    await win.waitFor(`document.getElementById('export-screen')?.dataset.state === 'finished'`, {what: 'the export finished', timeout: 15000});
    await win.clickOn('#export-done');
    await page.waitFor(`!__fakeDesktop.state().dialogs.export.open`, {what: 'Done closes it'});
    on = page; await win.close();
    await fake.set({exportMs: 0});
  }
  // The Mixer popped out into its own window (its strips through the mixer bridge; its meters from the meters lane) while
  // a song plays, throttled 4×: a knob dragged, then the meters at rest.
  {
    where = 'Mixer window 720x760';
    await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'mixer'`, {what: 'mixer docked'});
    await read(`__vizi.sidePanel.popOut('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'mixer floating'});
    if (!await playing()) { await page.clickOn('#display-play'); await sleep(300); }
    const win = await openPanelWindow(launched, 'mixer', {}, {}, `document.querySelectorAll('#side-panel .mx-strip:not([hidden])').length >= 3`);
    on = win;
    await win.send('Performance.enable', {});
    await instrument(); await sleep(600);
    await win.send('Emulation.setCPUThrottlingRate', {rate: 4});
    await turn('mixer window');
    await phase('mixer window', 'meters', () => sleep(PHASE_MS));
    await win.send('Emulation.setCPUThrottlingRate', {rate: 1});
    on = page; await win.close();
    if (await playing()) { await page.clickOn('#display-play'); await sleep(300); }
    await read(`__vizi.sidePanel.close('mixer'), true`);
  }
  // Sound and Play popped out into their own windows (their controls through the sound and play bridges), throttled 4×:
  // Sound's pad and a knob dragged, Play's tempo dragged. Each must hold the drums' bar (30 fps,
  // no long task over 50 ms); `sent`: the engine's control messages during the drag (the pad's and knobs' moves reaching
  // it), docked and in the window.
  const controlsSent = async () => (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls').length;
  {
    where = 'Sound docked 1440x900';
    await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
    await read(`__vizi.sidePanel.show('sound'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'sound'`, {what: 'sound docked'}); await sleep(900);
    await page.send('Emulation.setCPUThrottlingRate', {rate: 4});
    { const n0 = (await page.eval(`__fakeDesktop.clearCommands(), true`), 0), row = await phase('sound', 'pad', () => drag('#sound-pad', (k, r) => [r.w * .35 * Math.sin(k * Math.PI * 4), r.h * .35 * Math.cos(k * Math.PI * 3)])); if (row) row.sent = await controlsSent() - n0; }
    await page.send('Emulation.setCPUThrottlingRate', {rate: 1});
    for (const id of ['sound', 'play']) {
      where = (id === 'sound' ? 'Sound' : 'Play') + ' window 720x760';
      on = page;
      await read(`__vizi.sidePanel.show(${J(id)}), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === ${J(id)}`, {what: id + ' docked'});
      await read(`__vizi.sidePanel.popOut(${J(id)}), true`); await page.waitFor(`__vizi.sidePanel.shows(${J(id)}) === 'floating'`, {what: id + ' floating'});
      const win = await openPanelWindow(launched, id, {}, {}, id === 'sound' ? `document.querySelectorAll('#side-panel #instrument-buttons .kit-row').length >= 3` : `!!document.querySelector('#side-panel #bpm-display')`);
      on = win;
      await win.send('Performance.enable', {});
      await instrument(); await sleep(900);
      await win.send('Emulation.setCPUThrottlingRate', {rate: 4});
      if (id === 'sound') {
        await page.eval(`(window.__asks = {}, window.addEventListener('storage', e => { if (e.key !== 'note.panel-ask.v1' || !e.newValue) return; const a = JSON.parse(e.newValue).action; __asks[a] = (__asks[a] || 0) + 1; }), true)`);
        const asked = action => page.eval(`(n => (__asks = {}, n))(__asks[${J(action)}] || 0)`);
        await asked('pad');
        { const n0 = (await page.eval(`__fakeDesktop.clearCommands(), true`), 0), row = await phase('sound window', 'pad', () => drag('#side-panel #sound-pad', (k, r) => [r.w * .35 * Math.sin(k * Math.PI * 4), r.h * .35 * Math.cos(k * Math.PI * 3)])); if (row) { row.sent = await controlsSent() - n0; row.asks = await asked('pad'); } }
        { const n0 = (await page.eval(`__fakeDesktop.clearCommands(), true`), 0), row = await phase('sound window', 'knob', () => drag('#side-panel .sound-dials .panel-row:not([hidden]) [role=slider]', k => [0, -60 * Math.sin(k * Math.PI * 3)])); if (row) { row.sent = await controlsSent() - n0; row.asks = await asked('pad'); } }
      } else {
        await phase('play window', 'tempo', () => drag('#side-panel #bpm-display', k => [0, -45 * Math.sin(k * Math.PI * 3)]));
      }
      await win.send('Emulation.setCPUThrottlingRate', {rate: 1});
      on = page; await win.close();
      await read(`__vizi.sidePanel.close(${J(id)}), true`); await sleep(400);
    }
  }
  console.table(rows);
  for (const r of rows) {
    const tag = `${r.at} ${r.panel} ${r.phase}`;
    if (r.phase !== 'idle') assert.ok(r.longMax <= LIMIT.long, `${tag}: a long task of ${r.longMax} ms (limit ${LIMIT.long})`);
    assert.ok(r.dispPerFrame <= LIMIT.displayPerFrame, `${tag}: the display repainted ${r.dispPerFrame}× per frame`);
    if (r.phase !== 'idle') assert.ok(r.fps >= LIMIT.minFps, `${tag}: ${r.fps} fps (least ${LIMIT.minFps})`);
    if (/^mixer/.test(r.panel) && r.phase === 'knob') assert.ok(r.turned > 20, `${tag}: the knob turned (${r.turned} values)`);
    if (r.panel === 'export') {
      assert.ok(r.longMax <= LIMIT.playLong, `${tag}: a long task of ${r.longMax} ms while the fraction steps (limit ${LIMIT.playLong})`);
      assert.ok(r.moves >= 10, `${tag}: the percent moved (${r.moves} points)`);
      assert.equal(r.shell, 0, `${tag}: the main window's shell measured ${r.shell} times while only the fraction moved`);
    }
    if (/^(sound|play) window$/.test(r.panel)) {
      assert.ok(r.longMax <= LIMIT.playLong, `${tag}: a long task of ${r.longMax} ms in its window (limit ${LIMIT.playLong})`);
      assert.ok(r.fps >= LIMIT.playFps, `${tag}: ${r.fps} fps in its window (least ${LIMIT.playFps})`);
    }
    if (r.panel === 'mixer' && r.phase === 'live') {
      assert.ok(r.longMax <= LIMIT.playLong, `${tag}: a long task of ${r.longMax} ms while the live display moves (limit ${LIMIT.playLong})`);
      assert.ok(r.fps >= LIMIT.playFps, `${tag}: ${r.fps} fps while the live display moves (least ${LIMIT.playFps})`);
      assert.equal(r.shell, 0, `${tag}: the shell measured ${r.shell} times while only the live display moved`);
      assert.ok(r.lit, `${tag}: the live display showed the signal`);
    }
    if (r.panel === 'drums' && r.phase === 'play') {
      assert.ok(r.longMax <= LIMIT.playLong, `${tag}: a long task of ${r.longMax} ms while the playhead moves (limit ${LIMIT.playLong})`);
      assert.ok(r.fps >= LIMIT.playFps, `${tag}: ${r.fps} fps while the playhead moves (least ${LIMIT.playFps})`);
      assert.ok(r.moves > 8, `${tag}: the playhead moved (${r.moves} cells lit and let go)`);
      assert.equal(r.shell, 0, `${tag}: the shell measured ${r.shell} times while only the playhead moved`);
    }
  }
  // The window's moves reach the main window's pad model as they happen: at least 20 asks a second, never more than one
  // a frame (the latest value). No pad move is lost on either path, each counted by what that path sends: the docked pad
  // sends every value its pad takes (the press and each move), so the engine hears each one; the window sends a frame's
  // latest value once (a press and the first move in one frame are one value), so the engine hears once for every frame
  // in which the window's pad took a value. (Comparing the two paths' totals instead differs by the press alone.)
  const docked = rows.find(r => r.at.startsWith('Sound docked') && r.phase === 'pad');
  assert.ok(docked, 'the docked pad was dragged');
  assert.ok(docked.padEvents >= 40, `the docked pad took ${docked.padEvents} values in 2 s`);
  assert.equal(docked.sent, docked.padEvents, `the engine heard each of the docked pad's values (${docked.sent} of ${docked.padEvents})`);
  for (const p of ['pad', 'knob']) {
    const w = rows.find(r => r.panel === 'sound window' && r.phase === p); if (!w) continue;
    assert.ok(w.asks >= 40 && w.asks <= 2 * 61 + 2, `the Sound window's ${p} asked the main window ${w.asks} times in 2 s (a frame's latest value)`);
    if (p === 'pad') {
      assert.ok(w.padFrames >= 40, `the window's pad took values in ${w.padFrames} frames in 2 s`);
      assert.equal(w.sent, w.padFrames, `the engine heard the window's pad once for each frame it took a value in (${w.sent} of ${w.padFrames} frames, ${w.padEvents} values)`);
    }
  }
  console.log('ok the panels hold their frame rate under 4× CPU throttling, band closed and open; the drum playhead costs the shell nothing; Sound and Play hold 30 fps in their windows');
} finally { close(); }
