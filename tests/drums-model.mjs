// The drum panel's pure parts, in Node (needs the TypeScript build: npm run build:ts):
//   - drum-model.ts applies edits as rust/src/drum_machine.rs does (normal form, refusals, chain, make unique, double);
//   - the in-memory client: a gesture is one undo step, a pattern chosen while playing waits for the bar line, chance
//     rolls match the Rust hash;
//   - drum-pulses.ts: one pulse per pad per 70 ms, at most 12 a second, a new pulse replaces its pad's old one.
//   node tests/drums-model.mjs
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {applyEdit, blankMachine, patternOf, inkFor, slotName, conditionName, freeSlot, sanitizeName, patternLabel, viewAt, gridHits} from '../src/drums/drum-model.js';
import {createMemoryDrumClient, roll} from '../src/drums/drum-client.js';
import {createDrumPulses} from '../src/core/drum-pulses.js';
import {drumLaneBlocks} from '../src/ui/drum-lane.js';

// ---- The model
let m = applyEdit(null, {kind: 'paint', pattern: 1, voice: 0, steps: [0, 4, 64], on: true, velocity: 0.5}).machine;
assert.deepEqual(patternOf(m, 1).lanes[0].steps, [{at: 0, velocity: 0.5}, {at: 4, velocity: 0.5}], 'a paint makes the machine; step 64 is out of range');
assert.equal(applyEdit(m, {kind: 'paint', pattern: 1, voice: 0, steps: [0], on: true}), null, 'painting a step that is on changes nothing');
m = applyEdit(m, {kind: 'setSteps', pattern: 1, voice: 0, steps: [4], change: {probability: 64.6, ratchet: 9, nudge: 999, condition: {kind: 'ratio', a: 3, b: 2}}}).machine;
assert.deepEqual(patternOf(m, 1).lanes[0].steps[1], {at: 4, velocity: 0.5, probability: 65, ratchet: 8, nudge: 230}, 'clamped; an invalid condition is ignored');
m = applyEdit(m, {kind: 'setLock', pattern: 1, voice: 0, steps: [4], param: 'tune', value: 30}).machine;
assert.equal(patternOf(m, 1).lanes[0].steps[1].locks.tune, 24);
m = applyEdit(m, {kind: 'setLock', pattern: 1, voice: 0, steps: [4], param: 'tune'}).machine;
assert.equal(patternOf(m, 1).lanes[0].steps[1].locks, undefined, 'unlocking the last lock leaves no locks field');
m = applyEdit(m, {kind: 'double', pattern: 1}).machine;
assert.equal(patternOf(m, 1).length, 32); assert.deepEqual(patternOf(m, 1).lanes[0].steps.map(s => s.at), [0, 4, 16, 20]);
m = applyEdit(m, {kind: 'setChain', bar: 0, bars: 3, pattern: 1}).machine;
assert.equal(applyEdit(m, {kind: 'setChain', bar: 4, bars: 1}), null, 'a silent tail is dropped: no change');
assert.deepEqual(m.chain, [1, 1, 1]);
const free = freeSlot(m), u = applyEdit(m, {kind: 'makeUnique', bar: 1});
assert.equal(u.slot, free); assert.deepEqual(u.machine.chain, [free, free, free], 'make unique forks the whole run');
assert.equal(applyEdit(blankMachine(), {kind: 'clearPattern', pattern: 3}), null, 'clearing a blank pattern is refused');
assert.deepEqual([slotName(0), slotName(17), slotName(127)], ['A1', 'B2', 'H16']);
assert.deepEqual([inkFor(0).ink, inkFor(1).ink, inkFor(2).ink, inkFor(16).ink], ['#3e9b41', '#8fc7e8', '#b01e9b', '#f3b8df'], 'the mock\'s inks: A1 grass, A2 sky, A3 magenta, B1 pink');
assert.deepEqual([conditionName({kind: 'ratio', a: 1, b: 2}), conditionName({kind: 'notRatio', a: 3, b: 4}), conditionName(undefined)], ['1st of 2', 'Not 3rd of 4', 'Every pass']);
console.log('ok the model applies edits as the Rust model does');

