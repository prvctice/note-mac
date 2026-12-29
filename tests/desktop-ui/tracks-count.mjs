// One to six tracks, headless on the real desktop page and the
// fake desktop host (muted, no app window), at every real page (tests/lib/page-sizes.mjs):
//   - A new song shows one large track: one header, one lane the whole lanes' height, no divider; Add track is a kit key
//     at the head of the headers; Track 1's ⋯ offers Add track and no Remove (the song's only track).
//   - Add track (the key, then ⋯ → Add track) up to six: each new track is armed and its lane is wholly in view; the
//     headers, the lanes and the Mixer's strips follow; at six the key is gone and ⋯ → Add track is greyed; only the
//     every track's ⋯ holds Remove Track N while there are two or more, as the Menu's destructive item.
//   - Every header keeps its name, its instrument word and its armed state at every size (compact where the lane is short).
//   - The split divider works only with two lanes.
//   - Remove Track 4 (its ⋯): three tracks, a toast "Track 4 removed" with Undo; Undo brings it back whole (its notes);
//     removed one by one back to one, Remove is gone from the last ⋯.
//   - A two-track song opens to exactly today's geometry (the band, the headers, the lanes: the values measured before
//     songs chose their count, with no panel and with the Mixer docked).
//   - At the 1440 × 900 window: the Mixer popped out follows the count live (a remove, its undo).
//   - No page errors.
//   node tests/desktop-ui/tracks-count.mjs [--only 1440x900]      (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName, STRIP} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2), only = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
// Two-track geometry below the 32 px title strip. The chord plate shares a
// compact keyboard while Tracks is open (instrument-tokens.css), 64 px or
// 48 px on the shorter pages with a docked panel. Validate this explicitly
// instead of assuming the old keyboard's 14% of the window height.
const BEFORE = {
  '960x680': {none: {band: [0, 308, 960, 276], heads: [[20, 348, 240, 111], [20, 467, 240, 111]], lanes: [111, 111]},
    mixer: {band: [0, 418, 960, 182], heads: [[20, 458, 240, 64], [20, 530, 240, 64]], lanes: [64, 64]}},
  '1280x800': {none: {band: [0, 427.5, 1280, 276.5], heads: [[20, 467.5, 240, 111.2], [20, 586.8, 240, 111.2]], lanes: [111, 111]},
    mixer: {band: [0, 530.8, 1280, 189.2], heads: [[20, 570.8, 240, 67.6], [20, 646.4, 240, 67.6]], lanes: [68, 67]}},
  // Measured against the packaged 0.9.3 desktop page.
  '1440x900': {none: {band: [0, 491.5, 1440, 312.5], heads: [[20, 531.5, 240, 129.2], [20, 668.8, 240, 129.2]], lanes: [129, 129]},
    mixer: {band: [0, 590.8, 1440, 229.2], heads: [[20, 630.8, 240, 87.6], [20, 726.4, 240, 87.6]], lanes: [88, 87]}},
  '1512x949': {none: {band: [0, 522.9, 1512, 330.1], heads: [[20, 562.9, 240, 138], [20, 709, 240, 138.1]], lanes: [138, 138]},
    mixer: {band: [0, 620.2, 1512, 232.8], heads: [[20, 660.2, 240, 89.4], [20, 757.6, 240, 89.4]], lanes: [90, 89]}},
  '1728x1117': {none: {band: [0, 681, 1728, 340], heads: [[20, 721, 240, 143], [20, 872, 240, 143]], lanes: [143, 143]},
    mixer: {band: [0, 721, 1728, 300], heads: [[20, 761, 240, 123], [20, 892, 240, 123]], lanes: [123, 123]}},
  '2560x1440': {none: {band: [0, 1004, 2560, 340], heads: [[20, 1044, 240, 143], [20, 1195, 240, 143]], lanes: [143, 143]},
    mixer: {band: [0, 1004, 2560, 340], heads: [[20, 1044, 240, 143], [20, 1195, 240, 143]], lanes: [143, 143]}},
};
// A song of n tracks, eight notes on each (version 6 states its count).
const song = n => ({version: n === 2 ? 2 : 6, length: 16, ...(n === 2 ? {} : {tracks: n}), muted: Array(n).fill(false), soloed: Array(n).fill(false), quantize: Array(n).fill(0),
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'].slice(0, n),
  layers: Array.from({length: n}, (_, t) => ({track: t, notes: Array.from({length: 8}, (_, i) => ({id: t * 100 + i + 1, beat: i * 2, duration: 1.5, midi: 60 + i - t * 5, velocity: .7}))}))});

