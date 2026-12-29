// The Mixer's racks on screen (src/ui/panels/mixer-rack.ts) on the real desktop page and
// the fake desktop host (tests/lib/fake-desktop.mjs answers every rack command): muted headless Chrome, no app window,
// no sound. The real page sizes (tests/lib/page-sizes.mjs).
//   - Pages: Mix | Effects in the head; Effects shows the strips' list and the chosen rack, Mix the strips; remembered.
//   - Mix page, room enough (the 1728×1117 window): the chosen strip's slim rack under the strips; it follows the strip
//     used; Add from the Menu; a knob's drag is one gesture (one undo step) and its read-out moves; a press on the name
//     key switches it off and on; a drag by the name key reorders; ⋯ opens the rest and Remove; right-click Move up.
//   - Saved chains: load a shipped chain from the picker; Save as… names one in place and it is listed; Clear.
//   - Limits: Add is off at eight; a refusal (the strip's budget) is said on the display in the engine's words.
//   - Every redraw is the state's: an undo (the loop's) takes an Add back on screen.
//   - Master and Drums racks on the Effects page.
//   - Short (1440×900 window, Tracks band open): the Mix page is the strips only, no slim rack; the Effects page works.
//   - Popped out: the Effects page in the Mixer's own window adds to the same rack.
//   node tests/desktop-ui/mixer-rack.mjs     (needs the TypeScript build)
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {pageOf} from '../lib/page-sizes.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
const T0 = {kind: 'track', track: 0}, T1 = {kind: 'track', track: 1};
const SONG = {version: 6, length: 16, tracks: 3, muted: [false, false, false], soloed: [false, false, false], quantize: [0, 0, 0],
  instruments: ['note-electric-piano', 'note-organ', 'note-bells'], names: ['Keys', 'Organ', 'Bells'],
  layers: [{track: 0, notes: [{id: 1, beat: 0, duration: 1, midi: 60, velocity: .7}]}, {track: 1, notes: [{id: 2, beat: 0, duration: 1, midi: 48, velocity: .7}]},
    {track: 2, notes: [{id: 3, beat: 0, duration: 1, midi: 72, velocity: .7}]}]};

function kit(page, fake) {
  const read = e => page.eval(e);
  const strip = (s, which) => s.strips.find(x => x.strip.kind === which.kind && (which.kind !== 'track' || x.strip.track === which.track));
  const units = (which = T0) => read(`NoteDesktop.snapshot().racks`).then(s => strip(s, which).units);
  const rack = action => read(`NoteDesktop.rack(${J(action)})`);
  const toPage = async id => {
    await read(`[...document.querySelectorAll('#side-panel .kit-shell > .head [role=radio]')].forEach(b => b.dataset.t = b.textContent.trim().toLowerCase()), true`);
    await page.clickOn(`#side-panel .kit-shell > .head [role=radio][data-t=${id}]`);
    await page.waitFor(`document.querySelector('#side-panel .mx-page')?.dataset.page === ${J(id)}`, {what: 'the ' + id + ' page'});
    await sleep(300);
  };
  const menuPick = async label => { const sel = `.kit-pop .menu-row[data-label=${J(label)}]`; await page.waitFor(`!!document.querySelector(${J(sel)})`, {what: 'the Menu row ' + label}); await page.clickOn(sel); await sleep(250); };
  const shown = sel => read(`(e => !!e && e.getClientRects().length > 0 && !e.closest('[hidden]'))(document.querySelector(${J(sel)}))`);
  const hint = () => read(`document.querySelector('#side-panel .kit-display').textContent`);
  const drag = async (sel, dx, dy, steps = 8) => {
    const b = await page.box(sel); if (!b) throw Error('nothing to drag: ' + sel);
    await page.mouse('mouseMoved', b.x, b.y); await page.mouse('mousePressed', b.x, b.y);
    for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', b.x + dx * i / steps, b.y + dy * i / steps, {held: true}); await sleep(25); }
    await page.mouse('mouseReleased', b.x + dx, b.y + dy); await sleep(400);
  };
  return {read, units, rack, toPage, menuPick, shown, hint, drag, fake};
}