// ---- Parity: the same edit list rust/src/drum_machine/tests.rs runs through DrumMachine::apply
const parity = JSON.parse(readFileSync(new URL('./drums/edit-parity.json', import.meta.url), 'utf8'));
let pm = blankMachine();
for (const c of parity.cases) {
  const r = applyEdit(pm, c.edit);
  assert.deepEqual(r ? r.machine : null, c.expect, 'parity: ' + JSON.stringify(c.edit));
  if (r) pm = r.machine;
}
assert.equal(sanitizeName('  Fill\n in '), 'Fill in'); assert.equal(sanitizeName(' \t\u0007'), null);
assert.equal(patternLabel(patternOf(pm, 10)), 'Verse 2'); assert.equal(patternLabel(patternOf(pm, 11)), 'A12');
console.log('ok parity with DrumMachine::apply: setLaneSteps, setName and the rest of the shared list');

// ---- Parity: where the playhead is and which grid hits sound (DrumMachine::view_at and hits_between, same list)
const views = JSON.parse(readFileSync(new URL('./drums/view-parity.json', import.meta.url), 'utf8'));
for (const vm of views.machines) {
  let mm = blankMachine();
  for (const e of vm.edits) { const r = applyEdit(mm, e); assert.ok(r, vm.name + ': ' + JSON.stringify(e)); mm = r.machine; }
  for (const c of vm.cases) {
    const play = {bar: c.play.bar, fill: false, switch: c.play.switch, anchor: c.play.anchor};
    for (const v of c.views) {
      const got = viewAt(mm, v.beat, play);
      assert.deepEqual({pattern: got.pattern, queued: got.queued ?? null, steps: got.steps}, v.expect, c.name + ': view at ' + v.beat);
    }
    for (const w of c.hits) {
      const got = gridHits(mm, w.from, w.to, play).map(h => [h.beat, h.voice, h.slot, h.step, h.pass]);
      assert.deepEqual(got, w.expect, c.name + ': hits in (' + w.from + ', ' + w.to + ']');
    }
  }
}
console.log('ok parity with DrumMachine::view_at and hits_between: a switched pattern is anchored at the switch, passes counted from it');

// ---- The in-memory client
const c = createMemoryDrumClient({schedule: () => () => {}});
const g = c.gesture();
for (const s of [0, 1, 2]) await c.send({kind: 'paint', pattern: 0, voice: 0, steps: [s], on: true}, g);
await c.send({kind: 'paint', pattern: 0, voice: 1, steps: [0], on: true}, c.gesture());
c.undo();
assert.deepEqual(patternOf(c.machine, 0).lanes[0].steps.map(s => s.at), [0, 1, 2]);
c.undo();
assert.equal(c.machine, null, 'one gesture, one undo step');
c.redo(); c.redo();
assert.equal(patternOf(c.machine, 0).lanes[1].steps.length, 1);
const hits = []; c.subscribe(x => { if (typeof x === 'object') hits.push(x.hit); });
c.advance(0.5);
assert.deepEqual(hits.filter(h => h.voice === 0).map(h => h.step), [1, 2], 'steps passed sound');
await c.send({kind: 'select', pattern: 1});
assert.equal(c.view.queued, 1); assert.equal(c.view.pattern, 0, 'a pattern chosen while playing waits');
c.advance(4.25);
assert.equal(c.view.pattern, 1); assert.equal(c.view.queued, undefined, 'and takes over at the bar');
assert.deepEqual([roll(0x5eed, 0, 0, 0, 0), roll(0x5eed, 1, 2, 3, 4)].every(n => n >= 0 && n < 100), true);
{
  // A switched pattern starts from its first step at the bar line and counts its passes from there (looper.rs
  // DrumSwitch): a First step plays on its first pass only, and the switch is kept as the song plays on.
  const sw = createMemoryDrumClient({schedule: () => () => {}, machine: views.machines[0].edits.slice(0, -1)
    .reduce((x, e) => applyEdit(x, e).machine, blankMachine())});
  const heard = []; sw.subscribe(x => { if (typeof x === 'object') heard.push([sw.beat, x.hit.voice, x.hit.step]); });
  sw.advance(2);
  await sw.send({kind: 'select', pattern: 1});
  assert.equal(sw.view.queued, 1);
  sw.advance(3.9); heard.length = 0;
  sw.advance(7.5);
  assert.deepEqual([sw.view.pattern, sw.view.steps[0], sw.view.steps[4]], [1, 2, 1], 'A2 counts its steps from beat 4');
  assert.deepEqual(heard.filter(h => h[1] === 0).map(h => h[2]), [0], 'its First kick plays once, on the switch');
  await sw.send({kind: 'select', pattern: 0});
  assert.equal(sw.view.queued, 0);
  await sw.send({kind: 'select', pattern: 1});
  assert.deepEqual([sw.view.queued, sw.view.steps[0]], [undefined, 2], 'choosing the playing pattern again cancels the wait and keeps its phase');
  sw.advance(13);
  assert.equal(sw.view.steps[0], 0, 'and it keeps its phase on');
  sw.stop(); sw.advance(1);
  assert.deepEqual([sw.view.pattern, sw.view.steps[0]], [1, 4], 'stopped and played again: from song beat 0');
}
console.log('ok the in-memory client: gestures undo whole, steps sound, a cued pattern waits for the bar');

