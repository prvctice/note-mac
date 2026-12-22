// The drum machine panel (src/ui/drum-machine.ts) on the real desktop page and the fake desktop host (protocol v21 on
// the WASM looper): muted headless Chrome, its own $TMPDIR profile, no app window, no sound, no mic.
//   - Painting (⌥-drag; a plain drag selects, tests/desktop-ui/drums-grid.mjs): from an empty step it paints every step
//     it crosses, as one gesture; ⌘Z (the page's undo path) takes the whole drag back in one step; from a hit it erases;
//     the inspector's Velocity sets a hit's velocity.
//   - The inspector: a click (or right-click) selects a hit; Chance, Condition and Ratchet change it; with a step
//     selected the voice knobs lock their value on it; Esc lets the step go.
//   - ⌘C ⌘V ⌘D on steps; the row-length and key line (the hovered step in words).
//   - The cued switch: a pattern chosen while playing is a block of its ink until the bar ends, then takes over.
//   - Song: choose a pattern chip, then click and drag bars to paint it in; ⌥ empties; Make unique forks a run.
//   - Keys: switched to Drums (the "Keys play" switch, ⌘K; opening the panel leaves the instrument, tests/desktop-ui/
//     drums-keys.mjs), the piano's letters play pads (drumHit, GM notes) and never the piano; ⌥ erases; ⌘ chords still reach the page.
//   - Docked and floating: panel.html?panel=drums mounts the same panel, wide, with Put back, and its keys play pads.
//   node tests/desktop-ui/drums-panel.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  // The body scrolls (the Faceplate's flow rows): a control under the fold is scrolled into view before it is pressed.
  const shownBox = async sel => { await page.eval(`document.querySelector(${JSON.stringify(sel)})?.scrollIntoView({block: 'nearest'}), true`); await sleep(50); return page.box(sel); };
  const ok = text => console.log('ok', text);
  const machine = () => read(`NoteDesktop.snapshot().drums?.machine ?? null`);
  const steps = async (slot, voice) => ((await machine())?.patterns.find(p => p.slot === slot)?.lanes[voice]?.steps || []);
  const at = async (slot, voice) => (await steps(slot, voice)).map(s => s.at);
  const settle = () => sleep(350);
  const cell = (v, c) => page.box(`#dm-cell-${v}-${c}`);
  const drag = async (from, to, {mods = 0, path = null} = {}) => {
    const a = await cell(...from), points = path || [await cell(...to)];
    await page.mouse('mouseMoved', a.x, a.y); await page.mouse('mousePressed', a.x, a.y, {modifiers: mods});
    for (const p of points) {
      for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', a.x + (p.x - a.x) * i / 4, a.y + (p.y - a.y) * i / 4, {held: true, modifiers: mods}); await sleep(25); }
    }
    const last = points.at(-1); await page.mouse('mouseReleased', last.x, last.y, {modifiers: mods});
    await settle();
  };
  await sleep(1200);
  // The keys hidden (with them showing, the panel is shorter and its body scrolls).
  await page.clickOn('#kb-collapse'); await sleep(600);
  await page.clickOn('#drums-toggle');
  await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid')`, {what: 'the drum machine in the panel'}); await sleep(600);
  assert.deepEqual(await read(`['side-panel-pop-out', 'side-panel-close'].map(id => (b => !!b && !b.hidden && b.getAttribute('aria-label'))(document.getElementById(id)))`), ['Pop out', 'Close'],
    'the faceplate\'s head: pop out and close as icon keys');
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel [aria-label="Drums pages"] > [role=radio]')].map(b => b.textContent)`), ['Pattern', 'Song']);
  assert.equal(await read(`document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Bank"] > [role=radio]').length`), 8, 'banks A–H');

  // ---- Paint (⌥-drag): one drag, one gesture, one undo.
  const ALT = 1;
  const sentBefore = (await fake.messages('drum')).length;
  await drag([0, 0], [0, 3], {mods: ALT});
  assert.deepEqual(await at(0, 0), [0, 1, 2, 3], 'the drag painted the four steps it crossed');
  const paints = (await fake.messages('drum')).slice(sentBefore).filter(m => m.edit.kind === 'paint');
  assert.ok(paints.length >= 4 && paints.every(m => m.edit.on && m.gesture === paints[0].gesture && m.gesture != null), 'every paint shares one gesture');
  await drag([4, 0], [4, 2], {mods: ALT});
  assert.deepEqual(await at(0, 4), [0, 1, 2]);
  await page.key('z', 4); await settle();
  assert.deepEqual(await at(0, 4), [], '⌘Z takes the whole hat drag back');
  assert.deepEqual(await at(0, 0), [0, 1, 2, 3], 'and only that drag');
  await page.key('z', 4); await settle();
  assert.deepEqual(await at(0, 0), [], 'the next ⌘Z takes the kick drag back in one step');
  ok('a ⌥ paint-drag is one gesture: ⌘Z (the page\'s undo) takes each drag back whole');

  // ---- Erase from a hit (⌥-drag); velocity from the inspector.
  await drag([0, 0], [0, 7], {mods: ALT});
  assert.deepEqual(await at(0, 0), [0, 1, 2, 3, 4, 5, 6, 7], 'a quick stroke (52 px a move) leaves no holes');
  await drag([0, 2], [0, 5], {mods: ALT});
  assert.deepEqual(await at(0, 0), [0, 1, 6, 7], 'a ⌥-drag from a hit erases what it crosses');
  await page.clickOn('#dm-cell-0-0'); await sleep(200);
  const vel = await shownBox('.dm-step-parts .dm-knob[aria-label="Velocity"]');
  await page.mouse('mouseMoved', vel.x, vel.y); await page.mouse('mousePressed', vel.x, vel.y);
  for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', vel.x, vel.y + i * 8, {held: true}); await sleep(25); }
  await page.mouse('mouseReleased', vel.x, vel.y + 48); await settle();
  const v0 = (await steps(0, 0)).find(s => s.at === 0).velocity;
  assert.ok(v0 < 0.8 && v0 > 0.2, 'the Velocity knob lowers it: ' + v0);
  await page.key('Escape'); await sleep(150);
  ok('a ⌥-drag from a hit erases; the inspector\'s Velocity sets a hit\'s velocity (' + v0 + ')');

  // ---- The key line describes the hovered step.
  const h = await cell(0, 6); await page.mouse('mouseMoved', h.x, h.y); await sleep(150);
  assert.match(await read(`document.querySelector('.dm-readout').textContent`), /^Step 7 · Kick · velocity 80%/);
  const e = await cell(3, 9); await page.mouse('mouseMoved', e.x, e.y); await sleep(150);
  assert.equal(await read(`document.querySelector('.dm-readout').textContent`), 'Step 10 · Clap · empty. Click to add it; ⌥ drag paints.');
  await page.mouse('mouseMoved', 1300, 400); await sleep(150);
  assert.equal(await read(`document.querySelector('.dm-key').hidden`), false, 'away from the grid the glyph key returns');
  ok('the glyph key line turns into the hovered step\'s description');

  // ---- The inspector.
  await page.clickOn('#dm-cell-0-6'); await sleep(250);
  assert.deepEqual(await read(`[...document.querySelectorAll('[data-sec="side"] .t18')].map(t => t.textContent)`), ['Kick', 'Step 7'], 'a click selects the hit: its voice and step');
  assert.equal(await read(`document.querySelectorAll('.dm-sel').length`), 1, 'one gold outline');
  const chance = await shownBox('.dm-step-parts .dm-knob[aria-label="Chance"]');
  await page.mouse('mouseMoved', chance.x, chance.y); await page.mouse('mousePressed', chance.x, chance.y);
  for (let i = 1; i <= 5; i++) { await page.mouse('mouseMoved', chance.x, chance.y + i * 8, {held: true}); await sleep(25); }
  await page.mouse('mouseReleased', chance.x, chance.y + 40); await settle();
  const p6 = (await steps(0, 0)).find(s => s.at === 6).probability;
  assert.ok(p6 < 100 && p6 > 50, 'the Chance knob sets its probability: ' + p6);
  await read(`document.querySelector('[data-sec="side"] .dm-step [data-kit=picker][aria-label^="Condition"]').click(), true`); await sleep(200);
  assert.equal(await read(`document.querySelector('[data-kit=menu][role=menu]')?.getAttribute('aria-label')`), 'Condition', 'the Condition menu is open');
  await read(`[...document.querySelectorAll('[role=menu][aria-label="Condition"] [role=menuitemradio]')].find(b => b.textContent === '1st of 2').click(), true`); await settle();
  assert.deepEqual((await steps(0, 0)).find(s => s.at === 6).condition, {kind: 'ratio', a: 1, b: 2});
  assert.equal(await read(`!!document.querySelector('#dm-cell-0-6 .dm-hit.chance.cond')`), true, 'the step wears its chance hatching and condition corner');
  // A voice knob with the step selected locks its value on the step (Tune is the first knob).
  const tune = await shownBox('[data-sec="side"] .dm-voice [role=slider]');
  await page.mouse('mouseMoved', tune.x, tune.y); await page.mouse('mousePressed', tune.x, tune.y);
  for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', tune.x + i * 6, tune.y, {held: true}); await sleep(25); }
  await page.mouse('mouseReleased', tune.x + 24, tune.y); await settle();
  const m1 = await machine();
  assert.ok(m1.patterns[0].lanes[0].steps.find(s => s.at === 6).locks?.tune > 0, 'Tune locked on the step');
  assert.equal(m1.voices[0].tune, 0, 'the voice itself is unchanged');
  assert.ok(await read(`!!document.querySelector('#dm-cell-0-6 .dm-lock')`), 'the step shows its lock dot');
  // Right-click selects too; Esc lets the selection go, and then the knob sets the voice.
  await read(`document.getElementById('dm-cell-0-1').dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: ${(await cell(0, 1)).x}, clientY: ${(await cell(0, 1)).y}})), true`);
  await sleep(150);
  assert.deepEqual(await read(`__drumsPanel.ui.selection`), [{voice: 0, steps: [1]}], 'a right-click selects the step');
  assert.equal(await read(`document.querySelector('[data-kit=menu][role=menu]')?.getAttribute('aria-label')`), 'Hit velocity');
  await page.key('Escape'); await sleep(150); // close the velocity menu first
  await page.key('Escape'); await sleep(150);
  assert.equal(await read(`__drumsPanel.ui.selection`), null, 'Esc lets it go');
  ok('the inspector: select by click or right-click, chance, condition, a parameter lock from the voice knob, Esc');

  // ---- ⌘C ⌘V ⌘D on steps.
  await page.clickOn('#dm-cell-0-6'); await sleep(150);
  await page.key('d', 4); await settle();
  const dup = (await steps(0, 0)).find(s => s.at === 7);
  assert.equal(dup.probability, p6, '⌘D: the selected step again, flush after it, with its chance');
  assert.deepEqual(await read(`__drumsPanel.ui.selection`), [{voice: 0, steps: [7]}]);
  await page.key('c', 4);
  await page.clickOn('#dm-cell-0-0'); await sleep(100);
  await page.key('v', 4); await settle();
  assert.deepEqual((await steps(0, 0)).find(s => s.at === 0).condition, {kind: 'ratio', a: 1, b: 2}, '⌘V pastes the copied step there');
  ok('⌘D duplicates the selected steps flush after them; ⌘C ⌘V copies them');

  // ---- Keys play pads; ⌥ erases while recording.
  await read(`document.getElementById('side-panel').focus(), true`);
  if (await read(`localStorage.getItem('note.keys-target.v1')`) !== 'drums') { await page.key('k', 4); await sleep(150); }
  assert.equal(await read(`localStorage.getItem('note.keys-target.v1')`), 'drums', '⌘K: the keys play the drums');
  const ons = (await fake.messages('on')).length, hitsBefore = (await fake.messages('drumHit')).length;
  for (const k of ['a', 's', 'd', 'j']) await page.key(k, 0, 40);
  await sleep(200);
  const pads = (await fake.messages('drumHit')).slice(hitsBefore);
  assert.deepEqual(pads.map(m => m.pad), [36, 38, 42, 56], 'A S D J play kick, snare, closed hat and perc');
  assert.ok(pads.every(m => m.quantize === 'sixteenth' && m.erase === false));
  assert.equal((await fake.messages('on')).length, ons, 'and never the piano');
  await page.keyDown('a', 1); await page.keyUp('a', 1); await sleep(150);
  assert.equal((await fake.messages('drumHit')).at(-1).erase, true, '⌥ with a pad erases');
  ok('the piano letters play pads in the panel (GM notes), never the piano; ⌥ erases');

  // ---- The cued switch: choose a pattern while playing; it waits for the bar.
  await drag([2, 4], [2, 4]);
  await read(`[...document.querySelectorAll('.dm-numbers [role=radio]')][1].click(), true`); await settle();
  assert.equal(await read(`document.querySelector('.dm-numeral').textContent`), 'A2', 'stopped: the choice takes over at once');
  await drag([2, 4], [2, 4]); await drag([0, 0], [0, 0]);
  await read(`[...document.querySelectorAll('.dm-numbers [role=radio]')][0].click(), true`); await settle();
  await fake.send({type: 'tempo', bpm: 120});
  await fake.send({type: 'loop', action: 'play'});
  await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.drums?.steps?.[0] === 2`, {what: 'A1 playing', timeout: 8000});
  await read(`[...document.querySelectorAll('.dm-numbers [role=radio]')][1].click(), true`); await sleep(120);
  assert.equal(await read(`document.querySelector('.dm-cue').hidden`), false, 'the cued number is a block of its ink');
  assert.equal(await read(`document.querySelector('.dm-numeral').textContent`), 'A1', 'A1 plays on to the bar\'s end');
  assert.match(await read(`document.getElementById('side-panel-status').textContent`), /A2 plays from the next bar/, 'the display\'s hint says so');
  await page.waitFor(`document.querySelector('.dm-numeral').textContent === 'A2'`, {what: 'A2 taking over at the bar', timeout: 4000});
  assert.equal(await read(`document.querySelector('.dm-cue').hidden`), true, 'the block clears');
  ok('a pattern chosen while playing waits as a block of its ink and takes over at the bar\'s end');
  // A hit at the playhead flips to cream.
  await page.waitFor(`!!document.querySelector('.dm-hit.now')`, {what: 'a hit at the playhead in cream', timeout: 4000});
  await fake.send({type: 'loop', action: 'stop'}); await settle();
  ok('hits at the playhead flip to cream');

  // ---- Song: choose a chip, paint bars, ⌥ empties, Make unique.
  await page.clickOn('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(2)'); await sleep(700);
  assert.equal((await machine()).mode, 'song');
  assert.ok(await read(`!!document.querySelector('.dm-bars')`), 'the Song view');
  await read(`[...document.querySelectorAll('.dm-chips .dm-block')].find(b => b.textContent === 'A1').click(), true`); await sleep(150);
  const b0 = await page.box('[data-bar="0"]'), b3 = await page.box('[data-bar="3"]');
  await page.mouse('mouseMoved', b0.x, b0.y); await page.mouse('mousePressed', b0.x, b0.y);
  for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', b0.x + (b3.x - b0.x) * i / 6, b0.y, {held: true}); await sleep(30); }
  await page.mouse('mouseReleased', b3.x, b3.y); await settle();
  assert.deepEqual((await machine()).chain, [0, 0, 0, 0], 'a drag paints four bars with A1');
  await read(`[...document.querySelectorAll('.dm-chips .dm-block')].find(b => b.textContent === 'A2').click(), true`); await sleep(150);
  await page.clickOn('[data-bar="2"]'); await settle();
  assert.deepEqual((await machine()).chain, [0, 0, 1, 0]);
  const b2 = await page.box('[data-bar="2"]');
  await page.click(b2.x, b2.y, 1); await settle();
  assert.deepEqual((await machine()).chain, [0, 0, null, 0], '⌥-click empties a bar');
  await page.clickOn('[data-bar="1"]'); await settle();
  assert.deepEqual((await machine()).chain, [0, 1, null, 0]);
  // A right-click chooses a bar without painting it.
  await read(`(b => b.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true})))(document.querySelector('[data-bar="3"]')), true`); await settle();
  assert.deepEqual((await machine()).chain, [0, 1, null, 0], 'a right-click paints nothing');
  assert.match(await read(`document.querySelector('.dm-inspector .t18').textContent`), /^Bar 4/);
  await read(`[...document.querySelectorAll('.dm-inspector [data-kit=key]')].find(b => b.textContent === 'Make unique').click(), true`); await settle();
  const chain = (await machine()).chain;
  assert.ok(chain[3] !== 0 && chain[0] === 0, 'Make unique gives bar 4 its own copy: ' + J(chain));
  await page.key('z', 4); await settle();
  assert.equal((await machine()).chain[3], 0, '⌘Z takes it back');
  ok('Song: a chip chosen, bars painted by click and drag, ⌥ empties, Make unique forks, ⌘Z');
  await page.clickOn('#side-panel [aria-label="Drums pages"] > [role=radio]:nth-child(1)'); await sleep(700);

  // ---- Floating: the same panel in panel.html, wide, with Put back; its keys play pads.
  await read(`__vizi.sidePanel.popOut()`); await sleep(200);
  await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
  await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm .dm-grid')`, {what: 'the floating drum machine'});
  assert.equal(await read(`document.querySelector('.dm').classList.contains('wide')`), true, 'the floating window\'s wide layout');
  assert.ok(await read(`!!document.getElementById('side-panel-put-back') && !document.getElementById('side-panel-pop-out')`), 'Put back, not Pop out');
  assert.equal(await read(`document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Bank"] > [role=radio]').length`), 8);
  const fh = (await fake.messages('drumHit')).length;
  await page.key('a', 0, 40); await page.key('w', 0, 40);
  for (let i = 0; i < 40 && (await fake.messages('drumHit')).length < fh + 2; i++) await sleep(100);
  assert.deepEqual((await fake.messages('drumHit')).slice(fh).map(m => m.pad), [36, 37], 'keys play pads in the floating window');
  await drag([0, 0], [0, 2], {mods: ALT});
  assert.deepEqual(await at(0, 0), [0, 1, 2], 'and ⌥-drag paints');
  await page.key('z', 4); await settle();
  assert.deepEqual(await at(0, 0), [], '⌘Z in the floating window undoes through the engine');
  ok('the floating window mounts the same panel (wide, Put back); keys play pads; paint and ⌘Z work there');

  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS drum panel: ⌥ paint, one-gesture undo, inspector, clipboard, keys to pads, cued switch, song, floating');
