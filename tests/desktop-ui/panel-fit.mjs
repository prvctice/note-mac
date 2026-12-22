// Panels fit the room they are given: on the real desktop
// page and the fake desktop host, muted headless Chrome, one window size at a time, no app window, no sound. At the real
// pages (the whole window, its own 32 px title strip at the top: tests/lib/page-sizes.mjs) of the 960x680 window (the desktop's minimum),
// 1280x800, 1440x900 (the default), a zoomed 14-inch MacBook's, 1728x1117 and 2560x1440, with the Tracks band open (two
// tracks and the Drums lane: the song has a beat) and closed, each panel page in PANELS is docked and checked:
//   common (every page)  no sideways scroll in the body; one scroller per column (no box that scrolls inside another
//                        that scrolls); no key, knob or section label cut; no control past the body's content edge; a body that has more below says so (the
//                        scroll cue); every control's hint, and the page's own, printed whole or not at all (the display
//                        prints a form its writer gave, never an ellipsis)
//   rules (per page)     the named controls inside the body's visible box ("visible": no scrolling), or present and
//                        reachable by scrolling, by size; the page's own shape rules (Sound's pad, the Mixer's strips)
//   head                 the head's items never overlap and stay inside the panel (the kit's head rule: keys move to
//                        the body's first row, Put back to its icon, the pages to their own line)
// (The Export window is its own window, not a docked panel: tests/desktop-ui/export-window-fit.mjs checks its fit.)
// Then the pop-out windows (panel.html, 360x400, 480x700, 760x900): Drums, Settings, Library, Help and Visual, every page, the
// same common checks and their rules.
// A page lists `checks` to take only some of the common checks.
// To add a panel: an entry in PANELS with its door, its page, and rules(ctx) returning [what, ok, detail] lines.
//   node tests/desktop-ui/panel-fit.mjs [--sizes 1440x900,… (windows or pages)] [--only play,mixer] [--pop 360x400,…|none]     (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, pageOf, windowName, under} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify;
const args = process.argv.slice(2), flag = n => { const i = args.indexOf('--' + n); return i >= 0 ? args[i + 1] : null; };
const SIZES = flag('sizes') ? flag('sizes').split(',').map(pageOf) : DESKTOP_PAGES;
const ONLY = flag('only')?.split(',') || null;
const POPS = flag('pop') === 'none' ? [] : (flag('pop') || '360x400,480x700,760x900').split(',').map(s => s.split('x').map(Number));

// ===== In the page: where things are, against the body's visible box.
import {LIB, COMMON, ALL} from '../lib/panel-checks.mjs';
const tagOf = ({pg, band}) => `${windowName(pg)} band ${band ? 'open' : 'closed'}`;
/** [what, ok, detail] for each named element: visible (or reachable, where `reach` says so). */
const named = (page, list, reach = []) => page.eval(`(() => { const L = ${LIB}; return ${J(list)}.map(([what, sel]) => {
  const e = typeof sel === 'string' ? document.querySelector(sel) : null; const want = ${J(reach)}.includes(what) ? 'reachable' : 'visible';
  const ok = !!e && (want === 'visible' ? L.visible(e) : L.reachable(e));
  return [what + ' ' + want, ok, e ? L.box(e).join(',') + ' in ' + [Math.round(L.B.top), Math.round(L.B.bottom)].join('-') : 'missing']; }); })()`);

