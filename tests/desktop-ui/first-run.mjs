// The first-run guide (src/ui/first-run-guide.ts), on the real desktop page and the fake host
// (headless, muted, no app window). Under ?test the guide starts only with ?guide=1 (the other suites' pages are first
// launches too); everything else is as on a first launch.
//   - Each step advances on the real action: a key played; an instrument chosen in Sound; a pass recorded and playing
//     back; a drum step set in the grid. Then the closing plate; Done ends it for good.
//   - The ring moves with the panel: the rail's sound cell → Sound's instrument list (docked); the rail's Drums key → the
//     step grid. The recording stage says "Play, then press ⌘R.".
//   - The plate is a solid plate of the deal's plate ink (--deal-plate) with its type (--deal-plate-pair) at 7:1 or more;
//     the ring wears the plate's ink. Under the close key the skip key (an arrow, "Skip this step"); the finish has only
//     the close key and Done.
//   - The skip key moves on to the next step; the plate's close key ends it at any step; done or closed is remembered across a
//     reload (note.guide.v2); an old v1 'done' or dismissed hint (note.first-note.v1) gets it once more.
//   - Help → Show the guide again runs it from step 1, in the main window and from Help popped out into its own window.
//   - A panel popped out: the plate stays without a ring and the step still completes (an instrument chosen in Sound's
//     window).
//   - The plate never overlaps its ringed control nor the scene's middle half, takes no pointer but its keys, and its keys
//     are reached by Tab (close, then skip); at the 1440 × 900 and 960 × 680 windows (the page with its own title strip), the Tracks band closed and open.
//   node tests/desktop-ui/first-run.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ok = t => console.log('ok', t);
let checks = 0;
const check = (cond, what) => { assert.ok(cond, what); checks++; };

/** The plate, its ring, its target and the scene, measured in the page. */
const GEOMETRY = `(() => {
  const g = document.getElementById('guide'), ring = document.querySelector('.guide-ring');
  if (!g) return null;
  const box = e => { const r = e.getBoundingClientRect(); return {l: r.left, t: r.top, r: r.right, b: r.bottom}; };
  let scene = null;
  for (const c of document.querySelectorAll('canvas[id$="-canvas"]')) { if (!c.getClientRects().length) continue; const r = box(c); if (r.r - r.l > 1 && (!scene || (r.r - r.l) * (r.b - r.t) > (scene.r - scene.l) * (scene.b - scene.t))) scene = r; }
  return {step: g.dataset.step, stage: g.dataset.stage, plate: box(g), ring: ring && !ring.hidden ? box(ring) : null, scene,
    words: g.querySelector('[role=status]')?.textContent || '', key: g.querySelector('.guide-key')?.textContent || '',
    keys: [...g.querySelectorAll('button')].filter(b => b.getClientRects().length).map(b => b.getAttribute('aria-label') || b.textContent),
    pointer: getComputedStyle(g).pointerEvents, view: [innerWidth, innerHeight], onBand: g.classList.contains('on-band'),
    band: document.body.classList.contains('tracks-open') ? box(document.getElementById('tracks-band')) : null,
    heads: [...document.querySelectorAll(document.body.classList.contains('tracks-open') ? '#tracks-band .tracks-head, #tracks-band .tracks-cap, #sound-toggle' : '#sound-toggle')].filter(e => e.getClientRects().length).map(box)};
})()`;
const overlaps = (a, b) => !!a && !!b && Math.min(a.r, b.r) - Math.max(a.l, b.l) > 0.5 && Math.min(a.b, b.b) - Math.max(a.t, b.t) > 0.5;
const middle = s => { const w = s.r - s.l, h = s.b - s.t; return {l: s.l + w / 4, r: s.r - w / 4, t: s.t + h / 4, b: s.b - h / 4}; };
function placed(g, what) {
  check(g, what + ': the plate shows');
  check(!overlaps(g.plate, g.ring), what + ': the plate is off its ringed control ' + J({plate: g.plate, ring: g.ring}));
  check(!overlaps(g.plate, middle(g.scene)), what + ': the plate is out of the scene\'s middle ' + J({plate: g.plate, scene: g.scene}));
  const inside = (o, b) => !!b && o.l >= b.l - 0.5 && o.r <= b.r + 0.5 && o.t >= b.t - 0.5 && o.b <= b.b + 0.5;
  check(inside(g.plate, g.scene) || (g.onBand && inside(g.plate, g.band)), what + ': the plate stays inside the scene (or, a short scene, the band) ' + J(g));
  check(!g.heads.some(h => overlaps(g.plate, h)), what + ': the plate is clear of the lane headers ' + J({plate: g.plate, hit: g.heads.filter(h => overlaps(g.plate, h))}));
  check(g.pointer === 'none', what + ': the plate takes no pointer but its keys');
}