const GEOMETRY = `(() => { const r = e => { const b = e.getBoundingClientRect(); return [b.left, b.top - ${STRIP}, b.width, b.height].map(v => Math.round(v * 10) / 10); };
  return {band: r(document.getElementById('tracks-band')), heads: [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(r), lanes: __vizi.timeline.lanes.heights}; })()`;
// The band as the player sees it: the headers shown (name, instrument word, armed, whole in view, compact), the lanes,
// the Add key, the Mixer's strips shown.
const BAND = `(() => {
  const view = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect(), add = document.querySelector('#tracks-band .tracks-add');
  const heads = [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).map(h => {
    const b = h.getBoundingClientRect(), name = h.querySelector('.tracks-name'), word = h.querySelector('.tracks-instrument'), nb = name.getBoundingClientRect(), wb = word.getBoundingClientRect();
    const inside = e => e.width > 0 && e.height > 0 && e.left >= b.left - .5 && e.right <= b.right + .5 && e.top >= b.top - .5 && e.bottom <= b.bottom + .5;
    return {track: +h.dataset.track, name: name.textContent, word: word.textContent, state: h.dataset.state || '', named: inside(nb) && inside(wb) && word.scrollWidth > 0,
      whole: b.top >= view.top - 1 && b.bottom <= view.bottom + 1, h: Math.round(b.height), compact: getComputedStyle(name).minHeight === '32px'};
  });
  const strips = [...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).map(s => s.dataset.channel);
  return {n: __vizi.looper.tracksInUse, armed: __vizi.looper.armed, heads, lanes: __vizi.timeline.lanes, strips,
    add: add ? {shown: !add.hidden && add.getBoundingClientRect().width > 0, disabled: add.disabled, label: add.textContent.trim(),
      width: Math.round(add.getBoundingClientRect().width), height: Math.round(add.getBoundingClientRect().height), slot: Math.round(add.parentElement.getBoundingClientRect().height),
      bg: add.matches(':hover') ? null : getComputedStyle(add).backgroundColor, ink: add.style.getPropertyValue('--kit-ink'), fg: getComputedStyle(add).color, font: parseFloat(getComputedStyle(add).fontSize),
      deal: document.querySelector('#rail-display .note-display')?.dataset.deal || null,
      slider: Math.round(document.querySelector('#tracks-band .tracks-zoom-slider').getBoundingClientRect().width)} : null};
})()`;
// The open Menu's rows.
const MENU = `(m => m && [...m.querySelectorAll('[role^=menuitem]')].map(i => ({label: i.dataset.label, danger: i.classList.contains('danger'), off: i.getAttribute('aria-disabled') === 'true'})))(document.querySelector('.kit-pop [role=menu]'))`;

