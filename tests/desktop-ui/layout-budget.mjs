// The frame's budget (styles/instrument-tokens.css; src/ui/side-panel.ts):
// on the real desktop page and the fake desktop host, muted headless Chrome, one window size at a time, no app window,
// no sound. At the real pages (the whole window, the page's own 32 px title strip at its top: tests/lib/page-sizes.mjs) of
// the 960x680 window (the desktop's minimum), 1280x800, 1440x900 (the default), a zoomed 14-inch MacBook's (1512x949),
// 1728x1117 and 2560x1440. Heights below are of the room under the strip:
//   - Tracks compacts the keyboard and chord plate together. Closing Tracks restores both. With no side
//     panel the Tracks band keeps its natural height (clamp(276, 36vh, 340)).
//   - The rail is one 64 px row and its Display shows the "sound" part.
//   - With a panel docked and the band open (two tracks, the keys shown): the panel's body is at least the size's
//     floor (194 / 306 / 363 at the 960, 1280 and 1440 windows); the scene is at least
//     300 tall from 1280 up; the keys and the lanes give way in that order (keys first, to 64, or 48 on a page under 900
//     high; lanes no shorter than 64); every control in a track's header has a hit area of 28 x 28 or more and none
//     overlaps another.
//   - The desktop's own margins: the frame's sides 8 (the room under the last block too), its top edge 6 under the strip (the strip parts the page from the screen), the band's air 4
//     over the ruler and 6 over the keys.
//   - More lanes than the room: three (two tracks and a Drums lane), and four tracks with the Drums lane, on a page under
//     900 high with a panel docked: the band is no taller than with two tracks, its lanes scroll inside it, whole and
//     alike, and the armed lane is kept in view; with no panel four tracks grow the band by --lane-more each past two; at every size no track
//     lane is partly in view (whole lanes: the view holds a whole number of them, the scroll a lane at a time).
//   - The split: the default panel is 46 % of the room held to 620-760, the scene keeps 400 (the panel 480).
//   - Forced short (the band given less than two lanes at their minimum), the lanes scroll inside the band with the
//     ruler pinned, and the headers scroll with them.
//   node tests/desktop-ui/layout-budget.mjs        (needs the TypeScript build: npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName, under, STRIP} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify;
// The floor of the panel's body (the shell's scrolling area between its 56 px head and its display row, CSS px) with a panel docked and the band open, per size; 2560's is today's.
const FLOOR = {960: 194, 1280: 306, 1440: 363, 1512: 390, 1728: 480, 2560: 576};
const SIZES = DESKTOP_PAGES.map(p => [p.width, p.height, FLOOR[p.width], p]);
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const rows = [];

const MEASURE = `(() => {
  const r = sel => { const e = document.querySelector(sel); if (!e) return null; const b = e.getBoundingClientRect(); return b.width || b.height ? {x: b.left, y: b.top, w: b.width, h: b.height} : null; };
  const scene = [...document.querySelectorAll('canvas[id$=-canvas]')].find(c => { const b = c.getBoundingClientRect(); return b.width > 1 && getComputedStyle(c).visibility !== 'hidden' && getComputedStyle(c).display !== 'none'; });
  const rim = r('#instrument-rim');
  const heads = [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(h => h.getBoundingClientRect().height);
  const fit = document.querySelector('#rail-display .note-display')?.dataset.fit || '';
  const sound = document.getElementById('audio-toggle');
  // The panel's body as the frame gives it: the shell less its head and the display row at its one-line, tall form (92).
  // (Inside it the panel may lend room to its display's graphic, or tighten the row when short: kit.ts, Short panels.)
  const shell = document.querySelector('#side-panel .kit-shell'), head = shell?.querySelector(':scope > .head');
  const body = shell && head ? {h: shell.getBoundingClientRect().height - head.getBoundingClientRect().height - 92} : null;
  return {panel: r('#side-panel'), body, rim, band: document.body.classList.contains('tracks-open') ? r('#tracks-band') : null,
    keys: r('#keyboard'), plate: r('#chord-plate'), plateFit: document.querySelector('#chord-plate')?.dataset.fit,
    rail: r('#instrument-rail'), heads, fit, soundOnDisplay: !!sound && !sound.classList.contains('rail-word'),
    // One row: every part of the rail (its buttons, the Display) starts within one cap's height of the others.
    railSpread: (t => Math.max(...t) - Math.min(...t))([...document.querySelectorAll('#instrument-rail button, #rail-display')].filter(e => { const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0 && getComputedStyle(e).visibility !== 'hidden'; }).map(e => e.getBoundingClientRect().top)),
    lanes: window.__vizi?.timeline?.lanes || null, cover: document.body.classList.contains('side-cover')};
})()`;
// Every control in the track headers: its box, and any two that overlap.
const HITS = `(() => {
  const all = [...document.querySelectorAll('#tracks-band .tracks-head')].flatMap(h => [...h.querySelectorAll('button, [role=button]')]).filter(b => { const r = b.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(b).visibility !== 'hidden'; });
  const boxes = all.map(b => { const r = b.getBoundingClientRect(); return {name: b.getAttribute('aria-label') || b.textContent.trim().slice(0, 20), x: r.left, y: r.top, w: r.width, h: r.height, head: b.closest('.tracks-head').getBoundingClientRect()}; });
  const small = boxes.filter(b => b.w < 28 || b.h < 28).map(b => b.name + ' ' + Math.round(b.w) + 'x' + Math.round(b.h));
  const outside = boxes.filter(b => b.y < b.head.top - .5 || b.y + b.h > b.head.bottom + .5).map(b => b.name);
  const overlaps = [];
  for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
    const a = boxes[i], b = boxes[j], w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x), h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
    if (w > .5 && h > .5 && !all[i].contains(all[j]) && !all[j].contains(all[i])) overlaps.push(a.name + ' / ' + b.name);
  }
  return {count: boxes.length, small, outside, overlaps};
})()`;

