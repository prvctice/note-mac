// The drum grid as a step sequencer (src/ui/drum-machine.ts: a drag must not just add notes), on
// the real desktop page and the fake desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no
// sound, no mic. Each check runs on its own and all failures are reported.
//   1. A drag from an empty step adds nothing: it draws a flat rectangle and selects the hits inside it (⇧ adds).
//   2. ⌥-drag paints (on or off by the first cell), as one gesture; only its first cell sounds.
//   3. A click on an empty step adds it, selects it and sounds it once (drumHit, that pad, the step's velocity); a click
//      on a hit selects it and sounds it without removing it, and so does a slow second click on the selected hit; only
//      a double-click (the platform's click count) removes it; a double-click on an empty step leaves one step; ⌘-click
//      toggles a hit in or out; a muted voice stays silent.
//   4. A click on a row's name sounds that voice.
//   5. Delete removes the selection; ⌘Z brings it all back in one step.
//   6. Dragging a selected hit moves the whole selection (snapped to steps, across rows) with a ghost where it lands;
//      ⌘Z takes the move back whole; ⌥ and an arrow move it a step.
//   7. The inspector edits every selected step at once and says "4 steps selected".
//   8. Esc, or a click on the panel's empty space, lets the selection go.
//   9. ⌘C ⌘V and ⌘D work on a selection across rows.
//  10. The floating window behaves the same.
//   node tests/desktop-ui/drums-grid.mjs        (needs a build: npm run build)
//   DRUMS_GRID_STILLS=<dir> also writes grid-rectangle.png (a rectangle being drawn) and grid-four-selected.png.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const failures = [];
const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
const STILLS = process.env.DRUMS_GRID_STILLS ? resolve(process.env.DRUMS_GRID_STILLS) : null;
if (STILLS) mkdirSync(STILLS, {recursive: true});
const check = async (name, fn) => {
  if (only && !only.some(o => name.startsWith(o + '.'))) return;
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
const META = 4, ALT = 1, SHIFT = 8;
const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  // The body scrolls (the Faceplate's flow rows): a control under the fold is scrolled into view before it is pressed.
  const shownBox = async sel => { await page.eval(`document.querySelector(${JSON.stringify(sel)})?.scrollIntoView({block: 'nearest'}), true`); await sleep(50); return page.box(sel); };
  const machine = () => read(`NoteDesktop.snapshot().drums?.machine ?? null`);
  const lane = async (voice, slot = 0) => ((await machine())?.patterns.find(p => p.slot === slot)?.lanes[voice]?.steps || []);
  const at = async (voice, slot = 0) => (await lane(voice, slot)).map(s => s.at);
  const edit = (e, gesture = null) => fake.send({type: 'drum', edit: e, gesture});
  const settle = () => sleep(350);
  const cell = (v, c) => page.box(`#dm-cell-${v}-${c}`);
  const selection = () => read(`__drumsPanel.ui.selection`);
  const hits = async () => (await fake.messages('drumHit')).length;
  const hitsSince = async n => (await fake.messages('drumHit')).slice(n);
  const shoot = async name => {
    if (!STILLS) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    const file = resolve(STILLS, name); writeFileSync(file, Buffer.from(data, 'base64')); console.log('still', file);
  };
  /** A drag from one cell to another, in steps; `before` runs with the button still down at the end. */
  const drag = async (from, to, {mods = 0, before = null} = {}) => {
    const a = await cell(...from), b = await cell(...to);
    await page.mouse('mouseMoved', a.x, a.y); await page.mouse('mousePressed', a.x, a.y, {modifiers: mods});
    for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', a.x + (b.x - a.x) * i / 6, a.y + (b.y - a.y) * i / 6, {held: true, modifiers: mods}); await sleep(25); }
    if (before) await before();
    await page.mouse('mouseReleased', b.x, b.y, {modifiers: mods});
    await settle();
  };
  const clickCell = async (v, c, mods = 0) => { const b = await cell(v, c); await page.click(b.x, b.y, mods); await sleep(250); };
  /** A double-click as the platform makes one: the second press carries click count 2 (MouseEvent.detail). */
  const doubleClickCell = async (v, c) => {
    const b = await cell(v, c);
    await page.mouse('mouseMoved', b.x, b.y);
    await page.mouse('mousePressed', b.x, b.y); await page.mouse('mouseReleased', b.x, b.y); await sleep(60);
    await page.mouse('mousePressed', b.x, b.y, {clickCount: 2}); await page.mouse('mouseReleased', b.x, b.y, {clickCount: 2});
    await sleep(300);
  };
  const clear = async (...voices) => { for (const voice of voices) await edit({kind: 'clearVoice', pattern: 0, voice}); await settle(); };
  const escape = async () => { await page.key('Escape'); await sleep(150); };
  /** A point in the gap under row `v` (Clap: the family gap before Closed hat), over step 3. */
  const gap = async v => { const a = await cell(v, 3), b = await cell(v + 1, 3); return {x: a.x, y: Math.round((a.y + b.y) / 2)}; };

  await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(600);
  await page.clickOn('#drums-toggle');
  await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid')`, {what: 'the drum machine in the panel'}); await sleep(700);

  await check('1. a drag adds nothing: it draws a rectangle and selects the hits inside it', async () => {
    await clear(0, 2, 3, 4);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [4, 5, 6, 7], on: true});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [5, 9], on: true}); await settle();
    const sent = (await fake.messages('drum')).length, h = await hits();
    let mid = null;
    await drag([1, 3], [3, 6], {before: async () => {
      mid = await read(`(() => { const m = document.querySelector('.dm-marquee'); if (!m) return null; const r = m.getBoundingClientRect(), s = getComputedStyle(m);
        return {w: r.width, h: r.height, border: s.borderTopStyle + ' ' + s.borderTopWidth, shadow: s.boxShadow, sel: __drumsPanel.ui.selection}; })()`);
      await shoot('grid-rectangle.png');
    }});
    assert.ok(mid && mid.w > 40 && mid.h > 40, 'a rectangle shows while dragging: ' + J(mid));
    assert.equal(mid.shadow, 'none', 'flat: no glow');
    assert.deepEqual(mid.sel, [{voice: 2, steps: [4, 5, 6]}, {voice: 3, steps: [5]}], 'it selects as it sweeps');
    assert.equal(await read(`!!document.querySelector('.dm-marquee')`), false, 'the rectangle goes on release');
    assert.deepEqual(await selection(), [{voice: 2, steps: [4, 5, 6]}, {voice: 3, steps: [5]}], 'the hits inside are selected');
    assert.equal((await fake.messages('drum')).length, sent, 'no edit at all');
    assert.equal(await hits(), h, 'sweeping sounds nothing');
    assert.deepEqual(await at(1), [], 'nothing painted on Rim');
    assert.equal(await read(`document.querySelectorAll('.dm-sel').length`), 4, 'four outlines');
    // ⇧ adds a second rectangle's hits.
    await drag([3, 8], [3, 10], {mods: SHIFT});
    assert.deepEqual(await selection(), [{voice: 2, steps: [4, 5, 6]}, {voice: 3, steps: [5, 9]}], '⇧-drag adds to the selection');
    // From between the steps, too (the gap between Clap and Closed hat): the grid's whole area starts a rectangle.
    const a = await gap(3), b = await cell(3, 10);
    assert.equal(await read(`document.elementFromPoint(${a.x}, ${a.y})?.className`), 'dm-grid-area', 'the gap is the grid\'s');
    await page.mouse('mouseMoved', a.x, a.y); await page.mouse('mousePressed', a.x, a.y);
    for (let i = 1; i <= 5; i++) { await page.mouse('mouseMoved', a.x + (b.x - a.x) * i / 5, a.y + (b.y - a.y) * i / 5, {held: true}); await sleep(25); }
    await page.mouse('mouseReleased', b.x, b.y); await settle();
    assert.deepEqual(await selection(), [{voice: 3, steps: [5, 9]}], 'a rectangle from between two rows');
  });

  await check('2. ⌥-drag paints, as one gesture; only its first cell sounds', async () => {
    await clear(0); await escape();
    const sent = (await fake.messages('drum')).length, h = await hits();
    await drag([0, 0], [0, 3], {mods: ALT});
    assert.deepEqual(await at(0), [0, 1, 2, 3], '⌥-drag painted the four steps it crossed');
    const paints = (await fake.messages('drum')).slice(sent).filter(m => m.edit.kind === 'paint');
    assert.ok(paints.length === 4 && paints.every(m => m.edit.on && m.gesture === paints[0].gesture && m.gesture != null), 'one gesture: ' + J(paints.map(m => m.gesture)));
    const pads = await hitsSince(h);
    assert.deepEqual(pads.map(m => m.pad), [36], 'only the first cell sounds: ' + J(pads));
    await page.key('z', META); await settle();
    assert.deepEqual(await at(0), [], '⌘Z takes the whole stroke back');
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [0, 1, 2, 3, 6, 7], on: true}); await settle();
    await drag([0, 1], [0, 3], {mods: ALT});
    assert.deepEqual(await at(0), [0, 6, 7], '⌥-drag from a hit erases what it crosses');
    assert.match(await read(`document.querySelector('[data-sec="side"] .dm-lines')?.textContent ?? ''`), /⌥ drag to paint/, 'the inspector says how to paint');
  });

  await check('3. a click adds and sounds once; a click on a hit, again or not, selects and sounds it; only a double-click removes it', async () => {
    await clear(2);
    await escape();
    const h = await hits();
    await clickCell(2, 9);
    assert.deepEqual(await at(2), [9], 'the click added the step');
    assert.deepEqual(await selection(), [{voice: 2, steps: [9]}], 'and selected it');
    const pads = await hitsSince(h);
    assert.equal(pads.length, 1, 'exactly one audition: ' + J(pads));
    assert.equal(pads[0].pad, 38, 'the snare');
    assert.equal(pads[0].velocity, (await lane(2))[0].velocity, 'at the step\'s velocity');
    assert.equal(pads[0].erase, false);
    await edit({kind: 'setSteps', pattern: 0, voice: 2, steps: [9], change: {velocity: 0.5}});
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [3], on: true}); await settle();
    const h2 = await hits();
    await clickCell(2, 3); await sleep(300);
    assert.deepEqual(await at(2), [3, 9], 'a click on a hit does not remove it');
    assert.deepEqual(await selection(), [{voice: 2, steps: [3]}], 'it selects it');
    await clickCell(2, 9);
    const heard = await hitsSince(h2);
    assert.deepEqual(heard.map(m => [m.pad, m.velocity]), [[38, (await lane(2)).find(s => s.at === 3).velocity], [38, 0.5]], 'selecting a hit sounds it at its velocity');
    // A slow second click on the selected hit: it stays, selected, and sounds again.
    await sleep(500);
    const h3a = await hits();
    await clickCell(2, 9);
    assert.deepEqual(await at(2), [3, 9], 'a slow second click on the selected hit keeps it');
    assert.deepEqual(await selection(), [{voice: 2, steps: [9]}], 'still selected');
    assert.deepEqual((await hitsSince(h3a)).map(m => [m.pad, m.velocity]), [[38, 0.5]], 'and sounds it again');
    // Only a double-click removes a hit.
    await sleep(500);
    await doubleClickCell(2, 9);
    assert.deepEqual(await at(2), [3], 'a double-click on a hit removes it');
    assert.equal(await selection(), null);
    await sleep(500);
    await doubleClickCell(2, 3);
    assert.deepEqual(await at(2), [], 'a double-click on an unselected hit removes it too');
    // A double-click on an empty step leaves one step there.
    await sleep(500);
    await doubleClickCell(2, 11);
    assert.deepEqual(await at(2), [11], 'a double-click on an empty step leaves one step');
    await clear(2);
    // ⌘-click toggles one hit in and out.
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [1, 3, 5], on: true}); await settle();
    await clickCell(2, 1); await clickCell(2, 5, META);
    assert.deepEqual(await selection(), [{voice: 2, steps: [1, 5]}], '⌘-click adds a hit');
    await clickCell(2, 1, META);
    assert.deepEqual(await selection(), [{voice: 2, steps: [5]}], '⌘-click takes one out');
    // A muted voice: the step goes in, silently.
    await edit({kind: 'setVoice', voice: 2, change: {mute: true}}); await settle();
    const h3 = await hits();
    await clickCell(2, 12);
    assert.deepEqual(await at(2), [1, 3, 5, 12], 'added on a muted voice');
    assert.equal(await hits(), h3, 'a muted voice is not heard');
    await edit({kind: 'setVoice', voice: 2, change: {mute: false}}); await settle();
  });

  await check('4. a click on a row\'s name sounds it', async () => {
    const h = await hits();
    await read(`[...document.querySelectorAll('.dm-vname')][4].click(), true`); await sleep(200);
    assert.deepEqual((await hitsSince(h)).map(m => m.pad), [42], 'Closed hat sounds');
  });

  await check('5. Delete removes the selection; ⌘Z brings it back in one step', async () => {
    await clear(2, 3);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [0, 2, 4], on: true});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [2, 6], on: true}); await settle();
    await drag([2, 1], [3, 4]);
    assert.deepEqual(await selection(), [{voice: 2, steps: [2, 4]}, {voice: 3, steps: [2]}]);
    await page.key('Delete'); await settle();
    assert.deepEqual([await at(2), await at(3)], [[0], [6]], 'the three selected hits are gone');
    assert.equal(await selection(), null);
    await page.key('z', META); await settle();
    assert.deepEqual([await at(2), await at(3)], [[0, 2, 4], [2, 6]], '⌘Z brings all three back at once');
    // Backspace too, with focus on an inspector knob.
    await clickCell(3, 6);
    await read(`document.querySelector('.dm-step-parts .dm-knob').focus(), true`);
    await page.key('Backspace'); await settle();
    assert.deepEqual(await at(3), [2], 'Backspace removes it from the inspector too');
  });

  await check('6. dragging a selected hit moves the selection, with a ghost; ⌘Z; ⌥ arrows', async () => {
    await clear(2, 3, 4);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [0, 1], on: true});
    await edit({kind: 'setSteps', pattern: 0, voice: 2, steps: [1], change: {probability: 40}});
    await edit({kind: 'paint', pattern: 0, voice: 4, steps: [8], on: true}); await settle();
    await drag([2, 0], [2, 1]);
    assert.deepEqual(await selection(), [{voice: 2, steps: [0, 1]}]);
    let ghosts = 0;
    const sent = (await fake.messages('drum')).length;
    await drag([2, 1], [3, 4], {before: async () => { ghosts = await read(`document.querySelectorAll('.dm-move-ghost').length`); }});
    assert.equal(ghosts, 2, 'a ghost for each step where it lands');
    assert.deepEqual([await at(2), await at(3)], [[], [3, 4]], 'both steps moved three along and a row down');
    assert.equal((await lane(3)).find(s => s.at === 4).probability, 40, 'with their own settings');
    const moves = (await fake.messages('drum')).slice(sent);
    assert.ok(moves.length && moves.every(m => m.gesture === moves[0].gesture), 'one gesture');
    assert.deepEqual(await selection(), [{voice: 3, steps: [3, 4]}], 'the selection moved with them');
    assert.equal(await read(`document.querySelectorAll('.dm-move-ghost').length`), 0, 'the ghosts go');
    await page.key('z', META); await settle();
    assert.deepEqual([await at(2), await at(3)], [[0, 1], []], '⌘Z takes the move back whole');
    // ⌥ and an arrow: a step along, a row down.
    await drag([2, 0], [2, 1]);
    await page.key('ArrowRight', ALT); await settle();
    assert.deepEqual(await at(2), [1, 2], '⌥→ a step along');
    await page.key('ArrowDown', ALT); await settle();
    assert.deepEqual([await at(2), await at(3)], [[], [1, 2]], '⌥↓ a row down');
    assert.deepEqual(await at(4), [8], 'the hat stays');
  });

  await check('7. the inspector edits every selected step: "4 steps selected"', async () => {
    await clear(2, 3);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [4, 6], on: true});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [4, 6], on: true}); await settle();
    await drag([2, 3], [3, 7]);
    assert.deepEqual(await read(`[...document.querySelectorAll('[data-sec="side"] .t18')].map(t => t.textContent)`), ['Snare', '4 steps selected']);
    await shoot('grid-four-selected.png');
    const knob = async label => shownBox(`.dm-step-parts .dm-knob[aria-label="${label}"]`);
    const turn = async (label, dy) => {
      const k = await knob(label);
      await page.mouse('mouseMoved', k.x, k.y); await page.mouse('mousePressed', k.x, k.y);
      for (let i = 1; i <= 5; i++) { await page.mouse('mouseMoved', k.x, k.y + dy * i / 5, {held: true}); await sleep(25); }
      await page.mouse('mouseReleased', k.x, k.y + dy); await settle();
    };
    await turn('Velocity', 40);
    const all = [...await lane(2), ...await lane(3)];
    assert.ok(all.length === 4 && all.every(s => s.velocity < 0.8 && s.velocity === all[0].velocity), 'Velocity sets all four: ' + J(all.map(s => s.velocity)));
    await turn('Chance', 30);
    const all2 = [...await lane(2), ...await lane(3)];
    assert.ok(all2.every(s => s.probability < 100 && s.probability === all2[0].probability), 'Chance sets all four: ' + J(all2.map(s => s.probability)));
    await read(`document.querySelector('.dm-step-parts [data-kit=picker][aria-label^="Ratchet"]').click(), true`); await sleep(200);
    await read(`[...document.querySelectorAll('[role=menu][aria-label="Ratchet"] [role=menuitemradio]')].find(b => b.textContent === '3 hits').click(), true`); await settle();
    assert.ok([...await lane(2), ...await lane(3)].every(s => s.ratchet === 3), 'Ratchet sets all four');
    await read(`document.querySelector('[data-sec="side"] .dm-step [data-kit=picker][aria-label^="Condition"]').click(), true`); await sleep(200);
    await read(`[...document.querySelectorAll('[role=menu][aria-label="Condition"] [role=menuitemradio]')].find(b => b.textContent === '1st of 2').click(), true`); await settle();
    assert.ok([...await lane(2), ...await lane(3)].every(s => J(s.condition) === J({kind: 'ratio', a: 1, b: 2})), 'Condition sets all four');
    // The display reads the selection out (its words as text), once nothing is touched.
    await page.mouse('mouseMoved', 5, 5); await read(`document.activeElement?.blur(), true`); await sleep(150);
    assert.match(await read(`document.getElementById('side-panel-status').textContent`), /4 steps Snare, Clap, velocity \d+%/);
    // ⌘Z takes a knob turn back on all four at once.
    await page.key('z', META); await settle(); await page.key('z', META); await settle();
    assert.ok([...await lane(2), ...await lane(3)].every(s => (s.ratchet ?? 1) === 1), '⌘Z undoes each edit on every step at once');
  });

  await check('8. Esc, or a click on the panel\'s empty space, lets the selection go', async () => {
    await clear(2, 3);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [4, 6], on: true});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [4, 6], on: true}); await settle();
    await drag([2, 3], [3, 7]);
    assert.ok(await selection());
    await escape();
    assert.equal(await selection(), null, 'Esc');
    await drag([2, 3], [3, 7]);
    assert.ok(await selection());
    // Under the glyph key, above the inspector: empty space.
    await page.mouse('mouseMoved', 5, 5); await sleep(150);
    const g = await shownBox('[data-sec="side"] > .dm-rule');
    assert.equal(await read(`document.elementFromPoint(${g.x}, ${g.y - 8})?.className`), 'dm-page', 'nothing there but the panel\'s page');
    await page.click(g.x, g.y - 8); await sleep(200);
    assert.equal(await selection(), null, 'a click on empty space');
    await drag([2, 3], [3, 7]);
    const sent = (await fake.messages('drum')).length;
    const between = await gap(3); await page.click(between.x, between.y); await sleep(200);
    assert.equal(await selection(), null, 'a click between the rows');
    assert.equal((await fake.messages('drum')).length, sent, 'which adds nothing');
  });

  await check('9. ⌘C ⌘V and ⌘D on a selection across rows', async () => {
    await clear(2, 3);
    await edit({kind: 'paint', pattern: 0, voice: 2, steps: [0, 1], on: true});
    await edit({kind: 'paint', pattern: 0, voice: 3, steps: [1], on: true}); await settle();
    await drag([2, 0], [3, 1]);
    await page.key('d', META); await settle();
    assert.deepEqual([await at(2), await at(3)], [[0, 1, 2, 3], [1, 3]], '⌘D: again, flush after, on both rows');
    assert.deepEqual(await selection(), [{voice: 2, steps: [2, 3]}, {voice: 3, steps: [3]}]);
    await page.key('c', META);
    await clickCell(2, 8);
    await page.key('v', META); await settle();
    assert.deepEqual([await at(2), await at(3)], [[0, 1, 2, 3, 8, 9], [1, 3, 9]], '⌘V pastes both rows from the clicked step');
    // What does not fit changes nothing and says so, as in the Tracks.
    const saysNoRoom = (text, what) => page.waitFor(`[...document.querySelectorAll('.dm, .kit-toast, [role=status], [role=alert]')].some(e => e.textContent.includes(${J(text)}))`, {timeout: 3000, what});
    await clear(2, 3); await edit({kind: 'paint', pattern: 0, voice: 2, steps: [15], on: true}); await settle();
    await clickCell(2, 15); await page.key('v', META);
    await saysNoRoom('Not enough room for the notes', 'a paste past the end'); await settle();
    assert.deepEqual(await at(2), [15], 'a paste past the end changes nothing');
    await escape(); await clickCell(2, 15); await page.key('d', META);
    await saysNoRoom('No room after the notes', 'a duplicate past the end'); await settle();
    assert.deepEqual(await at(2), [15], 'nor does a duplicate');
  });

  await check('9b. ⌘A selects every step; ⌘X cuts them in one step', async () => {
    await clear(2, 3); await edit({kind: 'paint', pattern: 0, voice: 2, steps: [0, 1], on: true}); await settle();
    await clickCell(2, 0); await page.key('a', META); await sleep(200);
    assert.deepEqual((await selection()).find(r => r.voice === 2)?.steps, [0, 1]);
    await escape(); await drag([2, 4], [2, 0]);
    await page.key('x', META); await settle();
    assert.deepEqual(await at(2), [], 'cut');
    await page.key('z', META); await settle();
    assert.deepEqual(await at(2), [0, 1], 'one ⌘Z brings both back');
    await clickCell(2, 8); await page.key('v', META); await settle();
    assert.deepEqual(await at(2), [0, 1, 8, 9], 'and they paste');
  });

  await check('10. the floating window behaves the same', async () => {
    await clear(0, 2, 3);
    await read(`__vizi.sidePanel.popOut()`); await sleep(200);
    await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm .dm-grid')`, {what: 'the floating drum machine'});
    await sleep(600);
    const h = await hits();
    await clickCell(0, 2);
    for (let i = 0; i < 40 && !(await at(0)).length; i++) await sleep(100);
    assert.deepEqual(await at(0), [2], 'a click adds');
    assert.deepEqual((await hitsSince(h)).map(m => m.pad), [36], 'and sounds once');
    await edit({kind: 'paint', pattern: 0, voice: 0, steps: [4, 5], on: true}); await settle();
    const sent = (await fake.messages('drum')).length;
    await drag([0, 3], [1, 6]);
    assert.equal((await fake.messages('drum')).length, sent, 'a drag edits nothing');
    assert.deepEqual(await selection(), [{voice: 0, steps: [4, 5]}], 'it selects');
    await drag([0, 4], [0, 7]);
    assert.deepEqual(await at(0), [2, 7, 8], 'a selected hit drags the selection along');
    await page.key('Delete'); await settle();
    assert.deepEqual(await at(0), [2], 'Delete');
    await page.key('z', META); await settle();
    assert.deepEqual(await at(0), [2, 7, 8], '⌘Z through the engine');
    await drag([0, 0], [0, 1], {mods: ALT});
    assert.deepEqual(await at(0), [0, 1, 2, 7, 8], '⌥-drag paints');
  });

  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
if (failures.length) { console.log('FAIL drum grid: ' + failures.join('; ')); process.exit(1); }
console.log('PASS drum grid: a drag selects, ⌥-drag paints, clicks add and sound, Delete, move, the inspector on many, Esc, clipboard, floating');