// ===== Room enough: the 1728×1117 window.
{
  const P = pageOf('1728x1117');
  await withDesktopPage(async ({page, fake, errors, launched}) => {
    const {read, units, rack, toPage, menuPick, shown, hint, drag} = kit(page, fake);
    await fake.set({loop: SONG}); await sleep(800);
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(800);

    // ---- Pages.
    await toPage('effects');
    assert.ok(await shown('#side-panel .rk-big'), 'the Effects page shows the racks');
    assert.ok(!(await shown('#side-panel .mx-strips')), 'and not the strips');
    assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .rk-strips .kit-row')].map(r => r.dataset.strip)`), ['track0', 'track1', 'track2', 'master'], 'the strips listed (no drums yet)');
    await toPage('mix');
    assert.ok(await shown('#side-panel .mx-strips'), 'the Mix page shows the strips');
    await toPage('effects');
    await read(`__vizi.sidePanel.close('mixer'), true`); await sleep(400);
    await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(800);
    assert.equal(await read(`document.querySelector('#side-panel .mx-page').dataset.page`), 'effects', 'the page is remembered');
    await toPage('mix');
    ok('pages: Mix | Effects in the head; Effects lists the strips and shows the rack; the page is remembered');

    // ---- The slim rack follows the strip used; empty, it says so.
    await page.clickOn('#mixer-track1-high'); await sleep(300);
    assert.ok(await shown('#side-panel .rk-slim'), 'the slim rack shows under the strips');
    assert.equal(await read(`document.querySelector('#side-panel .rk-slim .rk-title').textContent`), 'Organ · effects');
    assert.equal(await read(`document.querySelector('#side-panel .rk-slim .rk-empty')?.textContent`), 'No effects on Organ');
    await page.clickOn('#mixer-track0-high'); await sleep(300);
    assert.equal(await read(`document.querySelector('#side-panel .rk-slim .rk-title').textContent`), 'Keys · effects', 'the chosen strip follows the strip used');
    ok('slim rack: under the strips, the strip used last (Keys, then Organ, then Keys), a calm empty line');

    // ---- Add from the Menu.
    await page.clickOn('#side-panel .rk-slim .rk-add');
    await page.waitFor(`!!document.querySelector('.kit-pop .menu-title')`, {what: 'effect groups'});
    assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop .menu-title')].map(t => t.textContent)`),
      ['Level and tone', 'Color', 'Movement', 'Space', 'Shared']);
    await menuPick('Phaser');
    await page.waitFor(`!!document.querySelector('#side-panel .rk-slim .rk-unit[data-unit=phaser]')`, {what: 'the phaser on screen'});
    assert.deepEqual((await units()).map(u => u.type), ['phaser']);
    await page.clickOn('#side-panel .rk-slim .rk-add'); await menuPick('Plate');
    await page.waitFor(`document.querySelectorAll('#side-panel .rk-slim .rk-unit').length === 2`, {what: 'two units'});
    assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit[data-unit=phaser] [data-param]')].map(k => k.dataset.param)`), ['rate', 'depth', 'feedback', 'mix'], 'the phaser\'s four front knobs');
    assert.match(await read(`document.querySelector('#side-panel .mx-strip[data-channel=track0] .mx-lamps').childElementCount + ''`), /^2$/, 'two lamps on the strip\'s head');
    ok('add: the Menu\'s units land at the end, with their front knobs; the strip\'s head shows a lamp each');

    // Alternating empty and populated racks can change the height of the lane during pointerdown.
    for (const ch of ['track1', 'track0']) {
      const selector = '#mixer-' + ch + '-level';
      const b = await page.box(selector + ' .cap');
      const level = () => read(`__vizi.mixer.get('${ch}').level`);
      const before = await level();
      await page.mouse('mouseMoved', b.x, b.y); await page.mouse('mousePressed', b.x, b.y);
      await sleep(120); assert.equal(await level(), before, ch + ' gain unchanged while selecting its rack');
      await page.mouse('mouseReleased', b.x, b.y); await sleep(200);
      assert.equal(await level(), before, ch + ' gain unchanged after release');
    }


    // ---- A knob's drag: one gesture, the read-out moves, one undo takes it back.
    await fake.clearCommands();
    const knob = '#side-panel .rk-slim .rk-unit[data-unit=phaser] [data-param=rate]';
    const before = await read(`document.querySelector(${J(knob)}).getAttribute('aria-valuetext')`);
    await drag(knob + ' .dial', 60, -30, 12);
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units[0].params.find(p => p.key === 'rate').value > 0.6`, {what: 'the rate turned up'});
    const sets = (await fake.commands()).filter(c => c.args?.message?.type === 'rack' && c.args.message.action.kind === 'set');
    assert.ok(sets.length >= 1, 'the drag sent its moves');
    assert.equal(new Set(sets.map(c => c.args.message.gesture)).size, 1, 'one gesture for the whole drag: ' + J(sets.map(c => c.args.message.gesture)));
    assert.ok(sets.length <= 12, 'never more requests than moves: ' + sets.length);
    const after = await read(`document.querySelector(${J(knob)}).getAttribute('aria-valuetext')`);
    assert.notEqual(after, before); assert.match(after, /Hz$/, 'the read-out in the engine\'s words: ' + after);
    await fake.send({type: 'loop', action: 'undo'});
    await page.waitFor(`document.querySelector(${J(knob)}).getAttribute('aria-valuetext') === ${J(before)}`, {what: 'one undo takes the whole drag back, on screen'});
    ok(`knob: a drag is one gesture (${sets.length} sets for 12 moves), its read-out ${before} → ${after}; one undo back`);

    // Shift after a coarse movement must preserve the phaser's rate.
    // Compare normalized travel as the actual displayed rate is logarithmic.
    const dial = await page.box(knob + ' .dial');
    const travel = () => read(`Number(document.querySelector(${J(knob)}).getAttribute('aria-valuenow'))`);
    const rate = () => read("NoteDesktop.snapshot().racks.strips[0].units[0].params.find(p => p.key === 'rate').value");
    const originalRate = await rate();
    await fake.clearCommands();
    await page.mouse('mouseMoved', dial.x, dial.y); await page.mouse('mousePressed', dial.x, dial.y);
    await page.mouse('mouseMoved', dial.x+32, dial.y,{held:true});
    const coarse = await travel();
    await page.mouse('mouseMoved', dial.x+48, dial.y,{held:true, modifiers:8});
    const fine = await travel();
    assert.ok(Math.abs((fine-coarse)-.01)<.002, 'Shift adds 1% of travel after a 20% sweep');
    await page.key('Escape');
    await page.mouse('mouseMoved', dial.x+72, dial.y,{held:true});
    await page.mouse('mouseReleased', dial.x+72, dial.y);
    await sleep(450);
    assert.ok(Math.abs((await rate())-originalRate)<1e-7, 'the rack settled on the original rate');
    assert.equal(await read(`document.querySelector(${J(knob)}).getAttribute('aria-valuetext')`), before);
    const sweep = (await fake.commands()).filter(c=>c.args?.message?.type==='rack' && c.args.message.action.kind==='set');
    assert.ok(sweep.length>=2 && new Set(sweep.map(c=>c.args.message.gesture)).size===1);
    ok('phaser moved continuously through Shift and Esc restored its exact rate in one gesture');

    // ---- Bypass: a press on the name key.
    await page.clickOn('#side-panel .rk-slim .rk-unit[data-unit=phaser] .rk-name');
    await page.waitFor(`document.querySelector('#side-panel .rk-slim .rk-unit[data-unit=phaser]').classList.contains('off')`, {what: 'the phaser shown off'});
    await sleep(300);
    assert.equal((await units())[0].on, false, 'off in the state: ' + J((await fake.commands()).filter(c => c.args?.message?.type === 'rack').slice(-3).map(c => c.args.message.action)));
    assert.equal(await read(`document.querySelector('#side-panel .rk-slim .rk-unit[data-unit=phaser] .kit-knob').classList.contains('off')`), true, 'its knobs read off');
    await page.clickOn('#side-panel .rk-slim .rk-unit[data-unit=phaser] .rk-name');
    await page.waitFor(`!document.querySelector('#side-panel .rk-slim .rk-unit[data-unit=phaser]').classList.contains('off')`, {what: 'and on again'});
    ok('bypass: a press on the name switches the unit off (shown off) and on');

    // ---- Reorder by dragging the name key; right-click Move up.
    await drag('#side-panel .rk-slim .rk-unit[data-unit=plate] .rk-name', 0, -45);
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units.map(u => u.id).join() === 'plate,phaser'`, {what: 'the plate dragged first'});
    await page.waitFor(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit')].map(u => u.dataset.unit).join() === 'plate,phaser'`, {what: 'shown in its new order'});
    assert.equal(await read(`document.querySelector('#side-panel .kit-display').textContent.includes('moving')`), false, 'the display lets the move go');
    const b = await page.box('#side-panel .rk-slim .rk-unit[data-unit=phaser]');
    await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: b.x + 200, y: b.y, button: 'right', buttons: 2, clickCount: 1});
    await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: b.x + 200, y: b.y, button: 'right', buttons: 0, clickCount: 1});
    await menuPick('Move up');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units.map(u => u.id).join() === 'phaser,plate'`, {what: 'Move up from the right-click Menu'});
    ok('reorder: a drag by the name key moves a unit (state and screen); right-click Move up');

    // ---- ⋯: the rest of the unit; Remove.
    await page.clickOn('#side-panel .rk-slim .rk-unit[data-unit=plate] .rk-more');
    await page.waitFor(`!!document.querySelector('.rk-sheet')`, {what: 'the plate\'s sheet'});
    const rest = await read(`[...document.querySelectorAll('.rk-sheet [data-param]')].map(k => k.dataset.param)`);
    const fronts = (await units())[1].params.filter(p => p.front != null).map(p => p.key);
    assert.ok(rest.length > 0 && rest.every(k => !fronts.includes(k)), 'the sheet holds the controls not on the front: ' + rest.join());
    await page.clickOn('.rk-sheet .kit-key.danger');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units.length === 1 && !document.querySelector('.rk-sheet')`, {what: 'Remove from the sheet'});
    assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit')].map(u => u.dataset.unit)`), ['phaser']);
    ok('⋯: the unit\'s other controls; Remove takes it out (state and screen)');

    // ---- Redraw from the state: an undo brings the plate back on screen.
    await fake.send({type: 'loop', action: 'undo'});
    await page.waitFor(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit')].map(u => u.dataset.unit).join() === 'phaser,plate'`, {what: 'the undo drawn'});
    ok('undo: the screen is the state\'s (the removed plate is back)');

    // ---- The knobs a redraw replaces are let go, in a song with no automation too.
    await read(`window.__drawn = [], true`);
    for (let i = 0; i < 12; i++) {
      await rack(i % 2 ? {kind: 'move', strip: T0, from: 0, to: 1} : {kind: 'move', strip: T0, from: 1, to: 0}); await sleep(120);
      await read(`__drawn.push(...[...document.querySelectorAll('#side-panel .rk-slim .kit-knob')].map(k => new WeakRef(k))), true`);
    }
    await sleep(400); await page.send('HeapProfiler.collectGarbage');
    const kept = await read(`__drawn.filter(k => k.deref() && !k.deref().isConnected).length`), drawn = await read(`__drawn.length`);
    assert.ok(drawn > 60 && kept < drawn / 4, `the knobs drawn before go: ${kept} of ${drawn} kept`);
    ok(`redraws: ${kept} of ${drawn} replaced knobs kept`);

    // ---- Saved chains: load a shipped one; save as; clear.
    await page.clickOn('#side-panel .rk-slim .rk-chain'); await menuPick('Phased seventies');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].name === 'Phased seventies'`, {what: 'the chain loaded'});
    await page.waitFor(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit')].map(u => u.dataset.unit).join() === 'preamp,phaser,tone'`, {what: 'its three units on screen: Saturation, Phaser, EQ'});
    // An EQ's face is Low, Mid, High (the engine's front table).
    assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .rk-slim .rk-unit[data-unit=tone] .kit-knob')].map(k => k.querySelector('.lab').textContent)`), ['Low', 'Mid', 'High']);
    assert.match(await read(`document.querySelector('#side-panel .rk-slim .rk-chain').getAttribute('aria-label')`), /Phased seventies$/);
    await page.clickOn('#side-panel .rk-slim .rk-unit:nth-child(2) .rk-name');
    await page.waitFor(`/changed$/.test(document.querySelector('#side-panel .rk-slim .rk-chain').getAttribute('aria-label'))`, {what: 'the picker marks it changed'});
    await page.clickOn('#side-panel .rk-slim .rk-chain'); await menuPick('Save as…');
    await page.waitFor(`document.activeElement?.closest('.rk-chain-name') != null`, {what: 'the name field in place'});
    await read(`document.activeElement.value = 'Keys glow', true`);
    await page.key('Enter');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].name === 'Keys glow'`, {what: 'saved by name'});
    assert.match(await hint(), /Saved/, 'the display says it was saved');
    await page.clickOn('#side-panel .rk-slim .rk-chain');
    await page.waitFor(`!!document.querySelector('.kit-pop .menu-row[data-label="Keys glow"]')`, {what: 'your chain listed after the shipped ones'});
    const rows = await read(`[...document.querySelectorAll('.kit-pop .menu-row')].map(r => r.dataset.label)`);
    assert.ok(rows.indexOf('Keys glow') > rows.indexOf('Master: clean and loud'), 'shipped first, then yours: ' + rows.join(' | '));
    // Saved again: the name offered is free, and a name that is taken is numbered, never written over.
    await menuPick('Save as…');
    await page.waitFor(`document.activeElement?.closest('.rk-chain-name') != null`, {what: 'the name field again'});
    assert.equal(await read(`document.activeElement.value`), 'Keys glow 2');
    await read(`document.activeElement.value = 'Keys glow', true`);
    await page.key('Enter');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].name === 'Keys glow 2'`, {what: 'the second one numbered'});
    assert.match(await hint(), /Saved.*Keys glow 2/);
    assert.deepEqual(await read(`NoteDesktop.snapshot().racks.chains.filter(c => !c.builtin).map(c => c.name)`), ['Keys glow', 'Keys glow 2']);
    await page.clickOn('#side-panel .rk-slim .rk-chain');
    await menuPick('Clear');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units.length === 0 && !!document.querySelector('#side-panel .rk-slim .rk-empty')`, {what: 'cleared'});
    ok('chains: Phased seventies loaded by name; changed marked; Save as… names it in place and lists it after the shipped; Clear');

    // ---- Limits: the strip's budget refused in words; Add off at eight.
    for (let i = 0; i < 4; i++) await rack({kind: 'add', strip: T0, type: 'amp'});
    await page.clickOn('#side-panel .rk-slim .rk-add'); await menuPick('Amp');
    await page.waitFor(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => t.title === 'That is more than one strip can run. Remove one, or use a lighter one.')`, {what: 'the refusal in its words, in a toast'});
    await page.mouse('mouseMoved', 1700, 40); await sleep(300);
    assert.match(await hint(), /more than one strip can run/, 'and on the display once nothing is touched');
    assert.equal((await units()).length, 4, 'nothing added');
    await rack({kind: 'clear', strip: T0});
    for (let i = 0; i < 8; i++) await rack({kind: 'add', strip: T0, type: 'eq'});
    await page.waitFor(`document.querySelector('#side-panel .rk-add').disabled === true`, {what: 'Add off at eight'});
    assert.equal(await read(`document.querySelector('#side-panel .rk-add').title`), 'A strip holds 8 effects');
    // Shown under the strips only whole: all eight units in the rack's box, none cut by the body.
    // Eight under the strips: whole rows only, the rest in the list's own scroll with its More tab.
    await page.waitFor(`document.querySelectorAll('#side-panel .rk-slim .rk-unit').length === 8`, {what: 'eight on screen'});
    const list = await read(`(() => { const l = document.querySelector('#side-panel .rk-slim .rk-list'), r = l.getBoundingClientRect(), b = document.querySelector('#side-panel .kit-shell > .body').getBoundingClientRect();
      const inView = [...l.querySelectorAll('.rk-unit')].map(u => u.getBoundingClientRect()).filter(u => u.top < r.bottom - (l.classList.contains('scrolls') ? 20 : 0) - 1 && u.bottom > r.top);   // (the rest is clipped under the More tab)
      return {cut: inView.filter(u => u.bottom > r.bottom - (l.classList.contains('scrolls') ? 20 : 0) + 1).length, shown: inView.length, scrolls: l.classList.contains('scrolls'), more: !l.querySelector('.kit-more')?.hidden, inBody: r.bottom <= b.bottom + 1}; })()`);
    assert.equal(list.cut, 0, 'no row cut: ' + J(list)); assert.ok(list.inBody, 'the list inside the body');
    if (list.scrolls) assert.ok(list.more && list.shown >= 2, 'the rest behind its More tab, at least two rows shown: ' + J(list));
    await rack({kind: 'clear', strip: T0});
    ok('limits: a fifth Amp over the strip\'s budget refused in the engine\'s words on the display; Add off at eight (its title says why); the slim rack only whole');

    // ---- Master and Drums on the Effects page.
    for (const s of [0, 4]) await read(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: 0, step: ${s}})`);
    await toPage('effects');
    await page.waitFor(`!!document.querySelector('#side-panel .rk-strips .kit-row[data-strip=drums]')`, {what: 'Drums listed once the song has drums'});
    await page.clickOn('#side-panel .rk-strips .kit-row[data-strip=master] .main');
    await page.waitFor(`document.querySelector('#side-panel .rk-strips .kit-row[data-strip=master]').classList.contains('lit')`, {what: 'Master chosen'});
    await page.clickOn('#side-panel .rk-big .rk-chain');
    assert.equal(await read(`document.querySelector('.kit-pop .menu-row[data-label]')?.dataset.label`), 'Master: gentle');
    await menuPick('Master: gentle');
    const comp = '#side-panel .rk-big .rk-unit[data-unit=compressor]';
    await page.waitFor(`!!document.querySelector('${comp} [data-param=threshold_db]')`, {what: 'compressor threshold on the face'});
    assert.deepEqual(await read(`[...document.querySelectorAll('${comp} [data-param]')].map(e => e.dataset.param)`),
      ['threshold_db', 'ratio', 'attack', 'release']);
    await fake.set({signal: {peak: -12, shape: 'low', rackReductionsDb: [...Array.from({length: ENGINE_TRACK_COUNT + 1}, () => []), [1.4]]}});
    await page.waitFor(`document.querySelector('${comp} .rk-cut-value')?.textContent === '−1.4 dB'`, {what: 'gain reduction on the Master compressor'});
    await fake.set({signal: null});
    await page.clickOn(comp + ' .rk-more');
    await page.waitFor(`!!document.querySelector('.rk-sheet [data-param=makeup_db]')`, {what: 'makeup gain remains available'});
    await page.key('Escape');
    await page.clickOn('#side-panel .rk-big .rk-chain'); await menuPick('Master: tape glue');
    await page.waitFor(`[...document.querySelectorAll('#side-panel .rk-big .rk-unit')].map(u => u.dataset.unit).join() === 'compressor,tape,limiter'`, {what: 'Master: tape glue on screen (no flat EQ)'});
    assert.equal(await read(`!!document.querySelector('#side-panel .rk-big .rk-unit[data-unit=tape] [data-param=hiss]')`), false, 'tape hiss is not on the front');
    assert.match(await hint(), /Master/, 'the display shows Master');
    await page.clickOn('#side-panel .rk-strips .kit-row[data-strip=drums] .main');
    await page.clickOn('#side-panel .rk-big .rk-add'); await menuPick('Saturation');
    await page.waitFor(`!!document.querySelector('#side-panel .rk-big .rk-unit[data-unit=saturation]')`, {what: 'the drums\' saturation'});
    assert.deepEqual((await units({kind: 'drums'})).map(u => u.type), ['saturation']);
    assert.equal(await read(`document.querySelectorAll('#side-panel .rk-big .rk-unit[data-unit=saturation] .rk-side .kit-picker').length`), 1, 'one chooser on the plate (its curve)');
    assert.equal(await read(`document.querySelector('#side-panel .rk-big .rk-unit[data-unit=saturation] .rk-side .kit-picker').dataset.option`), 'curve');
    assert.equal(await read(`!!document.querySelector('#side-panel .rk-big .rk-unit .rk-remove, #side-panel .rk-big .rk-unit [aria-label^="Remove"]')`), false, 'no remove key on the face');
    assert.deepEqual(await read(`[...new Set([...document.querySelectorAll('#side-panel .rk-big .rk-unit.big')].map(u => Math.round(u.getBoundingClientRect().height)))]`), [96], 'plates of one height');
    await page.clickOn('#side-panel .rk-big .rk-unit[data-unit=saturation] .rk-more');
    await page.waitFor(`!!document.querySelector('.rk-sheet [data-option=oversampling]')`, {what: 'the other options in the sheet'});
    await page.clickOn('.rk-sheet .kit-key.danger');
    await page.waitFor(`!document.querySelector('#side-panel .rk-big .rk-unit')`, {what: 'removed from its sheet'});
    ok('Effects page: Drums and Master listed; Master takes "Master: tape glue" (no hiss on the front); plates one height with one chooser; the rest and Remove in ⋯');

    // ---- Popped out: the Effects page in the Mixer's own window.
    await read(`__vizi.sidePanel.popOut('mixer'), true`);
    await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'the Mixer floating'});
    const w = await openPanelWindow(launched, 'mixer', {width: 720, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`);
    await w.waitFor(`document.querySelector('#side-panel .mx-page')?.dataset.page === 'effects'`, {what: 'the window on the Effects page'});
    await w.waitFor(`!!document.querySelector('#side-panel .rk-big .rk-strips .kit-row')`, {what: 'the strips listed in the window'});
    await w.clickOn('#side-panel .rk-strips .kit-row[data-strip=track1] .main');
    await w.clickOn('#side-panel .rk-big .rk-add');
    await w.waitFor(`!!document.querySelector('.kit-pop .menu-row[data-label="Chorus"]')`, {what: 'the Add Menu in the window'});
    await w.clickOn('.kit-pop .menu-row[data-label="Chorus"]');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[1].units.map(u => u.type).join() === 'chorus'`, {what: 'the window\'s Add on the same rack'});
    await w.waitFor(`!!document.querySelector('#side-panel .rk-big .rk-unit[data-unit=chorus]')`, {what: 'shown in the window'});
    w.close();
    ok('popped out: the Mixer\'s window opens on the Effects page; its Add lands on the same rack');
    if (errors.length) throw Error('page errors:\n  ' + errors.join('\n  '));
  }, {width: P.width, height: P.height});
}

// ===== Short: the 1440×900 window with the Tracks band open.
{
  const P = pageOf('1440x900');
  await withDesktopPage(async ({page, fake, errors}) => {
    const {read, rack, toPage, shown} = kit(page, fake);
    await fake.set({loop: SONG}); await sleep(800);
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(800);
    await rack({kind: 'add', strip: T0, type: 'phaser'});
    await page.clickOn('#mixer-track0-high'); await sleep(400);
    assert.ok(await shown('#side-panel .rk-slim'), 'band closed, one unit: the slim rack fits');
    // Band closed, Phased seventies (three units): the Effects page: plates and the live display.
    await rack({kind: 'load', strip: T0, chain: 'phased-seventies'});
    await toPage('effects');
    await page.waitFor(`document.querySelectorAll('#side-panel .rk-big:not(.short) .rk-unit.big').length === 3`, {what: 'three plates (tall form)'});
    await sleep(600);
    const disp = await read(`document.querySelector('#side-panel .kit-display').getBoundingClientRect().height`);
    assert.ok(disp > 120, 'the display keeps its curve and spectrum under three plates: ' + disp);
    // Six: three plates in view, the rest in the list with its More tab; the display keeps its curve.
    for (const type of ['tape', 'chorus', 'delay']) await rack({kind: 'add', strip: T0, type});
    await page.waitFor(`document.querySelectorAll('#side-panel .rk-big .rk-unit.big').length === 6 && document.querySelector('#side-panel .rk-big .rk-list').classList.contains('scrolls')`, {what: 'six plates, the list scrolling'});
    await sleep(600);
    assert.ok(await read(`document.querySelector('#side-panel .kit-display').getBoundingClientRect().height`) > 120, 'the display keeps its curve with six');
    // The Mix page with six: whole rows and the More tab, the display one line.
    await toPage('mix');
    await page.waitFor(`!document.querySelector('#side-panel .rk-slim').hidden && document.querySelector('#side-panel .rk-slim .rk-list').classList.contains('scrolls')`, {what: 'six on the Mix page: whole rows and More'});
    assert.ok(await read(`(l => { const r = l.getBoundingClientRect(); return [...l.querySelectorAll('.rk-unit')].filter(u => { const b = u.getBoundingClientRect(); return b.top < r.bottom - 20 && b.bottom > r.bottom - 20 + 1; }).length === 0; })(document.querySelector('#side-panel .rk-slim .rk-list'))`), 'no row cut by the list');
    await rack({kind: 'clear', strip: T0}); await rack({kind: 'add', strip: T0, type: 'phaser'});
    await page.waitFor(`!document.querySelector('#side-panel .rk-slim').hidden && document.querySelectorAll('#side-panel .rk-slim .rk-unit').length === 1`, {what: 'one unit again'});
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(1200); }
    await page.waitFor(`document.querySelector('#side-panel .rk-slim').hidden`, {what: 'band open: the slim rack steps out'});
    assert.equal(await read(`document.querySelector('#side-panel .mx-page').classList.contains('with-slim')`), false, 'the strips keep their own rhythm');
    const strips = await read(`(() => { const r = document.querySelector('#side-panel .mx-strips').getBoundingClientRect(); return {h: Math.round(r.height)}; })()`);
    assert.ok(strips.h >= 300, 'the strips whole: ' + strips.h);
    await toPage('effects');
    assert.ok(await shown('#side-panel .rk-big.short .rk-unit[data-unit=phaser]:not(.big)'), 'short: the strips a row of keys, the units in their slim rows');
    await page.clickOn('#side-panel .rk-big .rk-unit[data-unit=phaser] .rk-name');
    await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units[0].on === false`, {what: 'and works'});
    await toPage('mix');
    ok('1440×900: Effects tall with three plates and the live display (six: three in view, More); Mix with six: whole rows and More; band open: Mix strips only, Effects in its short form, working');
    void T1;
    if (errors.length) throw Error('page errors:\n  ' + errors.join('\n  '));
  }, {width: P.width, height: P.height});
}
console.log('mixer rack: ok');