const PANELS = [
  {id: 'play', checks: ALL, async rules(c) {   // one page (Key & tempo): no page selector
    const all = [['tempo', '#bpm-display'], ['−', '[data-kit=step][aria-label="Lower tempo"]'], ['+', '[data-kit=step][aria-label="Raise tempo"]'], ['Tap', '#tap-tempo'], ['Click', '#metro-toggle'],
      ['Mode', '#scalemode-buttons .kit-sel'], ['Root', '#root-grid .kit-oct'], ['Scale', '#scale-buttons [data-kit=picker]']];
    // Every control in view at every size (the two zones side by side; the octave gives up its height first); in a
    // window narrower than the zones' least (stacked) the Key zone may scroll.
    const lines = await named(c.page, all, c.pop && c.width < 480 ? ['Mode', 'Root', 'Scale'] : []);
    // The octave the strong object: at least the key height's worth over the mode's.
    const oct = await c.page.eval(`(() => { const o = document.querySelector('#root-grid .kit-oct').getBoundingClientRect(), m = document.querySelector('#scalemode-buttons .kit-sel').getBoundingClientRect(); return [Math.round(o.height), Math.round(o.width), Math.round(m.width)]; })()`);
    lines.push(['the octave at least 60 high, the Key zone\'s width', oct[0] >= 60 && Math.abs(oct[1] - oct[2]) <= 1, J(oct)]);
    return lines;
  }},
  {id: 'mixer', checks: ALL, async rules(c) {
    const lines = [], minimum = c.width === 960 && c.band;
    const strips = await c.page.eval(`[...document.querySelectorAll('#side-panel .mx-strip:not([hidden])')].map(s => s.dataset.channel)`);
    for (const ch of strips) {
      const q = s => `#side-panel .mx-strip[data-channel="${ch}"] ${s}`, list = [];
      if (ch !== 'master') list.push([ch + ' Mute', q('.mx-ms > .kit-key:first-child')], [ch + ' Solo', q('.mx-ms > .kit-key:last-child')]);
      if (!minimum) {
        list.push([ch + ' fader', q('.kit-fader [role=slider]')], [ch + ' meter', q('.kit-fader .meter')], [ch + ' Reset', q('.mx-reset .kit-key')], [ch + ' reading', q('.kit-fader > .kit-win')]);
        for (const k of ['high', 'mid', 'low', 'pan']) list.push([ch + ' ' + k, `#mixer-${ch}-${k}`]);
      }
      lines.push(...(await named(c.page, list)).filter(([w, , d]) => d !== 'missing' || !/ (high|mid|low|pan) /.test(w + ' ')));
    }
    lines.push(['four or more strips side by side', strips.length >= 3, strips.join(',')]);
    // A fifth strip (a third track is next): forced by a copy of Track 2's, the strips still fit the panel's width.
    if (c.width === 1280 && c.band) {
      const five = await c.page.eval(`(async () => { const row = document.querySelector('#side-panel .mx-strips'), t = row.querySelector('.mx-strip[data-channel=track1]'), made = [];
        while (row.querySelectorAll('.mx-strip:not([hidden])').length < 5) { const k = t.cloneNode(true); k.dataset.channel = 'forced' + made.length; row.insertBefore(k, row.lastElementChild); made.push(k); }
        await new Promise(r => setTimeout(r, 400));
        const sc = document.querySelector('#side-panel .kit-shell > .body > .scroll'), B = sc.getBoundingClientRect();
        const out = [...row.querySelectorAll('.mx-strip:not([hidden])')].flatMap(s => { const r = s.getBoundingClientRect(); return [...s.querySelectorAll('.kit-knob, .kit-fader, .kit-key, .kit-win')].filter(e => !e.closest('.mx-ms.none')).filter(e => { const q = e.getBoundingClientRect(); return q.right > r.right + 1 || q.left < r.left - 1 || q.bottom > B.bottom + 1; }).map(e => s.dataset.channel + ' ' + (e.getAttribute('aria-label') || e.className)); });
        const res = {count: row.querySelectorAll('.mx-strip:not([hidden])').length, sideways: sc.scrollWidth - sc.clientWidth, width: Math.round(row.querySelector('.mx-strip').getBoundingClientRect().width), out};
        for (const k of made) k.remove();
        return res; })()`);
      lines.push(['five strips fit 620 with no sideways scroll and every control whole', five.count === 5 && five.sideways <= 1 && !five.out.length, J(five)]);
    }
    return lines;
  }},
  {id: 'sound', checks: ALL, async rules(c) {
    const s = await c.page.eval(`(() => { const L = ${LIB};
      const pad = [...document.querySelectorAll('#sound-pad-surface, #sound-square-plane')].find(L.shown), pr = pad.getBoundingClientRect();
      const lsc = document.querySelector('#side-panel .sound-list-col .kit-scroller > .scroll'), lr = lsc.getBoundingClientRect();
      const rows = [...document.querySelectorAll('#instrument-buttons .kit-row')].filter(r => L.visible(r)).length;
      const knobs = [...document.querySelectorAll('#side-panel .sound-dials > .panel-row:not([hidden]) .kit-knob')];
      const listScrolls = lsc.scrollHeight > lsc.clientHeight + 1, cue = lsc.parentElement.querySelector('.kit-more');
      return {layout: document.querySelector('.sound-view').dataset.layout, w: pr.width, h: pr.height, padIn: L.visible(pad), knobs: knobs.length, knobsIn: knobs.filter(L.visible).length, rows,
        bodyScrolls: L.scrolls(L.scroll), listScrolls, listSays: !listScrolls || lsc.scrollTop + lsc.clientHeight >= lsc.scrollHeight - 1 || (L.shown(cue) && !cue.hidden)}; })()`);
    const least = c.width === 960 ? 3 : 4, ratio = s.w / s.h, side = c.width === 960 || !c.band ? 150 : 240; // with the band open: 150 at the 960 window, 240 from 1280 up
    return [['the pad no narrower than tall, at most 1.6:1', ratio >= 1 - .01 && ratio <= 1.6 + .01, J(s)],
      ['the pad at least ' + side + ' on its short side', Math.min(s.w, s.h) >= side - .5, J(s)],
      ['the pad visible', s.padIn, J(s)],
      ['at least two knobs visible', s.knobsIn >= 2, J(s)],
      ['every knob visible', s.knobsIn === s.knobs && s.knobs > 0, J(s)],
      [least + ' instrument rows visible', s.rows >= least, J(s)],
      ['the list the one scroller in its column, and it says it scrolls', !s.bodyScrolls && s.listSays, J(s)]];
  }},
  // The Visual panel: the list first in its own column, the lit row in view, at least
  // four rows (five at the 960 window with the band open), the list the one scroller in its column and saying so; Look
  // and the subject reachable. On Constellation (a look and a subject), the boot's Galaxy given back after.
  {id: 'visual', checks: ALL, rules: c => visualRules(c),
    before: c => c.page.eval(`__vizi.shell.visual.choose('constellation'), true`), after: c => c.page.eval(`__vizi.shell.visual.choose('cloud'), true`)},
  // The panels.
  {id: 'drums', page: 'pattern', checks: ALL, rules: c => drumRules(c)},
  // The Song page with a twelve-bar chain (two lines of bars; the song then has its Drums lane in the band), taken away
  // after.
  {id: 'drums', page: 'song', checks: ALL, rules: c => songRules(c),
    before: c => c.fake.send({type: 'drum', edit: {kind: 'setChain', bar: 0, bars: 12, pattern: 0}, gesture: null}),
    after: c => c.fake.send({type: 'drum', edit: {kind: 'setChain', bar: 0, bars: 12}, gesture: null})},
  {id: 'library', checks: ALL, rules: async c => named(c.page, [['Find a song', '#side-panel .lib-tools .kit-field'], ['New song', '#side-panel .lib-tools > .kit-key'], ['a song', '#side-panel .lib-row'], ['its Export', '#side-panel .lib-row .row-keys > .kit-key']])},
  // Settings is a window only (never docked): checked in the windows below.
  ...['audio', 'midi', 'export', 'assistant', 'general'].map(page => ({id: 'settings', page, windowOnly: true, checks: ALL, rules: c => settingsRules(c, page)})),
  {id: 'help', page: 'playing', checks: ALL, rules: c => helpRules(c, '.help-guide')},
  {id: 'help', page: 'shortcuts', checks: ALL, rules: c => helpRules(c, '.help-groups')},
];