async function open({width = 1440, height = 900, query = 'guide=1', storage = null} = {}) {
  const launched = await launch({root: ROOT, width, height}), {page} = launched;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  if (storage) await page.send('Page.addScriptToEvaluateOnNewDocument', {source: `try { if (!sessionStorage.__seeded) { sessionStorage.__seeded = 1; ${Object.entries(storage).map(([k, v]) => `localStorage.setItem(${J(k)}, ${J(v)});`).join(' ')} } } catch (_) {}`});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', mute: false, query});
  await sleep(900);
  const read = e => page.eval(e);
  return {launched, page, fake, read, errors, geometry: () => read(GEOMETRY), close: () => launched.close()};
}
const waitStep = (page, s, what, stage) => page.waitFor(`(g => g && g.dataset.step === ${J(s)}${stage != null ? ` && g.dataset.stage === ${J(stage)}` : ''})(document.getElementById('guide'))`, {what, timeout: 15000});

// ===== The whole guide by the real actions, at the 1440 × 900 window.
{
  const {page, fake, read, errors, geometry, close} = await open();
  try {
    let g = await geometry();
    check(g?.step === 'play', 'a first launch shows step 1');
    check(/step 1 of 4/.test(g.words) && /Play a note\./.test(g.words), 'step 1 reads "step 1 of 4, Play a note." ' + J(g.words));
    check(J(g.keys) === J(['Close the guide', 'Skip this step']), 'a step\'s keys: close, then skip, in the page\'s order ' + J(g.keys));
    check(await read(`(() => { const c = document.querySelector('#guide .guide-close').getBoundingClientRect(), n = document.querySelector('#guide .guide-next').getBoundingClientRect();
      return Math.abs(c.left - n.left) < .5 && c.width === n.width && c.height === n.height && Math.abs(n.top - c.bottom - 2) < .5; })()`), 'the skip key is the close key\'s shape, 2 under it');
    // The plate's ink from the deal, its type at 7:1 or more, the ring in the plate's ink; never the dark casing.
    check(await read(`(async () => { const {NoteDeal} = await import('/src/ui/note-deal.js'), K = await import('/src/ui/kit.js');
      const g = document.getElementById('guide'), ring = document.querySelector('.guide-ring'), cs = getComputedStyle(g);
      const hex = c => '#' + c.match(/\\d+/g).slice(0, 3).map(v => (+v).toString(16).padStart(2, '0')).join('');
      const plate = K.plateInk(NoteDeal.current), bg = hex(cs.backgroundColor), type = hex(getComputedStyle(g.querySelector('.guide-screen')).color);
      return bg === plate && type === K.pairOf(plate, 7) && NoteDeal.contrast(type, bg) >= 7 && NoteDeal.contrast(bg, NoteDeal.PANEL) >= 4.5 && hex(getComputedStyle(ring).borderTopColor) === plate; })()`), 'the plate wears the deal\'s plate ink, its type at 7:1, the ring its ink');
    check(await read(`document.querySelector('#guide .guide-legend').textContent === 'First steps' && !!document.querySelector('#guide .guide-legend').getClientRects().length`), '"First steps" printed under the lamps');
    check(await read(`document.querySelectorAll('.guide-caps kbd').length`) === 8, 'A–K printed on the eight keys');
    check(await read(`document.querySelectorAll('.guide-lamps .lamp.on').length`) === 1, 'one lamp lit');
    placed(g, 'step 1');
    // Tab reaches the close and skip keys (in the page's order and announced: the display is a polite status).
    check(await read(`(() => { const b = [...document.querySelectorAll('#guide .guide-keys button')]; return b.length === 2 && b.every(k => k.tabIndex === 0 && !k.disabled) && document.querySelector('#guide [role=status]').getAttribute('aria-live') === 'polite'; })()`), 'close and skip are reachable by Tab; the plate speaks politely');
    // Its keys never take the computer keyboard: A plays.
    await page.key('a', 0, 150);
    await waitStep(page, 'sound', 'step 2 after a key played');
    ok('1. a note played (the computer keyboard) → step 2');

    g = await geometry(); placed(g, 'step 2');
    const doorRect = await read(`(r => ({l: r.left, t: r.top, r: r.right, b: r.bottom}))(document.getElementById('audio-toggle').getBoundingClientRect())`);
    check(g.ring && g.ring.l <= doorRect.l && g.ring.r >= doorRect.r, 'step 2 rings the rail\'s sound cell');
    await page.clickOn('#audio-toggle');
    await waitStep(page, 'sound', 'Sound docked: step 2 open', 'open'); await sleep(500);
    g = await geometry(); placed(g, 'step 2, Sound open');
    const list = await read(`(r => ({l: r.left, t: r.top, r: r.right, b: r.bottom}))(document.querySelector('#side-panel .sound-list-col').getBoundingClientRect())`);
    check(g.ring && Math.abs(g.ring.l - (list.l - 4)) < 2 && Math.abs(g.ring.t - (list.t - 4)) < 2, 'the ring moved to Sound\'s instrument list ' + J({ring: g.ring, list}));
    const before = await read(`__vizi.readout.sound`);
    const target = before === 'Piano' ? 'Organ' : 'Piano';
    const row = await read(`(r => ({x: r.left + 24, y: r.top + r.height / 2}))([...document.querySelectorAll('#side-panel .kit-row')].find(e => e.textContent.trim() === ${J(target)}).getBoundingClientRect())`);
    await page.click(row.x, row.y);
    await waitStep(page, 'record', 'step 3 after an instrument was chosen');
    ok('2. ring: the sound cell, then the instrument list; an instrument chosen → step 3');
    await page.clickOn('#side-panel-close'); await sleep(700);

    g = await geometry(); placed(g, 'step 3');
    check(/Record a loop\./.test(g.words), 'step 3 reads "Record a loop."');
    await page.clickOn('#display-record');
    await waitStep(page, 'record', 'the recording stage', 'recording');
    g = await geometry(); check(/Play, then press ⌘R\./.test(g.words), 'while recording: "Play, then press ⌘R." ' + J(g.words)); placed(g, 'step 3, recording');
    await page.waitFor(`(p => p && p.state === 'recording' && !p.countIn && !p.waiting)(__fakeDesktop.state().publication)`, {what: 'past the count-in', timeout: 15000});
    for (const k of ['a', 'd', 'g', 'h']) await page.key(k, 0, 220);
    check(await read(`document.getElementById('guide').dataset.step`) === 'record', 'not done while recording');
    await page.clickOn('#display-record');
    // The engine stops with the pass kept: the guide rings play.
    await waitStep(page, 'record', 'the pass kept: press play', 'kept');
    g = await geometry(); check(/Now press play\./.test(g.words), 'kept: "Now press play." ' + J(g.words)); placed(g, 'step 3, kept');
    const play = await read(`(r => ({l: r.left, r: r.right}))(document.getElementById('display-play').getBoundingClientRect())`);
    check(g.ring && g.ring.l < play.r && g.ring.r > play.l, 'the ring moved to play');
    await page.clickOn('#display-play');
    await waitStep(page, 'drums', 'step 4 after a pass was kept and plays back');
    check((await fake.state()).publication.state === 'playing', 'the loop plays back');
    ok('3. ring on record; "Play, then press ⌘R." while recording; a pass kept and playing back → step 4');

    g = await geometry(); placed(g, 'step 4');
    const drumKey = await read(`(r => ({l: r.left, t: r.top, r: r.right, b: r.bottom}))(document.getElementById('drums-toggle').getBoundingClientRect())`);
    check(g.ring && g.ring.l < drumKey.l && g.ring.r > drumKey.r, 'step 4 rings the rail\'s Drums key');
    await page.clickOn('#drums-toggle');
    await waitStep(page, 'drums', 'Drums docked: step 4 open', 'open'); await sleep(600);
    g = await geometry(); placed(g, 'step 4, Drums open');
    const grid = await read(`(r => ({l: r.left, t: r.top, r: r.right, b: r.bottom}))(document.querySelector('#side-panel .dm-grid').getBoundingClientRect())`);
    check(g.ring && Math.abs(g.ring.l - (grid.l - 4)) < 2, 'the ring moved to the step grid ' + J({ring: g.ring, grid}));
    const cell = await page.box('#dm-cell-0-0');
    await page.click(cell.x, cell.y);
    await waitStep(page, 'done', 'the finish after a step was set');
    ok('4. ring: the Drums key, then the step grid; a step set → the finish');

    g = await geometry();
    check(/songs, help, settings, assistant Home/.test(g.words) && !/⇧⌘H/.test(g.words) && /export File ⇧⌘E/.test(g.words), 'the finish names Home (its key in the title strip) and File ⇧⌘E ' + J(g.words));
    const homeKey = await read(`(r => ({l: r.left, t: r.top, r: r.right, b: r.bottom}))(document.getElementById('home-key').getBoundingClientRect())`);
    check(g.ring && g.ring.l < homeKey.l && g.ring.r > homeKey.r, 'the finish rings the Home key ' + J({ring: g.ring, homeKey}));
    check(g.key === 'Done', 'Done is the finish\'s key');
    check(J(g.keys) === J(['Done', 'Close the guide']), 'the finish has Done and the close key only, no skip key ' + J(g.keys));
    check(await read(`document.querySelectorAll('.guide-lamps .lamp.on').length`) === 4, 'all four lamps lit');
    await page.clickOn('#side-panel-close'); await sleep(700);
    g = await geometry(); placed(g, 'the finish');
    check(await read(`localStorage.getItem('note.guide.v2')`) === 'done', 'the finish is remembered');
    await page.clickOn('#guide .guide-key');
    await page.waitFor(`!document.getElementById('guide') && !document.querySelector('.guide-ring')`, {what: 'Done ends it'});
    ok('Done ends it; remembered');

    // Help → Show the guide again: step 1.
    await read(`window.NoteDesktop.menu('help'), true`);
    await page.waitFor(`__vizi.sidePanel.shows('help') === 'docked'`, {what: 'Help docked'}); await sleep(600);
    const again = await read(`[...document.querySelectorAll('#side-panel button')].some(b => b.textContent === 'Show the guide again')`);
    check(again, 'Help → Playing has "Show the guide again"');
    await read(`[...document.querySelectorAll('#side-panel button')].find(b => b.textContent === 'Show the guide again').click(), true`);
    await waitStep(page, 'play', 'replayed from step 1'); await sleep(600);
    await page.clickOn('#guide .guide-close');
    await page.waitFor(`!document.getElementById('guide')`, {what: 'the close key ends it'});
    ok('Help runs it again from step 1; the close key ends it');
    check(!errors.length, 'no page errors: ' + errors.join('; '));
  } finally { close(); }
}