// ---- Pulses
let t = 0; const log = [];
const p = createDrumPulses({now: () => t, pulseOn: (_, e) => log.push(['on', e.id]), pulseCut: id => log.push(['cut', id]), pulseOff: id => log.push(['off', id])});
p.on({light: 1, midi: 36, velocity: 1}); t = 30; p.on({light: 2, midi: 36, velocity: 1});
assert.deepEqual(log, [['on', 36.25]], 'a second kick within 70 ms only keeps the light');
t = 100; p.on({light: 3, midi: 36, velocity: .5});
assert.deepEqual(log.slice(1), [['cut', 36.25], ['on', 36.25]], 'a new kick replaces the old pulse');
p.off(1); assert.equal(log.length, 3, 'the replaced light\'s off does nothing'); p.off(3); assert.deepEqual(log.at(-1), ['off', 36.25]);
log.length = 0; t = 2000;
for (let i = 0; i < 40; i++) { t += 10; p.on({light: 100 + i, midi: [36, 38, 42, 49][i % 4], velocity: 1}); }
assert.equal(log.filter(x => x[0] === 'on').length, 12, 'at most 12 pulses start in a second');
console.log('ok drum pulses: one per pad per 70 ms, at most 12 a second, replaced not stacked');

// ---- The Drums lane is bounded by the song's limit (loop-format LIMITS.beats, 4,096 beats), whatever it is handed: a
// length or a bar from a bad publish never makes it build blocks without end (the page would grow until the machine
// swaps; the 2026-11-09 freeze review).
{
  const beat = applyEdit(null, {kind: 'paint', pattern: 0, voice: 0, steps: [0, 8], on: true}).machine;
  assert.equal(drumLaneBlocks(beat, 32, 4).length, 8, 'eight bars of a 32-beat song');
  for (const [length, bar] of [[1e6, 4], [4096 * 3, 4], [1e9, 1e-9], [64, 0], [Infinity, 4], [NaN, 4], [-8, 4], [64, NaN], [64, -4]]) {
    const b = drumLaneBlocks(beat, length, bar);
    assert.ok(Array.isArray(b) && b.length >= 1 && b.length <= 4096, 'length ' + length + ', bar ' + bar + ': ' + (b && b.length) + ' blocks');
    assert.ok(b.every(x => Number.isFinite(x.start) && Number.isFinite(x.end) && x.end > x.start && x.end <= 4096 + 1e-9), 'every block finite, inside the song limit');
  }
  const song = {...applyEdit(beat, {kind: 'setChain', bar: 0, bars: 3, pattern: 0}).machine, mode: 'song'};
  song.chain = Array.from({length: 5000}, () => 0);
  assert.ok(drumLaneBlocks(song, 64, 4).length <= 1024, 'a chain past the song limit draws to the limit');
}
console.log('ok the Drums lane: blocks bounded by the song limit, finite, for any length or bar');
console.log('PASS drums model, client and pulses');