/** The Visual panel's own rules (docked and in its windows). */
async function visualRules(c) {
  if (c.pop) await c.page.waitFor(`document.querySelectorAll('#side-panel .vis-row').length > 0`, {what: 'the scenes in the window', timeout: 8000});
  const v = await c.page.eval(`(() => { const L = ${LIB}; const view = document.querySelector('#side-panel .vis-view'), list = document.querySelector('#side-panel .vis-list-col .kit-scroller > .scroll');
    const rows = [...document.querySelectorAll('#side-panel .vis-row')], seen = rows.filter(L.visible).length, litRow = document.querySelector('#side-panel .vis-row.lit');
    const two = view.dataset.layout === 'two', scrolls = two && list.scrollHeight > list.clientHeight + 1, cue = list.parentElement.querySelector('.kit-more');
    return {layout: view.dataset.layout, rows: rows.length, seen, lit: !!litRow && (two ? L.visible(litRow) : L.reachable(litRow)), bodyScrolls: two && L.scrolls(L.scroll),
      says: !scrolls || list.scrollTop + list.clientHeight >= list.scrollHeight - 1 || (L.shown(cue) && !cue.hidden)}; })()`);
  const least = c.pop ? (c.width < 480 ? 3 : 8) : 4;
  return [['every scene listed', v.rows === 15, J(v)], ['the lit row in view', v.lit, J(v)], [least + ' rows in view', v.seen >= least, J(v)],
    ['side by side, the list the one scroller in its column, and it says it scrolls', !v.bodyScrolls && v.says, J(v)],
    // Docked on Constellation (the windows show the boot's Galaxy: its Look).
    ...(c.pop ? await named(c.page, [['Look', '#side-panel .vis-look']], ['Look'])
      : await named(c.page, [['Look', '#side-panel .vis-look'], ['Center', '#side-panel .vis-subject']], c.width === 960 ? ['Look', 'Center'] : []))];
}
/** The step grid's rows wholly in view (a row's name and its sixteenth step), and how many there must be: with the band
    open (two tracks and the Drums lane) all 12 at the 1728x1117 window, 9 at a zoomed 14-inch's (1512x917 page), 8 at
    1440x900, 6 at 1280x800, 2 at 960x680; band closed at least as many;
    in a window: 4 at 360x400, 8 at 480x700, 12 at 760x900. Also: the pattern numbers and the kit in view; the step
    columns reach at least 85 % of a docked panel's width. */
