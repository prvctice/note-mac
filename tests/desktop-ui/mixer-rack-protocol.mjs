// The Mixer racks' desktop protocol (version 33, docs/mixer-rack/PROTOCOL.md) on the fake desktop host
// (tests/lib/fake-desktop.mjs): muted headless Chrome, no app window, no sound.
//   - `rack` actions answer every strip's rack; the `racks` state shows the same: the Add menu's four groups, the
//     saved chains, each unit's front controls with their labels and shown values.
//   - Add, set (clamped, shown as the engine shows it), move, switch off and on, remove; a chain loaded by name
//     remembers its name and says when it has been edited; save as lists the owner's chain after the shipped ones.
//   - Undo takes a rack edit back (a drag's moves under one gesture are one step); a ninth unit is refused in words.
//   A tiny scripted example for the UI builder: the steps below are the calls a Mixer page makes.
//   node tests/desktop-ui/mixer-rack-protocol.mjs     (needs a build: npm run build)
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const T0 = {kind: 'track', track: 0};
  const rack = (action, gesture) => read(`NoteDesktop.rack(${JSON.stringify(action)}, ${JSON.stringify(gesture ?? null)})`);
  const state = () => read(`NoteDesktop.snapshot().racks`);
  const strip = (s, which = T0) => s.strips.find(x => x.strip.kind === which.kind && (which.kind !== 'track' || x.strip.track === which.track));
  await sleep(800);

  // ---- The menu, the chains, the empty strips.
  await page.waitFor(`!!NoteDesktop.snapshot().racks`, {what: 'the racks on the state lane'});
  let s = await state();
  assert.deepEqual(s.menu.map(g => g.name), ['Level and tone', 'Colour', 'Movement', 'Space']);
  assert.deepEqual(s.menu[3].units.map(u => u.name), ['Delay', 'Plate', 'Spring', 'Room reverb', 'Width']);
  assert.ok(s.chains.some(c => c.name === 'Phased seventies' && c.builtin));
  assert.equal(s.strips.length, ENGINE_TRACK_COUNT + 2, 'one strip per track, the drums, the master');
  assert.equal(s.maxUnits, 8);
  ok('racks: the Add menu in its four groups, the shipped chains and empty strips');

  // ---- Add a phaser and a plate; the phaser's fronts.
  await rack({kind: 'add', strip: T0, type: 'phaser'});
  s = await rack({kind: 'add', strip: T0, type: 'plate'});
  let units = strip(s).units;
  assert.deepEqual(units.map(u => u.id), ['phaser', 'plate']);
  const fronts = units[0].params.filter(p => p.front != null).map(p => [p.label, p.text]);
  assert.deepEqual(fronts, [['Rate', '0.4 Hz'], ['Depth', '60'], ['Feedback', '40'], ['Mix', '50']]);
  ok('add: a phaser (Rate 0.4 Hz, Depth, Feedback, Mix) and a plate');

  // ---- A drag: five moves under one gesture, clamped and shown as the engine shows them.
  for (const v of [0.5, 0.8, 1.2, 2, 99]) s = await rack({kind: 'set', strip: T0, unit: 'phaser', param: 'rate', value: v}, 41);
  const rate = strip(s).units[0].params.find(p => p.key === 'rate');
  assert.equal(rate.value, 10); assert.equal(rate.text, '10 Hz');
  await fake.send({type: 'loop', action: 'undo'});
  await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units[0]?.params.find(p => p.key === 'rate').value === 0.4`, {what: 'one undo takes the whole drag back'});
  ok('set: a drag under one gesture clamps, shows "10 Hz", and is one undo step');

  // ---- Move, switch off and on, remove.
  s = await rack({kind: 'move', strip: T0, from: 1, to: 0});
  assert.deepEqual(strip(s).units.map(u => u.id), ['plate', 'phaser']);
  s = await rack({kind: 'setOn', strip: T0, unit: 'plate', on: false});
  assert.equal(strip(s).units[0].on, false);
  s = await rack({kind: 'setOn', strip: T0, unit: 'plate', on: true});
  s = await rack({kind: 'remove', strip: T0, unit: 'plate'});
  assert.deepEqual(strip(s).units.map(u => u.id), ['phaser']);
  ok('move, switch off and on, remove');

  // ---- Load by name, edit, save as.
  s = await rack({kind: 'load', strip: T0, chain: 'phased-seventies'});
  assert.equal(strip(s).name, 'Phased seventies'); assert.equal(strip(s).changed, false);
  s = await rack({kind: 'setOption', strip: T0, unit: 'phaser', option: 'stages', value: 8});
  assert.equal(strip(s).changed, true, 'edited since loaded');
  s = await rack({kind: 'saveAs', strip: T0, name: 'My phaser'});
  assert.equal(strip(s).chain, 'my-phaser'); assert.equal(strip(s).changed, false);
  assert.equal(s.chains.at(-1).name, 'My phaser'); assert.equal(s.chains.at(-1).builtin, false);
  ok('load by name remembers it; an edit marks it changed; save as lists the owner\'s chain');

  // ---- The master; the limits in words.
  s = await rack({kind: 'load', strip: {kind: 'master'}, chain: 'master-tape-glue'});
  assert.equal(strip(s, {kind: 'master'}).units.at(-1).type, 'limiter');
  await rack({kind: 'clear', strip: T0});
  for (let i = 0; i < 8; i++) await rack({kind: 'add', strip: T0, type: 'eq'});
  await assert.rejects(rack({kind: 'add', strip: T0, type: 'eq'}), /holds 8 effects/);
  await page.waitFor(`NoteDesktop.snapshot().racks.strips[0].units.length === 8`, {what: 'the state shows eight'});
  ok('the master takes a chain; a ninth unit is refused in words');
});
console.log('mixer rack protocol: ok');