// ===== Remembered across a reload; never for someone who dismissed the old hint; the skip key moves on, the close key ends it.
{
  const {page, read, close} = await open({storage: {'note.guide.v2': 'done'}});
  try { check(!(await read(`!!document.getElementById('guide')`)), 'done before: not shown after a reload'); }
  finally { close(); }
}
{
  // v1's 'done' (it could be written unseen under the loading cover) does not stop it.
  const {page, read, close} = await open({storage: {'note.guide.v1': 'done', 'note.first-note.v1': '1'}});
  try { check(await read(`!!document.getElementById('guide')`), 'an old v1 done or old hint: the guide shows once more'); }
  finally { close(); }
}
{
  const {page, read, close} = await open();
  try {
    await read(`__noteGuide.goTo('record'), true`); await waitStep(page, 'record', 'at step 3'); await sleep(500);
    await page.clickOn('#guide .guide-next');
    await waitStep(page, 'drums', 'the skip key at step 3 moves on to step 4');
    await page.clickOn('#guide .guide-close');
    await page.waitFor(`!document.getElementById('guide')`, {what: 'the close key at step 4'});
    check(await read(`localStorage.getItem('note.guide.v2')`) === 'done', 'closing is remembered');
    await page.reload(); await sleep(1500);
    await page.waitFor(`!!window.__vizi`, {what: 'reloaded'});
    check(!(await read(`!!document.getElementById('guide')`)), 'closed: not shown after a reload');
    ok('the skip key moves on; remembered across a reload (done, closed); not shown to someone who dismissed the old hint');
  } finally { close(); }
}

