// The Visual panel (DIRECTION.md, The Visual panel; src/ui/panels/visual-panel.ts), on the real desktop page and the fake
// desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound.
//   - The Display's visual word (#scene-browse) docks it beside the scene and closes it again; its door says so
//     (aria-controls, aria-expanded); View → Visual in the menu bar toggles it too. The old scene tray is gone (no
//     #scene-strip, no scene cards, no options bar, no 'tray' layer).
//   - The list: every scene of the catalogue, in the owner's order, as kit rows; the scene on screen is the one lit row.
//   - Choosing a row switches the scene at once (the app's scene id follows), the lit row and the display follow, the
//     scene's canvas and the playing surface are the opening beside the docked panel (no stretch, no bars); the rows are
//     the same nodes before and after (no rebuild, no flash). Arrows move between rows and the screen shows the pointed
//     row's poster without switching; Return switches.
//   - The choices: Look and the subject as kit selectors (Pool's Night swim and Beach ball reach the scene's settings and
//     light their keys); a scene without either says so; the display reads visual, look and subject.
//   - Swap: Sound's door swaps it out and the visual word back in; its close key closes it.
//   - Pop out: its window lists the scenes with the main window's lit; a scene and a look chosen in the window reach the
//     main window's scene at once; one chosen in the main window shows in the window; Put back docks it.
//   - The six real pages, band open and closed: docked beside a scene of at least 400 that it never covers; side by side
//     the list comes first in its own column (the body itself never scrolls) and its lit row is in view; a list that does
//     not show whole says so (its cue); no control past the body's edge.
//   - Four tracks at the 1440×900, 1280×800 and 960×680 pages: docked with the band dragged tall and short (the body
//     keeps 150 and its short form, list first, More cue; the scene's canvas whole; the right-hand keys whole, apart and
//     clear of the cycle's end grip; no fatal overlay); Visual ↔ Mixer ↔ Sound by their doors; pop out and put back; no
//     tray; View → Visual toggles it.
//   node tests/desktop-ui/visual-panel.mjs [--shots <dir>]        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
const args = process.argv.slice(2), at = args.indexOf('--shots'), SHOTS = at >= 0 ? resolve(args[at + 1]) : null;
if (SHOTS) mkdirSync(SHOTS, {recursive: true});
/** The owner's order (scene-catalog.ts ORDER, 2026-09-27; Ink taken out 2026-11-14, Nature 2026-11-19, Shimmer in after
    Signal 2026-11-21, Cumulus and Murmuration appended). */