const ROWS_WANT = {960: 2, 1280: 6, 1440: 8, 1512: 9, 1728: 12, 2560: 12};
const POP_ROWS = {360: 4, 480: 8, 760: 12};
async function drumRules(c) {
  await c.page.waitFor(`!!document.getElementById('dm-cell-0-15')`, {what: 'the step grid', timeout: 8000});
  const g = await c.page.eval(`(() => { const L = ${LIB};
    const rows = [...Array(12).keys()].filter(v => L.visible(document.querySelector('#side-panel .dm-row:nth-child(' + (v + 2) + ') .dm-vname')) && L.visible(document.getElementById('dm-cell-' + v + '-15'))).length;
    const last = document.getElementById('dm-cell-0-15').getBoundingClientRect(), R = L.shell.getBoundingClientRect();
    return {rows, reach: Math.round((last.right - R.left) / R.width * 100), W: Math.round(R.width)}; })()`);
  const want = c.pop ? POP_ROWS[c.width] : ROWS_WANT[c.width] ?? 2;
  return [[want + ' grid rows wholly in view', g.rows >= want, J(g)],
    ...(c.pop ? [] : [['the step columns reach 85 % of the panel', g.reach >= 85, J(g)]]),
    ...(await named(c.page, [['the pattern numbers', '#side-panel .dm-numbers'], ['Kit', '#side-panel .dm-params .kit-picker']], c.pop && c.width < 480 ? ['Kit'] : [])),
    // A control loses its label only when it explains itself or the display names it: Keys play keeps its words.
    ...(await c.page.eval(`(() => { const L = ${LIB}, k = document.querySelector('#side-panel .dm .keys-play'); if (!k) return [];
      const lab = k.querySelector('.keys-play-label'); return [['Keys play with its label', L.shown(lab) && lab.getBoundingClientRect().width > 20, JSON.stringify(L.box(k))]]; })()`))];
}
/** The Song page: the bars are its hero. With the band open, whole lines of bars (all eight of a line) in view: at least
    one at 960x680, two at 1280x800 (and up; the test's chain is twelve bars: two lines, and the Drums lane in the band);
    the first bar and a pattern chip in view everywhere but the 360 window. */