// ===== A panel popped out: no ring, the step still completes; Help in its own window replays it.
{
  const {launched, page, read, close} = await open();
  try {
    await read(`__noteGuide.goTo('sound'), true`); await waitStep(page, 'sound', 'at step 2');
    await read(`__vizi.sidePanel.show('sound'), true`); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`); await sleep(600);
    await page.clickOn('#side-panel-pop-out');
    await page.waitFor(`__vizi.sidePanel.shows('sound') === 'floating'`, {what: 'Sound floating'}); await sleep(500);
    const g = await read(GEOMETRY);
    check(g && g.step === 'sound' && g.ring === null, 'Sound popped out: the plate stays, without a ring');
    const w = await openPanelWindow(launched, 'sound', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`);
    await w.waitFor(`document.querySelectorAll('#side-panel #instrument-buttons .kit-row > button.main').length >= 6`, {what: 'the instruments in the window'});
    const now = await read(`__vizi.readout.sound`), pick = now === 'Organ' ? 'Bells' : 'Organ';
    await w.eval(`(() => {
      const row = document.querySelector('#side-panel #instrument-buttons button[aria-label=${J(pick)}]');
      row.closest('.family-group')?.querySelector('.family-name[aria-expanded=false]')?.click();
      row.scrollIntoView({block: 'nearest'});
    })()`); await sleep(200);
    const b = await w.eval(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(document.querySelector('#side-panel #instrument-buttons button[aria-label=${J(pick)}]').getBoundingClientRect())`);
    await w.click(b.x, b.y);
    await waitStep(page, 'record', 'an instrument chosen in Sound\'s window completes step 2');
    w.close();
    ok('a popped-out panel: no ring, and the step completes on its event');
    // Help in its own window: Show the guide again reaches the main window.
    await sleep(500); await page.clickOn('#guide .guide-close'); await page.waitFor(`!document.getElementById('guide')`, {what: 'the close key'});
    await read(`window.NoteDesktop.menu('help'), true`); await page.waitFor(`__vizi.sidePanel.shows('help') === 'docked'`); await sleep(600);
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('help') === 'floating'`, {what: 'Help floating'});
    const hw = await openPanelWindow(launched, 'help', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`);
    await sleep(600);
    await hw.eval(`[...document.querySelectorAll('#side-panel button')].find(b => b.textContent === 'Show the guide again').click(), true`);
    await waitStep(page, 'play', 'Help\'s window replays it in the main window');
    hw.close();
    ok('Help in its own window: Show the guide again runs it in the main window');
  } finally { close(); }
}

// ===== Placement at the real pages, the band closed and open, every step and panel stage.
for (const [width, height] of [[1440, 900], [960, 680]]) {
  const {page, read, geometry, close, errors} = await open({width, height});
  try {
    for (const band of [false, true]) {
      if (await read(`document.body.classList.contains('tracks-open')`) !== band) { await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open') === ${band}`); await sleep(900); }
      for (const [s, panel] of [['play'], ['sound'], ['sound', 'sound'], ['record'], ['drums'], ['drums', 'drums'], ['done']]) {
        await read(`__vizi.sidePanel.close(), true`); await sleep(400);
        if (panel) { await read(`__vizi.sidePanel.show(${J(panel)}), true`); await page.waitFor(`__vizi.sidePanel.shows(${J(panel)}) === 'docked'`); await sleep(900); }
        await read(`__noteGuide.goTo(${J(s)}), true`); await sleep(300);
        const g = await geometry();
        placed(g, `${width}×${height}, band ${band ? 'open' : 'closed'}, ${s}${panel ? ' (' + panel + ' docked)' : ''}`);
        // Every step rings its control; the finish rings the title strip's Home key (tests/desktop-ui/home.mjs).
        check(g.ring !== null, `${width}×${height} ${s}: ringed`);
      }
    }
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok(`${width}×${height}: the plate is off its control and out of the scene's middle at every step, band closed and open`);
  } finally { close(); }
}

console.log(`PASS first-run guide: ${checks} checks`);
