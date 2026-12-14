// A clip (a MIDI part) selects and deletes from its own body, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), in muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic.
// Trusted pointer and key events only. The owner's report: "I can't select the yellow part and delete it; I have to
// select the track." The part did select (its ring showed), but a press on the band's canvas left the keyboard focus
// where it was: in the docked drum panel, whose keys are its own (transport-ui.ts PANEL_KEYS), so Delete went there and
// never reached the band. A press anywhere on the band now takes the keys.
//   1. With focus in the drum panel (a step clicked), a click on the clip's body selects the clip and the band takes the
//      keys (no focus ring round the lanes: the clip's own ring shows the selection); Delete removes the clip (no drum
//      step is touched), ⌘Z brings it back.
//   2. A click on a note selects only that note; Delete removes that note alone, the clip stays.
//   3. Delete in a text field does nothing to a selected clip.
//   4. Esc clears the selection; a click on an empty lane clears it; a ruler click seeks and selects nothing.
//
//   node tests/desktop-ui/clip-select.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, ARRANGE, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, META = 4;
const failures = [];
const check = async (name, fn) => {
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const {regions, parts} = arrangeKit(page);
  const selection = () => read(`__vizi.timeline.selection()`);
  const settled = (test, what) => page.waitFor(`(rs => ${test})(__vizi.looper.regions().filter(r => !r.live))`, {timeout: 8000, what});
  const notesOf = layer => read(`__vizi.looper.notes(false).filter(n => n.layer === ${layer}).map(n => ({id: n.id, beat: n.beat, midi: n.midi}))`);
  const canvasBox = () => read(`(b => ({left: b.left, top: b.top, width: b.width, height: b.height}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
  // A point on the clip's body that is no note and no strip, edge or loop grip: scanned through the view's own hit().
  const bodyPoint = async layer => read(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
    for (let y = c.height; y > 0; y -= 2) for (let x = 0; x < c.width; x += 3) { const h = view.hit(x, y);
      if (h && h.region === ${layer} && !h.strip && !h.loop && !h.edge && !h.note && x > h.x0 + 20 && x < h.x1 - 20) return {x: c.left + x, y: c.top + y}; }
    return null; })()`);
  const notePoint = async id => read(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
    for (let y = 0; y < c.height; y += 1) for (let x = 0; x < c.width; x += 2) { const h = view.hit(x, y); if (h && h.note && h.note.id === ${id}) return {x: c.left + x + 3, y: c.top + y + 1}; }
    return null; })()`);
  const drumSteps = () => read(`document.querySelectorAll('#side-panel .dm .dm-cell.on, #side-panel .dm .dm-w.on').length`);
  const inBand = () => read(`!!document.activeElement?.closest?.('#tracks-band')`);

  await sleep(800);
  await fake.set({tempo: 100, loop: ARRANGE});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1000);
  await page.key('0', META); await sleep(500); // the whole song in view
  const [first] = await regions();

  await check('1. focus in the drum panel: a click on the clip\'s body selects it and takes the keys; Delete removes it, ⌘Z restores it', async () => {
    await page.clickOn('#drums-toggle');
    await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid, #side-panel .dm .dm-bars') && !document.querySelector('#side-panel.side-leaving')`, {what: 'the drum panel'});
    await sleep(600);
    const step = await read(`(() => { const c = document.querySelector('#side-panel .dm .dm-grid') || document.querySelector('#side-panel .dm button'); const r = c.getBoundingClientRect(); return {x: r.left + 6, y: r.top + 6}; })()`);
    await page.click(step.x, step.y); await sleep(300);
    // Put the panel's focus back if the click toggled a step: the point is only where the keys are.
    assert.equal(await read(`!!document.activeElement?.closest?.('#side-panel')`), true, 'the drum panel holds the focus');
    const steps = await drumSteps();
    const p = await bodyPoint(first.layer);
    assert.ok(p, 'a point on the clip\'s body clear of its notes');
    await page.click(p.x, p.y); await sleep(250);
    const s = await selection();
    assert.deepEqual([s.kind, s.layer], ['region', first.layer], 'the click on the body selects the clip: ' + J(s));
    assert.equal(await inBand(), true, 'the band has the keys after the click');
    await page.key('Delete');
    await settled(`!rs.some(r => r.key === ${first.key})`, 'Delete removes the clip');
    assert.equal(await drumSteps(), steps, 'no drum step was erased');
    // After Esc the page marks keyboard navigation and rings :focus-visible (release.css); the lanes holding the keys
    // draw none.
    await page.key('Escape'); await sleep(150);
    assert.equal(await read(`document.body.classList.contains('keyboard-navigation') && document.activeElement.matches(':focus-visible')`), true, 'the ring would show');
    assert.equal(await inBand(), true, 'the band still has the keys');
    assert.equal(await read(`getComputedStyle(document.activeElement).outlineStyle`), 'none', 'no focus ring round the lanes');
    await page.key('z', META);
    await settled(`rs.some(r => r.key === ${first.key} && r.start === ${first.start} && r.end === ${first.end})`, '⌘Z brings the clip back');
    assert.equal((await notesOf((await regions()).find(r => r.key === first.key).layer)).length, 4, 'with its four notes');
    await read(`__vizi.sidePanel.close(), true`); await sleep(800);
  });

  await check('2. a note click selects only that note; Delete removes it alone', async () => {
    const r = (await regions()).find(q => q.key === first.key), before = await notesOf(r.layer);
    const target = before[1], p = await notePoint(target.id);
    assert.ok(p, 'the note is drawn');
    await page.click(p.x, p.y); await sleep(250);
    const s = await selection();
    assert.deepEqual([s.kind, s.ids], ['notes', [target.id]], 'just that note: ' + J(s));
    await page.key('Backspace');
    await page.waitFor(`__vizi.looper.notes(false).filter(n => n.layer === ${r.layer}).length === ${before.length - 1}`, {timeout: 8000, what: 'one note gone'});
    const after = await notesOf(r.layer);
    assert.deepEqual(after.map(n => n.id), before.filter(n => n.id !== target.id).map(n => n.id), 'only that note went');
    assert.ok((await regions()).some(q => q.key === first.key), 'the clip stays');
    await page.key('z', META);
    await page.waitFor(`__vizi.looper.notes(false).filter(n => n.layer === ${r.layer}).length === ${before.length}`, {timeout: 8000, what: '⌘Z: the note back'});
  });

  await check('3. Delete in a text field does nothing to a selected clip', async () => {
    const r = (await regions()).find(q => q.key === first.key), p = await bodyPoint(r.layer);
    await page.click(p.x, p.y); await sleep(250);
    assert.equal((await selection()).kind, 'region');
    await read(`(() => { const i = document.createElement('input'); i.id = 'clip-select-field'; i.value = 'abc'; document.body.append(i); i.focus(); return true; })()`);
    await page.key('Backspace'); await page.key('Delete'); await sleep(600);
    assert.ok((await regions()).some(q => q.key === first.key), 'the clip stays');
    assert.equal(await read(`document.getElementById('clip-select-field').value`), 'ab', 'the field took the Backspace');
    await read(`document.getElementById('clip-select-field').remove(), true`);
  });

  await check('4. Esc clears the selection; an empty lane clears it; the ruler seeks and selects nothing', async () => {
    const r = (await regions()).find(q => q.key === first.key);
    let p = await bodyPoint(r.layer);
    await page.click(p.x, p.y); await sleep(250);
    assert.equal((await selection()).kind, 'region');
    await page.key('Escape'); await sleep(250);
    assert.equal((await selection()).kind, null, 'Esc clears it');
    p = await bodyPoint(r.layer);
    await page.click(p.x, p.y); await sleep(250);
    assert.equal((await selection()).kind, 'region');
    // An empty point on Track 1's lane, past every part.
    const box = await canvasBox(), all = await parts(), lane = Object.values(all).find(q => q.track === 0);
    const empty = await read(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
      for (let x = c.width - 40; x > 0; x -= 4) { const h = view.hit(x, ${lane.y1 - box.top - 10}); if (h && h.track === 0 && h.region == null && !h.note) return {x: c.left + x, y: ${lane.y1 - 10}}; } return null; })()`);
    assert.ok(empty, 'an empty point on the lane');
    await page.click(empty.x, empty.y); await sleep(250);
    assert.equal((await selection()).kind, null, 'an empty lane clears it');
    await page.click(p.x, p.y); await sleep(250);
    assert.equal((await selection()).kind, 'region');
    await page.click(p.x, box.top + 28); await sleep(300);
    const at = await read(`window.__fakeDesktop.looper.position`), beat = await read(`__vizi.timeline.hit(${p.x - box.left}, 28).beat`);
    assert.ok(Math.abs(at - beat) < 1, 'the ruler seeks: ' + at + ' vs ' + beat);
    assert.equal((await selection()).kind, 'region', 'a seek leaves the selection as it was');
  });

  await check('5. ⌘E splits the selected clip at the playhead; ⇧⌘E is not the band\'s: it reaches the menu bar\'s Export audio…', async () => {
    const r = (await regions()).find(q => q.key === first.key), p = await bodyPoint(r.layer);
    await page.click(p.x, p.y); await sleep(250);
    assert.equal((await selection()).kind, 'region');
    const mid = (r.start + r.end) / 2;
    await read(`__vizi.looper.locate(${mid}), true`);
    await page.waitFor(`Math.abs(window.__fakeDesktop.looper.position - ${mid}) < 1e-6`, {what: 'the playhead inside the clip'});
    await page.waitFor(`__vizi.timeline.can('split')`, {what: 'a split the band can make'});
    // What the page did with each ⌘E (after every page handler: a window listener runs last). WebKit gives the menu bar a
    // key the page left alone (src-tauri/src/menu.rs), never one it took (preventDefault).
    await read(`(window.__keys = [], window.addEventListener('keydown', e => { if (e.key.toLowerCase() === 'e') window.__keys.push({shift: e.shiftKey, taken: e.defaultPrevented}); }), true)`);
    const count = (await regions()).length;
    await page.key('e', META | 8); await sleep(600);
    assert.deepEqual(await read(`window.__keys`), [{shift: true, taken: false}], '⇧⌘E left to the menu bar');
    assert.equal((await regions()).length, count, '⇧⌘E split nothing');
    await page.key('e', META);
    await settled(`rs.length === ${count + 1}`, '⌘E splits the clip');
    assert.deepEqual((await read(`window.__keys`))[1], {shift: false, taken: true}, '⌘E is the band\'s');
    await page.key('z', META);
    await settled(`rs.length === ${count}`, '⌘Z joins it again');
  });

  if (errors.length) failures.push('page errors: ' + errors.join('; '));
  if (failures.length) { console.log(J({accepted: false, failures})); process.exitCode = 1; }
  else console.log(J({accepted: true}));
});
