// The host for many panels (src/ui/side-panel.ts, docs/ui-pass/PLAN.md stage 2) in the real page: muted headless Chrome,
// its own $TMPDIR profile, no app window, no sound.
//   On the fake desktop host, with test panels registered through the test facade (__vizi.sidePanel):
//   - the casing is the kit's shell: title, the page selector for a panel with pages, pop out and close as icon keys,
//     the panel's display at its foot (the shell's last row, 24 in; one line, or grown for a graphic), its words as
//     text in #side-panel-status;
//   - a panel's display reads its rest parts and hint; a kit control in it names itself on hover and focus;
//   - opening another panel while one is docked swaps it (the first unmounted, the second mounted, one casing);
//   - a page chosen in the selector is remembered per panel and comes back after a reload, with the docked panel;
//   - floats: false: no pop out key, popOut does nothing;
//   - two panels floating and one docked at once; a window closing ends only its own panel;
//   - Esc inside a docked panel gives focus back and never closes it.
//   On the website (no native windows): the host exists, a panel docks with no pop out key; ⌘B toggles the panel named
//   drums whatever the order panels registered in; below 600 px a docked panel covers the frame.
//   node tests/desktop-ui/panels.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify;
const ok = text => console.log('ok', text);

// Test panels, made in the page from the kit: each mounts a knob, reads out its id, says a hint, and logs its mounts.
const PANELS = `(async () => {
  const kit = await import('/src/ui/kit.js'), host = __vizi.sidePanel;
  window.__mounts = []; window.__ctx = {};
  const make = (id, more = {}) => ({id, title: id[0].toUpperCase() + id.slice(1), ...more,
    mount(root, ctx) { __mounts.push('+' + id); __ctx[id] = ctx;
      const k = kit.knob({label: id + ' amount', min: 0, max: 1, read: () => ({value: .5, text: '50%'}), input() {}}); k.el.id = id + '-knob'; root.append(k.el);
      ctx?.display?.rest([{label: 'panel', value: id}]); ctx?.status(id + ' hint'); },
    unmount() { __mounts.push('-' + id); }});
  for (const [id, more] of ${'${LIST}'}) if (!host.has(id)) host.register(make(id, more));
  return true; })()`;
const register = (page, list) => page.eval(PANELS.replace('${LIST}', J(list)));
const LIST = [['alpha', {pages: [{id: 'one', title: 'One'}, {id: 'two', title: 'Two'}]}], ['beta', {floats: false}], ['gamma', {}]];

