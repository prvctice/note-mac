#!/usr/bin/env node
// Film the transitions (DIRECTION.md, How we work: motion is checked on film, not from a picture of the settled state).
// Each transition runs on its own fresh desktop page (index.html?desktop=1 on the fake desktop host, the 1440 × 900
// window's page; the Export window's own page for its states), in muted headless Chrome, its own $TMPDIR profile. No
// app window, no sound.
//
// The clock: the page's virtual time is paused (Emulation.setVirtualTimePolicy) and moved on STEP ms a frame, so the
// page's timers, requestAnimationFrame and performance.now step evenly; every CSS transition and animation is paused as
// it appears (document.getAnimations()) and its currentTime moved on by the same STEP, so the CSS motion and the
// scripts' motion run on one even, repeatable clock. After each step: a picture (for the contact sheet) and the
// measurements: each tracked element's box and its visible opacity (the product of its and its ancestors' opacity; 0
// when hidden), and for the rail's Display (a canvas) the ink in a part's zone.
//
// What it finds, per transition:
//   snap   a moving element's box covers more than 60 % of its whole travel in one frame (travel 16 px or more), or a
//          box appears or leaves in one frame while it is visible
//   flash  the moving surface's visible opacity (or a Display part's ink) drops to nothing for a frame or more between
//          frames where it shows (a transition with `blank: ms` dips through nothing by design, as a swapped panel's
//          contents do, one fading out before the other fades in: only a blank standing longer than that is a flash)
//   shift  something that should stay put moves more than 1 px
//   stall  a frame identical to the one before while the transition is under way (between the first and the last
//          frame that changed)
//
//   node scripts/film.mjs [--only name,name]        contact sheets and film.json in artifacts/usability/film/
// tests/desktop-ui/film.mjs (npm run test:ui-film) runs the same and judges it.
import {mkdirSync, writeFileSync, rmSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../tests/lib/browser.mjs';
import {openExportWindow} from '../tests/lib/fake-desktop.mjs';
import {SONG, withDesktopPage} from './desktop-ui-shots.mjs';
import {pageOf} from '../tests/lib/page-sizes.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/[\/]+$/, '');
export const OUT = resolve(ROOT, 'artifacts/usability/film');
export const STEP = 16, TAIL = 160;
const J = JSON.stringify, META = 4;
process.setMaxListeners(64); // a fresh page (and its exit hook) per transition
const PAGE = pageOf('1440x900');

// ===== The page's side: the clock and the measurements.
const PAGE_CLOCK = `window.__film = {
  /** Pause every animation not yet seen (it starts from 0: it appeared in the step just run) and move every one on. */
  /** A one-pixel change each step, so the page always has a new frame to draw (a still page under paused virtual time
      never draws one, and a picture of it would wait forever). Invisible: one corner pixel, alpha 1 %. */
  damage() {
    let d = document.getElementById('film-damage');
    if (!d) { d = document.createElement('i'); d.id = 'film-damage'; d.style.cssText = 'position:fixed;left:0;top:0;width:1px;height:1px;pointer-events:none;z-index:2147483647;background:#fff'; document.documentElement.append(d); }
    d.style.opacity = d.style.opacity === '0.01' ? '0.011' : '0.01';
  },
  step(ms) {
    __film.damage();
    // Styles first, so a transition the last change started exists (and is paused at its start) before it is read.
    void document.documentElement.getBoundingClientRect();
    for (const e of document.querySelectorAll('#side-panel, #side-panel .kit-shell > *, #tracks-band, #note-toasts, .kit-pop')) void getComputedStyle(e).opacity;
    for (const a of document.getAnimations()) {
      // One that had finished before the clock stopped (a panel's way in, filled forwards) is over: left as it is, never
      // rewound to its start (that would film a flash no one sees).
      if (!a.__film && a.playState === 'finished') { a.__film = true; a.__done = true; continue; }
      if (a.__done) continue;
      if (!a.__film) { a.__film = true; a.__t = 0; try { a.pause(); } catch (_) {} }
      else a.__t += ms;
      const end = a.effect?.getComputedTiming?.().endTime;
      try { if (Number.isFinite(end) && a.__t >= end) a.finish(); else a.currentTime = a.__t; } catch (_) {}
    }
  },
  opacity(e) { let o = 1; for (let a = e; a && a.nodeType === 1; a = a.parentElement) { const s = getComputedStyle(a); if (s.display === 'none' || a.hidden) return 0; o *= +s.opacity; } return getComputedStyle(e).visibility === 'hidden' ? 0 : o; },
  measure(spec) {
    const out = {};
    for (const [name, sel] of Object.entries(spec.track || {})) {
      const e = [...document.querySelectorAll(sel)].find(x => x.getClientRects().length) || null;
      if (!e) { out[name] = null; continue; }
      const r = e.getBoundingClientRect();
      out[name] = {box: [r.left, r.top, r.right, r.bottom].map(v => Math.round(v * 10) / 10), op: Math.round(__film.opacity(e) * 1000) / 1000};
    }
    for (const [name, part] of Object.entries(spec.ink || {})) {
      const c = document.querySelector('#rail-display canvas'), z = window.__vizi?.display?.zones?.()[part];
      if (!c || !z) { out[name] = null; continue; }
      const k = c.width / c.getBoundingClientRect().width, w = Math.max(1, Math.round(z.w * k)), h = Math.max(1, Math.round(z.h * k));
      const d = c.getContext('2d').getImageData(Math.round(z.x * k), Math.round(z.y * k), w, h).data;
      let s = 0; for (let i = 0; i < d.length; i += 4) s += d[i] + d[i + 1] + d[i + 2];
      out[name] = {ink: Math.round(s / (w * h)), op: 1};
    }
    return out;
  },
};`;

// ===== The transitions. setup: real time, before the clock stops. act: what starts it (the clock stopped). ms: its
// length. track: elements whose box and opacity are measured (moving: those expected to move or fade; the rest should
// stay put: `still`, compared on `axes`). ink: Display parts measured by their ink. at: [ms, fn] more steps on the way.
const click = sel => async ({page}) => { await page.eval(`document.querySelector(${J(sel)}).click(), true`); };
const dock = async ({page}, id) => { await page.eval(`__vizi.sidePanel.show(${J(id)}), true`); await page.waitFor(`__vizi.sidePanel.shows(${J(id)}) === 'docked'`); await sleep(900); };
const band = async ({page}) => { await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1000); };
const song = async ({fake}) => { await fake.set({loop: SONG}); await sleep(900); };
const edge = {x: 0, y: 0}; // where the band's top edge was pressed (band-drag)
const PANEL = {panel: '#side-panel', shell: '#side-panel .kit-shell', contents: '#side-panel .kit-shell > .body', rail: '#instrument-rail', keys: '#console'};
export const TRANSITIONS = [
  {name: 'panel-open', what: 'Sound opening docked (the rail\'s Sound)', ms: 700, act: click('#audio-toggle'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'panel-close', fades: ['contents'], what: 'Sound closing (its close key)', ms: 700, setup: s => dock(s, 'sound'), act: click('#side-panel-close'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'panel-swap', fades: ['contents'], blank: 60, what: 'Play docked, swapped for Sound (the rail\'s Sound)', ms: 700, setup: s => dock(s, 'play'), act: click('#audio-toggle'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'pop-out', fades: ['contents'], what: 'Sound popping out (the main window\'s side)', ms: 700, setup: s => dock(s, 'sound'), act: click('#side-panel-pop-out'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  // The Visual panel (DIRECTION.md, The Visual panel): its door is the Display's visual word; a choice switches the scene
  // beside it, the panel itself standing still (no flash, nothing moving but the lit row and the choices).
  {name: 'visual-open', what: 'Visual opening docked (the Display\'s visual word)', ms: 700, act: click('#scene-browse'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'visual-close', fades: ['contents'], what: 'Visual closing (its close key)', ms: 700, setup: s => dock(s, 'visual'), act: click('#side-panel-close'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'visual-swap', fades: ['contents'], blank: 60, what: 'Sound docked, swapped for Visual (the Display\'s visual word)', ms: 700, setup: s => dock(s, 'sound'), act: click('#scene-browse'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'visual-pop-out', fades: ['contents'], what: 'Visual popping out (the main window\'s side)', ms: 700, setup: s => dock(s, 'visual'), act: click('#side-panel-pop-out'), track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'visual-switch', what: 'Visual docked, Pool chosen in its list (the scene switches beside it)', ms: 700, setup: s => dock(s, 'visual'),
    act: click('#side-panel .vis-row[data-scene-id=pool] > button.main'),
    track: {panel: '#side-panel', shell: '#side-panel .kit-shell', contents: '#side-panel .kit-shell > .body', list: '#side-panel .vis-list', rail: '#instrument-rail'},
    moving: ['contents', 'list'], still: {panel: 'xywh', shell: 'xywh', rail: 'xywh'}},
  // The Play panel (DIRECTION.md, The Play panel): a scale chosen lights its notes on the octave in place (the lamps
  // switch; the panel and the octave never move or flash); Tap pulses on a press, nothing else moving.
  {name: 'play-scale', what: 'Play docked in key, Minor chosen in the scale\'s Menu (the octave relit)', ms: 500,
    setup: async s => { await dock(s, 'play'); await s.page.eval(`[...document.querySelectorAll('#scalemode-buttons [role=radio]')].find(b => b.textContent.trim() === 'In key').click(), true`); await sleep(500); },
    act: async ({page}) => { await page.eval(`document.querySelector('#side-panel [data-kit=picker][aria-label^="Scale:"]').click(), document.querySelector('.kit-pop [role=menuitemradio][data-label="Minor"]').click(), true`); },
    track: {panel: '#side-panel', shell: '#side-panel .kit-shell', octave: '#root-grid .kit-oct', tempo: '#bpm-display', rail: '#instrument-rail'},
    moving: [], still: {panel: 'xywh', shell: 'xywh', octave: 'xywh', tempo: 'xywh', rail: 'xywh'}},
  {name: 'play-tap', what: 'Play docked, Tap pressed (its face pulses)', ms: 400, setup: s => dock(s, 'play'), act: click('#tap-tempo'),
    track: {tap: '#tap-tempo', octave: '#root-grid .kit-oct', panel: '#side-panel'}, moving: [], still: {tap: 'xywh', octave: 'xywh', panel: 'xywh'}},
  {name: 'put-back', what: 'Sound put back from its window (the main window\'s side)', ms: 700,
    setup: async s => { await dock(s, 'sound'); await s.page.clickOn('#side-panel-pop-out'); await s.page.waitFor(`__vizi.sidePanel.shows('sound') === 'floating'`); await sleep(900); },
    act: async ({fake}) => { await fake.panelWindow('sound', 'dock'); }, track: PANEL, moving: ['panel', 'shell', 'contents'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'menu-open', what: 'A track\'s ⋯ menu opening', ms: 400, setup: async s => { await song(s); await band(s); }, act: click('.tracks-head[data-track="0"] .tracks-more'),
    track: {menu: '.kit-pop', band: '#tracks-band', rail: '#instrument-rail'}, moving: ['menu'], still: {band: 'xywh', rail: 'xywh'}},
  {name: 'menu-close', what: 'A track\'s ⋯ menu closing (Escape)', ms: 400,
    setup: async s => { await song(s); await band(s); await s.page.clickOn('.tracks-head[data-track="0"] .tracks-more'); await sleep(600); },
    act: async ({page}) => { await page.key('Escape'); }, track: {menu: '.kit-pop', band: '#tracks-band', rail: '#instrument-rail'}, moving: ['menu'], still: {band: 'xywh', rail: 'xywh'}},
  {name: 'toast', what: 'A toast appearing, a second stacking under it', ms: 900,
    act: async ({page}) => { await page.eval(`__vizi.shell.say('Track 1 cleared · ⌘Z to undo'), true`); },
    at: [[400, async ({page}) => { await page.eval(`__vizi.shell.say('Take 2 deleted · ⌘Z to undo'), true`); }]],
    track: {first: '#note-toasts .note-toast:nth-child(1)', second: '#note-toasts .note-toast:nth-child(2)', rail: '#instrument-rail'}, moving: ['first', 'second'], still: {rail: 'xywh'}},
  {name: 'toast-fade', fades: ['toast'], what: 'A toast fading after its moment', ms: 1400, lead: 3600,
    act: async ({page}) => { await page.eval(`__vizi.shell.say('Track 1 cleared · ⌘Z to undo'), true`); },
    track: {toast: '#note-toasts .note-toast', rail: '#instrument-rail'}, moving: ['toast'], still: {rail: 'xywh'}},
  {name: 'band-open', what: 'The Tracks band opening', ms: 700, setup: song, act: click('#tracks-toggle'),
    track: {band: '#tracks-band', rail: '#instrument-rail', keys: '#console'}, moving: ['band', 'rail'], still: {rail: 'xw', keys: 'xw'}},
  {name: 'band-close', what: 'The Tracks band closing', ms: 700, setup: async s => { await song(s); await band(s); }, act: click('#tracks-toggle'),
    track: {band: '#tracks-band', rail: '#instrument-rail', keys: '#console'}, moving: ['band', 'rail'], still: {rail: 'xw', keys: 'xw'}},
  // One to four tracks (DIRECTION.md, Lanes for one to four tracks): a track added with the Add key (two to three: the
  // band grows by --lane-more and the lanes are laid out once at each end) and one removed from the last track's ⋯ (three
  // to two). The headers that stay and the lanes' well must never blank; the keys stay put.
  {name: 'track-add', what: 'A third track added (the Add track key)', ms: 700, setup: async s => { await song(s); await band(s); },
    act: click('#tracks-band .tracks-add'),
    track: {band: '#tracks-band', well: '#tracks-band .tracks-well', first: '#tracks-band .tracks-head[data-track="0"]', added: '#tracks-band .tracks-head[data-track="2"]', rail: '#instrument-rail', keys: '#console'},
    moving: ['band', 'well', 'first', 'added'], still: {keys: 'xywh'}},
  {name: 'track-remove', what: 'The third track removed (Remove Track 3 on its ⋯)', ms: 700,
    setup: async s => { await s.fake.set({loop: {...SONG, version: 6, tracks: 3, muted: [false, false, false], soloed: [false, false, false], quantize: [0, .25, 0], instruments: [...SONG.instruments, 'note-organ']}}); await sleep(900); await band(s);
      await s.page.eval(`document.querySelector('#tracks-band .tracks-head[data-track="2"] .tracks-more').click(), true`); await sleep(600); },
    act: click('.kit-pop [role=menu] [data-label="Remove Track 3"]'),
    track: {band: '#tracks-band', well: '#tracks-band .tracks-well', first: '#tracks-band .tracks-head[data-track="0"]', removed: '#tracks-band .tracks-head[data-track="2"]', toast: '#note-toasts .note-toast', rail: '#instrument-rail', keys: '#console'},
    moving: ['band', 'well', 'first', 'toast'], still: {keys: 'xywh'}},
  // A middle track removed (Remove Track 2 on its ⋯): the third moves up into its place (its header keeps its box while
  // its words become the moved track's; the last header leaves).
  {name: 'track-remove-middle', what: 'The middle of three tracks removed (Remove Track 2 on its ⋯)', ms: 700,
    setup: async s => { await s.fake.set({loop: {...SONG, version: 6, tracks: 3, muted: [false, false, false], soloed: [false, false, false], quantize: [0, .25, 0], instruments: [...SONG.instruments, 'note-organ'],
      layers: [...SONG.layers, {track: 2, notes: [{id: 900, beat: 1, duration: 2, midi: 67, velocity: .7}]}]}}); await sleep(900); await band(s);
      await s.page.eval(`document.querySelector('#tracks-band .tracks-head[data-track="1"] .tracks-more').click(), true`); await sleep(600); },
    act: click('.kit-pop [role=menu] [data-label="Remove Track 2"]'),
    track: {band: '#tracks-band', well: '#tracks-band .tracks-well', first: '#tracks-band .tracks-head[data-track="0"]', second: '#tracks-band .tracks-head[data-track="1"]', removed: '#tracks-band .tracks-head[data-track="2"]', toast: '#note-toasts .note-toast', rail: '#instrument-rail', keys: '#console'},
    moving: ['band', 'well', 'first', 'second', 'toast'], still: {keys: 'xywh'}},
  // The band's top edge (DIRECTION.md, The band's height): dragged up 120 px, the pointer 8 px a frame (the band, the rail
  // and the headers follow it at once, no lag and no easing; the keys stay put), and a double-click on it going back to the
  // automatic height (easing over --note-dur-frame, as the band does when it opens).
  {name: 'band-drag', what: 'The band\'s top edge dragged up 120 px', ms: 300, setup: async s => { await song(s); await band(s); },
    act: async ({page}) => { const h = await page.box('#tracks-resize'); edge.x = h.x + 120; edge.y = h.y; await page.mouse('mouseMoved', edge.x, edge.y); await page.mouse('mousePressed', edge.x, edge.y); },
    at: [...Array.from({length: 15}, (_, i) => [(i + 1) * STEP, async ({page}) => { await page.mouse('mouseMoved', edge.x, edge.y - 8 * (i + 1), {held: true}); }]),
      [16 * STEP, async ({page}) => { await page.mouse('mouseReleased', edge.x, edge.y - 120); }]],
    track: {band: '#tracks-band', rail: '#instrument-rail', first: '#tracks-band .tracks-head[data-track="0"]', keys: '#console'}, moving: ['band', 'rail', 'first'], still: {keys: 'xywh'}},
  {name: 'band-reset', what: 'A double-click on the band\'s top edge: back to the automatic height', ms: 700,
    setup: async s => { await song(s); await band(s); const h = await s.page.box('#tracks-resize');
      await s.page.mouse('mouseMoved', h.x + 120, h.y); await s.page.mouse('mousePressed', h.x + 120, h.y);
      for (let y = 8; y <= 160; y += 8) { await s.page.mouse('mouseMoved', h.x + 120, h.y - y, {held: true}); await sleep(16); }
      await s.page.mouse('mouseReleased', h.x + 120, h.y - 160); await s.page.mouse('mouseMoved', 4, 4); await sleep(900); },
    act: async ({page}) => { const h = await page.box('#tracks-resize');
      for (const clickCount of [1, 2]) { await page.mouse('mousePressed', h.x + 120, h.y, {clickCount}); await page.mouse('mouseReleased', h.x + 120, h.y, {clickCount}); } },
    track: {band: '#tracks-band', rail: '#instrument-rail', first: '#tracks-band .tracks-head[data-track="0"]', keys: '#console'}, moving: ['band', 'rail', 'first'], still: {keys: 'xywh'}},
  {name: 'count-in-enter', what: 'The rail Display entering the count-in (⌘R)', ms: 700, setup: song,
    act: async ({page}) => { await page.key('r', META); }, ink: {time: 'time', rec: 'rec'}, track: {rail: '#instrument-rail'}, moving: [], inkMoving: ['time'], still: {rail: 'xywh'}},
  {name: 'count-in-leave', what: 'The rail Display leaving the count-in (the take starting)', ms: 900, setup: song, lead: 0,
    act: async ({page}) => { await page.key('r', META); }, skip: 1700, ink: {time: 'time', rec: 'rec'}, track: {rail: '#instrument-rail'}, moving: [], inkMoving: ['time'], still: {rail: 'xywh'}},
  {name: 'sound-key', what: 'The sound key turned off and on again', ms: 900, act: click('#sound-toggle'), at: [[450, click('#sound-toggle')]],
    ink: {keyInk: 'out', soundInk: 'sound'}, track: {key: '#sound-toggle', rail: '#instrument-rail'}, moving: [], inkMoving: ['keyInk', 'soundInk'], still: {key: 'xywh', rail: 'xywh'}},
  {name: 'export-window', what: 'The Export window stepping: rendering 10 %, 42 %, finished', ms: 1100, exportWindow: true,
    track: {screen: '#export-screen', bar: '#export-screen .kit-display, #export-screen canvas', done: '#export-done', stop: '#export-stop'}, moving: [], still: {screen: 'xywh'}},
];

// ===== One film.
async function advance(page, ms, real = false) { if (real) return sleep(ms); const done = page.once('Emulation.virtualTimeBudgetExpired', 20000); await page.send('Emulation.setVirtualTimePolicy', {policy: 'advance', budget: ms}); await done; }
async function filmOn(target, t, s, dir) {
  const page = target;
  await page.eval(PAGE_CLOCK + '; true');
  const spec = {track: t.track || {}, ink: t.ink || {}};
  // The Export window's page draws no new frame for a picture under paused virtual time (a second tab, kept in the
  // background by the browser): it is filmed on the real clock, its CSS motion still stepped by STEP.
  const real = !!t.realTime;
  if (!real) await page.send('Emulation.setVirtualTimePolicy', {policy: 'pause'});
  // The picture before it starts (frame -1): what appears or leaves is judged against it.
  const before = {t: -STEP, file: null, same: false, m: await page.eval(`__film.measure(${J(spec)})`)};
  // Every animation the act starts is paused at its start at once (it would run on the real clock until the first step).
  const acted = async fn => { await fn?.(s); await page.eval(`__film.step(0), true`); };
  if (t.lead) { await acted(t.act); await advance(page, t.lead, real); await page.eval(`__film.step(${t.lead}), true`); }
  else await acted(t.act);
  if (t.skip) { await advance(page, t.skip, real); await page.eval(`__film.step(${t.skip}), true`); }
  const frames = [before], at = [...(t.at || [])];
  const n = Math.ceil((t.ms + TAIL) / STEP);
  let last = '';
  for (let i = 0; i <= n; i++) {
    const dbg = process.env.FILM_DEBUG ? m => console.log('  ·', i, m) : () => {};
    if (i) { dbg('advance'); await advance(page, STEP, real); dbg('step'); await page.eval(`__film.step(${STEP}), true`); }
    dbg('measure');
    const time = i * STEP;
    while (at.length && at[0][0] <= time) { const [, fn] = at.shift(); await acted(fn); }
    const m = await page.eval(`__film.measure(${J(spec)})`);
    dbg('shot');
    const {data} = await page.send('Page.captureScreenshot', {format: 'jpeg', quality: 55, clip: {x: 0, y: 0, width: t.width || PAGE.width, height: t.height || PAGE.height, scale: t.scale || .25}});
    const file = `f${String(i).padStart(3, '0')}.jpg`;
    writeFileSync(resolve(dir, file), Buffer.from(data, 'base64'));
    frames.push({t: time, file, same: data === last, m}); last = data;
  }
  return frames;
}

/** Judge a film: snaps, flashes, shifts and stalls, with numbers. */
export function judge(t, frames) {
  const faults = {snap: [], flash: [], shift: [], stall: [], pop: []};
  // In view: a box with area inside the page (one travelled out of the frame and then removed is no pop).
  const fades = t.fades || [];
  const inView = v => v && v.op > .5 && v.box[2] - v.box[0] > 2 && v.box[3] - v.box[1] > 2 && v.box[2] > 0 && v.box[0] < (t.width || PAGE.width) && v.box[3] > 0 && v.box[1] < (t.height || PAGE.height);
  const series = name => frames.map(f => f.m[name]);
  for (const name of t.moving || []) {
    const s = series(name);
    // A box appearing or leaving in one frame while it shows.
    for (let i = 1; i < s.length; i++) {
      // A whole surface appearing or leaving at once (a menu, as a desktop menu does) is reported, not judged.
      // One that should fade (t.fades) and leaves at once is a snap.
      // (Not the first picture after a lead or a skip: the frames between were not filmed.)
      if ((!s[i - 1] || s[i - 1].op < .05) && inView(s[i]) && !(i === 1 && (t.lead || t.skip))) (fades.includes(name) ? faults.snap : faults.pop).push({what: name, at: frames[i].t, kind: 'appears in one frame at opacity ' + s[i].op});
      if (inView(s[i - 1]) && (!s[i] || s[i].op < .05)) (fades.includes(name) ? faults.snap : faults.pop).push({what: name, at: frames[i].t, kind: 'leaves in one frame from opacity ' + s[i - 1].op});
    }
    // A box's jump counts only where it shows (a box moved while transparent is seen by no one).
    const boxes = s.map((v, i) => v && v.op > .05 ? {i, b: v.box} : null).filter(Boolean);
    if (boxes.length > 2) {
      const edge = (a, b) => Math.max(...a.map((v, k) => Math.abs(v - b[k])));
      let travel = 0; const d = [];
      for (let k = 1; k < boxes.length; k++) { const x = boxes[k].i === boxes[k - 1].i + 1 ? edge(boxes[k].b, boxes[k - 1].b) : 0; d.push(x); travel += x; }
      const most = Math.max(0, ...d);
      if (travel >= 16 && most > .6 * travel) { const k = d.indexOf(most); faults.snap.push({what: name, at: frames[boxes[k + 1].i].t, kind: `moves ${most.toFixed(1)} of ${travel.toFixed(1)} px in one frame`}); }
    }
    // A flash: its opacity at nothing between frames where it shows.
    const op = s.map(v => v ? v.op : 0), top = Math.max(...op);
    if (top > .2) for (let i = 1; i < op.length - 1; i++) {
      if (op[i] < .02 * top && op.slice(0, i).some(v => v > .5 * top) && op.slice(i + 1).some(v => v > .5 * top)) {
        let j = i; while (j < op.length && op[j] < .02 * top) j++;
        const blank = (j - i) * STEP;
        if (t.blank && blank <= t.blank) { i = j - 1; continue; }
        faults.flash.push({what: name, at: frames[i].t, kind: `opacity ${op[i]} between ${Math.max(...op.slice(0, i))} and ${Math.max(...op.slice(i + 1))}, blank ${blank} ms`}); break;
      }
    }
  }
  for (const name of t.inkMoving || []) {
    const s = series(name).map(v => v ? v.ink : 0), top = Math.max(...s);
    if (top > 0) for (let i = 1; i < s.length - 1; i++) {
      if (s[i] < .25 * Math.min(Math.max(...s.slice(0, i)), Math.max(...s.slice(i + 1))) && s.slice(0, i).some(v => v > .5 * top) && s.slice(i + 1).some(v => v > .5 * top)) { faults.flash.push({what: name, at: frames[i].t, kind: `ink ${s[i]} between ${Math.max(...s.slice(0, i))} and ${Math.max(...s.slice(i + 1))}`}); break; }
    }
  }
  for (const [name, axes] of Object.entries(t.still || {})) {
    const s = series(name).filter(Boolean); if (s.length < 2) continue;
    const pick = b => ({x: b[0], y: b[1], w: b[2] - b[0], h: b[3] - b[1]});
    const first = pick(s[0].box);
    let worst = 0, at = 0;
    s.forEach((v, i) => { const p = pick(v.box); for (const a of axes) { const dv = Math.abs(p[a] - first[a]); if (dv > worst) { worst = dv; at = i; } } });
    if (worst > 1) faults.shift.push({what: name, at: frames[at].t, kind: `moves ${worst.toFixed(1)} px (${axes})`});
  }
  const changed = frames.map((f, i) => i > 1 && !f.same).map((v, i) => v ? i : -1).filter(i => i >= 0);
  if (changed.length) { const a = changed[0], b = changed.at(-1); for (let i = a + 1; i < b; i++) if (frames[i].same) faults.stall.push({at: frames[i].t}); }
  return {faults, changedFrom: changed.length ? frames[changed[0]].t : null, changedTo: changed.length ? frames[changed.at(-1)].t : null};
}

/** A contact sheet of the film's frames, its faults marked, as one PNG beside the frames. */
async function sheet(launched, t, frames, result, dir) {
  const marks = new Map();
  for (const [kind, list] of Object.entries(result.faults)) for (const f of list) { const k = f.at; marks.set(k, [...(marks.get(k) || []), kind + (f.what ? ' ' + f.what : '')]); }
  // The sheet holds the frames up to three after the last change (the rest are the settled picture, counted above).
  const lastAt = result.changedTo ?? 0, shown = frames.filter(f => f.file && f.t <= lastAt + 3 * STEP);
  const cells = shown.map(f => `<figure class="${f.same ? 'same' : ''} ${marks.has(f.t) ? 'bad' : ''}"><img src="${f.file}"><figcaption>${f.t} ms${f.same ? ' · same' : ''}${marks.has(f.t) ? ' · ' + marks.get(f.t).join(', ') : ''}</figcaption></figure>`).join('');
  const html = `<!doctype html><meta charset=utf-8><style>body{margin:0;padding:16px;background:#0d0d0c;color:#f2efe8;font:12px/16px Helvetica Neue,Helvetica,sans-serif}
    h1{font-size:14px;font-weight:500;margin:0 0 4px}p{margin:0 0 12px;color:#bdbab3}.g{display:grid;grid-template-columns:repeat(${t.cols || 6},auto);gap:6px;justify-content:start}
    figure{margin:0}img{display:block;border:1px solid #333}figcaption{color:#a19e98}.same figcaption{color:#666}.bad img{border-color:#ff6b5e}.bad figcaption{color:#ff6b5e}</style>
    <h1>${t.what}</h1><p>${STEP} ms a frame · ${frames.length} frames (${shown.length} shown) · changes ${result.changedFrom ?? '–'}–${result.changedTo ?? '–'} ms · snaps ${result.faults.snap.length} · flashes ${result.faults.flash.length} · shifts ${result.faults.shift.length} · stalls ${result.faults.stall.length} · pops ${result.faults.pop.length}</p><div class=g>${cells}</div>`;
  writeFileSync(resolve(dir, 'sheet.html'), html);
  const p = await launched.newPage({width: 1600, height: 900});
  try {
    await p.goto(p.url('artifacts/usability/film/' + t.name + '/sheet.html'));
    await sleep(400);
    const h = await p.eval(`document.documentElement.scrollHeight`), w = await p.eval(`document.documentElement.scrollWidth`);
    const {data} = await p.send('Page.captureScreenshot', {format: 'png', captureBeyondViewport: true, clip: {x: 0, y: 0, width: w, height: h, scale: 1}});
    writeFileSync(resolve(OUT, t.name + '.png'), Buffer.from(data, 'base64'));
  } finally { await p.close(); }
}

/** Film every transition (or those named); returns {name: {what, frames, ...judge}}. */
export async function filmAll({only = null, log = console.log} = {}) {
  mkdirSync(OUT, {recursive: true});
  const results = {};
  for (const t of TRANSITIONS) {
    if (only && !only.includes(t.name)) continue;
    const dir = resolve(OUT, t.name); rmSync(dir, {recursive: true, force: true}); mkdirSync(dir, {recursive: true});
    await withDesktopPage(async s => {
      const {page, fake, launched} = s;
      await sleep(1500);
      await t.setup?.(s);
      let frames;
      if (t.exportWindow) {
        // The Export window's own page: its states stepping as the export runs (the main window's fake drives it).
        await fake.set({loop: SONG}); await sleep(600);
        await fake.set({exportMs: 6000, exportHold: .1, exportSheetMs: 0});
        await page.eval(`window.NoteDesktop.menu('export-audio'), true`);
        await page.waitFor(`(d => !!d && d.open)(__fakeDesktop.state().dialogs.export)`, {what: 'the Export window asked for', timeout: 10000});
        const win = await openExportWindow(launched);
        await win.waitFor(`document.getElementById('export-screen')?.dataset.percent === '10%'`, {what: 'rendering 10 %', timeout: 10000}); await sleep(600);
        // A background tab draws no frames (its pictures would never come): the window's page in front while filmed.
        await win.send('Page.bringToFront');
        t.width = 460; t.height = 264; t.scale = .8; t.cols = 5; t.realTime = true;
        t.act = async () => { await fake.set({exportHold: .42}); };
        t.at = [[500, async () => { await fake.set({exportHold: null, exportMs: 0}); }]];
        frames = await filmOn(win, t, s, dir);
      } else frames = await filmOn(page, t, s, dir);
      const result = judge(t, frames);
      await sheet(launched, t, frames, result, dir);
      results[t.name] = {what: t.what, frames: frames.length, ...result};
      const f = result.faults;
      log(`${t.name}: ${frames.length} frames; changes ${result.changedFrom}–${result.changedTo} ms; snaps ${f.snap.length}, flashes ${f.flash.length}, shifts ${f.shift.length}, stalls ${f.stall.length}, pops ${f.pop.length}` +
        [...f.snap, ...f.flash, ...f.shift, ...f.pop].map(x => `\n    ${x.what} at ${x.at} ms: ${x.kind}`).join(''));
    }, {width: PAGE.width, height: PAGE.height});
  }
  writeFileSync(resolve(OUT, 'film.json'), JSON.stringify(results, null, 1));
  return results;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2), at = args.indexOf('--only');
  filmAll({only: at >= 0 ? args[at + 1].split(',') : null}).then(() => console.log('wrote ' + OUT), error => { console.error(error); process.exit(1); });
}