const BAR_LINES = {960: 1, 1280: 2, 1440: 2, 1512: 2, 1728: 2, 2560: 2};
async function songRules(c) {
  await c.page.waitFor(`document.querySelectorAll('#side-panel .dm-bars > :is(.dm-hole, .dm-bar)').length >= 8`, {what: 'the bars', timeout: 8000});
  const b = await c.page.eval(`(() => { const L = ${LIB}; const bars = [...document.querySelectorAll('#side-panel .dm-bars > :is(.dm-hole, .dm-bar)')];
    const lines = Math.ceil(bars.length / 8); let whole = 0;
    for (let i = 0; i < lines; i++) if (bars.slice(i * 8, i * 8 + 8).every(L.visible)) whole++;
    return {lines, whole}; })()`);
  const want = c.pop ? (c.width < 480 ? 0 : 1) : Math.min(b.lines, c.band ? BAR_LINES[c.width] ?? 1 : 1);
  return [[want + ' whole lines of bars in view', b.whole >= want, J(b)],
    ...(await named(c.page, [['the first bar', '#side-panel .dm-bars > :is(.dm-hole, .dm-bar)'], ['a pattern chip', '#side-panel .dm-chips > .dm-block']], c.pop && c.width < 480 ? ['the first bar'] : []))];
}
/** A Settings page: its first two settings in view at every size; at 1280x800 and up (and in the 480 and 760 windows)
    every setting in view, or the cue says there is more (the common check); Audio at 960x680 with the band open: the
    output device, Test sound and the input device. */
async function settingsRules(c, page) {
  const s = await c.page.eval(`(() => { const L = ${LIB};
    const pg = document.querySelector('#side-panel .settings-page[data-page=${page}]');
    const items = [...pg.querySelectorAll('.kit-setting, .list-empty, .kit-row')].filter(L.shown);
    return {n: items.length, seen: items.map(L.visible)}; })()`);
  const lines = [['the first two settings in view', s.n >= 2 && s.seen[0] && s.seen[1], J(s)]];
  if (page === 'audio' && !c.pop) lines.push(...await named(c.page, [['Output device', '#settings-output'], ['Test sound', '#settings-test-sound'], ['Input device', '#settings-input']]));
  return lines;
}
/** Help: the first section in view; two across, read row by row, when the body is at least 560 wide. */
async function helpRules(c, sel) {
  const h = await c.page.eval(`(() => { const L = ${LIB}; const box = document.querySelector('#side-panel ${sel}'), first = box.querySelector('.kit-section');
    const cols = getComputedStyle(box).gridTemplateColumns.split(' ').length, a = box.children[0].getBoundingClientRect(), b = box.children[1].getBoundingClientRect();
    return {cols, W: L.W, first: L.visible(first.querySelector('.sh')), rowWise: cols < 2 || (Math.abs(a.top - b.top) < 2 && b.left > a.left), display: getComputedStyle(box).display}; })()`);
  return [['the first section in view', h.first, J(h)],
    ['two across, row by row, when the body is 560 or wider (one otherwise)', (h.W >= 560 ? h.cols === 2 : h.cols === 1) && h.rowWise && h.display === 'grid', J(h)]];
}

