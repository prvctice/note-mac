// The Visual panel (src/ui/panels/visual-panel.ts), on the real desktop page and the fake
// desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound.
//   - The Display's visual word (#scene-browse) docks it beside the scene and closes it again; its door says so
//     (aria-controls, aria-expanded); View → Visual in the menu bar toggles it too. The old scene tray is gone (no
//     #scene-strip, no scene cards, no options bar, no 'tray' layer).
//   - The list: every scene of the catalogue, the newest first, as kit rows; the scene on screen is the one lit row.
//   - Favorites: with none, one plain list; a star (or the row's Menu) moves a visual to the end of Favorites without
//     switching to it, and off puts it back in its place in System; next and previous follow the list; kept over a
//     reload, as are the closed folders; the popped-out window and the main window agree; the keyboard's focus stays on
//     the star; storage that is not a list reads as none, and an unknown id in it is not shown and stays.
//   - Its motion (list-glide.ts), read on its own clock, never the wall's: the rows start from where they stood, move by
//     transform and opacity alone to where they now stand, and leave nothing behind; a press while they move picks up
//     from where they are, and counts at once; the star, the Menu, the keyboard and the other window all play it; the
//     list never scrolls for a press; until the pointer moves the row now under it neither lights nor takes a press (a
//     double click favorites one). The first draw, another scene, a folder and reduced motion play none.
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
import {existsSync, mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
const args = process.argv.slice(2), at = args.indexOf('--shots'), SHOTS = at >= 0 ? resolve(args[at + 1]) : null;
if (SHOTS) mkdirSync(SHOTS, {recursive: true});
/** The catalogue's order: the first visit's scene and the welcome tour (scene-catalog.ts ORDER). */
const ORDER = ['murmuration', 'constellation', 'shimmer', 'static', 'halation', 'blue-hour', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow', 'phosphor-cat'];
/** The panel's order, the newest first (scene-catalog.ts PANEL). */
// Blue Hour is its clips, which a source copy may lack (npm run fetch:media): listed always, opened when they are there.
const BLUE_HOUR = existsSync(new URL('../../scenes/blue-hour/assets/01.mp4', import.meta.url)) ? ['blue-hour'] : [];
const PANEL = ['phosphor-cat', 'halation', 'static', 'blue-hour', 'murmuration', 'constellation', 'shimmer', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow'];
/** Every visual's Look and subject keys as the panel shows them (Signal and Living Garden have none). */
const CHOICES = {
  constellation: [['1972', 'Aurora', 'Blacklight', 'Glacier'], ['NOTE logo', 'Tim', 'None']],
  aquarium: [['Day', 'Night'], []],
  garden: [[], []],
  pool: [['Original', 'Night swim', 'Drizzle'], ['None', 'Duck', 'Beach ball', 'Beams', 'Duck + beams']],
  passage: [['Metro', 'Sodium', 'Nocturne', 'Rush hour'], []],
  signal: [[], []],
  shimmer: [[], []],
  static: [[], []],
  'phosphor-cat': [[], []],
  halation: [['Low', 'Medium', 'High'], ['Shuffle', 'All lights', 'Sunburst', 'Soft focus', 'Silver', 'Glitter']],
  'blue-hour': [[], []],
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
  /** Each shown group of the chosen visual: where its keys stand, their sizes and the least air beside their words. */
  const sizes = new Set(), layouts = () => read(`[...document.querySelectorAll('#side-panel .vis-choices .kit-sel')].filter(g => g.offsetWidth).map(g => {
    const keys = [...g.querySelectorAll('.kit-key')], xs = [...new Set(keys.map(k => k.offsetLeft))], ys = [...new Set(keys.map(k => k.offsetTop))];
    return {label: g.getAttribute('aria-label'), at: keys.map(k => [xs.indexOf(k.offsetLeft), ys.indexOf(k.offsetTop)]), sizes: [...new Set(keys.map(k => k.offsetWidth + 'x' + k.offsetHeight))],
      air: Math.min(...keys.map(k => (k.clientWidth - k.querySelector('.kit-label').offsetWidth) / 2))}; })`);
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
  assert.deepEqual(catalogue, ORDER, 'the catalogue in its own order');
  assert.deepEqual((await rows()).map(([id]) => id), PANEL, 'every scene, the newest first');
  assert.deepEqual(await lit(), [await read(`__vizi.sceneWorld`)], 'the scene on screen is the one lit row');
  ok('the list: all ' + ORDER.length + ' scenes, the newest first, the one on screen lit');

  // ---- Choosing switches the scene; the canvas is the opening beside the panel; no rebuild.
  await read(`document.querySelector('#side-panel .vis-list').__mark = 1, true`);
  for (const id of ['phosphor-cat', 'static', 'halation', ...BLUE_HOUR, 'aquarium', 'passage', 'pool']) {
    await page.clickOn(`#side-panel .vis-row[data-scene-id=${id}] > button.main`);
    await page.waitFor(`__vizi.sceneWorld === ${J(id)}`, {what: id + ' on screen'});
    await page.waitFor(`document.body.dataset.scene === ${J(id)}`, {what: id + ' the body\'s scene'});
    assert.deepEqual(await lit(), [id], id + ' lit');
    await untouched();
    const name = await read(`window.NoteScenes.byId(${J(id)}).name`);
    assert.match(await display(), new RegExp('^visual ' + name), 'the display reads it: ' + await display());
    assert.equal(await read(`document.querySelector('#side-panel .vis-list').__mark`), 1, 'the same list (no rebuild, no flash)');
    // Blue Hour waits for three moving layers, including two opening seeks.
    // The scene id lights immediately, while Galaxy still covers the loading canvas.
    if (id === 'blue-hour') {
      await page.waitFor(`document.getElementById('blue-hour-canvas')?.checkVisibility({checkOpacity: true, checkVisibilityCSS: true})`,
        {what: 'Blue Hour visible after its initial video frames decode'});
    } else {
      await sleep(900);
      if (id === 'phosphor-cat') await page.waitFor(`document.getElementById('phosphor-cat-canvas')?.checkVisibility()`, {what: 'Whiskers on screen'});
    }
    const c = await canvases(), panel = await box('#side-panel');
    assert.ok(c.out.length >= 1, id + ': a scene canvas shows');
    if (['phosphor-cat', 'static', 'halation', 'blue-hour'].includes(id)) assert.ok(c.out.some(k => k.id === id + '-canvas'), name + ' renders on its own canvas');
    for (const k of c.out) assert.deepEqual(k.box, c.rim, id + ': ' + k.id + ' is the opening, whole ' + J(c));
    assert.ok(c.rim[0] >= panel[0] + panel[2] + 7, id + ': the opening beside the panel, never under it ' + J({rim: c.rim, panel}));
    await shot(page, 'docked-' + id);
  }
  ok('a row chosen switches the scene at once (phosphor-cat, static, halation, blue-hour, aquarium, passage, pool): lit row, display, its canvas the opening beside the panel, no rebuild');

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
  // Every visual's choices: Signal and Living Garden none, the rest as listed.
  for (const id of ORDER) {
    await read(`__vizi.shell.visual.choose(${J(id)}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(id)}`, {what: id}); await sleep(300);
    const got = [(await keys('.vis-look')).map(k => k.replace('*', '')), (await keys('.vis-subject')).map(k => k.replace('*', ''))];
    assert.deepEqual(got, CHOICES[id], id + '\'s Look and subject');
    // Laid out the same way whatever their number and words: two a row, all of one size, no word cut.
    for (const g of await layouts()) {
      assert.deepEqual(g.at, g.at.map((_, i) => [i % 2, Math.floor(i / 2)]), `${id}: ${g.label} stands two a row`);
      assert.ok(g.air >= 8, `${id}: ${g.label}'s words fit their keys (${g.air})`); sizes.add(g.sizes.join());
    }
  }
  assert.equal(sizes.size, 1, 'every visual\'s keys are one size: ' + [...sizes].join(' / '));
  // Up and down stay in their column; where it holds one key only they go on to the next.
  await read(`__vizi.shell.visual.choose('murmuration'), true`); await page.waitFor(`__vizi.sceneWorld === 'murmuration'`); await sleep(300);
  await read(`document.querySelector('#side-panel .vis-subject [role=radio]').focus(), true`);
  const walked = [];
  for (const key of ['ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowRight', 'ArrowDown', 'ArrowUp', 'ArrowUp']) {
    await page.key(key); await sleep(60); walked.push(await read(`document.activeElement.textContent.trim()`));
  }
  assert.deepEqual(walked, ['Paper Moon', 'Flow', 'One Wind', 'Brass', 'After Hours', 'Brass', 'After Hours']);
  await read(`__vizi.shell.applySubject('one-wind'), true`);
  // A Shimmer source is a live choice, separate from the song's look and subject.
  await read(`__vizi.shell.visual.choose('shimmer'), true`);
  await page.waitFor(`__vizi.sceneWorld === 'shimmer' && document.querySelector('.vis-source [role=radio]') != null`);
  assert.deepEqual(await keys('.vis-source'), ['Clips*', 'Camera', 'Folder', 'Live'], 'Shimmer opens with its original footage');
  assert.equal(await read(`__vizi.shell.visual.state().camera.phase`), 'off');
  assert.equal(await read(`!!document.querySelector('.vis-vintage, .vis-vintage-picker')`), false);
  assert.equal(await read("document.querySelector('.vis-road-credit').hidden"), true);
  await shot(page, 'docked-shimmer');
  await read(`__vizi.shell.visual.choose('signal'), true`);
  await page.waitFor(`__vizi.sceneWorld === 'signal' && __vizi.shell.visual.state().camera?.available`);
  assert.deepEqual(await keys('.vis-source'), ['Clips*', 'Camera', 'Folder', 'Live']);
  assert.equal(await read('__vizi.shell.visual.state().camera.phase'), 'off');
  // Cross the boundary slowly. At a 489px divider, the layout would switch
  // inside its own observer callback and bring up recovery while narrowing.
  await read(`window.visualResizeErrors = [];
    window.addEventListener('error', e => { if (e.message?.startsWith('ResizeObserver')) visualResizeErrors.push(e.message); }); true`);
  const divider = await page.box('#side-panel-divider');
  const initialWidth = await read("Number(document.getElementById('side-panel-divider').getAttribute('aria-valuenow'))");
  await page.mouse('mouseMoved', divider.x, divider.y);
  await page.mouse('mousePressed', divider.x, divider.y);
  for (const target of [590, 530, 494, 492, 491, 490, 489, 488, 480, 490, 515, initialWidth]) {
    await page.mouse('mouseMoved', divider.x + target - initialWidth, divider.y, {held: true});
    await sleep(70);
    if (target === 480) await page.waitFor("document.querySelector('.vis-view')?.dataset.layout === 'stack'");
  }
  await page.mouse('mouseReleased', divider.x, divider.y);
  await page.waitFor("document.querySelector('.vis-view')?.dataset.layout === 'two'");
  assert.deepEqual(await read('window.visualResizeErrors'), []);
  assert.equal(await read('!!window.NoteRecovery?.active'), false);
  // Dragging stores a share even when we return to the initial pixel width.
  // Restore the default sizing policy before the six viewport checks below.
  await read('__vizi.sidePanel.resetWidth(), true');
  ok('Signal narrows through the single-column layout and expands without resize errors');
  // Without selectors the display reads the visual's name alone.
  for (const [id, name] of [['garden', 'Living Garden'], ['cumulus', 'Cumulus'], ['static', 'Static'], ...BLUE_HOUR.map(id => [id, 'Blue Hour'])]) {
    await read(`__vizi.shell.visual.choose(${J(id)}), true`); await page.waitFor(`__vizi.sceneWorld === ${J(id)}`); await sleep(400);
    assert.equal(await read(`document.querySelectorAll('#side-panel .vis-choices .kit-sel').length`), 0, name + ' has no selectors');
    await untouched();
    assert.equal(await display(), 'visual ' + name, 'the display reads ' + name + ' alone: ' + await display());
  }
  await read(`__vizi.shell.visual.choose('halation'), true`);
  await page.waitFor(`__vizi.sceneWorld === 'halation' && __vizi.shell.visual.state().subjectValue === 'shuffle'`);
  assert.equal(await read(`document.querySelector('#side-panel .vis-look').getAttribute('aria-label')`), 'Intensity');
  assert.equal(await read(`document.querySelector('#side-panel .vis-look [aria-checked=true]').textContent.trim()`), 'Medium');
  await page.eval(`[...document.querySelectorAll('#side-panel .vis-subject [role=radio]')].find(b => b.textContent.trim() === 'Glitter').click(), true`);
  await page.waitFor(`__vizi.getSceneSettings('halation').halationLights === 'spray'`, {what: 'Glitter chosen'});
  for (const [label, heat] of [['Low', .45], ['High', 1.3], ['Medium', 1]]) {
    await page.eval(`[...document.querySelectorAll('#side-panel .vis-look [role=radio]')].find(b => b.textContent.trim() === ${J(label)}).click(), true`);
    await page.waitFor(`__vizi.getSceneSettings('halation').halationHeat === ${heat} && __vizi.shell.visual.state().subjectValue === 'spray'`, {what: label + ' keeps Glitter'});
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
  assert.deepEqual((await rows(w)).map(([id]) => id), PANEL, 'the window lists every scene in order');
  assert.deepEqual(await lit(w), ['constellation'], 'the window lights the main window\'s scene');
  // With sixteen rows the default 720 × 760 window uses the compact list.
  // All the rows still fit, and giving the window more height restores the heading.
  const compact = `document.querySelector('#side-panel .kit-shell').classList.contains('short')`;
  const wholeList = `(el => el.scrollHeight <= el.clientHeight + 1)(document.querySelector('.vis-list-col .kit-scroller > .scroll'))`;
  assert.equal(await w.eval(compact), true, 'compact at the native opening size');
  assert.ok(await w.eval(wholeList), 'every visual in view on opening');
  await shot(w, 'window-compact');
  await w.send('Emulation.setDeviceMetricsOverride', {width: 720, height: 894, deviceScaleFactor: 1, mobile: false});
  await w.waitFor(`!(${compact}) && ${wholeList}`, {what: 'tall layout with every visual in view'});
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

  // ---- Favorites.
  /** The list as it shows: the folders with their rows ('favorites 2' then its ids), or the plain rows. */
  const shown = (p = page) => p.eval(`[...document.querySelector('#side-panel .vis-list').children].map(e => e.matches('.vis-row') ? e.dataset.sceneId
    : [e.querySelector('.sound-folder .name').textContent + ' ' + e.querySelector('.sound-folder .count').textContent, ...[...e.querySelectorAll('.vis-row')].map(r => r.dataset.sceneId)])`);
  const folders = (...ids) => [['Favorites ' + ids.length, ...ids], ['System ' + (PANEL.length - ids.length), ...PANEL.filter(id => !ids.includes(id))]];
  const starSel = id => `#side-panel .vis-row[data-scene-id=${id}] .vis-star`, headSel = id => `#side-panel .sound-folder[data-folder=${id}]`;
  /** A press on a row's star as a hand makes it: the pointer comes to it, then presses. */
  const pick = async (id, p = page) => { const b = await p.box(starSel(id)); await p.mouse('mouseMoved', b.x, b.y); await p.eval(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(1))))`); await p.clickOn(starSel(id)); };
  const star = async (id, p = page) => { await p.eval(`document.querySelector(${J(starSel(id))}).scrollIntoView({block: 'nearest'}), true`); await sleep(120); await pick(id, p); await sleep(250); };
  const stored = key => read(`localStorage.getItem(${J(key)})`);
  const seen = sel => read(`getComputedStyle(document.querySelector(${J(sel)})).visibility === 'visible'`);
  const press = async (key, text) => { for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key, code: key === ' ' ? 'Space' : key, windowsVirtualKeyCode: key === ' ' ? 32 : 13, ...(type === 'keyDown' ? {text, unmodifiedText: text} : {})}); await sleep(250); };
  const again = async () => { await page.reload(); await page.waitFor(`!!(window.__vizi?.sidePanel && window.NoteDesktop?.snapshot().audio?.initialized && window.__vizi.sceneWorld)`, {timeout: 30000, what: 'the page after a reload'}); await sleep(900);
    if (await docked() !== 'docked') { await page.clickOn('#scene-browse'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'Visual docked after the reload'}); } await rest(); await sleep(400); };
  assert.deepEqual(await shown(), PANEL, 'no favorites: one plain list');
  // The star: on the scene on screen's row, under the pointer and with focus in the row; the name never moves for it.
  await untouched();
  assert.equal(await seen(starSel('signal')), true, 'a star on the scene on screen');
  assert.equal(await seen(starSel('aquarium')), false, 'none on another row at rest');
  const nameAt = () => read(`(r => [r.left, r.width])(document.querySelector('#side-panel .vis-row[data-scene-id=aquarium] .name').getBoundingClientRect())`), nameWas = await nameAt();
  { const b = await page.box('#side-panel .vis-row[data-scene-id=aquarium]'); await page.mouse('mouseMoved', b.x, b.y); await sleep(200); }
  assert.equal(await seen(starSel('aquarium')), true, 'one under the pointer'); assert.deepEqual(await nameAt(), nameWas, 'the name stays where it was');
  await read(`document.querySelectorAll('#side-panel .vis-row').forEach(r => { r.__mark = r.dataset.sceneId; }), true`);
  for (const id of ['prism', 'aquarium', 'pool']) await star(id);
  assert.deepEqual(await shown(), folders('prism', 'aquarium', 'pool'), 'each goes to the end of Favorites and out of System');
  assert.equal(await read(`__vizi.sceneWorld`), 'signal', 'a star does not switch the visual'); assert.deepEqual(await lit(), ['signal']);
  assert.equal(await read(`[...document.querySelectorAll('#side-panel .vis-row')].every(r => r.__mark === r.dataset.sceneId)`), true, 'the same rows, moved');
  await untouched();
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .vis-star')].filter(b => b.getAttribute('aria-pressed') === 'true').map(b => b.getAttribute('aria-label'))`), ['Favorite Prism', 'Favorite Aquarium', 'Favorite Pool'], 'the favorites\' stars are on');
  assert.equal(await seen(starSel('prism')), true, 'a favorite\'s star is always there');
  assert.equal(await read(`document.activeElement === document.body`), true, 'a press leaves no focus behind: the computer keys play');
  await shot(page, 'favorites');
  // Next and previous go through the list as it shows, and wrap.
  const visit = async delta => { await read(`__vizi.shell.step(${delta})`); await sleep(150); return read(`__vizi.sceneWorld`); };
  await read(`__vizi.shell.visual.choose('pool'), true`); await page.waitFor(`__vizi.sceneWorld === 'pool'`);
  assert.deepEqual([await visit(1), await visit(-1), await visit(-1), await visit(-1), await visit(-1), await visit(1)], ['phosphor-cat', 'pool', 'aquarium', 'prism', 'overflow', 'prism'], 'next and previous');
  // Off, a visual goes back to its place; the others keep their order.
  await star('aquarium'); assert.deepEqual(await shown(), folders('prism', 'pool'), 'aquarium back in its place in System');
  // The row's Menu does the same, by right-click and by key.
  const item = `document.querySelector('.kit-pop [role=menuitem]')?.textContent.trim()`;
  { const b = await page.box('#side-panel .vis-row[data-scene-id=pool]'); for (const type of ['mousePressed', 'mouseReleased']) await page.mouse(type, b.x, b.y, {button: 'right', buttons: type === 'mousePressed' ? 2 : 0}); }
  await page.waitFor(item, {what: 'the row\'s Menu'}); assert.equal(await read(item), 'Remove from Favorites'); await page.clickOn('.kit-pop [role=menuitem]'); await sleep(300);
  assert.deepEqual(await shown(), folders('prism'), 'removed from the Menu');
  await read(`document.querySelector('#side-panel .vis-row[data-scene-id=halation] > button.main').focus(), true`);
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'F10', code: 'F10', windowsVirtualKeyCode: 121, modifiers: 8}); await page.waitFor(item, {what: 'the Menu by key'}); assert.equal(await read(item), 'Add to Favorites'); await press('Enter', '\r');
  assert.deepEqual(await shown(), folders('prism', 'halation'), 'added from the Menu by key');
  assert.equal(await read(`document.activeElement?.dataset?.sceneId`), 'halation', 'focus is still on its row');
  ok('favorites: a star or the row\'s Menu moves a visual to the end of Favorites and back to its place, without switching; the same rows; next and previous follow the list');

  // The keyboard: Tab to a row's star, Space or Return presses it and focus stays on it; arrows go through rows and headers.
  await read(`document.querySelector('#side-panel .vis-row[data-scene-id=garden] > button.main').focus(), true`);
  await page.key('Tab'); assert.equal(await read(`document.activeElement === document.querySelector(${J(starSel('garden'))})`), true, 'Tab reaches the row\'s star');
  assert.equal(await seen(starSel('garden')), true, 'and it shows');
  for (const [key, text, ids] of [[' ', ' ', ['prism', 'halation', 'garden']], ['Enter', '\r', ['prism', 'halation']]]) {
    await press(key, text); assert.deepEqual(await shown(), folders(...ids), 'pressed by key: ' + ids);
    assert.equal(await read(`document.activeElement === document.querySelector(${J(starSel('garden'))})`), true, 'focus stays on the star');
    assert.equal(await read(`(l => { const r = document.activeElement.getBoundingClientRect(), v = l.getBoundingClientRect(); return r.top >= v.top - 1 && r.bottom <= v.bottom + 1; })(document.querySelector('.vis-list-col .kit-scroller > .scroll'))`), true, 'and in view');
  }
  await read(`document.querySelector('#side-panel .vis-row[data-scene-id=prism] > button.main').focus(), true`);
  const at = () => read(`document.activeElement.dataset.sceneId || document.activeElement.dataset.folder`), walk = [];
  for (const key of ['ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'End', 'Home']) { await page.key(key); walk.push(await at()); }
  assert.deepEqual(walk, ['favorites', 'prism', 'halation', 'system', 'phosphor-cat', 'overflow', 'favorites'], 'the arrows, Home and End');

  // The folders: Left closes, Right opens; closed over the scene on screen, a folder's lamp is lit; kept over a reload.
  await read(`__vizi.shell.visual.choose('prism'), true`); await page.waitFor(`__vizi.sceneWorld === 'prism'`);
  const folder = id => read(`(h => [h.getAttribute('aria-expanded'), h.classList.contains('holds'), getComputedStyle(h.querySelector('.lamp')).display !== 'none'])(document.querySelector(${J(headSel(id))}))`);
  await page.key('ArrowLeft'); assert.deepEqual(await folder('favorites'), ['false', true, true], 'Left closes Favorites; it holds the scene on screen: its lamp');
  await page.key('ArrowDown'); assert.equal(await at(), 'system', 'its rows are out of the arrows\' way');
  await page.key('ArrowUp'); await page.key('ArrowRight'); assert.deepEqual(await folder('favorites'), ['true', false, false], 'Right opens it');
  await page.clickOn(headSel('favorites')); await page.clickOn(headSel('system')); assert.deepEqual([await folder('favorites'), await folder('system')], [['false', true, true], ['false', false, false]]);
  await page.clickOn(headSel('system'));
  await again();
  assert.deepEqual(await shown(), folders('prism', 'halation'), 'the favorites after a reload');
  assert.deepEqual([(await folder('favorites'))[0], (await folder('system'))[0]], ['false', 'true'], 'the closed folder after a reload');
  await page.clickOn(headSel('favorites'));
  ok('favorites by the keyboard: Tab, Space and Return on a star keep its focus; arrows, Home and End through rows and headers; folders close and open, light their lamp and are kept, with the favorites, over a reload');

  // The popped-out window and the main window agree.
  await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'floating'`, {what: 'Visual floating'});
  const f = await openPanelWindow(launched, 'visual', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .vis-row')`); await sleep(700);
  assert.deepEqual(await shown(f), folders('prism', 'halation'), 'the window shows the favorites');
  await star('pool', f); await page.waitFor(`__vizi.shell.visual.state().favorites.join() === 'prism,halation,pool'`, {what: 'a star in the window reaches the main window'});
  await f.waitFor(`document.querySelector(${J(starSel('pool'))}).getAttribute('aria-pressed') === 'true'`, {what: 'and lights there'}); assert.deepEqual(await shown(f), folders('prism', 'halation', 'pool'));
  await read(`__vizi.shell.visual.favorite('prism', false), true`); await f.waitFor(`document.querySelector(${J(starSel('prism'))}).getAttribute('aria-pressed') === 'false'`, {what: 'a change in the main window shows in the window'});
  assert.deepEqual(await shown(f), folders('halation', 'pool'));
  await shot(f, 'favorites-window');
  await f.clickOn('#side-panel-put-back'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'Put back'}); f.close(); await rest(); await sleep(400);
  assert.deepEqual(await shown(), folders('halation', 'pool'), 'docked again, the same');
  ok('favorites: the popped-out window and the main window agree both ways');

  // Storage: an unknown id is not shown and stays; what is not a list is none. All favorites, or none: no empty folder.
  await read(`localStorage.setItem('note.visual-favorites.v1', '["gone", "pool", 7, "pool"]'), true`); await again();
  assert.deepEqual(await shown(), folders('pool'), 'only the known one'); await star('prism');
  assert.deepEqual([await shown(), await stored('note.visual-favorites.v1')], [folders('pool', 'prism'), '["gone","pool","prism"]'], 'the unknown id stays');
  await read(`${J(PANEL)}.forEach(id => __vizi.shell.visual.favorite(id, true)), true`); await sleep(300);
  assert.deepEqual((await shown()).map(g => g[0]), ['Favorites ' + PANEL.length], 'every visual a favorite: no System folder');
  await read(`${J(PANEL)}.forEach(id => __vizi.shell.visual.favorite(id, false)), true`); await sleep(300);
  assert.deepEqual(await shown(), PANEL, 'none again: the plain list, in its order');
  for (const bad of ['{oops', '{"prism": true}', '"prism"']) { await read(`localStorage.setItem('note.visual-favorites.v1', ${J(bad)}), true`); await again(); assert.deepEqual(await shown(), PANEL, 'malformed storage is none: ' + bad); }
  await read(`localStorage.removeItem('note.visual-favorites.v1'), localStorage.removeItem('note.visual-folders.v1'), true`);
  ok('favorites: an unknown id stays in storage unseen, malformed storage is none, and no empty folder shows');

  // ---- The favorites' motion.
  /** What a movement leaves until it is over: its marks and its running animations. */
  const LEFT = `[...document.querySelectorAll('#side-panel :is(.glide, .travels, .held, .lands, .takes, .glide-ghost, .glide-cover, .glide-view)')].map(e => e.className).concat(document.querySelector('.vis-list-col').getAnimations({subtree: true}).map(a => a.playState + ' ' + (a.transitionProperty || 'glide')))`;
  const still = async (p = page) => { try { await p.waitFor(`!${LEFT}.length`, {what: 'nothing left of the movement', timeout: 5000}); } catch (e) { e.message += ' ' + J(await p.eval(LEFT)); throw e; } };
  // __moved(): whether any line glided since the last look (noted as it begins, so nothing is missed between two looks).
  const WATCH = `(() => { if (window.__moved) return; let moved = false; const look = list => { for (const r of list) for (const e of [r.target, ...r.addedNodes]) if (e.matches?.('.glide, .glide-ghost')) moved = true; };
    const o = new MutationObserver(look); o.observe(document, {subtree: true, childList: true, attributes: true, attributeFilter: ['class']});
    window.__moved = () => { look(o.takeRecords()); const was = moved; moved = false; return was; }; })()`;
  const did = (p = page) => p.eval(`__moved()`);
  // In the page: the lines' middles as drawn; the movement held at a time of its own clock (0: the change).
  const HELP = `(() => { const list = () => document.querySelector('.vis-list');
    const mid = () => Object.fromEntries([...list().querySelectorAll('.vis-row')].filter(r => r.getClientRects().length).map(r => { const b = r.querySelector('.name').getBoundingClientRect(); return [r.dataset.sceneId, b.top + b.height / 2]; }));
    const held = new Set(), all = () => document.querySelector('.vis-list-col').getAnimations({subtree: true}), each = f => { for (const a of all()) held.add(a); held.forEach(f); };
    const stop = () => each(a => a.pause()), hold = t => each(a => { a.pause(); a.currentTime = t; }), on = dt => each(a => { a.currentTime += dt; }), play = () => { each(a => a.play()); held.clear(); };
    window.__fav = {mid, all, stop, hold, on, play, off: (a, b) => Math.max(...Object.keys(a).map(k => Math.abs(a[k] - b[k])))}; })()`;
  await read(WATCH); await read(HELP); await untouched(); await still(); await did();
  const fav = (id, on = true) => `__vizi.shell.visual.favorite(${J(id)}, ${on})`;
  { const m = await read(`(() => { const was = __fav.mid(); ${fav('pool')}; __fav.hold(0);
      const start = __fav.off(was, __fav.mid()), kept = localStorage.getItem('note.visual-favorites.v1'), props = [...new Set(__fav.all().filter(a => !a.effect.target.closest('.kit-key')).flatMap(a => a.effect.getKeyframes().flatMap(Object.keys)))].filter(k => !['offset', 'computedOffset', 'easing', 'composite'].includes(k)).sort();
      __fav.hold(90); const beat = __fav.off(was, __fav.mid()); __fav.hold(200); const half = __fav.mid();
      const row = document.querySelector('.vis-row[data-scene-id=pool]'), z = getComputedStyle(row).zIndex, plate = getComputedStyle(row).backgroundColor;
      __fav.hold(379.9); const end = __fav.mid(); return {start, kept, props, beat, was, half, end, z, plate}; })()`);
    assert.ok(m.start < 1.01 && m.beat < 1.01, 'every row starts from where it stood, and waits for the star: ' + J([m.start, m.beat]));
    assert.equal(m.kept, '["pool"]', 'the press counts at once'); assert.deepEqual(m.props, ['opacity', 'transform'], 'transform and opacity alone (but for the key\'s own plate)');
    assert.ok(m.half.pool < m.was.pool - 40 && m.half.pool > m.end.pool, 'the row is on its way up: ' + J([m.was.pool, m.half.pool, m.end.pool]));
    assert.ok(m.half.halation > m.was.halation && m.half.halation < m.end.halation, 'while the others make room');
    assert.ok(+m.z > 1 && !/, 0\)|transparent/.test(m.plate), 'it passes over them, opaque: ' + J([m.z, m.plate]));
    await read(`__fav.play()`); await still();
    assert.ok(await read(`__fav.off(${J(m.end)}, __fav.mid())`) < 1.01, 'and it ends where the list now stands'); assert.deepEqual(await shown(), folders('pool')); }
  // Pressed while it moves: from where things are on screen, whatever the press.
  { const m = await read(`(() => { const jumps = [], step = f => { const was = __fav.mid(); f(); __fav.stop(); jumps.push(__fav.off(was, __fav.mid())); };
      step(() => ${fav('aquarium')}); __fav.on(180); step(() => ${fav('cloud')}); __fav.on(180); step(() => ${fav('aquarium', false)}); __fav.on(60); step(() => ${fav('aquarium')}); __fav.on(200); step(() => ${fav('pool', false)});
      const kept = localStorage.getItem('note.visual-favorites.v1'); __fav.play(); return {jumps, kept}; })()`);
    assert.ok(m.jumps.every(j => j < 1.6), 'no row jumps at a press: ' + J(m.jumps)); assert.equal(m.kept, '["cloud","aquarium"]', 'every press counts');
    await still(); assert.deepEqual(await shown(), folders('cloud', 'aquarium'), 'and the list ends as the last press left it');
    await read(`${fav('cloud', false)}, ${fav('aquarium', false)}`); await still(); assert.deepEqual(await shown(), PANEL); }
  ok('favorites move as one: from where the rows stand, after the star, over the others, to where the list now is; quick presses pick up from there and all count; nothing is left');

  // Three quick stars by the pointer, and a double click: one visual each.
  const spot = id => page.box(starSel(id)), under = (x, y) => read(`(e => e?.closest('.vis-row')?.dataset.sceneId ?? null)(document.elementFromPoint(${x}, ${y}))`);
  const alight = () => read(`[...document.querySelectorAll('.vis-list .vis-row')].filter(r => r.matches(':hover') || (!r.matches('.lit') && r.querySelector('.vis-star:not(.lit)') && getComputedStyle(r.querySelector('.vis-star')).visibility === 'visible')).map(r => r.dataset.sceneId)`);
  await did();
  for (const id of ['garden', 'static', 'halation']) { await pick(id); await read(`__fav.stop(), __fav.on(150)`); }   // each pressed where the last one's movement has it
  await read(`__fav.play()`);
  assert.deepEqual(await read(`__vizi.shell.visual.state().favorites`), ['garden', 'static', 'halation'], 'three quick stars'); assert.equal(await stored('note.visual-favorites.v1'), '["garden","static","halation"]'); assert.equal(await did(), true, 'the star plays it');
  await still(); assert.deepEqual(await shown(), folders('garden', 'static', 'halation'));
  await read(`(v => v.scrollTop = v.scrollHeight)(document.querySelector('.vis-list-col .scroll'))`); await sleep(200);   // (its foot settles)
  { const top = await read(`document.querySelector('.vis-list-col .scroll').scrollTop`), scene = await read(`__vizi.sceneWorld`), id = 'prism', b = await spot(id);
    await page.mouse('mouseMoved', b.x, b.y); await sleep(60);
    for (const clickCount of [1, 2]) for (const type of ['mousePressed', 'mouseReleased']) await page.mouse(type, b.x, b.y, {clickCount});
    const now = ['garden', 'static', 'halation', id];
    assert.deepEqual(await read(`__vizi.shell.visual.state().favorites`), now, 'a double click favorites one'); assert.equal(await read(`__vizi.sceneWorld`), scene, 'and chooses nothing');
    await still(); assert.deepEqual(await shown(), folders(...now)); assert.equal(await read(`document.querySelector('.vis-list-col .scroll').scrollTop`), top, 'the list does not scroll for a press');
    assert.deepEqual([await under(b.x, b.y), await alight()], [null, []], 'the row now under the pointer stays quiet');
    await page.click(b.x + 1, b.y); assert.deepEqual(await read(`__vizi.shell.visual.state().favorites`), now, 'and takes no press');
    await page.mouse('mouseMoved', b.x - 9, b.y); await sleep(150);
    const next = await under(b.x - 9, b.y); assert.ok(next, 'a row is under the pointer once it moves'); assert.deepEqual(await alight(), [next], 'and lights'); }
  ok('favorites by the pointer: three quick stars all count, a double click favorites one, the list does not scroll, and the row left under a still pointer waits for it to move');

  // The Menu, the keyboard and the other window play the same; focus stays with its row while it moves.
  await untouched(); await still(); await did();
  await read(`document.querySelector('#side-panel .vis-row[data-scene-id=pool] > button.main').focus(), true`); await page.key('Tab');
  await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', unmodifiedText: '\r'});
  assert.equal(await read(`document.activeElement === document.querySelector(${J(starSel('pool'))})`), true, 'focus on the star as its row moves'); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13});
  await still(); assert.equal(await did(), true, 'the keyboard plays it'); assert.equal(await read(`document.activeElement === document.querySelector(${J(starSel('pool'))})`), true, 'and still on it');
  await untouched(); { const b = await page.box('#side-panel .vis-row[data-scene-id=pool]'); await page.mouse('mouseMoved', b.x, b.y); await sleep(60); for (const type of ['mousePressed', 'mouseReleased']) await page.mouse(type, b.x, b.y, {button: 'right', buttons: type === 'mousePressed' ? 2 : 0}); }
  await page.waitFor(item, {what: 'the row\'s Menu'}); await page.clickOn('.kit-pop [role=menuitem]'); await still(); assert.equal(await did(), true, 'the Menu plays it'); assert.ok(!(await read(`__vizi.shell.visual.state().favorites`)).includes('pool'));
  await untouched(); await page.clickOn(headSel('favorites')); await page.clickOn(headSel('favorites')); await sleep(100); assert.equal(await did(), false, 'a folder closes and opens as Sound\'s does');
  await read(`__vizi.shell.visual.choose('aquarium'), true`); await page.waitFor(`__vizi.sceneWorld === 'aquarium'`); await sleep(300); assert.equal(await did(), false, 'another scene plays none');
  await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'floating'`, {what: 'Visual floating'});
  { const f = await openPanelWindow(launched, 'visual', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .vis-row')`); await sleep(500);
    assert.deepEqual(await f.eval(LEFT), [], 'its window opens still'); await f.eval(WATCH); await read(fav('garden', false));
    await f.waitFor(`document.querySelector(${J(starSel('garden'))}).getAttribute('aria-pressed') === 'false'`, {what: 'the change in the window'}); await still(f); assert.equal(await did(f), true, 'the other window\'s change plays it');
    assert.deepEqual(await shown(f), folders('static', 'halation', 'prism'));
    await f.clickOn('#side-panel-put-back'); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: 'Put back'}); f.close(); await rest(); await sleep(400); }
  assert.equal(await did(), false, 'opening the panel plays none');
  // Reduced motion: the change alone.
  await page.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]}); await sleep(150);
  assert.deepEqual(await read(`(${fav('garden')}, ${LEFT})`), [], 'reduced motion: nothing moves'); assert.equal(await did(), false); assert.deepEqual(await shown(), folders('static', 'halation', 'prism', 'garden'));
  await page.send('Emulation.setEmulatedMedia', {features: []});
  const {identifier} = await page.send('Page.addScriptToEvaluateOnNewDocument', {source: WATCH}); await again();
  assert.deepEqual([await did(), await shown()], [false, folders('static', 'halation', 'prism', 'garden')], 'the first draw plays none');
  await page.send('Page.removeScriptToEvaluateOnNewDocument', {identifier});
  await read(`localStorage.removeItem('note.visual-favorites.v1'), true`); await again(); assert.deepEqual(await shown(), PANEL);
  ok('favorites: the Menu, the keyboard and the other window play the same movement, focus stays on its star; opening, another scene, a folder, the first draw and reduced motion play none');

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
      assert.ok(m.rimLeft >= m.panelRight + 7, tag + ': the panel never covers the scene ' + J(m));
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
  //   (c) no trace of a scene tray; (d) View → Visual toggles it.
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
      assert.ok(m.rim[0] >= m.panel[0] + m.panel[2] + 7, `${tag} ${what}: the panel never covers the scene ${J(m)}`);
      assert.ok(m.body >= 150 - 1, `${tag} ${what}: the panel keeps its body of 150 ${J(m)}`);
      if (m.band > m.auto + 1) assert.ok(m.short, `${tag} ${what}: a tall band: the panel takes its short form ${J(m)}`);
      assert.ok(m.listFirst, `${tag} ${what}: the list first ${J(m)}`);
      assert.ok(m.listSays, `${tag} ${what}: a list not shown whole says so (More) ${J(m)}`);
      const meets = (a, b, air = 0) => a.x0 < b.x1 + air && b.x0 < a.x1 + air && a.y0 < b.y1 && b.y0 < a.y1;
      assert.ok(m.keys.length >= 4, `${tag} ${what}: the right-hand keys (count-in, snap, follow, ⋯) ${J(m.keys)}`);
      for (const [i, k] of m.keys.entries()) {
        // Whole and on top at every height, the band's least too (its least is never under the column's height),
        // and never under the keyboard.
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

    // (c) No trace of a scene tray. (d) View → Visual toggles it.
    assert.deepEqual(await read(`['scene-strip', 'scene-options', 'scene-strip-close'].filter(id => document.getElementById(id))`), [], tag + ': no tray');
    assert.equal(await read(`document.querySelectorAll('.scene-card, .scene-choice, .scene-options-set, [class*=scene-strip]').length`), 0, tag + ': no scene cards, options bar or strip');
    await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`!__vizi.sidePanel.shows('visual')`, {what: tag + ': View → Visual closes it'}); await rest();
    await read(`window.NoteDesktop.menu('view-visual'), true`); await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`, {what: tag + ': View → Visual opens it'}); await rest();
    ok(`${tag}: (c) no tray in the DOM; (d) View → Visual closes and opens it`);
  }
  console.table(four);

  assert.deepEqual(errors.filter(e => BLUE_HOUR.length || !e.includes('Could not load Blue Hour clip')), [], 'no page errors');
}, {width: 1440, height: 900, scene: 'constellation'});
console.log('PASS Visual panel: the Display\'s visual word docks it; every scene, the newest first; favorites; a choice switches the scene at once beside it; Look and subject; swap and close; pop out with the main scene following; the six pages');