// One Chrome at a time: the desktop page (with the fake host installed in every document it loads), then a fresh one for
// the website, which must have no host at all.
let page, close;
const errors = [];
async function browser() {
  close?.();
  ({page, close} = await launch({root: ROOT, width: 1440, height: 900}));
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
}
await browser();
const read = expression => page.eval(expression);
const state = () => read(`__vizi.sidePanel.state`);
const settle = () => page.waitFor(`!document.querySelector('#side-panel.side-leaving')`, {what: 'the casing at rest', timeout: 4000}).then(() => sleep(250));
try {
  // ======================================================================== the desktop page on the fake host
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny'});
  await sleep(800);
  await register(page, LIST);

  // ---- The casing and its display.
  await read(`__vizi.sidePanel.show('alpha'), true`); await settle();
  assert.deepEqual((await state()).docked?.panel, 'alpha');
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Alpha');
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel [role=radiogroup] [role=radio]')].map(b => b.textContent + ':' + b.getAttribute('aria-checked'))`), ['One:true', 'Two:false'], 'its page selector');
  assert.deepEqual(await read(`['side-panel-pop-out', 'side-panel-close'].map(id => !document.getElementById(id).hidden)`), [true, true], 'pop out and close');
  assert.equal(await read(`document.getElementById('side-panel-status').textContent`), 'panel alpha, alpha hint', 'the display\'s words as text');
  assert.equal(await read(`document.getElementById('side-panel-status').closest('[role=status]').getAttribute('aria-live')`), 'polite');
  // The display at the panel's foot (the foot pass): the shell's last row, 24 in from its foot, one line high without a
  // graphic; a graphic grows it into the room the controls leave (to 256 at most); a short window scrolls the body above it.
  const FOOT = `(() => { const sh = document.querySelector('#side-panel .kit-shell'), row = sh.querySelector(':scope > .display-row'), d = row.querySelector('.kit-display');
    const a = sh.getBoundingClientRect(), b = d.getBoundingClientRect(), body = document.getElementById('side-panel-body');
    return {last: sh.lastElementChild === row, below: Math.round(a.bottom - b.bottom), left: Math.round(b.left - a.left), right: Math.round(a.right - b.right), h: b.height,
      zone: d.dataset.zone, graphic: d.dataset.graphic || '', under: b.top >= body.getBoundingClientRect().bottom - 1, inView: b.bottom <= innerHeight}; })()`;
  await sleep(600); let foot = await read(FOOT);
  assert.deepEqual([foot.last, foot.below, foot.left, foot.right, foot.h, foot.zone, foot.under], [true, 24, 24, 24, 52, 'none', true], 'the display at the foot, 24 in, one line without a graphic: ' + J(foot));
  await read(`__ctx.alpha.display.graphic(g => { g.lamps([0, 0, 1, 1], g.ink('on')); return 'drawn ' + g.lampCols + 'x' + g.lampRows; }), true`); await sleep(300);
  foot = await read(FOOT);
  assert.ok(foot.h > 52 && foot.h <= 256 && foot.h % 4 === 0 && foot.zone !== 'none' && /^drawn \d+x\d+$/.test(foot.graphic), 'a graphic grows it: ' + J(foot));
  assert.deepEqual([foot.last, foot.below], [true, 24], 'still at the foot');
  await read(`(() => { for (let i = 0; i < 30; i++) { const d = document.createElement('div'); d.className = 'filler'; d.style.cssText = 'height:40px;margin:4px 24px;background:#1c1c1b'; document.getElementById('side-panel-body').append(d); } return true; })()`);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 560, deviceScaleFactor: 1, mobile: false}); await sleep(700);
  foot = await read(FOOT);
  assert.equal(await read(`(b => b.scrollHeight > b.clientHeight + 1)(document.getElementById('side-panel-body'))`), true, 'a short window: the body scrolls');
  // Short (kit.ts, DIRECTION.md Short panels): the display row tightens, the display 12 above the foot instead of 24.
  const shortShell = await read(`!!document.querySelector('#side-panel .kit-shell.short')`);
  assert.deepEqual([foot.h, foot.under, foot.inView, foot.below], [52, true, true, shortShell ? 12 : 24], 'the display one line, under the body, in view: ' + J(foot));
  await read(`document.querySelectorAll('#side-panel-body > .filler').forEach(e => e.remove()), __ctx.alpha.display.graphic(null), true`);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(700);
  assert.equal((await read(FOOT)).h, 52, 'no graphic: one line again');
  const knob = await page.box('#alpha-knob .dial');
  await page.mouse('mouseMoved', knob.x, knob.y); await sleep(80);
  assert.equal(await read(`document.getElementById('side-panel-status').textContent`), 'alpha amount 50%. alpha hint', 'a control in it names itself on hover');
  await page.mouse('mouseMoved', 1200, 300); await sleep(80);
  assert.equal(await read(`document.getElementById('side-panel-status').textContent`), 'panel alpha, alpha hint', 'and lets go');
  ok('the kit shell: title, page selector, pop out and close; the display reads out the panel and names a touched control; its words are text');

  // ---- Esc inside a docked panel: focus goes back, the panel stays.
  await read(`document.body.classList.add('keyboard-navigation'), document.getElementById('alpha-knob').focus(), true`);
  assert.equal(await read(`document.getElementById('side-panel-status').textContent`), 'alpha amount 50%. alpha hint', 'keyboard focus names it too');
  await page.key('Escape'); await sleep(100);
  assert.equal(await read(`document.getElementById('side-panel').contains(document.activeElement)`), false, 'Esc gives focus back to the scene');
  assert.equal((await state()).docked?.panel, 'alpha', 'and never closes the panel');
  ok('Esc in a docked panel returns focus and leaves it open');

  // ---- Swap while docked.
  await read(`__mounts.length = 0, __vizi.sidePanel.show('gamma'), true`); await settle();
  assert.equal((await state()).docked?.panel, 'gamma', 'gamma docked in alpha\'s place');
  assert.deepEqual(await read(`__mounts`), ['-alpha', '+gamma'], 'alpha unmounted, then gamma mounted');
  assert.equal(await read(`document.querySelectorAll('#side-panel').length`), 1, 'one casing');
  assert.equal(await read(`document.querySelectorAll('#side-panel [role=radiogroup]').length`), 0, 'gamma has no pages: no selector');
  assert.equal(await read(`document.getElementById('side-panel-status').textContent`), 'panel gamma, gamma hint');
  ok('opening another panel while one is docked swaps it: one unmounted, the other mounted, one casing');

  // ---- floats: false.
  await read(`__vizi.sidePanel.show('beta'), true`); await settle();
  assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), true, 'no pop out key');
  assert.equal(await read(`__vizi.sidePanel.popOut('beta')`), false);
  assert.equal((await state()).docked?.panel, 'beta');
  ok('floats: false: no pop out key, popOut does nothing');

  // ---- Two floating and one docked; a window ending ends only its own panel.
  await read(`__vizi.sidePanel.show('alpha'), true`); await settle();
  await read(`__vizi.sidePanel.popOut('alpha'), true`); await sleep(300);
  await read(`__vizi.sidePanel.show('gamma'), true`); await settle();
  await read(`__vizi.sidePanel.popOut(), true`); await sleep(300);
  await read(`__vizi.sidePanel.show('drums'), true`); await settle();
  assert.deepEqual(await state(), {docked: {panel: 'drums', width: (await state()).docked.width}, floating: ['alpha', 'gamma']}, 'drums docked, alpha and gamma in windows');
  assert.deepEqual(Object.keys((await fake.state()).panels.open).sort(), ['alpha', 'gamma'], 'two native windows');
  assert.equal(await read(`document.getElementById('drums-toggle').getAttribute('aria-expanded')`), 'true', 'the drums door is open');
  await fake.panelWindow('gamma', 'closed');
  await page.waitFor(`!__vizi.sidePanel.state.floating.includes('gamma')`, {what: 'gamma\'s window closing its panel'});
  assert.deepEqual((await state()).floating, ['alpha'], 'only gamma closed');
  assert.equal((await state()).docked?.panel, 'drums', 'the docked panel stays');
  await fake.panelWindow('alpha', 'dock');
  await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'alpha'`, {what: 'alpha put back'});
  assert.deepEqual((await state()).floating, [], 'put back: no window left');
  await settle();
  ok('two panels in windows beside a docked one; a window\'s close ends its panel only; Put back docks it in place of the docked one');

  // ---- A page chosen is remembered per panel, and comes back after a reload with the docked panel.
  const two = await page.box('#side-panel [role=radio]:nth-of-type(2)');
  await page.click(two.x, two.y); await sleep(200);
  assert.equal(await read(`__vizi.sidePanel.page('alpha')`), 'two');
  assert.deepEqual(JSON.parse(await read(`localStorage.getItem('note.side-panel-pages.v1')`)), {alpha: 'two'}, 'stored per panel');
  assert.equal(await read(`__ctx.alpha.page()`), 'two', 'the panel reads it');
  await fake.boot({query: 'deal=sunny'}); await sleep(500);
  await register(page, LIST); await settle();
  assert.equal((await state()).docked?.panel, 'alpha', 'the docked panel comes back as it registers');
  assert.equal(await read(`__vizi.sidePanel.page('alpha')`), 'two', 'at its page');
  assert.equal(await read(`document.querySelector('#side-panel [role=radio][aria-checked=true]').textContent`), 'Two', 'the selector says so');
  ok('a page is remembered per panel and restored after a reload, with the docked panel');
  assert.deepEqual(errors, [], 'no page errors on the desktop page');

  // ======================================================================== the website
  await browser();
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0'));
  await page.waitFor(`!!window.__vizi?.sidePanel`, {what: 'the website\'s side panel host', timeout: 30000});
  await sleep(800);
  assert.equal(await read(`__vizi.sidePanel.canFloat`), false, 'no native windows on the website');
  // Registered in this order, alpha first: ⌘B still toggles the panel named drums (a stand-in here).
  await register(page, [['alpha', {}], ['drums', {}]]);
  assert.ok(await read(`(ids => ids.indexOf('alpha') < ids.indexOf('drums'))(__vizi.sidePanel.panels().map(p => p.id))`), 'alpha registered before drums');
  await read(`document.activeElement?.blur?.(), true`);
  await page.key('b', 4); await settle();
  assert.equal((await state()).docked?.panel, 'drums', '⌘B docks drums, not the first registered');
  assert.equal(await read(`document.getElementById('side-panel-pop-out')`), null, 'no pop out key without windows');
  await page.key('b', 4); await settle();
  assert.equal((await state()).docked, null, '⌘B closes it');
  // ⌘, (browser.mjs has no code for ','): raw, as a person's.
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: ',', code: 'Comma', windowsVirtualKeyCode: 188, modifiers: 4});
  await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: ',', code: 'Comma', windowsVirtualKeyCode: 188, modifiers: 4}); await sleep(150);
  assert.equal((await state()).docked, null, '⌘, with no Settings registered does nothing');
  ok('the website: the host is there, panels dock without pop out, ⌘B toggles drums whatever the order, ⌘, waits for Settings');
  // Below 600 px a docked panel covers the frame.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 560, height: 800, deviceScaleFactor: 1, mobile: false});
  await sleep(400);
  await read(`__vizi.sidePanel.show('alpha'), true`); await settle(); await sleep(500);
  const box = sel => read(`(r => [r.left, r.top, r.width, r.height].map(Math.round))(document.querySelector(${J(sel)}).getBoundingClientRect())`);
  const panel = await box('#side-panel'), rim = await box('#instrument-rim');
  assert.equal(await read(`document.body.classList.contains('side-cover')`), true);
  assert.deepEqual([panel[0], panel[2]], [rim[0], rim[2]], 'the panel covers the frame\'s opening, edge to edge: ' + J({panel, rim}));
  assert.equal(await read(`getComputedStyle(document.getElementById('side-panel-divider')).display`), 'none', 'no divider');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1000, height: 800, deviceScaleFactor: 1, mobile: false});
  await sleep(500);
  assert.equal(await read(`document.body.classList.contains('side-cover')`), false, 'wider again: side by side');
  ok('below 600 px a docked panel takes the whole frame; wider, it goes back beside the scene');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS panels: the kit shell and its display, swaps, pages, floats: false, many windows, Esc, the website, phones');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close?.(); }
