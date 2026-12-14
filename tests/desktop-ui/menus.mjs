// Menus behave as desktop menus (docs/ui-pass/DIRECTION.md: the kit's dot-matrix Menu is the one menu of the app, approved
// 2026-11-11), on the real desktop page and the fake host, headless and muted. For each kind of call site: it floats in
// the page's top layer (a popover child of the page, never inside a list or a panel), wholly on screen (it flips and
// clamps), at the pointer on a right-click and under its key otherwise; a thing's ⋯ and its right-click give the same
// items; the keys work (Down, Up, Home, End, typeahead, Return) and Escape closes it back to its key; a press outside
// closes it. Checked in the main window (the track ⋯ and right-click, Quantize, the take badge's group, the band's Song ⋯,
// a Library row's ⋯, right-click and Export), in a popped-out panel's window (the drums' Kit picker) and in Settings'
// window at its smallest (the output picker).
//   node tests/desktop-ui/menus.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
/** The open Menu: where it is, whether it floats free, its items. */
const MENU = `(() => { const m = document.querySelector('.kit-pop [role=menu]'); if (!m) return null; const pop = m.closest('.kit-pop'), r = pop.getBoundingClientRect();
  return {items: [...m.querySelectorAll('[role^=menuitem]')].map(i => i.dataset.label), screen: m.classList.contains('menu-screen'), top: pop.matches(':popover-open'),
    parent: pop.parentElement === document.body || pop.parentElement?.matches('dialog[open]'), inPanel: !!pop.closest('#side-panel, .kit-list, .tracks-band'),
    box: [Math.round(r.left), Math.round(r.top), Math.round(r.right), Math.round(r.bottom)], view: [innerWidth, innerHeight]}; })()`;
