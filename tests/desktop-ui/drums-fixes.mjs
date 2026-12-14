// The drum panel's review fixes (2026-11-08), on the real desktop page and the fake desktop host: muted headless Chrome,
// its own $TMPDIR profile, no app window, no sound, no mic. Each check runs on its own and all failures are reported.
//   1. Paste and duplicate: a 32-step lane with chance, ratchets and a lock per step pastes whole, as one edit
//      (setLaneSteps), without blocking the page; nothing refused silently.
//   2. A piano note held when focus moves into the panel ends on its key's release.
//   3. Keys inside the panel never reach the Tracks band (Delete, arrows, ⌥↑, Return, Home, ⌘A, ⌘E, the clipboard);
//      Space, ⌘R and ⌘Z still do the transport's work, ⌘Z in a drum popover too.
//   4. Song view while playing: nothing is rebuilt per step, so a focused chip keeps focus.
//   5. Unmounting within a mode switch's 120 ms throws nothing later.
//   6. Keyboard: Return selects a hit for the inspector (Chance follows the arrows), Delete erases, Return on an empty step
//      adds it; the bars paint from the keys.
//   7. A drag whose capture is lost, or whose button came up unseen, stops: knob and grid.
//   8. The floating window: Space and ⌘R go to the main window (which runs them), ⌘R never reloads.
//   9. No dead Variation control; a pattern is named in place (double-click the numeral) and the name shows on its chip.
//   node tests/desktop-ui/drums-fixes.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const failures = [];
const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
const check = async (name, fn) => {
  if (only && !only.some(o => name.startsWith(o + '.'))) return;
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
const META = 4, ALT = 1, SHIFT = 8;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  // The body scrolls (the Faceplate's flow rows): a control under the fold is scrolled into view before it is pressed.
  const shownBox = async sel => { await page.eval(`document.querySelector(${JSON.stringify(sel)})?.scrollIntoView({block: 'nearest'}), true`); await sleep(50); return page.box(sel); };
  const machine = () => read(`NoteDesktop.snapshot().drums?.machine ?? null`);
  const lane = async (slot, voice) => ((await machine())?.patterns.find(p => p.slot === slot)?.lanes[voice]?.steps || []);
  const edit = (e, gesture = null) => fake.send({type: 'drum', edit: e, gesture});
  const settle = () => sleep(400);
  const open = async () => { if (!(await read(`document.body.classList.contains('side-open')`))) { await page.clickOn('#drums-toggle'); } await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid, #side-panel .dm .dm-bars') && !document.querySelector('#side-panel.side-leaving')`, {what: 'the drum panel'}); await sleep(500); };
  await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(600);

  await check('2. a piano note held into the panel ends on its release', async () => {
    await read(`document.activeElement?.blur?.(), true`);
    await fake.clearCommands();
    await page.keyDown('a'); await sleep(150);
    await page.keyDown('b', META); await page.keyUp('b', META); await sleep(300);
    assert.ok(await read(`!!document.activeElement?.closest('#side-panel')`), 'focus moved into the panel');
    await page.keyUp('a'); await sleep(300);
    const on = (await fake.messages('on')).map(m => m.midi), off = (await fake.messages('off')).map(m => m.midi);
    assert.equal(on.length, 1, 'one note');
    assert.ok(off.includes(on[0]), 'its note-off was sent: on ' + JSON.stringify(on) + ', off ' + JSON.stringify(off));
    await sleep(500);
  });
  await open();

  await check('1. a 32-step lane with chance, ratchets and a lock per step pastes whole, quickly, as one edit', async () => {
    const all = Array.from({length: 32}, (_, i) => i);
    await edit({kind: 'setPattern', pattern: 0, change: {length: 32}});
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: all, on: true});
    await edit({kind: 'setSteps', pattern: 0, voice: 0, steps: all, change: {probability: 50, ratchet: 3}});
    for (const s of all) await edit({kind: 'setLock', pattern: 0, voice: 0, steps: [s], param: 'tune', value: (s % 24) - 12});
    await settle();
    await read(`[...document.querySelectorAll('.dm-vname')][0].click(), true`); await sleep(150);
    await page.key('c', META); await sleep(100);
    await read(`[...document.querySelectorAll('.dm-vname')][2].click(), true`); await sleep(150);
    const sent = (await fake.messages('drum')).length, t0 = Date.now();
    await page.key('v', META);
    const blocked = Date.now() - t0;
    await sleep(1500);
    const snare = await lane(0, 2);
    assert.equal(snare.length, 32, 'every step pasted: ' + snare.length);
    assert.ok(snare.every(s => s.probability === 50 && s.ratchet === 3 && s.locks?.tune === (s.at % 24) - 12), 'with its chance, ratchets and lock');
    const edits = (await fake.messages('drum')).slice(sent);
    assert.ok(edits.length <= 2, 'one edit for the paste: ' + edits.length + ' (' + [...new Set(edits.map(m => m.edit.kind))] + ')');
    assert.ok(blocked < 500, 'the key came back in ' + blocked + ' ms');
    assert.equal(await read(`NoteDesktop.diagnostics().pendingCommands`), 0, 'nothing left waiting');
  });

  await check('1b. ⌘D on the selected steps writes them again flush after, in one edit', async () => {
    await edit({kind: 'clearVoice', pattern: 0, voice: 4});
    await edit({kind: 'paint', pattern: 0, voice: 4, steps: [0, 1], on: true});
    await edit({kind: 'setSteps', pattern: 0, voice: 4, steps: [0, 1], change: {probability: 30}}); await settle();
    await page.clickOn('#dm-cell-4-0'); await sleep(150);
    await page.click(...Object.values(await page.box('#dm-cell-4-1')).slice(0, 2), SHIFT); await sleep(150);
    const sent = (await fake.messages('drum')).length;
    await page.key('d', META); await settle();
    assert.deepEqual((await lane(0, 4)).map(s => [s.at, s.probability]), [[0, 30], [1, 30], [2, 30], [3, 30]]);
    assert.ok((await fake.messages('drum')).length - sent <= 1, 'one edit');
  });

  await check('3. panel keys never reach the Tracks band; Space, ⌘R and ⌘Z still do the transport', async () => {
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
    const asked = await read(`(() => {
      const t = window.__vizi.timeline, calls = [];
      const can = t.can.bind(t), run = t.run.bind(t); t.can = n => { calls.push('can:' + n); return can(n); }; t.run = n => { calls.push('run:' + n); return run(n); };
      const plays = []; document.getElementById('display-play').addEventListener('click', () => plays.push('play'), {once: true});
      document.getElementById('display-record').addEventListener('click', e => { plays.push('record'); e.stopImmediatePropagation(); }, {once: true, capture: true});
      const b = document.querySelector('.dm-numbers [role=radio]'); b.focus();
      const press = (key, o = {}) => b.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles: true, cancelable: true, ...o}));
      for (const key of ['Delete', 'Backspace', 'ArrowRight', 'ArrowUp', 'Enter', 'Home', 'Escape']) press(key);
      press('ArrowUp', {altKey: true});
      for (const key of ['a', 'e', 'c', 'v', 'd']) press(key, {metaKey: true});
      const band = calls.slice();
      // From the grid (a press on a word reached from the keys keeps Space for itself, as everywhere).
      const g = document.querySelector('.dm-grid'); g.focus();
      for (const [key, o] of [[' ', {}], ['r', {metaKey: true}]]) g.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles: true, cancelable: true, ...o}));
      t.can = can; t.run = run;
      return {band, plays};
    })()`);
    assert.deepEqual(asked.band, [], 'the band was never asked: ' + JSON.stringify(asked.band));
    assert.deepEqual(asked.plays, ['play', 'record'], 'Space and ⌘R still reach the transport');
    // The song has drums, so Space played them (drums alone play): stop, so the checks after start from a still grid.
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'playing'`, {what: 'Space played the drums'});
    await fake.send({type: 'loop', action: 'stop', track: null, value: null, ticket: null});
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'paused'`, {what: 'stopped'});
    await page.clickOn('#tracks-toggle'); await sleep(900);
    // The numbers are a radiogroup now: the arrows pressed on them chose patterns. Back to A1 for the checks after.
    await edit({kind: 'select', pattern: 0}); await settle();
  });

  await check('3b. ⌘Z works while a drum popover has focus', async () => {
    await edit({kind: 'clearVoice', pattern: 0, voice: 5}); await settle();
    await read(`NoteDesktop.drum({kind: 'paint', pattern: 0, voice: 5, steps: [3], on: true}, 777), true`); await settle();
    assert.equal((await lane(0, 5)).length, 1);
    await read(`document.querySelector('.dm [data-kit=picker][aria-label^="Kit"]').click(), true`); await sleep(200);
    assert.ok(await read(`!!document.activeElement?.closest('[role=menu][aria-label="Kit"]')`), 'focus is in the Kit menu');
    await page.key('z', META); await settle();
    assert.equal((await lane(0, 5)).length, 0, '⌘Z undid the paint');
    await page.key('Escape'); await sleep(150);
  });

  await check('6. Return selects a hit for the inspector, Chance follows the arrows, Delete erases', async () => {
    await edit({kind: 'clearVoice', pattern: 0, voice: 3});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [2], on: true}); await settle();
    await read(`document.querySelector('.dm-grid').focus(), true`);
    // From where the cursor is, down to Clap and along to step 3.
    const c = await read(`__drumsPanel.ui.cursor`);
    for (let i = c.voice; i < 3; i++) await page.key('ArrowDown');
    for (let i = c.voice; i > 3; i--) await page.key('ArrowUp');
    for (let i = c.col; i < 2; i++) await page.key('ArrowRight');
    for (let i = c.col; i > 2; i--) await page.key('ArrowLeft');
    await page.key('Enter'); await sleep(150);
    assert.deepEqual(await read(`__drumsPanel.ui.selection`), [{voice: 3, steps: [2]}], 'Return on a hit selects it');
    await read(`document.querySelector('.dm-step-parts .dm-knob[aria-label="Chance"]').focus(), true`);
    await page.key('ArrowDown'); await settle();
    assert.equal((await lane(0, 3)).find(s => s.at === 2).probability, 99, 'the Chance knob from the keys');
    await read(`document.querySelector('.dm-grid').focus(), true`);
    await page.key('Delete'); await settle();
    assert.equal((await lane(0, 3)).length, 0, 'Delete erased it');
    await page.key('Enter'); await settle();
    assert.equal((await lane(0, 3)).length, 1, 'Return on an empty step adds it');
  });

  await check('7. a knob drag whose capture is lost, or whose button came up unseen, stops', async () => {
    const k = await shownBox('[data-sec="side"] .dm-voice [role=slider]');
    const before = (await fake.messages('drum')).length;
    await page.mouse('mouseMoved', k.x, k.y); await page.mouse('mousePressed', k.x, k.y);
    await page.mouse('mouseMoved', k.x + 10, k.y, {held: true}); await sleep(50);
    // The capture taken away (as a window switch or a system gesture does): its lostpointercapture.
    await read(`document.querySelector('[data-sec="side"] .dm-voice [role=slider]').dispatchEvent(new PointerEvent('lostpointercapture', {pointerId: 1, bubbles: true})), true`);
    const mid = (await fake.messages('drum')).length;
    for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', k.x + 10 + i * 8, k.y, {held: true}); await sleep(30); }
    await page.mouse('mouseReleased', k.x + 42, k.y); await settle();
    assert.equal((await fake.messages('drum')).length, mid, 'nothing turned after the capture was lost');
    assert.ok(mid > before, 'it turned before (' + before + ' → ' + mid + ', knob at ' + JSON.stringify(k) + ')');
    // The button up where we never heard it: the next move (no button) ends the drag.
    await page.mouse('mouseMoved', k.x, k.y); await page.mouse('mousePressed', k.x, k.y);
    await page.mouse('mouseMoved', k.x + 8, k.y, {held: true}); await sleep(50);
    const pressed = (await fake.messages('drum')).length;
    for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', k.x + 8 + i * 8, k.y); await sleep(30); }
    await settle();
    assert.equal((await fake.messages('drum')).length, pressed, 'a move with no button down turns nothing');
    await page.mouse('mouseReleased', k.x + 40, k.y);
  });

  await check('7b. a grid ⌥ paint-drag whose capture is lost stops painting', async () => {
    await edit({kind: 'clearVoice', pattern: 0, voice: 6}); await settle();
    const a = await page.box('#dm-cell-6-0'), b = await page.box('#dm-cell-6-1'), z = await page.box('#dm-cell-6-8');
    await page.mouse('mouseMoved', a.x, a.y); await page.mouse('mousePressed', a.x, a.y, {modifiers: ALT});
    for (let i = 1; i <= 3; i++) { await page.mouse('mouseMoved', a.x + (b.x - a.x) * i / 3, b.y, {held: true, modifiers: ALT}); await sleep(30); }
    await sleep(80);
    await read(`document.querySelector('.dm-grid').dispatchEvent(new PointerEvent('lostpointercapture', {pointerId: 1, bubbles: true})), true`);
    for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', b.x + (z.x - b.x) * i / 6, b.y, {held: true, modifiers: ALT}); await sleep(30); }
    await page.mouse('mouseReleased', z.x, z.y, {modifiers: ALT}); await settle();
    assert.deepEqual((await lane(0, 6)).map(s => s.at), [0, 1], 'the stroke stopped where the capture went: ' + JSON.stringify((await lane(0, 6)).map(s => s.at)) + JSON.stringify((await fake.messages('drum')).slice(-4).map(m => m.edit)) + JSON.stringify([a, b]));
  });

  await check('5. unmounting within a mode switch\'s 120 ms throws nothing later', async () => {
    const n = errors.length;
    await read(`(async () => {
      const {mountDrumMachine} = await import('/src/ui/drum-machine.js'), {createMemoryDrumClient} = await import('/src/drums/drum-client.js');
      const box = document.createElement('div'); box.style.cssText = 'position:fixed;left:0;top:0;width:641px;height:800px'; const body = document.createElement('div'); box.append(body); document.body.append(box);
      const client = createMemoryDrumClient(), panel = mountDrumMachine(body, {document, client, head: null});
      await client.send({kind: 'setMode', mode: 'song'});
      panel.unmount(); box.remove(); return true; })()`);
    await sleep(500);
    assert.deepEqual(errors.slice(n), [], 'no error after the unmount');
  });

  await check('4. Song view while playing keeps a focused chip focused and rebuilds nothing per step', async () => {
    await read(`document.querySelector('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(2)').click(), true`); await sleep(700);
    await edit({kind: 'setChain', bar: 0, bars: 2, pattern: 0});
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true});
    await settle();
    await fake.send({type: 'loop', action: 'play'}); await sleep(800);
    const focused = await read(`(() => { const c = document.querySelector('.dm-chips .dm-block'); c.focus(); return document.activeElement === c; })()`);
    assert.ok(focused, 'the chip took focus');
    await sleep(700);
    const after = await read(`({chip: !!document.activeElement?.closest('.dm-chips')})`);
    const churn = await read(`new Promise(res => { let n = 0; const o = new MutationObserver(m => { n += m.reduce((a, x) => a + x.addedNodes.length, 0); }); o.observe(document.querySelector('.dm'), {childList: true, subtree: true}); setTimeout(() => { o.disconnect(); res(n); }, 1000); })`);
    const playing = await read(`!!document.querySelector('.dm-bar.now .dm-progress')`);
    await fake.send({type: 'loop', action: 'stop'}); await settle();
    assert.ok(after.chip, 'focus stayed on the chip while playing');
    assert.ok(churn <= 4, 'nodes added in a second of playback: ' + churn);
    assert.ok(playing, 'the bar playing shows its progress');
  });

  await check('6b. the bars paint from the keys', async () => {
    await edit({kind: 'deleteBars', bar: 0, bars: 64}); await settle();
    await read(`[...document.querySelectorAll('.dm-chips .dm-block')].find(b => b.dataset.slot === '0').click(), true`); await sleep(150);
    await read(`document.querySelector('.dm-bars').focus(), true`);
    for (let i = 0; i < 9; i++) await page.key('ArrowLeft');
    await page.key('ArrowRight'); await page.key('Enter'); await settle();
    assert.deepEqual((await machine()).chain, [null, 0], 'Return painted bar 2 with A1');
    await page.key('ArrowLeft'); await page.key('Enter'); await page.key('ArrowRight'); await page.key('Delete'); await settle();
    assert.deepEqual((await machine()).chain ?? [], [0], 'bar 1 painted, bar 2 emptied');
  });

  await check('9. no Variation control; a pattern is named in place and shows by name', async () => {
    await read(`document.querySelector('[data-bar="0"]').dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true})), true`); await sleep(200);
    assert.ok(await read(`!!document.querySelector('.dm-inspector .t18')`), 'a bar is chosen');
    assert.equal(await read(`[...document.querySelectorAll('.dm-inspector *')].some(e => /^Variation$|^B$/.test(e.textContent.trim()) && !e.children.length)`), false, 'no Variation words');
    await read(`document.querySelector('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(1)').click(), true`); await sleep(700);
    const n = await page.box('.dm-numeral');
    await page.mouse('mouseMoved', n.x, n.y);
    await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: n.x, y: n.y, button: 'left', buttons: 1, clickCount: 1});
    await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: n.x, y: n.y, button: 'left', buttons: 0, clickCount: 1});
    await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: n.x, y: n.y, button: 'left', buttons: 1, clickCount: 2});
    await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: n.x, y: n.y, button: 'left', buttons: 0, clickCount: 2});
    await sleep(200);
    assert.ok(await read(`document.activeElement?.classList.contains('dm-rename')`), 'a double-click opens the name in place');
    await page.send('Input.insertText', {text: 'Fill'});
    await page.key('Enter'); await settle();
    assert.equal((await machine()).patterns.find(p => p.slot === 0).name, 'Fill');
    assert.equal(await read(`document.querySelector('.dm-numeral').textContent`), 'Fill');
    await read(`document.querySelector('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(2)').click(), true`); await sleep(700);
    assert.ok(await read(`[...document.querySelectorAll('.dm-chips .dm-block')].some(b => b.textContent === 'Fill')`), 'its chip says Fill');
    assert.ok(await read(`[...document.querySelectorAll('.dm-bars .dm-block')].some(b => b.textContent === 'Fill')`), 'and its bars');
    await read(`document.querySelector('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(1)').click(), true`); await sleep(700);
  });

  await check('8. the floating window: Space and ⌘R go to the main window, ⌘R never reloads', async () => {
    // The main window runs what the floating one asks.
    const ran = await read(`(() => { const got = []; document.getElementById('display-play').addEventListener('click', () => got.push('play'), {once: true});
      window.dispatchEvent(new StorageEvent('storage', {key: 'note.panel-transport.v1', newValue: JSON.stringify({name: 'playStop', at: 1})})); return got; })()`);
    assert.deepEqual(ran, ['play'], 'the main window plays when the floating one asks');
    await read(`__vizi.sidePanel.popOut()`); await sleep(300);
    await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm .dm-grid')`, {what: 'the floating drum machine'});
    await read(`window.__alive = 1; window.addEventListener('keydown', e => { window.__prevented = e.defaultPrevented; }); document.querySelector('.dm-grid').focus(), true`);
    await page.key(' '); await sleep(100);
    assert.equal(JSON.parse(await read(`localStorage.getItem('note.panel-transport.v1')`))?.name, 'playStop', 'Space asks for play');
    await page.key('r', META); await sleep(300);
    assert.equal(JSON.parse(await read(`localStorage.getItem('note.panel-transport.v1')`))?.name, 'record', '⌘R asks for record');
    assert.equal(await read(`window.__prevented`), true, '⌘R\'s default (reload) is prevented');
    assert.equal(await read(`window.__alive`), 1, 'the page did not reload');
  });

  assert.deepEqual(failures, [], 'failed: ' + failures.join('; '));
  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS drum panel fixes: paste whole, held notes end, keys stay in the panel, Song in place, timers, keyboard, capture, floating keys, names');
