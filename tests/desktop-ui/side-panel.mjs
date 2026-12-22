// The split view on the real desktop page (src/ui/side-panel.ts), on the fake desktop host (tests/lib/fake-desktop.mjs):
// muted headless Chrome, its own $TMPDIR profile, no app window, no sound, no mic.
//   - The rail's Drums cap docks the panel left of the scene; the scene's opening (the rim, every scene canvas, the
//     playing surface) moves right of it and keeps the whole of what is left; the cap closes it again; ⌘B does both.
//   - The desktop logo is artwork. Clicking it or pressing Esc leaves the docked panel alone.
//   - A touch is a fraction of the scene's opening wherever the panel puts it.
//   - Keys: inside a panel that declares keys they go to the panel first, and one it takes stops there; the rest play
//     what the keys play (the instrument here: focus never changes it, src/input/keys-target.ts); outside, as before.
//   - The divider drags (clamped, stored); the choice and width come back after a reload.
//   - Pop out: the scene goes back to full width, the rail cap focuses the window (no second copy), its Put back docks
//     the panel, its close closes it; the floating window's own page (panel.html?panel=drums) boots the panel alone,
//     with Put back, and no piano.
//   - Narrow windows (the frame's budget): at 960 (the desktop's minimum) the panel takes the room less a
//     400 px scene; at 1100 the default 620; under 480 + 360 of room (800) the panel covers the frame.
//   node tests/desktop-ui/side-panel.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {STRIP} from '../lib/page-sizes.mjs';

