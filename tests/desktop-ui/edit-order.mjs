// Edits and Undo reach the engine in the order they were made, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), in muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic.
//   1. An edit with nothing ahead of it goes out at once, in its gesture's own turn: an Undo pressed right after it
//      follows it into the engine and undoes it (the packaged edits suite's "immediate Undo follows edit").
//   2. An Undo pressed while edits still wait their turn in the timeline's lane waits behind them, and undoes the
//      latest edit, not an earlier one.
//
//   node tests/desktop-ui/edit-order.mjs        (needs a build: node scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const LOOP = {version: 2, length: 4, layers: [{track: 0, notes: [
  {beat: 0, duration: 1, midi: 60, velocity: .7}, {beat: 2, duration: 1, midi: 64, velocity: .7}]}]};

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  // The edit and undo messages the page sent, in order.
  const order = async () => (await fake.messages()).filter(m => m.type === 'edit' || m.type === 'loop' && ['undo', 'redo'].includes(m.action))
    .map(m => m.type === 'edit' ? 'edit' : m.action);
  await sleep(800);
  await fake.set({tempo: 120, loop: LOOP});
  await page.waitFor(`__vizi.looper.layerCount === 1 && __vizi.looper.notes(false).length === 2`, {what: 'the loop to load'});

  // ---- 1. An edit, then Undo at once.
  await fake.clearCommands();
  const first = await read(`(async () => {
    const l = __vizi.looper, n = l.notes(false).find(m => m.midi === 60);
    const edit = l.commitTimeline({kind: 'edit', edits: [{id: n.id, midi: 61}]}, l.revision);
    l.undo();
    try { await edit; } catch (e) { return {error: e.message}; }
    return {id: n.id};
  })()`);
  assert.equal(first.error, undefined, 'the edit is not overtaken by the Undo pressed after it');
  await page.waitFor(`__vizi.looper.notes(false).find(n => n.id === ${first.id})?.midi === 60 && __vizi.looper.canRedo`, {what: 'the Undo to undo the edit'});
  assert.deepEqual(await order(), ['edit', 'undo'], 'the edit reaches the engine before the Undo pressed after it');
  ok('An Undo pressed right after an edit follows it into the engine and undoes it');

  // ---- 2. Two edits, the second waiting its turn, then Undo.
  const reloadedFrom = await read(`__vizi.looper.revision`);
  await fake.set({loop: LOOP});
  await page.waitFor(`__vizi.looper.revision !== ${reloadedFrom} && __vizi.looper.revision === window.__fakeDesktop.state().loop.revision`, {what: 'the loop to reload'});
  await fake.set({editDelay: 300});
  await fake.clearCommands();
  const ids = await read(`(() => {
    const l = __vizi.looper, a = l.notes(false).find(m => m.midi === 60), b = l.notes(false).find(m => m.midi === 64);
    l.editNote(a.id, {midi: 62});
    l.editNote(b.id, {midi: 65});
    l.undo();
    return {a: a.id, b: b.id};
  })()`);
  await page.waitFor(`(() => { const n = __vizi.looper.notes(false), a = n.find(m => m.id === ${ids.a}), b = n.find(m => m.id === ${ids.b});
    return a?.midi === 62 && b?.midi === 64 && __vizi.looper.canRedo; })()`, {timeout: 6000, what: 'the Undo to undo the second edit only'});
  await sleep(400);
  assert.deepEqual(await order(), ['edit', 'edit', 'undo'], 'the Undo waits behind the edits ahead of it');
  const notes = await read(`__vizi.looper.notes(false).map(n => n.midi).sort((x, y) => x - y)`);
  assert.deepEqual(notes, [62, 64], 'the first edit stays, the latest is undone');
  await fake.set({editDelay: 0});
  ok('An Undo pressed while edits wait their turn waits behind them and undoes the latest');
});
console.log('edit-order: all checks passed');