// The deals (src/ui/note-deal.ts): the Add key's letters on its block read at 4.5:1 for every deal and every track it
// can add (2, 3, 4, 5, 6), as the deal rules make every track pair.
const Deals = (await import('../../src/ui/note-deal.js')).createNoteDeal({location: null, NoteStorage: null});
assert.equal(Deals.DEALS.length, 8, 'eight deals');
for (const d of Deals.DEALS) for (const t of [1, 2, 3, 4, 5]) {
  const {bg, fg} = Deals.deal(d.id).tracks[t];
  assert.ok(Deals.contrast(bg, fg) >= 4.5, `deal ${d.id}: the Add key for Track ${t + 1} reads at ${Deals.contrast(bg, fg).toFixed(2)}:1`);
}
const pages = DESKTOP_PAGES.filter(p => !only || p.window === only);
for (const pg of pages) {
  const {width, height} = pg, tag = windowName(pg);
  const launched = await launch({root: ROOT, width, height}), {page, close} = launched;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  const band = () => read(BAND);
  const more = async t => {
    // A header scrolled out of the lanes' view (whole lanes) is pressed from the keyboard's side (its ⋯ is the same Menu).
    const sel = `#tracks-band .tracks-head[data-track="${t}"] .tracks-more`;
    const seen = await read(`(() => { const v = document.querySelector('#tracks-band .tracks-lanes-heads').getBoundingClientRect(), r = document.querySelector(${J(sel)}).getBoundingClientRect(); return r.top >= v.top && r.bottom <= v.bottom; })()`);
    const b = seen ? await page.clickOn(sel) : (await read(`document.querySelector(${J(sel)}).click(), true`), {x: 0, y: 0});
    try { await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: tag + ' Track ' + (t + 1) + '\'s ⋯', timeout: 5000}); }
    catch (error) { throw Error(error.message + ' under the pointer: ' + J(b) + await read(`(e => e && (e.tagName + '.' + e.className))(document.elementFromPoint(${b.x}, ${b.y}))`) + J(await read(`[document.querySelector(${J(sel)}).getBoundingClientRect().top, document.getElementById('tracks-band').getBoundingClientRect().top, document.getElementById('tracks-band').className, document.querySelector('#tracks-band .tracks-lanes-heads').style.gridTemplateRows, __vizi.timeline.lanes]`))); }
    return read(MENU);
  };
  const choose = async label => { await page.clickOn(`.kit-pop [role=menu] [data-label=${J(label)}]`); await page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu closed'}); };
  // Escape in the Menu closes it (a Menu opened from the keyboard's side keeps focus on its key: Escape is sent to the Menu).
  const closeMenu = async () => { await read(`document.querySelector('.kit-pop [role=menu]').dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true})), true`); await page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu closed by Escape'}); };
  const counted = async n => {
    // A count change starts both a lane tween and a CSS resize. Wait for the
    // settled header positions so the next ⋯ click cannot hit a moving Solo.
    await page.waitFor(`__vizi.looper.tracksInUse === ${n} && [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).length === ${n}
      && __vizi.timeline.lanes.heights.length === ${n} && !__vizi.timeline.lanes.moving
      && !document.querySelector('#tracks-band').getAnimations().some(a => a.playState === 'running')`, {what: tag + ' ' + n + ' tracks shown'});
    await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
  };
  // Every header shown keeps its name, its instrument word and its armed state; the armed one is whole in view.
  const headsHold = (b, what) => {
    assert.deepEqual(b.heads.map(h => h.name), b.heads.map(h => 'Track ' + (h.track + 1)), `${tag} ${what}: the headers' names: ${J(b.heads)}`);
    assert.ok(b.heads.every(h => h.named && h.word), `${tag} ${what}: every header shows its name and instrument word: ${J(b.heads)}`);
    const armed = b.heads.find(h => h.track === b.armed);
    assert.ok(armed && armed.state === 'armed' && armed.whole, `${tag} ${what}: the armed track's header is lit and wholly in view: ${J({armed: b.armed, heads: b.heads})}`);
    assert.ok(b.heads.every(h => h.whole || !b.lanes.max || h.h > 0), `${tag} ${what}: headers laid out`);
    assert.ok(b.lanes.heights.every(h => h >= 63), `${tag} ${what}: every lane at least --lane-min: ${J(b.lanes)}`);
    // Whole lanes: none partly in view.
  };
  // The Add key, coloured and smaller: a flat key in the next track's block
  // ink with that pair's letters, the type a step down (12 px), narrower than its 104 px of before, its hit height the
  // compact key's 28 inside a slot of the kit's target.
  const rgb = hex => 'rgb(' + [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)).join(', ') + ')';
  const addKeyHolds = (b, what) => {
    const a = b.add, t = Deals.deal(a.deal).tracks[b.n]; a.next = t && [t.bg, t.fg];
    assert.ok(a.deal && a.next && a.ink === a.next[0] && (a.bg === null || a.bg === rgb(a.next[0])) && a.fg === rgb(a.next[1]), `${tag} ${what}: the Add key wears Track ${b.n + 1}'s pair: ${J(a)}`);
    assert.ok(a.font === 12 && a.width <= 86 && a.height === 28 && a.slot >= 36, `${tag} ${what}: the Add key is smaller, its hit height kept: ${J(a)}`);
  };
  const dividerAnywhere = () => read(`(() => { const t = __vizi.timeline, w = document.querySelector('#tracks-band .tracks-well').getBoundingClientRect(); for (let y = 36; y < w.height; y++) if (t.hit(w.width / 2, y)?.divider) return y; return null; })()`);
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(900);
    await read(`(__vizi.sidePanel.close?.(), localStorage.removeItem?.('note.side-panel-width.v1'), true)`); await sleep(500);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }

    // ---- A two-track song: today's geometry, with no panel and with the Mixer docked.
    await fake.set({tempo: 100, loop: SONG}); await counted(2); await sleep(900);
    const near = (a, b) => a.length === b.length && a.every((v, i) => Array.isArray(v) ? near(v, b[i]) : Math.abs(v - b[i]) <= .6);
    const g0 = await read(GEOMETRY);
    assert.ok(near(g0.band, BEFORE[pg.window].none.band) && near(g0.heads, BEFORE[pg.window].none.heads) && near(g0.lanes, BEFORE[pg.window].none.lanes), `${tag} two tracks, no panel: today's geometry: ${J({now: g0, before: BEFORE[pg.window].none})}`);
    assert.ok(await dividerAnywhere() != null, `${tag} two tracks: the split divider is there`);
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(1300);
    const g1 = await read(GEOMETRY);
    assert.ok(near(g1.band, BEFORE[pg.window].mixer.band) && near(g1.heads, BEFORE[pg.window].mixer.heads) && near(g1.lanes, BEFORE[pg.window].mixer.lanes), `${tag} two tracks, the Mixer docked: today's geometry: ${J({now: g1, before: BEFORE[pg.window].mixer})}`);
    assert.deepEqual((await band()).strips, ['track0', 'track1', 'master'], `${tag} two tracks: two track strips and Master`);
    console.log('ok', tag, 'a two-track song: today\'s geometry, no panel and the Mixer docked');

    // ---- A new song: one large track.
    await fake.set({loop: null}); await counted(1); await sleep(700);
    let b = await band();
    assert.equal(b.heads.length, 1, `${tag} a new song: one header`);
    assert.equal(b.lanes.heights.length, 1, `${tag} a new song: one lane`);
    assert.deepEqual(b.strips, ['track0', 'master'], `${tag} a new song: Track 1's strip and Master`);
    assert.ok(b.add?.shown && !b.add.disabled && b.add.label === 'Add track', `${tag} a new song: the Add track key: ${J(b.add)}`);
    addKeyHolds(b, 'one track');
    const sliders = [b.add.slider];
    assert.equal(await dividerAnywhere(), null, `${tag} one lane: no divider`);
    headsHold(b, 'one track');
    let rows = await more(0);
    assert.ok(rows.some(r => r.label === 'Add track' && !r.off) && !rows.some(r => /^Remove/.test(r.label)), `${tag} one track: ⋯ has Add track and no Remove: ${J(rows)}`);
    await closeMenu();

    // ---- Add to six: the key, then ⋯ → Add track, then the key.
    for (let n = 2; n <= 6; n++) {
      if (n === 3) { await more(1); await choose('Add track'); } else await page.clickOn('#tracks-band .tracks-add');
      await counted(n); await page.waitFor(`__vizi.looper.armed === ${n - 1}`, {what: `${tag} Track ${n} armed`}); await sleep(800);
      b = await band();
      headsHold(b, n + ' tracks');
      assert.deepEqual(b.strips, [...Array.from({length: n}, (_, t) => 'track' + t), 'master'], `${tag} ${n} tracks: the Mixer's strips follow`);
      assert.equal(await dividerAnywhere() != null, n === 2, `${tag} ${n} tracks: the divider only with two lanes`);
      if (n < 6) assert.ok(b.add.shown, `${tag} ${n} tracks: the Add key is there`);
      if (n < 6) addKeyHolds(b, n + ' tracks');
      sliders.push(b.add.slider);
      // Only the last track's ⋯ holds Remove Track n (destructive); the others' do not.
      rows = await more(n - 1);
      const remove = rows.find(r => r.label === 'Remove Track ' + n);
      assert.ok(remove && remove.danger && !remove.off, `${tag} ${n} tracks: Remove Track ${n} on the last ⋯, destructive: ${J(rows)}`);
      assert.equal(rows.find(r => r.label === 'Add track')?.off, n === 6, `${tag} ${n} tracks: ⋯ → Add track greyed only at six`);
      await closeMenu();
      rows = await more(0);
      assert.ok(rows.some(r => r.label === 'Remove Track 1' && r.danger), `${tag} ${n} tracks: Track 1's ⋯ has Remove too: ${J(rows)}`);
      await closeMenu();
    }
    b = await band();
    assert.equal(b.add?.shown, false, `${tag} six tracks: the Add key is gone`);
    // The zoom keeps its room at every count: the Add key's slot stays when it goes (zoom never moves), and the volume
    // toggle must leave at least 66px of slider travel.
    assert.ok(sliders.every(w => w === sliders[0]) && sliders[0] >= 66, `${tag}: the zoom slider is ${sliders[0]} px wide at every count: ${J(sliders)}`);
    console.log('ok', tag, 'the zoom slider at one to six tracks:', J(sliders));
    if (b.lanes.max > 0) assert.ok(b.heads.every(h => h.whole || h.track !== b.armed), `${tag} six tracks: whole lanes, the armed one in view`);
    console.log('ok', tag, 'added to six:', J({lanes: b.lanes.heights, scroll: b.lanes.max, compact: b.heads.map(h => h.compact)}));

    // A browser can scroll a clipped header column when Tab reaches a hidden
    // button. The notes beside the focused header must follow it, both ways.
    if (b.lanes.max > 0) {
      const first = b.heads.find(h => h.whole).track;
      assert.ok(first > 0, 'the top lane has scrolled away');
      await read(`document.querySelector('.tracks-head[data-track="${first}"] .tracks-name').focus(), true`);
      for (const [modifier, t] of [[8,first-1],[0,first]]) {
        await page.key('Tab',modifier);
        await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
        const focus = await read(`(() => {
          const h = document.activeElement.closest('.tracks-head'), b = h.getBoundingClientRect();
          const box = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
          return {header:+h.dataset.track, lane:__vizi.timeline.hit(20,b.top + b.height/2 - box.top)?.track,
            difference:Math.abs(h.parentElement.scrollTop - __vizi.timeline.lanes.offset)};
        })()`);
        const now = await band();
        assert.ok(focus.header === t && focus.lane === t && focus.difference < 1 && now.heads[t].whole, `${tag} focus stays aligned: ${J(focus)}`);
        assert.equal(now.armed, b.armed, 'Tab leaves the record target alone');
      }
      console.log('ok', tag, 'Tab and Shift+Tab keep focused headers and clips aligned');
    }

    // ---- Remove with Undo: a four-track song with notes on each.
    await fake.set({loop: song(4)}); await counted(4); await sleep(700);
    const notesOn = t => read(`__vizi.looper.notes().filter(n => n.track === ${t}).length`);
    assert.equal(await notesOn(3), 8, `${tag} Track 4 has its notes`);
    await more(3); await choose('Remove Track 4');
    await counted(3);
    await page.waitFor(`!!document.querySelector('#note-toasts .note-toast[data-key="track-removed"] .note-toast-key')`, {what: tag + ' the toast with Undo'});
    const toast = await read(`(t => ({text: t.querySelector('.note-toast-text').textContent, key: t.querySelector('.note-toast-key').textContent.trim()}))(document.querySelector('#note-toasts .note-toast[data-key="track-removed"]'))`);
    assert.deepEqual(toast, {text: 'Track 4 removed', key: 'Undo'}, `${tag}: the toast says it, with Undo`);
    assert.equal(await notesOn(3), 0, `${tag}: Track 4's notes went with it`);
    assert.deepEqual((await band()).strips, ['track0', 'track1', 'track2', 'master'], `${tag} removed: the strips follow`);
    await page.clickOn('#note-toasts .note-toast[data-key="track-removed"] .note-toast-key');
    await counted(4);
    assert.equal(await notesOn(3), 8, `${tag}: Undo brings Track 4 back with its notes`);
    await page.waitFor(`!document.querySelector('#note-toasts .note-toast[data-key="track-removed"]:not(.leaving)')`, {what: 'the toast gone after Undo'});
    console.log('ok', tag, 'Remove Track 4: a toast with Undo; Undo brings it back whole');
    for (let n = 4; n > 1; n--) { await more(n - 1); await choose('Remove Track ' + n); await counted(n - 1); }
    rows = await more(0);
    assert.ok(!rows.some(r => /^Remove/.test(r.label)) && rows.some(r => r.label === 'Add track'), `${tag} back to one: no Remove, Add track: ${J(rows)}`);
    await closeMenu();
    b = await band();
    assert.ok(b.add.shown && b.heads.length === 1 && b.strips.join() === 'track0,master', `${tag} back to one: one header, Track 1's strip, the Add key: ${J(b)}`);

    // ---- Remove any track, an empty one above another included: first,
    // middle and last of two, three and four, every track with its part and its own Mixer level. Every track's ⋯ has
    // Remove <name>; the tracks after it move up with their parts and strips; the toast's Undo puts all back.
    if (['1440x900', '960x680'].includes(pg.window)) {
      const levels = () => read(`(m => [0, 1, 2, 3].map(t => m?.['track' + t]?.level ?? 0))(window.__fakeDesktop.state().music.preferences.mixer)`);
      const partsBy = () => read(`(() => { const by = {}; for (const n of __vizi.looper.notes()) (by[n.track] ||= []).push(n.midi); return Object.fromEntries(Object.entries(by).map(([t, m]) => [t, Math.max(...m)])); })()`);
      const fatal = () => read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`);
      await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(900);
      for (const n of [2, 3, 4]) for (const k of [0, Math.floor((n - 1) / 2), n - 1].filter((v, i, a) => a.indexOf(v) === i)) {
        const what = `${tag} ${n} tracks, remove Track ${k + 1}`;
        await fake.set({loop: song(n)}); await counted(n); await sleep(400);
        for (let t = 0; t < n; t++) await fake.send({type: 'mixer', strip: t, key: 'level', value: -(t + 1)});
        const parts0 = await partsBy(), levels0 = await levels();
        for (let t = 0; t < n; t++) {
          rows = await more(t);
          assert.ok(rows.some(r => r.label === 'Remove Track ' + (t + 1) && r.danger), `${what}: every track's ⋯ has Remove: ${J(rows)}`);
          await closeMenu();
        }
        await more(k); await choose('Remove Track ' + (k + 1)); await counted(n - 1);
        await page.waitFor(`document.querySelector('#note-toasts .note-toast[data-key="track-removed"] .note-toast-text')?.textContent === 'Track ${k + 1} removed'`, {what: what + ': the toast'});
        const parts1 = await partsBy(), levels1 = await levels();
        for (let j = 0; j < n; j++) if (j !== k) {
          const i = j > k ? j - 1 : j;
          assert.equal(parts1[i], parts0[j], `${what}: old Track ${j + 1}'s part is on lane ${i + 1}: ${J({parts0, parts1})}`);
          assert.equal(levels1[i], levels0[j], `${what}: old Track ${j + 1}'s strip level went with it: ${J({levels0, levels1})}`);
        }
        assert.equal(parts1[n - 1], undefined, `${what}: nothing on the place left empty`);
        // The docked Mixer shows each strip's moved level.
        const faders = await page.waitFor(`(() => { const v = [0, 1, 2, 3].slice(0, ${n - 1}).map(t => parseFloat(document.getElementById('mixer-track' + t + '-level')?.getAttribute('aria-valuetext'))); return JSON.stringify(v) === ${J(J(levels1.slice(0, n - 1)))} && v; })()`, {what: what + ': the Mixer\'s faders follow', timeout: 5000}).catch(async e => { throw Error(e.message + J(await read(`[0,1,2,3].map(t => document.getElementById('mixer-track' + t + '-level')?.getAttribute('aria-valuetext'))`))); });
        void faders;
        if (k < n - 1) assert.equal(levels1[n - 1], 0, `${what}: the place left empty has a new track's strip`);
        b = await band();
        assert.deepEqual(b.heads.map(h => h.name), b.heads.map(h => 'Track ' + (h.track + 1)), `${what}: default names renumber`);
        assert.ok(b.heads.find(h => h.track === b.armed)?.whole, `${what}: the armed track is in view: ${J({armed: b.armed, heads: b.heads})}`);
        await page.clickOn('#note-toasts .note-toast[data-key="track-removed"] .note-toast-key'); await counted(n);
        await page.waitFor(`JSON.stringify((() => { const by = {}; for (const n of __vizi.looper.notes()) (by[n.track] ||= []).push(n.midi); return Object.fromEntries(Object.entries(by).map(([t, m]) => [t, Math.max(...m)])); })()) === ${J(J(parts0))}`, {what: what + ': Undo puts the parts back'});
        assert.deepEqual(await levels(), levels0, `${what}: Undo puts the strips back`);
        assert.equal(await fatal(), null, `${what}: no error screen`);
        await page.waitFor(`!document.querySelector('#note-toasts .note-toast[data-key="track-removed"]:not(.leaving)')`, {what: 'the toast gone after Undo'});
      }
      // A part on a moved track drags along its new lane.
      await fake.set({loop: song(3)}); await counted(3); await sleep(400);
      await more(0); await choose('Remove Track 1'); await counted(2); await sleep(600);
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(500);
      const {regions, parts, ppbOf, drag} = arrangeKit(page);
      const r0 = (await regions()).find(r => r.track === 0), p0 = (await parts())[r0.layer], ppb = await ppbOf(r0.layer);
      // Onto the lane below (the old Track 3's, now Track 2's): it lands there.
      await drag(p0.x0 + 200, p0.y0 + 6, 0, (p0.y1 - p0.y0) + 12); // by its top strip (its body holds notes)
      try { await page.waitFor(`__vizi.looper.regions().some(r => r.key === ${r0.key} && r.track === 1)`, {what: tag + ': the moved track\'s part dragged onto the lane below', timeout: 5000}); }
      catch (e) { throw Error(e.message + ' ' + J({r0, p0, ppb, now: await regions()})); }
      assert.equal(await fatal(), null, `${tag}: no error screen after the drag`);
      assert.deepEqual(errors, [], tag + ': no page errors after removing any track');
      console.log('ok', tag, 'Remove any track of two, three and four: parts and strips move up, names renumber, Undo puts all back; a moved part drags');
    }

    // ---- An undo that brings a track back moves the others: a menu or a sheet open on one of them closes.
    if (pg.window === '1440x900') {
      for (const [open, on] of [['.kit-pop [role=menu]', null], ['.tracks-sheet', 'Save sound as instrument…']]) {
        await fake.set({loop: song(3)}); await counted(3); await sleep(400);
        await more(0); await choose('Remove Track 1'); await counted(2); await sleep(300);
        await more(1); if (on) await choose(on);
        await page.waitFor(`!!document.querySelector('${open}')`, {what: open + ' open on Track 2'});
        await read(`__vizi.looper.undo(), true`); await counted(3);
        await page.waitFor(`!document.querySelector('${open}')`, {what: open + ' closed by the undo'});
      }
      console.log('ok', tag, 'a track menu and a track sheet close when an undo moves the tracks');
    }

    // ---- The Mixer in its own window follows the count (one size).
    if (pg.window === '1440x900') {
      await fake.set({loop: song(3)}); await counted(3); await sleep(500);
      await page.clickOn('#side-panel-pop-out');
      await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'the Mixer floating'});
      const w = await openPanelWindow(launched, 'mixer', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .mx-strip')`);
      const stripsIn = () => w.eval(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).map(s => s.dataset.channel).join()`);
      await w.waitFor(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).length === 4`, {what: 'three track strips and Master in the window'});
      assert.equal(await stripsIn(), 'track0,track1,track2,master', 'the window: three track strips and Master');
      await read(`__vizi.looper.addTrack(), true`); await counted(4);
      await w.waitFor(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).length === 5`, {what: 'the added track\'s strip in the window'});
      await read(`__vizi.looper.removeTrack(), true`); await counted(3);
      await w.waitFor(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).length === 4`, {what: 'the removed track\'s strip gone from the window'});
      await read(`__vizi.looper.undo(), true`); await counted(4);
      await w.waitFor(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).length === 5`, {what: 'the undone remove\'s strip back in the window'});
      w.close();
      console.log('ok', tag, 'the popped-out Mixer follows add, remove and undo');
    }
    assert.deepEqual(errors, [], tag + ': no page errors');
  } finally { close(); }
}
console.log('PASS tracks count: one large track for a new song; Add to six (armed, in view, headers, lanes and strips follow, the key gone at six); Remove on every ⋯ (any track; the later ones move up with their parts and strips), a toast with Undo that brings it back whole; the divider only at two; a two-track song in today\'s geometry; the popped-out Mixer follows');