for (const [width, height, floor, pg] of SIZES) {
  const {page, close} = await launch({root: ROOT, width, height});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e), tag = windowName(pg);
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(1200);
    await fake.set({tempo: 100, loop: SONG}); await sleep(900);
    await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem?.('note.side-panel-width.v1'), true)`); await sleep(700);
    const inner = under(pg), kbNatural = Math.round(clamp(.14 * inner, 96, 140)), bandNatural = Math.round(clamp(.36 * inner, 276, 340));
    const near = (a, b, d = 1.5) => Math.abs(a - b) <= d;

    // ---- Tracks alone compacts both controls, even at the largest window.
    if (await read(`document.body.classList.contains('tracks-open')`)) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    const rest = await read(MEASURE);
    assert.ok(near(rest.keys.h, kbNatural), `${tag} rest: the keys keep ${kbNatural}: ${J(rest.keys)}`);
    assert.ok(near(rest.plate.h, kbNatural) && rest.plateFit !== 'compact', tag + ': chord plate starts at full height');
    assert.ok(near(rest.rail.h, 64), `${tag}: the rail is 64 tall: ${J(rest.rail)}`);
    assert.ok(rest.railSpread < 30, `${tag}: the rail is one row (its parts' tops within ${Math.round(rest.railSpread)} px)`);
    assert.ok(rest.soundOnDisplay && !/no-sound/.test(rest.fit), `${tag}: the Display shows "sound" (${rest.fit})`);
    await page.clickOn('#tracks-toggle'); await sleep(900);
    const open = await read(MEASURE);
    assert.ok(near(open.band.h, bandNatural), tag + ': Tracks keeps its natural height');
    assert.ok(near(open.keys.h, 64) && near(open.plate.h, 64) && open.plateFit === 'compact', tag + ': compact keys and chords');
    assert.ok(near(open.band.y + open.band.h, open.keys.y), tag + ': Tracks ends at the keys');

    // ---- A panel docked and the band open.
    await read(`__vizi.sidePanel.show('play'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'play'`); await sleep(1200);
    const m = await read(MEASURE), hits = await read(HITS);
    const room = width - 3 * 8, wantPanel = Math.round(Math.max(480, Math.min(room - 400, clamp(.46 * room, 620, 760))));
    const row = {size: pg.window + ' window', page: width + 'x' + height, body: Math.round(m.body.h), panelW: Math.round(m.panel.w), scene: Math.round(m.rim.w) + 'x' + Math.round(m.rim.h),
      lanes: m.heads.map(Math.round).join('/'), keys: Math.round(m.keys.h), band: Math.round(m.band.h)};
    rows.push(row);
    assert.ok(m.body.h >= floor, `${tag}: the panel's body is at least ${floor}: ${J(row)}`);
    if (width >= 1280) assert.ok(m.rim.h >= 300, `${tag}: the scene is at least 300 tall: ${J(row)}`);
    assert.ok(near(m.panel.w, wantPanel), `${tag}: the panel is ${wantPanel} wide (46 % of ${room} held to 620-760, the scene 400): ${J(row)}`);
    assert.ok(m.rim.w >= 400 - 1, `${tag}: the scene keeps 400: ${J(row)}`);
    const kbLeast = inner < 900 ? 48 : 64;
    assert.ok(near(m.keys.h, kbLeast) && near(m.plate.h, kbLeast) && m.plateFit === 'compact', tag + ': docked keys and chords stay compact');
    assert.ok(m.heads.every(h => h >= 64 - 1), `${tag}: lanes at least 64: ${J(row)}`);
    // The desktop's margins: the frame's sides 8, its top edge 6; the band's air 4 over its ruler, 6 over the keys.
    const air = await read(`(() => { const s = getComputedStyle(document.getElementById('tracks-band')); return {top: Math.round(document.getElementById('side-panel').getBoundingClientRect().top), t: s.paddingTop, b: s.paddingBottom, left: Math.round(document.getElementById('side-panel').getBoundingClientRect().left), right: Math.round(innerWidth - document.getElementById('instrument-rim').getBoundingClientRect().right)}; })()`);
    assert.deepEqual(air, {top: STRIP + 6, t: '4px', b: '6px', left: 8, right: 8}, `${tag}: the desktop's margins`);
    assert.deepEqual([hits.small, hits.overlaps, hits.outside], [[], [], []], `${tag}: every header control 28 x 28 or more, in its header, none overlapping: ${J(hits)}`);
    assert.ok(hits.count >= 12, `${tag}: the headers keep every control (${hits.count})`);
    assert.equal(m.lanes?.max, 0, `${tag}: two lanes fit, no scroll`);

    // ---- Forced short: the lanes scroll in the band, the ruler pinned, the headers with them.
    await read(`document.body.style.setProperty('--tracks-h', '170px'), true`); await sleep(1100);
    const s0 = await read(MEASURE);
    assert.ok(s0.lanes.max > 0 && await read(`document.getElementById('tracks-band').classList.contains('lanes-scroll')`), `${tag} forced short: the lanes scroll: ${J(s0.lanes)}`);
    assert.ok(s0.lanes.heights.every(h => h >= 63), `${tag} forced short: each lane keeps 64: ${J(s0.lanes)}`);
    const where = `(() => { const w = document.querySelector('#tracks-band .tracks-well').getBoundingClientRect(), h = document.querySelector('#tracks-band .tracks-head').getBoundingClientRect(), t = __vizi.timeline;
      return {ruler: !!t.hit(w.width / 2, 20)?.ruler, lane0: t.hit(w.width / 2, 36 + 8 - 0)?.track ?? null, head: Math.round(h.top), offset: t.lanes.offset, scrolled: document.querySelector('#tracks-band .tracks-lanes-heads').scrollTop}; })()`;
    const a = await read(where);
    const box = await read(`(r => ({x: r.left + r.width / 2, y: r.top + 36 + 20}))(document.querySelector('#tracks-band .tracks-well').getBoundingClientRect())`);
    await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: box.x, y: box.y, deltaX: 0, deltaY: 40});
    await sleep(400);
    const b = await read(where);
    assert.ok(b.offset > a.offset && b.ruler, `${tag} forced short: a wheel over the lanes scrolls them and the ruler stays: ${J({a, b})}`);
    assert.ok(Math.abs(b.scrolled - b.offset) <= 1 && Math.abs((a.head - b.head) - (b.offset - a.offset)) <= 1, `${tag} forced short: the headers scroll with the lanes: ${J({a, b})}`);
    await read(`document.body.style.removeProperty('--tracks-h'), true`); await sleep(900);
    assert.equal((await read(MEASURE)).lanes.max, 0, `${tag}: given room again, the lanes stop scrolling`);

    // ---- Three lanes: a drum beat gives the song its Drums lane.
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await page.waitFor(`document.body.classList.contains('tracks-drums')`, {what: tag + ' the Drums lane'}); await sleep(1100);
    const d = await read(MEASURE);
    // Whole lanes: no track lane partly in view (its header wholly inside the lanes' view, or wholly outside it).
    const WHOLE = `(() => { const v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect();
      return [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(h => { const r = h.getBoundingClientRect(); const inside = r.top >= v.top - 1 && r.bottom <= v.bottom + 1, outside = r.bottom <= v.top + 1 || r.top >= v.bottom - 1;
        return {track: h.dataset.track, top: Math.round(r.top - v.top), h: Math.round(r.height), view: Math.round(v.height), whole: inside || outside, seen: inside}; }); })()`;
    const whole = await read(WHOLE);
    assert.ok(whole.every(l => l.whole) && whole.some(l => l.seen), `${tag} three lanes: no track lane partly in view: ${J(whole)}`);
    if (inner < 900) {
      assert.ok(near(d.band.h, m.band.h), `${tag} three lanes: the band holds two lanes' height (${Math.round(d.band.h)} vs ${Math.round(m.band.h)})`);
      assert.ok(d.body.h >= floor, `${tag} three lanes: the panel's body still at least ${floor}: ${Math.round(d.body.h)}`);
      assert.ok(d.lanes.max > 0 || d.lanes.heights.every(h => h >= 63), `${tag} three lanes: the lanes scroll, or each keeps 64: ${J(d.lanes)}`);
      if (d.lanes.max > 0) {
        // Arm Track 2 (its name): the lanes scroll to show it whole; Track 1 again: back to the top.
        await read(`__vizi.looper.arm(1), true`); await page.waitFor(`__vizi.looper.armed === 1`, {what: 'Track 2 armed'}); await sleep(700);
        const two = await read(`(() => { const b = __vizi.timeline.lanes, h = document.querySelector('#tracks-band .tracks-head[data-track="1"]').getBoundingClientRect(), v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect();
          return {offset: b.offset, max: b.max, whole: h.top >= v.top - 1 && h.bottom <= v.bottom + 1}; })()`);
        assert.ok(two.offset > 0 && two.whole, `${tag} three lanes: Track 2 armed is scrolled into view, its header whole: ${J(two)}`);
        const armed = await read(WHOLE);
        assert.ok(armed.every(l => l.whole) && armed.find(l => l.track === '1')?.seen, `${tag} three lanes, Track 2 armed: whole lanes, Track 2 seen: ${J(armed)}`);
        await read(`__vizi.looper.arm(0), true`); await page.waitFor(`__vizi.looper.armed === 0`, {what: 'Track 1 armed'}); await sleep(700);
        assert.equal((await read(MEASURE)).lanes.offset, 0, `${tag} three lanes: Track 1 armed is in view again`);
      }
    } else assert.ok(d.lanes.max === 0, `${tag} three lanes: room for all three: ${J(d.lanes)}`);
    row.drumsBand = Math.round(d.band.h); row.drumsScroll = Math.round(d.lanes.max);

    // ---- More lanes than the room: a four-track song
    // with its Drums lane. With the panel docked, a page under 900 high keeps the band at the two-track band's height (it
    // never grows past two lanes' worth there); every size shows whole lanes, all alike, none under 64.
    const four = {version: 6, length: 16, tracks: 4, muted: [false, false, false, false], soloed: [false, false, false, false], quantize: [0, 0, 0, 0], instruments: [null, null, null, null],
      layers: [0, 1, 2, 3].map(t => ({track: t, notes: [{id: t + 1, beat: t, duration: 1, midi: 60 + t, velocity: .7}]}))};
    await fake.set({loop: four}); await page.waitFor(`__vizi.timeline.lanes.heights.length === 4`, {what: tag + ' four lanes'}); await sleep(1100);
    const f4 = await read(MEASURE), whole4 = await read(WHOLE);
    if (inner < 900) assert.ok(near(f4.band.h, m.band.h), `${tag} four tracks, a panel docked: the band holds the two-track band's height (${Math.round(f4.band.h)} vs ${Math.round(m.band.h)})`);
    assert.ok(f4.lanes.heights.every(h => h >= 63) && Math.max(...f4.lanes.heights) - Math.min(...f4.lanes.heights) <= 1, `${tag} four tracks: lanes alike (a pixel of rounding), none under 64: ${J(f4.lanes)}`);
    assert.ok(whole4.every(l => l.whole) && whole4.some(l => l.seen), `${tag} four tracks: no track lane partly in view: ${J(whole4)}`);
    row.fourBand = Math.round(f4.band.h); row.fourScroll = Math.round(f4.lanes.max);
    // No panel: the band's natural height grows by --lane-more for each track past two (none on a page under ~760).
    await read(`__vizi.sidePanel.close?.(), true`); await sleep(1100);
    const free4 = await read(MEASURE), more = clamp(.19 * inner - 142, 0, 72), drums4 = await read(`document.body.classList.contains('tracks-drums')`) ? 38 : 0;
    assert.ok(Math.abs(free4.band.h - (bandNatural + 2 * more + drums4)) <= 2, `${tag} four tracks, no panel: the band is ${Math.round(bandNatural + 2 * more)} (+ ${drums4} for a Drums lane): ${Math.round(free4.band.h)}`);
    row.fourNatural = Math.round(free4.band.h);
    assert.ok(near(free4.keys.h, 64) && free4.plateFit === 'compact', tag + ': closing the panel keeps compact keys');
    await page.clickOn('#tracks-toggle'); await sleep(900);
    const closed = await read(MEASURE);
    assert.equal(closed.band, null, tag + ': Tracks closed');
    assert.ok(near(closed.keys.h, rest.keys.h) && near(closed.plate.h, rest.plate.h), tag + ': both heights restored');
    assert.equal(closed.plateFit, rest.plateFit, tag + ': chord layout restored');
    await fake.set({tempo: 100, loop: SONG}); await sleep(600);
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: false}, gesture: null}); await sleep(600);
    assert.deepEqual(errors, [], tag + ': no page errors');
    console.log('ok', tag, J(row));
  } finally { close(); }
}
console.table(rows);
console.log('PASS layout budget: Tracks compacts and restores the keys and chords, one-row rail with sound, panel body floors, split widths, header hit areas, lanes scroll when forced short');