const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  // The place of the panel that shows, as {kind, panel, width} (the host's state is {docked, floating}: one docked panel
  // and any in windows; this test shows one at a time).
  const state = () => read(`(s => s.docked ? {kind: 'docked', panel: s.docked.panel, width: s.docked.width} : s.floating.length ? {kind: 'floating', panel: s.floating[0]} : {kind: 'closed'})(__vizi.sidePanel.state)`);
  const box = sel => read(`(r => r && [r.left, r.top, r.width, r.height].map(Math.round))(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
  const ons = async () => (await fake.messages('on')).length;
  // The opening travels over --note-dur-frame (and a leaving panel fades first): measure once it is at rest.
  const rest = () => page.waitFor(`(s => s.getPropertyValue('--scene-l-now') === s.getPropertyValue('--scene-l-to') && s.getPropertyValue('--visual-bottom-now') === s.getPropertyValue('--visual-bottom-to'))(getComputedStyle(document.body)) && !document.querySelector('#side-panel.side-leaving') && !document.body.style.getPropertyValue('--canvas-l')`, {what: 'the opening at rest', timeout: 4000});
  await sleep(1500);

  // ---- The rail cap docks the panel; the scene's opening moves right of it.
  assert.equal(await read(`document.getElementById('drums-toggle').getAttribute('aria-expanded')`), 'false');
  const full = await box('#instrument-rim');
  await page.clickOn('#drums-toggle'); await sleep(300); await rest();
  const s = await state();
  assert.equal(s.kind, 'docked'); assert.equal(s.panel, 'drums');
  assert.equal(s.width, Math.round(.46 * (1440 - 42)), 'the default split at 1440');
  assert.equal(await read(`document.body.classList.contains('side-open')`), true);
  assert.equal(await read(`document.getElementById('drums-toggle').getAttribute('aria-expanded')`), 'true');
  const panel = await box('#side-panel'), rim = await box('#instrument-rim'), surface = await box('#light-canvas'), scene = await box('#passage-canvas');
  // The frame's top edge on the desktop is 6 under the page's 32 px title strip (the strip parts the page from the screen).
  assert.equal(full[1], STRIP + 6, 'the desktop frame\'s top edge');
  assert.deepEqual([panel[0], panel[1], panel[3]], [14, full[1], full[3]], 'the panel runs from the top of the frame to the rail');
  assert.equal(panel[2], s.width);
  assert.equal(rim[0], 14 + s.width + 14, 'the opening starts after the panel and the gutter');
  assert.equal(rim[0] + rim[2], full[0] + full[2], 'and still ends at the frame');
  assert.deepEqual(surface, rim, 'the playing surface is the opening');
  assert.deepEqual(scene, rim, 'the scene canvas is the opening');
  assert.equal(await read(`document.activeElement === document.getElementById('side-panel')`), true, 'focus moves into the panel');
  ok('the Drums cap docks the panel (' + s.width + ' px); the scene opening, its canvas and the playing surface move right of it');

  // ---- A touch is a fraction of the opening.
  const before = await ons();
  await page.click(rim[0] + rim[2] * .25, rim[1] + rim[3] * .2); await sleep(300);
  const on = (await fake.messages('on')).at(-1);
  assert.equal(await ons(), before + 1, 'a touch on the scene plays');
  assert.ok(Math.abs(on.x - .25) < .01 && Math.abs(on.y - .8) < .01, 'x and y are fractions of the opening (' + on.x + ', ' + on.y + ')');
  ok('a touch a quarter across the opening is x 0.25 (not a fraction of the window)');

  // ---- Click the painted logo at its actual position, even though it has no button.
  const [x, y, interactive] = await read(`(() => {
    const r = document.getElementById('rail-display').getBoundingClientRect(), z = __vizi.display.zones().about;
    const x = r.left + z.x + z.w / 2, y = r.top + r.height / 2, hit = document.elementFromPoint(x, y);
    return [x, y, !!hit.closest('button,a,[tabindex],[role=button]') || getComputedStyle(hit).cursor === 'pointer'];
  })()`);
  assert.equal(interactive, false, 'no button, focus target or pointer on the logo');
  await page.click(x, y); await rest();
  assert.equal(await read(`!!document.querySelector('#about-toggle,#about-dialog,#web-about,dialog[open]')`), false);
  assert.equal(await read(`__vizi.store.get().session.panel`), null, 'the logo opens no layer');
  assert.deepEqual(await box('#side-panel'), panel, 'the side panel stays where it was');
  await page.key('Escape'); await sleep(300);
  assert.equal((await state()).kind, 'docked', 'Escape leaves the panel open');
  await page.eval(`document.getElementById('side-panel').focus()`);
  await page.key('Escape'); await sleep(200);
  assert.equal((await state()).kind, 'docked', 'Esc inside the panel does not close it either');
  ok('the logo opens nothing and Esc leaves the panel docked');

  // ---- Keys: a panel that declares keys gets them first; the ones it leaves play the instrument (focus in a panel never
  // changes what the keys play), the one it takes plays nothing.
  await read(`(() => { const host = __vizi.sidePanel; window.__panelKeys = [];
    host.register({id: 'keytest', title: 'Key test', mount(root) { const b = document.createElement('button'); b.id = 'keytest-pad'; b.textContent = 'Pad'; root.append(b); },
      unmount() {}, focusRoot: () => document.getElementById('keytest-pad'),
      keys(e) { window.__panelKeys.push(e.type + ':' + e.key); return e.key === 'k'; }}); return true; })()`);
  await read(`__vizi.sidePanel.show('keytest')`); await sleep(200);
  assert.equal(await read(`document.activeElement.id`), 'keytest-pad', 'focus goes to the panel\'s focusRoot');
  assert.equal(await read(`document.getElementById('side-panel').getAttribute('data-note-keys')`), 'keytest');
  let n = await ons();
  for (const k of ['a', 's', 'k']) await page.key(k, 0, 60);
  await sleep(250);
  assert.equal(await read(`localStorage.getItem('note.keys-target.v1')`), 'instrument', 'the keys play the instrument');
  assert.equal(await ons(), n + 2, 'A and S, left by the panel, play the instrument; K, taken by it, plays nothing');
  assert.deepEqual(await read(`window.__panelKeys`), ['keydown:a', 'keyup:a', 'keydown:s', 'keyup:s', 'keydown:k', 'keyup:k'], 'the panel got every key');
  // A ⌘ chord it leaves still reaches the page (⌘B toggles the drums panel: it swaps in for the key test's).
  await page.key('b', 4); await sleep(250);
  assert.equal((await state()).panel, 'drums', '⌘B from inside the panel reaches the page');
  // ⌘B opened the drums, and the keys still play the instrument: the drums are opt-in (the "Keys play" switch, ⌘K,
  // src/input/keys-target.ts). Switched to Drums, they play them from anywhere.
  await page.eval(`document.activeElement.blur()`);
  n = await ons(); let hits = (await fake.messages('drumHit')).length;
  await page.key('a', 0, 60); await sleep(250);
  assert.equal(await read(`localStorage.getItem('note.keys-target.v1')`), 'instrument', 'opening the drums leaves the keys on the instrument');
  assert.equal(await ons(), n + 1, 'with the drums open, A still plays a note');
  assert.equal((await fake.messages('drumHit')).length, hits, 'and no pad');
  await page.key('k', 4); await sleep(200);
  assert.equal(await read(`localStorage.getItem('note.keys-target.v1')`), 'drums', '⌘K: the keys play the drums');
  n = await ons(); hits = (await fake.messages('drumHit')).length;
  await page.key('a', 0, 60); await sleep(250);
  assert.equal(await ons(), n, 'switched to Drums, A plays no note');
  assert.equal((await fake.messages('drumHit')).length, hits + 1, 'it plays the kick');
  await page.key('k', 4); await sleep(200);
  // A note held from before still ends when its key comes up inside a keyed panel.
  await read(`__vizi.sidePanel.show('keytest')`); await page.eval(`document.activeElement.blur()`);
  await page.keyDown('d'); await sleep(150);
  await page.eval(`document.getElementById('keytest-pad').focus()`);
  const offs = (await fake.messages('off')).length;
  await page.keyUp('d'); await sleep(200);
  assert.equal((await fake.messages('off')).length, offs + 1, 'the held note ends on its release inside the panel');
  ok('keys inside a keyed panel go to it first and the rest play the instrument; ⌘ chords reach the page; outside, keys play; held notes end');

  // ---- ⌘B and the cap close it; the divider drags, clamped and stored.
  await read(`__vizi.sidePanel.open('drums')`); await sleep(100);
  await page.key('b', 4); await sleep(200);
  assert.equal((await state()).kind, 'closed', '⌘B closes it');
  await rest();
  assert.deepEqual(await box('#instrument-rim'), full, 'the opening is whole again');
  await page.key('b', 4); await sleep(200);
  assert.equal((await state()).kind, 'docked', '⌘B docks it');
  await rest();
  const drag = async (dx) => {
    const d = await page.box('#side-panel-divider');
    await page.mouse('mouseMoved', d.x, d.y); await page.mouse('mousePressed', d.x, d.y);
    for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', d.x + dx * i / 6, d.y, {held: true}); await sleep(30); }
    await page.mouse('mouseReleased', d.x + dx, d.y); await sleep(200);
  };
  await drag(-120);
  const narrow = (await state()).width;
  assert.ok(Math.abs(narrow - (s.width - 120)) <= 2, 'dragged to ' + narrow);
  assert.ok(+(await read(`__vizi.storage.readText('sidePanelWidth')`)) > 0, 'the width is stored when the drag ends');
  await drag(-2000);
  assert.equal((await state()).width, 480, 'the panel keeps its minimum');
  await drag(900); // to x 1400: past the scene's minimum, inside the window (moves outside it are not delivered)
  assert.equal((await state()).width, 1398 - 400, 'the scene keeps its minimum');
  assert.equal((await box('#instrument-rim'))[2], 400);
  await page.eval(`document.getElementById('side-panel-divider').focus()`); await page.key('Home'); await sleep(100);
  assert.equal((await state()).width, 480, 'Home on the divider: the narrowest panel');
  await page.key('ArrowRight'); await sleep(100);
  assert.equal((await state()).width, 504, 'an arrow steps it');
  ok('⌘B closes and docks; the divider drags and steps, clamped to 480 and to a 400 px scene, and is stored');

  // ---- Opening, closing and dragging make no new WebGL contexts and never stall the frame loop for long.
  await read(`(() => { const seen = new WeakSet(), original = HTMLCanvasElement.prototype.getContext; window.__newContexts = 0;
    for (const c of document.querySelectorAll('canvas')) { const g = c.sceneContext; if (g) seen.add(g); }
    HTMLCanvasElement.prototype.getContext = function (...a) { const g = original.apply(this, a); if (g && /webgl/.test(a[0]) && !seen.has(g)) { seen.add(g); window.__newContexts++; } return g; };
    window.__gaps = []; let last = performance.now(); const tick = now => { window.__gaps.push(now - last); last = now; if (!window.__stopGaps) requestAnimationFrame(tick); }; requestAnimationFrame(tick); return true; })()`);
  const contextsBefore = await read(`document.querySelectorAll('canvas').length`);
  for (let i = 0; i < 8; i++) { await page.clickOn('#drums-toggle'); await sleep(120); }
  await drag(-120); await drag(160);
  await sleep(400);
  const {fresh, worst, canvases} = await read(`(() => { window.__stopGaps = true; return {fresh: window.__newContexts, worst: Math.round(Math.max(...window.__gaps)), canvases: document.querySelectorAll('canvas').length}; })()`);
  assert.equal(fresh, 0, 'no new WebGL context');
  assert.equal(canvases, contextsBefore, 'no new canvas');
  assert.ok(worst < 400, 'the longest frame while toggling and dragging: ' + worst + ' ms');
  ok('8 toggles and two drags: no new WebGL context or canvas; the longest frame ' + worst + ' ms (headless)');

  // ---- Pop out: the scene goes back to full width; the cap focuses the window; Put back docks; its close closes.
  await page.clickOn('#side-panel-pop-out'); await sleep(300); await rest();
  assert.deepEqual(await state(), {kind: 'floating', panel: 'drums'});
  assert.equal(await read(`document.body.classList.contains('side-open')`), false);
  assert.deepEqual(await box('#instrument-rim'), full, 'floating: the scene is full width');
  assert.deepEqual(await box('#passage-canvas'), full);
  assert.equal(await read(`document.getElementById('side-panel').hidden`), true);
  assert.equal(await read(`document.getElementById('drums-toggle').getAttribute('aria-expanded')`), 'true', 'the cap stays lit');
  let panels = (await fake.state()).panels;
  assert.deepEqual(Object.keys(panels.open), ['drums'], 'one window');
  await page.clickOn('#drums-toggle'); await sleep(200);
  const calls = (await fake.commands()).filter(c => c.name === 'desktop_panel').map(c => c.args.request.action);
  assert.equal(calls.at(-1), 'focus', 'the cap focuses the floating window');
  assert.equal(calls.filter(a => a === 'open').length, 1, 'never a second copy');
  assert.equal((await state()).kind, 'floating');
  await fake.panelWindow('drums', 'move', {x: 200, y: 90, width: 700, height: 820});
  await fake.panelWindow('drums', 'dock');
  await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'drums'`, {what: 'Put back docking the panel'}); await rest();
  assert.deepEqual(JSON.parse(await read(`__vizi.storage.readText('sidePanelWindow')`)).drums, {x: 200, y: 90, width: 700, height: 820}, 'its bounds are kept');
  assert.equal((await box('#instrument-rim'))[0] > 300, true, 'docked again: the opening moves right');
  await page.clickOn('#side-panel-pop-out'); await sleep(200);
  panels = (await fake.state()).panels;
  assert.deepEqual(panels.open.drums, {x: 200, y: 90, width: 700, height: 820}, 'it pops out where it was');
  await fake.panelWindow('drums', 'closed');
  await page.waitFor(`!__vizi.sidePanel.state.docked && !__vizi.sidePanel.state.floating.length`, {what: 'its close closing the panel'});
  await page.clickOn('#drums-toggle'); await sleep(200);
  assert.equal((await state()).kind, 'docked', 'next time it opens docked');
  // A window that cannot be built leaves it docked.
  await fake.set({panels: {refuse: 1}});
  await page.clickOn('#side-panel-pop-out'); await sleep(400);
  assert.equal((await state()).kind, 'docked', 'docked when the window could not open');
  ok('pop out frees the scene, the cap focuses the one window, Put back docks it, its close closes it, bounds kept');

  // ---- After a reload, the panel and its width come back.
  const kept = (await state()).width;
  await page.reload(); await fake.boot({scene: 'passage'}).catch(() => {});
  await page.waitFor(`!!window.__vizi?.sidePanel && __vizi.sidePanel.state.docked?.panel === 'drums'`, {what: 'the panel restored'});
  assert.equal((await state()).width, kept, 'at its width');
  ok('a reload brings the docked panel back at its width');

  // ---- Narrow windows.
  // The stored drag first goes (a double-click on the divider: the default again).
  await read(`document.getElementById('side-panel-divider').dispatchEvent(new MouseEvent('dblclick', {bubbles: true})), true`); await sleep(200);
  assert.equal(await read(`__vizi.storage.readText('sidePanelWidth') || ''`), '', 'a double-click on the divider forgets the dragged width');
  for (const [width, want] of [[960, 960 - 42 - 400], [1100, 620]]) {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
    await sleep(500); await rest();
    const st = await state(), r = await box('#instrument-rim'), p = await box('#side-panel');
    assert.equal(st.width, want, width + ': the panel is ' + want);
    assert.ok(r[2] >= 400, width + ': the scene keeps its minimum (' + r[2] + ')');
    assert.ok(p[0] + p[2] < r[0], width + ': side by side, never overlapping');
    assert.deepEqual(await box('#light-canvas'), r, width + ': the surface is the opening');
  }
  await page.send('Emulation.setDeviceMetricsOverride', {width: 800, height: 900, deviceScaleFactor: 1, mobile: false});
  await sleep(500);
  assert.ok(await read(`document.body.classList.contains('side-cover')`), '800: under 480 + 360 of room the panel covers the frame');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  await sleep(500); await rest();
  ok('960 px: the panel takes the room less a 400 px scene; 1100: the default 620; 800: it covers the frame');

  // ---- The floating window's own page: the panel alone, with Put back, no scene, no rail, no piano.
  await read(`__vizi.sidePanel.popOut()`); await sleep(200);
  await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
  await page.waitFor(`!!document.querySelector('#side-panel:not([hidden])')`, {what: 'the floating panel'});
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Drums');
  assert.equal(await read(`document.title`), 'Drums · NOTE');
  assert.equal(await read(`!!document.querySelector('canvas:not(.kit-mx), #instrument-rail, #keys')`), false, 'no scene, no rail, no keys (the kit\'s dot canvases are its icons and display)');
  const fp = await box('#side-panel');
  assert.deepEqual(fp, [0, 0, 1440, 900], 'the panel is the window');
  const sent = (await fake.messages('on')).length;
  for (const k of ['a', 's', 'd']) await page.key(k, 0, 50);
  await sleep(200);
  assert.equal((await fake.messages('on')).length, sent, 'keys in the floating window never play the piano');
  // (The fake's native state is per page: this page's fake holds the window it is in.)
  await fake.set({panels: {open: {drums: {x: 200, y: 90, width: 700, height: 820}}}});
  await page.clickOn('#side-panel-put-back'); await sleep(200);
  const ended = (await fake.state()).panels.ended;
  assert.deepEqual(ended.map(e => [e.panel, e.outcome]), [['drums', 'dock']], 'Put back asks the native side to dock it');
  ok('the floating window\'s page holds only the panel, fills the window, plays no notes, and Put back docks it');

  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS side panel: docked split, keys, divider, pop out and put back, narrow windows, the floating page');