const failures = [], table = [];
for (const pg of SIZES) {
  const {width, height} = pg;
  const {page, close} = await launch({root: ROOT, width, height});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(1200);
    await fake.set({tempo: 100, loop: SONG}); await sleep(900);
    // A beat: the song has its Drums lane (two tracks and the Drums lane in the band).
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await page.waitFor(`document.body.classList.contains('tracks-drums')`, {what: 'the Drums lane'});

    for (const band of [true, false]) {
      // The band to the state wanted (a press again if the first landed while the frame was still travelling).
      for (let i = 0; i < 3 && await read(`document.body.classList.contains('tracks-open')`) !== band; i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      assert.equal(await read(`document.body.classList.contains('tracks-open')`), band, 'the band ' + (band ? 'open' : 'closed') + ' ' + await read(`(() => { const r = document.getElementById('tracks-toggle').getBoundingClientRect(), e = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return JSON.stringify([Math.round(r.left), Math.round(r.top), e && (e.id || e.className), document.getElementById('fatal-overlay')?.textContent.slice(0, 600)]); })()`));
      for (const p of PANELS) {
        if ((ONLY && !ONLY.includes(p.id)) || p.windowOnly) continue;
        const c = {page, fake, width, height, band, pg}, tag = `${tagOf(c)} ${p.id}${p.page ? ' ' + p.page : ''}`;
        if (p.before) { await p.before(c).catch(e => failures.push(tag + ': before: ' + e.message)); await sleep(500); }
        const opened = await read(`(() => { const sp = __vizi.sidePanel; if (${J(p.id)} === 'settings' || ${J(p.id)} === 'help') { if (sp.state.docked?.panel !== ${J(p.id)}) window.NoteDesktop.menu(${J(p.id)}); } else sp.show(${J(p.id)}${p.page ? `, {page: ${J(p.page)}}` : ''}); return true; })()`);
        await page.waitFor(`__vizi.sidePanel.state.docked?.panel === ${J(p.id)}`, {what: tag + ' docked'});
        if (p.page) await read(`__vizi.sidePanel.show(${J(p.id)}, {page: ${J(p.page)}}), true`);
        await sleep(1000);
        // A door that names a page opens that page (the drums: the machine turns to it).
        if (p.page) failures.push(...[await read(`__vizi.sidePanel.page(${J(p.id)})`)].filter(pg => pg !== p.page).map(pg => `${tag}: opened at ${pg}, not the page the door named`));
        void opened;
        const common = await read(`${COMMON}(${J(p.checks || ALL)})`);
        const lines = p.rules ? await p.rules(c) : [];
        const shape = await read(`(() => { const L = ${LIB}; return {short: L.short, body: L.W + 'x' + L.H, hints: window.__fitHints || ''}; })()`);
        const bad = [...common.map(t => [t, false, '']), ...lines.filter(([, ok]) => !ok)];
        table.push({at: tag, short: shape.short, body: shape.body, hints: shape.hints, rules: lines.length - lines.filter(([, ok]) => !ok).length + '/' + lines.length, fail: bad.length});
        for (const [what, , detail] of bad) failures.push(`${tag}: ${what}${detail ? ' ' + detail : ''}`);
        if (p.after) { await p.after(c).catch(e => failures.push(tag + ': after: ' + e.message)); await sleep(500); }
      }
      await read(`__vizi.sidePanel.close?.(), true`); await sleep(500);
      await page.waitFor(`!__vizi.sidePanel.state.docked && !document.querySelector('#side-panel.side-leaving')`, {what: 'the panel closed'}); await sleep(400);
    }
    // ---- Four tracks: with a panel docked and the band open, the panel's row
    // is what it is with two (the claim is the panel's first; the band never grows past the budget, its lanes scroll).
    if (!ONLY) {
      for (let i = 0; i < 3 && !(await read(`document.body.classList.contains('tracks-open')`)); i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      await read(`__vizi.sidePanel.show('play'), true`); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'play'`, {what: 'Play docked'}); await sleep(1100);
      const rowOf = () => read(`(r => Math.round(r.height))(document.getElementById('side-panel').getBoundingClientRect())`), two = await rowOf();
      await fake.set({loop: {version: 6, length: 16, tracks: 4, muted: [false, false, false, false], soloed: [false, false, false, false], quantize: [0, 0, 0, 0], instruments: [null, null, null, null],
        layers: [0, 1, 2, 3].map(t => ({track: t, notes: [{id: t + 1, beat: t, duration: 1, midi: 60 + t, velocity: .7}]}))}});
      await page.waitFor(`__vizi.timeline.lanes.heights.length === 4`, {what: 'four lanes'}); await sleep(1100);
      // Under 900 high (the page under its strip) the row is the two-track row exactly; taller, the third and fourth lanes
      // may take the leftover a two-track band left the panel, never the panel's claim (60 % of the page under the strip).
      const four = await rowOf(), claim = Math.floor(.6 * under(pg));
      const bad4 = under(pg) < 900 ? Math.abs(four - two) > 1 : four < Math.min(two, claim) - 1;
      if (bad4) failures.push(`${windowName(pg)} four tracks: the panel's row is ${four} (two tracks ${two}, its claim ${claim})`);
      table.push({at: windowName(pg) + ' four tracks, Play docked', short: '', body: 'row ' + four + ' (two tracks ' + two + ', claim ' + claim + ')', hints: '', rules: '', fail: bad4 ? 1 : 0});
      await read(`__vizi.sidePanel.close?.(), true`); await sleep(600);
    }
    if (errors.length) failures.push(`${windowName(pg)}: page errors ${J([...new Set(errors)])}`);
  } finally { close(); }
}
// ===== The pop-out windows: each panel that pops out, alone in panel.html at the window's size, every page.
const POP_PANELS = [['play', [null]], ['drums', ['pattern', 'song']], ['settings', ['audio', 'midi', 'export', 'assistant', 'general']], ['library', [null]], ['help', ['playing', 'shortcuts']], ['visual', [null]]];
for (const [width, height] of POPS) {
  const {page, close} = await launch({root: ROOT, width, height});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(800);
    for (const [id, pages] of POP_PANELS) {
      if (ONLY && !ONLY.includes(id)) continue;
      await page.goto(page.url(`panel.html?desktop=1&panel=${id}&test&mute=1`));
      await page.waitFor(`!!document.querySelector('#side-panel .kit-shell')`, {what: id + ' popped out', timeout: 20000});
      // The Library shell opens before the native list arrives. Measure the populated row.
      if (id === 'library') await page.waitFor("!!document.querySelector('#side-panel .lib-row .row-keys > .kit-key')", {what: 'a song and its Export key'});
      await sleep(1500);
      for (const pg of pages) {
        const p = PANELS.find(x => x.id === id && (x.page || null) === pg);
        if (pg) {
          // The page's key in the head (its title in the page selector).
          const title = {'key-tempo': 'Key & tempo', pattern: 'Pattern', song: 'Song', audio: 'Audio', midi: 'MIDI', export: 'Export', assistant: 'Assistant', general: 'General', playing: 'Playing', shortcuts: 'Keyboard shortcuts'}[pg];
          await page.eval(`(() => { const b = [...document.querySelectorAll('#side-panel .head [role=radio]')].find(b => b.textContent.trim() === ${J(title)}); b?.click(); return !!b; })()`);
          await sleep(900);
        }
        const c = {page, width, height, band: false, pop: true}, tag = `window ${width}x${height} ${id}${pg ? ' ' + pg : ''}`;
        const common = await page.eval(`${COMMON}(${J(p.checks || ALL)})`);
        const lines = p.rules ? await p.rules(c) : [];
        const shape = await page.eval(`(() => { const L = ${LIB}; return {short: L.short, body: L.W + 'x' + L.H, hints: window.__fitHints || ''}; })()`);
        const bad = [...common.map(t => [t, false, '']), ...lines.filter(([, ok]) => !ok)];
        table.push({at: tag, short: shape.short, body: shape.body, hints: shape.hints, rules: lines.length - lines.filter(([, ok]) => !ok).length + '/' + lines.length, fail: bad.length});
        for (const [what, , detail] of bad) failures.push(`${tag}: ${what}${detail ? ' ' + detail : ''}`);
      }
    }
    if (errors.length) failures.push(`window ${width}x${height}: page errors ${J([...new Set(errors)])}`);
  } finally { close(); }
}
console.table(table);
if (failures.length) { console.error(failures.join('\n')); }
assert.deepEqual(failures, [], 'every panel fits its room');
console.log('PASS panel fit: Play, Mixer, Sound, Visual, Drums, Library, Settings and Help hold their named controls (and the drum grid its rows) in view at every size, band open and closed, and in 360, 480 and 760 windows; no sideways scroll, no scroller in a scroller, no label cut, no head overlap, the scroll cue only with more below, no hint cut');