const ORDER = ['murmuration', 'constellation', 'shimmer', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow'];
/** Every visual's Look and subject keys as the panel shows them (2026-11-14: Signal's and Living Garden's taken out by the
    owner; every other visual's exactly as before). */
const CHOICES = {
  constellation: [['1972', 'Aurora', 'Blacklight', 'Glacier'], ['NOTE logo', 'Tim', 'None']],
  aquarium: [['Day', 'Night'], []],
  garden: [[], []],
  pool: [['Original', 'Night swim', 'Drizzle'], ['None', 'Duck', 'Beach ball', 'Beams', 'Duck + beams']],
  passage: [['Metro', 'Sodium', 'Nocturne', 'Rush hour'], []],
  signal: [[], []],
  shimmer: [[], []],
  cumulus: [[], []],
  murmuration: [[], ['One Wind', 'Brass', 'Paper Moon', 'After Hours', 'Flow']],
  cloud: [['Flow', 'Pop', 'Deep', 'Trip'], []],
  prism: [['Night', 'Gold', 'Neon noir', 'Ice'], ['Star', 'Heart', 'Ring', 'Logo']],
  overflow: [[], ['Tim', 'Disco balls']],
};

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = e => page.eval(e);
  const shot = async (p, name) => { if (!SHOTS) return; await sleep(400); const {data} = await p.send('Page.captureScreenshot', {format: 'png'}); writeFileSync(resolve(SHOTS, name + '.png'), Buffer.from(data, 'base64')); };
  const box = sel => read(`(r => r && [r.left, r.top, r.width, r.height].map(Math.round))(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
  const rest = () => page.waitFor(`(s => s.getPropertyValue('--scene-l-now') === s.getPropertyValue('--scene-l-to') && s.getPropertyValue('--visual-bottom-now') === s.getPropertyValue('--visual-bottom-to'))(getComputedStyle(document.body)) && !document.querySelector('#side-panel.side-leaving') && !document.body.style.getPropertyValue('--canvas-l')`, {what: 'the opening at rest', timeout: 4000});
  const rows = (p = page) => p.eval(`[...document.querySelectorAll('#side-panel .vis-row > button.main')].map(b => [b.dataset.sceneId, b.getAttribute('aria-pressed')])`);
  const lit = async (p = page) => (await rows(p)).filter(([, on]) => on === 'true').map(([id]) => id);
  const display = (p = page) => p.eval(`document.querySelector('#side-panel-status')?.textContent || ''`);
  const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1430, 860); await sleep(250); };
  const docked = () => read(`__vizi.sidePanel.shows('visual')`);
  // The scene's canvases and the playing surface: each visible one is the opening (the rim), whole.
  const canvases = () => read(`(() => { const rim = document.getElementById('instrument-rim').getBoundingClientRect();
    const out = [...document.querySelectorAll('canvas')].filter(c => !c.closest('#side-panel, #instrument-rail, #tracks-band, #console, .kit-pop, #note-toasts'))
      .map(c => ({c, r: c.getBoundingClientRect(), s: getComputedStyle(c)})).filter(({r, s}) => r.width > 200 && r.height > 150 && s.display !== 'none' && s.visibility !== 'hidden' && +s.opacity > 0)
      .map(({c, r}) => ({id: c.id || c.className, box: [r.left, r.top, r.width, r.height].map(Math.round)}));
    return {rim: [rim.left, rim.top, rim.width, rim.height].map(Math.round), out}; })()`);
  await fake.set({loop: SONG}); await sleep(1500);

  // ---- The door: the Display's visual word.
  assert.deepEqual(await read(`['scene-strip', 'scene-options', 'scene-strip-close'].filter(id => document.getElementById(id))`), [], 'no tray');
  assert.equal(await read(`document.querySelectorAll('.scene-card, .scene-choice, .scene-options-set').length`), 0, 'no scene cards or options bar');
  assert.equal(await read(`document.getElementById('scene-browse').getAttribute('aria-controls')`), 'side-panel', 'the visual word is a panel door');
  assert.equal(await read(`document.getElementById('scene-browse').getAttribute('aria-expanded')`), 'false');
  assert.equal(await read(`document.getElementById('scene-browse').dataset.part`), 'scene', 'laid over the Display\'s visual part');
  await page.clickOn('#scene-browse'); await rest(); await sleep(400);
  assert.equal(await docked(), 'docked', 'the visual word docks the Visual panel');
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Visual');
  assert.equal(await read(`document.getElementById('scene-browse').getAttribute('aria-expanded')`), 'true');
  assert.equal(await read(`!!document.getElementById('side-panel-pop-out') && !document.getElementById('side-panel-pop-out').hidden && !document.getElementById('side-panel-close').hidden`), true, 'the standard head: pop out and close');
  assert.equal(await read(`document.activeElement?.dataset?.sceneId`), await read(`__vizi.sceneWorld`), 'focus goes to the scene on screen\'s row');
  assert.notEqual(await read(`__vizi.store.get().session.panel`), 'tray', 'no tray layer');
  ok('the Display\'s visual word docks the Visual panel (title, pop out, close); focus on the lit row; the tray is gone');

  // ---- The list: complete, in order, the scene on screen lit.
  const catalogue = await read(`window.NoteScenes.list.map(s => s.id)`);
  assert.deepEqual(catalogue, ORDER, 'the catalogue in the owner\'s order');
  assert.deepEqual((await rows()).map(([id]) => id), ORDER, 'every scene, in the owner\'s order');
  assert.deepEqual(await lit(), [await read(`__vizi.sceneWorld`)], 'the scene on screen is the one lit row');
  ok('the list: all ' + ORDER.length + ' scenes in the owner\'s order, the one on screen lit');

  // ---- Choosing switches the scene; the canvas is the opening beside the panel; no rebuild.
  await read(`document.querySelector('#side-panel .vis-list').__mark = 1, true`);
  for (const id of ['aquarium', 'passage', 'pool']) {
    await page.clickOn(`#side-panel .vis-row[data-scene-id=${id}] > button.main`);
    await page.waitFor(`__vizi.sceneWorld === ${J(id)}`, {what: id + ' on screen'});
    await page.waitFor(`document.body.dataset.scene === ${J(id)}`, {what: id + ' the body\'s scene'});
    assert.deepEqual(await lit(), [id], id + ' lit');
    await untouched();
    const name = await read(`window.NoteScenes.byId(${J(id)}).name`);
    assert.match(await display(), new RegExp('^visual ' + name), 'the display reads it: ' + await display());
    assert.equal(await read(`document.querySelector('#side-panel .vis-list').__mark`), 1, 'the same list (no rebuild, no flash)');
    await sleep(900);
    const c = await canvases(), panel = await box('#side-panel');
    assert.ok(c.out.length >= 1, id + ': a scene canvas shows');
    for (const k of c.out) assert.deepEqual(k.box, c.rim, id + ': ' + k.id + ' is the opening, whole ' + J(c));
    assert.ok(c.rim[0] >= panel[0] + panel[2] + 13, id + ': the opening beside the panel, never under it ' + J({rim: c.rim, panel}));
    await shot(page, 'docked-' + id);
  }
  ok('a row chosen switches the scene at once (aquarium, passage, pool): lit row, display, its canvas the opening beside the panel, no rebuild');

  // ---- The keyboard: arrows move and preview, Return switches.
  await page.eval(`document.querySelector('#side-panel .vis-row[data-scene-id=pool] > button.main').focus(), true`); await page.mouse('mouseMoved', 1430, 860); await sleep(200);
  await page.key('ArrowDown'); await sleep(300);
  assert.equal(await read(`document.activeElement?.dataset?.sceneId`), 'passage', 'Down moves to the next row');
  await page.waitFor(`document.querySelector('#side-panel .vis-screen')?.dataset.poster === 'passage.jpg' || document.querySelector('#side-panel .vis-screen').hidden`, {what: 'the screen previews the pointed row'});
  assert.equal(await read(`__vizi.sceneWorld`), 'pool', 'moving does not switch');
  // Return as a person's (its text '\r', which activates the focused button).
  await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', unmodifiedText: '\r'});
  await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13});
  await page.waitFor(`__vizi.sceneWorld === 'passage'`, {what: 'Return switches'});
  ok('arrows move between rows and the screen shows the pointed row\'s poster; Return switches');

  // ---- The choices: Pool's Look and its subject.
  await page.clickOn(`#side-panel .vis-row[data-scene-id=pool] > button.main`); await page.waitFor(`__vizi.sceneWorld === 'pool'`); await sleep(400);
  const keys = sel => read(`[...document.querySelectorAll('#side-panel ${sel} [role=radio]')].map(b => b.textContent.trim() + (b.getAttribute('aria-checked') === 'true' ? '*' : ''))`);
  assert.deepEqual((await keys('.vis-look')).map(k => k.replace('*', '')), ['Original', 'Night swim', 'Drizzle'], 'Pool\'s looks');
  assert.deepEqual((await keys('.vis-subject')).map(k => k.replace('*', '')), ['None', 'Duck', 'Beach ball', 'Beams', 'Duck + beams'], 'Pool\'s subject');
  await page.eval(`[...document.querySelectorAll('#side-panel .vis-look [role=radio]')].find(b => b.textContent.trim() === 'Night swim').scrollIntoView({block: 'nearest'}), true`);
  await page.clickOn(`#side-panel .vis-look [role=radio]:nth-of-type(2)`);
  await page.waitFor(`__vizi.shell.visual.state().look === 'night-swim'`, {what: 'Night swim chosen'});
  assert.ok(Math.abs(await read(`__vizi.getSceneSettings('pool').roomLight`) - .12) < .001, 'the scene takes the look\'s values');
  await page.waitFor(`document.querySelector('#side-panel .vis-look [role=radio][aria-checked=true]')?.textContent.trim() === 'Night swim'`, {what: 'its key lit'});
  await page.eval(`[...document.querySelectorAll('#side-panel .vis-subject [role=radio]')].find(b => b.textContent.trim() === 'Beach ball').scrollIntoView({block: 'nearest'}), true`);
  await page.eval(`[...document.querySelectorAll('#side-panel .vis-subject [role=radio]')].find(b => b.textContent.trim() === 'Beach ball').click(), true`);
  await page.waitFor(`__vizi.shell.visual.state().subjectValue === 'ball'`, {what: 'Beach ball chosen'});
  assert.equal(await read(`__vizi.getSceneSettings('pool').pet`), 'ball', 'the scene takes the subject');
  await untouched();
  assert.match(await display(), /^visual Pool, look Night swim, floating Beach ball/, 'the display reads visual, look and subject: ' + await display());
  await shot(page, 'docked-pool-choices');
  // Back to Pool's first look and no floating thing, as it started.
  await read(`__vizi.shell.applyLook('original'), __vizi.shell.applySubject('none'), true`);
  // Every visual's choices: Signal and Living Garden none (the owner's), the rest exactly as before.
  for (const id of ORDER) {
    await read(`__vizi.shell.visual.choose(${J(id)}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(id)}`, {what: id}); await sleep(300);
    const got = [(await keys('.vis-look')).map(k => k.replace('*', '')), (await keys('.vis-subject')).map(k => k.replace('*', ''))];
    assert.deepEqual(got, CHOICES[id], id + '\'s Look and subject');
  }
  // Without selectors the display reads the visual's name alone.
  for (const [id, name] of [['signal', 'Signal'], ['shimmer', 'Shimmer'], ['garden', 'Living Garden'], ['cumulus', 'Cumulus']]) {
    await read(`__vizi.shell.visual.choose(${J(id)}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(id)}`); await sleep(400);
    assert.equal(await read(`document.querySelectorAll('#side-panel .vis-choices .kit-sel').length`), 0, name + ' has no selectors');
    await untouched();
    assert.equal(await display(), 'visual ' + name, 'the display reads ' + name + ' alone: ' + await display());
  }
  await read(`__vizi.shell.visual.choose('murmuration'), true`);
  await page.waitFor(`__vizi.sceneWorld === 'murmuration' && __vizi.shell.visual.state().subjectValue === 'one-wind'`);
  await page.eval(`[...document.querySelectorAll('#side-panel .vis-subject [role=radio]')].find(b => b.textContent.trim() === 'Flow').click(), true`);
  await page.waitFor(`__vizi.getSceneSettings('murmuration').murmurationMood === 'flow'`, {what: 'Flow chosen'});
  await read(`__vizi.shell.applySubject('one-wind'), true`);
  await page.waitFor(`__vizi.shell.visual.state().subjectValue === 'one-wind'`);
  await untouched();
  ok('Look and subject choices reach the scenes, including the Murmuration mood');

  // ---- Swap and close.
  await page.clickOn('#audio-toggle'); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: 'Sound swapped in'}); await sleep(900);
  assert.equal(await docked(), null, 'Visual swapped out');
  assert.equal(await read(`document.getElementById('scene-browse').getAttribute('aria-expanded')`), 'false');
  await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'Visual swapped back'}); await sleep(900);
  assert.equal(await read(`__vizi.sidePanel.shows('sound')`), null, 'Sound swapped out');
  assert.deepEqual(await lit(), ['murmuration'], 'the lit row after the swap');
  await page.clickOn('#side-panel-close'); await rest(); await sleep(300);
  assert.equal(await docked(), null, 'its close key closes it');
  assert.equal(await read(`document.body.classList.contains('side-open')`), false);
  await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`); await rest();
  await page.clickOn('#scene-browse'); await rest(); await sleep(300);
  assert.equal(await docked(), null, 'the visual word closes it again');
  await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'View → Visual'});
  await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`!__vizi.sidePanel.shows('visual')`, {what: 'View → Visual again'}); await rest();
  ok('Sound\'s door swaps it out and the visual word back in; its close key, the visual word and View → Visual close it');

  // ---- Pop out: the window's choices are the main window's.
  await read(`__vizi.shell.visual.choose('constellation'), true`); await page.waitFor(`__vizi.sceneWorld === 'constellation'`);
  await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`); await rest(); await sleep(400);
  await page.clickOn('#side-panel-pop-out');
  await page.waitFor(`__vizi.sidePanel.shows('visual') === 'floating'`, {what: 'Visual floating'});
  assert.ok('visual' in (await fake.state()).panels.open, 'its window asked for');
  await rest();
  { const c = await canvases(); for (const k of c.out) assert.deepEqual(k.box, c.rim, 'popped out: the scene back to the whole opening ' + J(c));
    assert.ok(c.rim[0] <= 14, 'the opening from the frame\'s edge'); }
  const w = await openPanelWindow(launched, 'visual', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .vis-row')`);
  await sleep(900);
  assert.deepEqual((await rows(w)).map(([id]) => id), ORDER, 'the window lists every scene in order');
  assert.deepEqual(await lit(w), ['constellation'], 'the window lights the main window\'s scene');
  assert.equal(await w.eval(`document.querySelector('#side-panel .kit-shell').classList.contains('short')`), false, 'its tall layout in its window');
  assert.equal(await w.eval(`!!document.getElementById('side-panel-put-back')`), true, 'Put back in its head');
  await shot(w, 'window-constellation');
  await w.clickOn(`#side-panel .vis-row[data-scene-id=prism] > button.main`);
  await page.waitFor(`__vizi.sceneWorld === 'prism'`, {what: 'a scene chosen in the window switches the main window\'s'});
  await w.waitFor(`document.querySelector('#side-panel .vis-row.lit')?.dataset.sceneId === 'prism'`, {what: 'and the window lights it'});
  await w.waitFor(`[...document.querySelectorAll('#side-panel .vis-look [role=radio]')].some(b => b.textContent.trim() === 'Ice')`, {what: 'Prism\'s looks in the window'});
  await w.eval(`[...document.querySelectorAll('#side-panel .vis-look [role=radio]')].find(b => b.textContent.trim() === 'Ice').click(), true`);
  await page.waitFor(`__vizi.shell.visual.state().look === 'ice'`, {what: 'a look chosen in the window reaches the main window'});
  assert.equal(await read(`__vizi.getSceneSettings('prism').prismLighting`), 'cool', 'the scene takes it');
  await w.waitFor(`document.querySelector('#side-panel .vis-look [role=radio][aria-checked=true]')?.textContent.trim() === 'Ice'`, {what: 'lit in the window'});
  await read(`__vizi.shell.applyLook('night'), true`);
  await read(`__vizi.shell.visual.choose('signal'), true`);
  await w.waitFor(`document.querySelector('#side-panel .vis-row.lit')?.dataset.sceneId === 'signal'`, {what: 'a scene chosen in the main window shows in the window'});
  await shot(w, 'window-signal');
  await w.clickOn('#side-panel-put-back');
  await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'Put back docks it'});
  w.close(); await rest(); await sleep(400);
  assert.deepEqual(await lit(), ['signal'], 'docked again with the scene lit');
  ok('pop out: the window lists the scenes with the main window\'s lit; a scene and a look chosen there switch the main window\'s at once; a choice in the main window shows there; Put back docks it');

  // ---- The six real pages, band open and closed.
  const table = [];
  for (const pg of DESKTOP_PAGES) {
    await page.send('Emulation.setDeviceMetricsOverride', {width: pg.width, height: pg.height, deviceScaleFactor: 1, mobile: false});
    for (const band of [true, false]) {
      for (let i = 0; i < 3 && await read(`document.body.classList.contains('tracks-open')`) !== band; i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      assert.equal(await read(`document.body.classList.contains('tracks-open')`), band, 'the band ' + band);
      await sleep(900); await rest(); await untouched(); await sleep(300);
      const tag = windowName(pg) + ' band ' + (band ? 'open' : 'closed');
      const m = await read(`(() => { const q = s => document.querySelector(s), R = e => e.getBoundingClientRect();
        const panel = R(q('#side-panel')), rim = R(q('#instrument-rim')), view = q('.vis-view'), body = q('#side-panel .kit-shell > .body > .scroll'), B = R(body);
        const list = q('#side-panel .vis-list-col .kit-scroller > .scroll'), L = R(list), litRow = q('#side-panel .vis-row.lit'), lr = R(litRow);
        const own = q('#side-panel .vis-own-col'), O = R(own);
        const listScrolls = list.scrollHeight > list.clientHeight + 1, cue = list.parentElement.querySelector('.kit-more');
        const ctl = [...document.querySelectorAll('#side-panel .vis-view .kit-key, #side-panel .vis-view .kit-row')].filter(e => e.getClientRects().length && !e.closest('.kit-scroller > .scroll')?.matches?.('.vis-list-col .scroll, .vis-own-col .scroll'));
        return {layout: view.dataset.layout, short: q('#side-panel .kit-shell').classList.contains('short'), panelRight: Math.round(panel.right), rimLeft: Math.round(rim.left), scene: Math.round(rim.width),
          bodyScrolls: body.scrollHeight > body.clientHeight + 1, listFirst: view.dataset.layout === 'two' ? L.left < O.left : L.top < O.top,
          litIn: lr.top >= L.top - 1 && lr.bottom <= L.bottom + 1, listScrolls, listSays: !listScrolls || (cue && !cue.hidden) || list.scrollTop + list.clientHeight >= list.scrollHeight - 1,
          sideways: body.scrollWidth > body.clientWidth + 1, past: ctl.filter(e => R(e).right > B.right + 1).length,
          rows: [...document.querySelectorAll('#side-panel .vis-row')].filter(r => { const x = R(r); return x.top >= L.top - 1 && x.bottom <= L.bottom + 1; }).length}; })()`);
      table.push({at: tag, layout: m.layout, short: m.short, scene: m.scene, rows: m.rows, listScrolls: m.listScrolls});
      assert.ok(m.scene >= 400, tag + ': the scene keeps 400 ' + J(m));
      assert.ok(m.rimLeft >= m.panelRight + 13, tag + ': the panel never covers the scene ' + J(m));
      assert.equal(m.layout, 'two', tag + ': the list beside the choices ' + J(m));
      assert.ok(m.listFirst, tag + ': the list first ' + J(m));
      assert.ok(!m.bodyScrolls, tag + ': the body itself never scrolls (one scroller per column) ' + J(m));
      assert.ok(m.litIn, tag + ': the lit row in view ' + J(m));
      assert.ok(m.listSays, tag + ': a list that does not show whole says so ' + J(m));
      assert.ok(!m.sideways && !m.past, tag + ': nothing past the body\'s edge ' + J(m));
      assert.ok(m.rows >= 4, tag + ': at least four rows in view ' + J(m));
      if (SHOTS && [960, 1280, 1440].includes(pg.width)) await shot(page, `docked-${pg.width}x${pg.height}-band-${band ? 'open' : 'closed'}`);
    }
  }
  console.table(table);
  ok('the six real pages, band open and closed: beside a scene of 400 or more, never over it; the list first in its own column, its lit row in view, its cue when it scrolls; the body never scrolls; nothing past its edge');

  // ---- With four tracks (the four-tracks branch meets the Visual panel), at the 1440×900, 1280×800 and 960×680 pages:
  //   (a) docked, the band dragged tall then short by #tracks-resize: the panel keeps its body (150) and its short form
  //       (list first, a list not shown whole says so), the scene's canvas is the whole opening, the right-hand keys
  //       (count-in, snap, follow, ⋯) are whole and apart and the cycle's end grip is clear of them; no fatal overlay;
  //   (b) Visual ↔ Mixer ↔ Sound swapped by their doors; popped out and put back;
  //   (c) no trace of the old tray; (d) View → Visual toggles it.
  const FOUR = {version: 6, length: 64, tracks: 4, muted: [false, false, false, false], soloed: [false, false, false, false], quantize: [0, 0, 0, 0],
    instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'], cycle: [0, 16],
    layers: [0, 1, 2, 3].map(t => ({track: t, notes: Array.from({length: 16}, (_, i) => ({id: t * 100 + i + 1, beat: i * 4, duration: 3, midi: 60 + i % 7 - t * 5, velocity: .7}))}))};
  const GRIP = 5, CYCLE_Y = 5, CYCLE_H = 8; // note-timeline.ts
  const fatal = () => read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`);
  const four = [];
  await read(`localStorage.removeItem('note.tracks-height.v1'), true`);
  await fake.set({tempo: 100, loop: FOUR});
  await page.waitFor(`__vizi.looper.tracksInUse === 4 && [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).length === 4`, {what: 'four tracks shown'});
  for (const pg of DESKTOP_PAGES.filter(p => [1440, 1280, 960].includes(p.width))) {
    const tag = windowName(pg) + ', four tracks';
    await page.send('Emulation.setDeviceMetricsOverride', {width: pg.width, height: pg.height, deviceScaleFactor: 1, mobile: false});
    for (let i = 0; i < 3 && !(await read(`document.body.classList.contains('tracks-open')`)); i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    console.log('band', tag, await read(`JSON.stringify({open: document.body.classList.contains('tracks-open'), band: (r => [r.top, r.height].map(Math.round))(document.getElementById('tracks-band').getBoundingClientRect()), vis: getComputedStyle(document.getElementById('tracks-band')).visibility, op: getComputedStyle(document.getElementById('tracks-band')).opacity, docked: __vizi.sidePanel.shows('visual')})`));
    if (await docked() !== 'docked') { await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: tag + ': Visual docked'}); }
    await sleep(900); await rest();
    // The row as the eye sees it, at the band's height as it stands.
    const look = async what => {
      await read(`__vizi.timeline.zoomFit(), true`); await sleep(300);
      const lastBar = await read(`Math.floor(__vizi.timeline.beatAt(document.querySelector('.note-timeline-canvas').getBoundingClientRect().width - 1) / 4) * 4`);
      const end = Math.min(lastBar, Math.floor((await read(`__vizi.looper.length`)) / 4) * 4);
      await read(`__vizi.looper.setCycle(${Math.max(0, end - 8)}, ${end}), true`); await page.waitFor(`__vizi.looper.cycle.end === ${end}`, {what: `${tag} ${what}: the cycle's end on the last bar`});
      await untouched(); await sleep(300);
      const m = await read(`(() => { const q = s => document.querySelector(s), R = e => e.getBoundingClientRect(), A = r => [r.left, r.top, r.width, r.height].map(Math.round);
        const view = q('.vis-view'), list = q('#side-panel .vis-list-col .kit-scroller > .scroll'), own = q('#side-panel .vis-own-col'), L = R(list), O = R(own);
        const listScrolls = list.scrollHeight > list.clientHeight + 1, cue = list.parentElement.querySelector('.kit-more');
        const c = R(q('.note-timeline-canvas')), t = __vizi.timeline, cy = __vizi.looper.cycle, per = (t.beatAt(100) - t.beatAt(0)) / 100, x1 = c.left + (cy.end - t.beatAt(0)) / per;
        const keys = [...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].filter(b => b.getBoundingClientRect().width > 0).map(b => { const r = R(b); return {what: b.className, x0: r.left, x1: r.right, y0: r.top, y1: r.bottom, at: document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) }; })
          .map(k => ({...k, on: !!k.at && (k.at === document.querySelector('#tracks-band .tracks-tools-right') || [...document.querySelectorAll('#tracks-band .tracks-tools-right > button')].some(b => b.contains(k.at))), at: k.at && (k.at.id + '.' + k.at.className + ' in ' + (k.at.closest('[id]')?.id || ''))}));
        return {band: Math.round(parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-band-h'))), auto: Math.round(parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-auto-h'))),
          short: !!q('#side-panel .kit-shell.short'), body: Math.round(R(q('#side-panel .kit-shell > .body')).height), panel: A(R(q('#side-panel'))), rim: A(R(q('#instrument-rim'))),
          layout: view.dataset.layout, listFirst: view.dataset.layout === 'two' ? L.left < O.left : L.top < O.top, listScrolls, listSays: !listScrolls || (cue && !cue.hidden) || list.scrollTop + list.clientHeight >= list.scrollHeight - 1,
          kbTop: R(q('#keyboard')).top, bandBottom: R(q('#tracks-band')).bottom, docked: __vizi.sidePanel.shows('visual'), lightCanvas: (e => e && A(R(e)))(q('#light-canvas')), keys, canvas: {x0: c.left, x1: c.right, y0: c.top, y1: c.bottom}, end: {x0: x1 - ${GRIP}, x1, y0: c.top + ${CYCLE_Y} - 3, y1: c.top + ${CYCLE_Y + CYCLE_H} + 3}, vw: innerWidth}; })()`);
      const cv = await canvases();
      if (SHOTS) await shot(page, `four-look-${pg.width}x${pg.height}-${what.replace(/\W+/g, '-')}`);
      assert.equal(await fatal(), null, `${tag} ${what}: no fatal overlay`);
      assert.ok(cv.out.length >= 1, `${tag} ${what}: a scene canvas shows ${J(cv)}`);
      for (const k of cv.out) assert.deepEqual(k.box, cv.rim, `${tag} ${what}: ${k.id} fills the scene's opening ${J(cv)}`);
      assert.ok(m.rim[0] >= m.panel[0] + m.panel[2] + 13, `${tag} ${what}: the panel never covers the scene ${J(m)}`);
      assert.ok(m.body >= 150 - 1, `${tag} ${what}: the panel keeps its body of 150 ${J(m)}`);
      if (m.band > m.auto + 1) assert.ok(m.short, `${tag} ${what}: a tall band: the panel takes its short form ${J(m)}`);
      assert.ok(m.listFirst, `${tag} ${what}: the list first ${J(m)}`);
      assert.ok(m.listSays, `${tag} ${what}: a list not shown whole says so (More) ${J(m)}`);
      const meets = (a, b, air = 0) => a.x0 < b.x1 + air && b.x0 < a.x1 + air && a.y0 < b.y1 && b.y0 < a.y1;
      assert.ok(m.keys.length >= 4, `${tag} ${what}: the right-hand keys (count-in, snap, follow, ⋯) ${J(m.keys)}`);
      for (const [i, k] of m.keys.entries()) {
        // Whole and on top at every height, the band's least too (its least is never under the column's height:
        // DIRECTION.md, The band's height), and never under the keyboard.
        assert.ok(k.on && k.x1 <= m.vw + .5 && k.x0 >= 0, `${tag} ${what}: ${k.what} whole and on top ${J({k, docked: m.docked, band: m.band, auto: m.auto, rim: m.rim, light: m.lightCanvas, cv})}`);
        assert.ok(k.y1 <= m.kbTop + .5 && k.y1 <= m.bandBottom + .5, `${tag} ${what}: ${k.what} above the keyboard, in the band ${J({k, kbTop: m.kbTop, bandBottom: m.bandBottom, band: m.band})}`);
        assert.ok(!meets(m.canvas, k), `${tag} ${what}: the timeline under ${k.what} ${J({canvas: m.canvas, k})}`);
        assert.ok(!meets(m.end, k, GRIP), `${tag} ${what}: the cycle's end grip meets ${k.what} ${J({end: m.end, k})}`);
        for (const o of m.keys.slice(i + 1)) assert.ok(!meets(k, o), `${tag} ${what}: ${k.what} overlaps ${o.what}`);
      }
      four.push({at: tag, what, band: m.band, body: m.body, short: m.short, layout: m.layout, scene: m.rim[2], keys: m.keys.length, listScrolls: m.listScrolls});
      return m;
    };
    const drag = async dy => {
      const h = await page.box('#tracks-resize'); assert.ok(h, tag + ': the band\'s handle');
      const px = h.x + 120; await page.mouse('mouseMoved', px, h.y); await page.mouse('mousePressed', px, h.y);
      const steps = Math.max(1, Math.ceil(Math.abs(dy) / 24));
      for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', px, h.y + dy * i / steps, {held: true}); await sleep(20); }
      await sleep(120); await page.mouse('mouseReleased', px, h.y + dy); await sleep(150); await page.mouse('mouseMoved', 4, 4); await sleep(700); await rest();
    };
    await look('automatic band');
    if (SHOTS) await shot(page, `four-docked-${pg.width}x${pg.height}-auto-band`);
    await drag(-900); const tall = await look('band dragged tall');
    await drag(1200); const low = await look('band dragged short');
    assert.ok(tall.band > low.band, `${tag}: the drags moved the band ${J({tall: tall.band, low: low.band})}`);
    { const least = await read(`parseFloat(getComputedStyle(document.body).getPropertyValue('--tracks-least'))`);
      assert.ok(Math.abs(low.band - least) <= 1, `${tag}: dragged short, the band at its least (${least}): ${low.band}`); }
    if (SHOTS) await shot(page, `four-docked-${pg.width}x${pg.height}-short-band`);
    // Back to the automatic height (a double-click on the handle) for the next checks.
    { const hb = await page.box('#tracks-resize');
      for (const clickCount of [1, 2]) {
        await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: hb.x + 120, y: hb.y, button: 'left', buttons: 1, clickCount});
        await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: hb.x + 120, y: hb.y, button: 'left', buttons: 0, clickCount});
      }
      await sleep(900); await rest(); }
    ok(`${tag}: (a) docked, band automatic, tall (${tall.band}) and short (${low.band}): body ${tall.body}/${low.body}, short form ${tall.short}/${low.short}, list first, the scene's canvas whole, the keys whole and clear of the cycle's end, no fatal overlay`);

    // (b) Swap by the doors: Visual → Mixer → Sound → Visual; then pop out and put back.
    await page.clickOn('#mixer-toggle'); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: tag + ': Mixer swapped in'}); await sleep(900);
    assert.equal(await docked(), null, tag + ': Visual swapped out by the Mixer');
    assert.equal(await read(`document.querySelectorAll('.mx-page .mx-strip').length >= 4`), true, tag + ': the Mixer\'s strips');
    await page.clickOn('#audio-toggle'); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: tag + ': Sound swapped in'}); await sleep(900);
    assert.equal(await read(`__vizi.sidePanel.shows('mixer')`), null, tag + ': the Mixer swapped out by Sound');
    await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: tag + ': Visual swapped back'}); await sleep(900); await rest();
    assert.equal(await read(`__vizi.sidePanel.shows('sound')`), null, tag + ': Sound swapped out by Visual');
    assert.deepEqual(await lit(), [await read(`__vizi.sceneWorld`)], tag + ': the lit row after the swaps');
    assert.equal(await read(`__vizi.looper.tracksInUse`), 4, tag + ': still four tracks');
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'floating'`, {what: tag + ': Visual floating'}); await rest();
    { const c = await canvases(); for (const k of c.out) assert.deepEqual(k.box, c.rim, tag + ': popped out, the scene the whole opening ' + J(c)); }
    const w = await openPanelWindow(launched, 'visual', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .vis-row')`);
    await sleep(700);
    assert.deepEqual(await lit(w), [await read(`__vizi.sceneWorld`)], tag + ': the window lights the main window\'s scene');
    await w.clickOn('#side-panel-put-back'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: tag + ': put back'});
    w.close(); await rest(); await sleep(400);
    assert.equal(await fatal(), null, tag + ': no fatal overlay after the swaps');
    ok(`${tag}: (b) Visual → Mixer → Sound → Visual by their doors; popped out and put back`);

    // (c) No trace of the old tray. (d) View → Visual toggles it.
    assert.deepEqual(await read(`['scene-strip', 'scene-options', 'scene-strip-close'].filter(id => document.getElementById(id))`), [], tag + ': no tray');
    assert.equal(await read(`document.querySelectorAll('.scene-card, .scene-choice, .scene-options-set, [class*=scene-strip]').length`), 0, tag + ': no scene cards, options bar or strip');
    await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`!__vizi.sidePanel.shows('visual')`, {what: tag + ': View → Visual closes it'}); await rest();
    await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: tag + ': View → Visual opens it'}); await rest();
    ok(`${tag}: (c) no tray in the DOM; (d) View → Visual closes and opens it`);
  }
  console.table(four);

  assert.deepEqual(errors, [], 'no page errors');
}, {width: 1440, height: 900, scene: 'constellation'});
console.log('PASS Visual panel: the Display\'s visual word docks it; every scene in order; a choice switches the scene at once beside it; Look and subject; swap and close; pop out with the main scene following; the six pages');