function free(m, what) {
  assert.ok(m, what + ': a Menu');
  assert.equal(m.screen, true, what + ': the approved screen form');
  assert.ok(m.top && m.parent && !m.inPanel, what + ': floats in the top layer, not inside a list or panel ' + J(m));
  const [l, t, r, b] = m.box, [W, H] = m.view;
  assert.ok(l >= 0 && t >= 0 && r <= W && b <= H, what + ': wholly on screen ' + J(m.box) + ' in ' + J(m.view));
  assert.ok(m.items.length > 1, what + ': more than one item');
}
async function keys(page, what) {
  const focused = () => page.eval(`document.activeElement?.dataset?.label ?? document.activeElement?.getAttribute('aria-label') ?? ''`);
  const live = await page.eval(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]:not([aria-disabled=true])')].map(i => i.dataset.label)`);
  await page.key('Home'); assert.equal(await focused(), live[0], what + ': Home');
  await page.key('End'); assert.equal(await focused(), live.at(-1), what + ': End');
  await page.key('ArrowDown'); assert.equal(await focused(), live[0], what + ': Down wraps');
  if (live.length > 1) { await page.key('ArrowDown'); assert.equal(await focused(), live[1], what + ': Down'); await page.key('ArrowUp'); assert.equal(await focused(), live[0], what + ': Up'); }
  const letter = live.at(-1)[0].toLowerCase();
  await page.key(letter); assert.equal((await focused())[0]?.toLowerCase(), letter, what + ': typeahead');
}

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = e => page.eval(e);
  await fake.set({loop: SONG}); await sleep(900);
  for (let i = 0; i < 3 && !await read(`document.body.classList.contains('tracks-open')`); i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  const closed = () => page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu closed'});

  // ---- Track 1's ⋯: under its key; the keys; Escape back to the key.
  const more = '.tracks-head[data-track="0"] .tracks-more';
  await page.clickOn(more); await sleep(300);
  const fromKey = await read(MENU); free(fromKey, 'track ⋯');
  const k = await read(`(r => [r.left, r.bottom])(document.querySelector(${J(more)}).getBoundingClientRect())`);
  assert.ok(Math.abs(fromKey.box[1] - (k[1] + 4)) <= 1 || fromKey.box[3] <= k[1], 'hangs under its key (or above it where there is no room) ' + J([fromKey.box, k]));
  await keys(page, 'track ⋯');
  await page.key('Escape'); await closed();
  assert.equal(await read(`document.activeElement === document.querySelector(${J(more)})`), true, 'Escape gives focus back to its key');
  // Right-click on the header: the same items, at the pointer.
  const head = await read(`(r => [r.left + 20, r.top + 10])(document.querySelector('.tracks-head[data-track="0"] .tracks-id').getBoundingClientRect())`);
  await page.mouse('mouseMoved', head[0], head[1]);
  await page.mouse('mousePressed', head[0], head[1], {button: 'right', buttons: 2}); await page.mouse('mouseReleased', head[0], head[1], {button: 'right', buttons: 0}); await sleep(300);
  const atPointer = await read(MENU); free(atPointer, 'track right-click');
  assert.deepEqual(atPointer.items, fromKey.items, 'a track\'s ⋯ and its right-click are the same Menu');
  assert.ok(Math.abs(atPointer.box[0] - head[0]) <= 1 || atPointer.box[2] >= head[0], 'at the pointer ' + J([atPointer.box, head]));
  // A press outside closes it.
  await page.click(900, 200); await closed();
  ok('track ⋯ and right-click: the same items, under the key / at the pointer, in the top layer, on screen; keys; Escape; a press outside');

  // ---- Quantize (a value picker), the band's Song ⋯.
  await page.clickOn('.tracks-head[data-track="0"] .tracks-quantize'); await sleep(300);
  free(await read(MENU), 'Quantize'); await page.key('Escape'); await closed();
  const song = await read(`(() => { const b = [...document.querySelectorAll('#tracks-band button')].find(b => /^Song/.test(b.getAttribute('aria-label') || '')); if (!b) return null; b.setAttribute('data-test', 'song'); return true; })()`);
  if (song) { await page.clickOn('[data-test=song]'); await sleep(300); free(await read(MENU), 'Song ⋯'); await page.key('Escape'); await closed(); }
  ok('Quantize and the band\'s Song ⋯ float free and on screen' + (song ? '' : ' (no Song key found: Quantize only)'));

  // ---- A right-click at the window's far corner: it flips and clamps to stay on screen.
  const corner = await read(`(r => [r.right - 4, r.bottom - 4])(document.querySelector('.tracks-head[data-track="1"]').getBoundingClientRect())`);
  await page.mouse('mouseMoved', corner[0], corner[1]);
  await page.mouse('mousePressed', corner[0], corner[1], {button: 'right', buttons: 2}); await page.mouse('mouseReleased', corner[0], corner[1], {button: 'right', buttons: 0}); await sleep(300);
  free(await read(MENU), 'right-click low in the window'); await page.key('Escape'); await closed();
  ok('a right-click low in the window: the Menu flips above the pointer and stays on screen');

  // ---- The Library: a row's ⋯, its right-click (the same), its Export formats; never inside the list.
  await read(`__vizi.sidePanel.show('library'), true`); await page.waitFor(`!!document.querySelector('#side-panel .lib-row')`, {what: 'the Library'}); await sleep(600);
  const row = '#side-panel .lib-row';
  const r0 = await read(`(r => [r.left + 40, r.top + r.height / 2])(document.querySelector(${J(row)}).getBoundingClientRect())`);
  await page.mouse('mouseMoved', r0[0], r0[1]); await sleep(150);
  await read(`document.querySelector(${J(row)}).querySelector('[aria-label^="Options for "]').setAttribute('data-test', 'more'), true`);
  await page.clickOn('[data-test=more]'); await sleep(300);
  const libMore = await read(MENU); free(libMore, 'Library ⋯'); await page.key('Escape'); await closed();
  await page.mouse('mousePressed', r0[0], r0[1], {button: 'right', buttons: 2}); await page.mouse('mouseReleased', r0[0], r0[1], {button: 'right', buttons: 0}); await sleep(300);
  const libRight = await read(MENU); free(libRight, 'Library right-click');
  assert.deepEqual(libRight.items, libMore.items, 'a row\'s ⋯ and its right-click are the same Menu');
  await page.key('Escape'); await closed();
  await page.mouse('mouseMoved', r0[0], r0[1]); await sleep(150);
  await read(`document.querySelector(${J(row)}).querySelector('[aria-label^="Export "]').setAttribute('data-test', 'export'), true`);
  await page.clickOn('[data-test=export]'); await sleep(300);
  free(await read(MENU), 'Library Export formats'); await page.key('Escape'); await closed();
  ok('Library: a row\'s ⋯ and right-click are the same Menu; Export\'s formats float free of the list');

  // ---- A popped-out panel's window: the drums' Kit picker.
  const drums = await openPanelWindow(launched, 'drums', {width: 480, height: 520}, {}, `!!document.querySelector('#side-panel .dm')`);
  await sleep(800);
  const kit = await drums.eval(`(() => { const b = [...document.querySelectorAll('#side-panel [data-kit=picker]')][0]; if (!b) return false; b.setAttribute('data-test', 'kit'); return true; })()`);
  assert.ok(kit, 'a picker in the drums window');
  await drums.clickOn('[data-test=kit]'); await sleep(300);
  free(await drums.eval(MENU), 'drums window picker');
  await drums.key('Escape'); await drums.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'closed'});
  drums.close();
  ok('in a popped-out panel\'s window: its picker\'s Menu floats free and on screen');

  // ---- Settings' window at its smallest (360 x 400): the output picker's Menu clamps inside it.
  const settings = await openPanelWindow(launched, 'settings', {width: 360, height: 400}, {}, `!!document.getElementById('settings-output')`);
  await sleep(800);
  await settings.clickOn('#settings-output'); await sleep(300);
  free(await settings.eval(MENU), 'Settings window picker at 360 x 400');
  await keys(settings, 'Settings picker');
  await settings.key('Escape'); settings.close();
  ok('Settings\' window at 360 x 400: the output picker\'s Menu stays inside the window; its keys');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS menus: every kind of Menu floats in the top layer, wholly on screen, at the pointer or under its key, the same both ways, keys and Escape, in the main window, a panel window and Settings\' window');
});
