// Cycle recording requirements independent of the historical implementation.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';

const {exports: core} = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url))));
installRustLoopFormat(createRustLoopFormatBackend(core));
const create = createRustLooperBackend(core);
const retained = () => [core.note_looper_live_loopers(), core.note_looper_live_operations(), core.note_looper_live_buffers()];
let cases = 0;
for (const [length, start, end] of [[4, 0, 4], [12, 4, 8], [16, 4, 12]]) {
  let time = 0, next = 0;
  const timers = new Map();
  const loop = create({clock: () => time, tempo: () => 120, meter: () => 4, countIn: () => 0,
    noteOn() {}, noteOff() {}, cancel() {}, onState() {}, onChange() {},
    setTimer(fn) {const id = ++next; timers.set(id, fn); return id;}, clearTimer: id => timers.delete(id)});
  const to = at => {
    const span = at - time, ticks = Math.ceil(span / .025);
    assert(span >= 0);
    for (let i = 0; i < ticks; i++) {time += span / ticks; for (const fn of [...timers.values()]) fn();}
  };
  const period = (end - start) / 2;
  try {
    const seed = {version: 2, length, cycle: [start, end], layers: [{track: 0, notes: [{beat: start, duration: .3, midi: 60, velocity: .6}]}]};
    loop.load(seed);
    loop.arm(1); loop.record();
    to(.25); loop.capture(true, 67, .7); to(.5); loop.capture(false, 67);
    to(period + .15); assert.equal(loop.regions().find(r => r.live).start, start, 'the new live pass starts at the cycle left edge');
    loop.capture(true, 69, .8); to(period + .4); loop.capture(false, 69);
    to(period + .7); loop.capture(true, 71, .9); to(period + .85); loop.capture(false, 71);
    to(period * 2 + .2); loop.capture(true, 72, .6); to(period * 2 + .4); loop.capture(false, 72);
    loop.finish(); loop.stop();
    const groups = loop.takes(1);
    assert.equal(groups.length, 1);
    assert.deepEqual(groups[0].takes.map(t => t.notes), [1, 2, 1], `one take per recorded cycle for ${start}–${end} within ${length} beats`);
    const notes = loop.notes({all: true}).filter(n => n.track === 1);
    assert.deepEqual(notes.map(n => n.midi), [67, 69, 71, 72]);
    for (const [index, [beat, duration]] of [[start + .5, .5], [start + .3, .5], [start + 1.4, .3], [start + .4, .4]].entries()) {
      assert(Math.abs(notes[index].beat - beat) < 1e-9, 'cycle-relative note placement');
      assert(Math.abs(notes[index].duration - duration) < 1e-9, 'a note inside a pass keeps its full duration');
    }
    assert.equal(groups[0].takes.filter(t => t.active).length, 1);
    assert(groups[0].takes.at(-1).active);
    const saved = JSON.parse(JSON.stringify(loop.snapshot()));
    loop.undo(); assert.equal(loop.notes(false).filter(n => n.track === 1).length, 0, 'the recording is one history action');
    loop.redo(); assert.deepEqual(loop.snapshot(), saved);
    const pitches = track => loop.notes(false).filter(n => n.track === track).map(n => n.midi);
    for (const [index, expected] of [[67], [69, 71], [72]].entries()) {
      assert(loop.chooseTake(groups[0].group, groups[0].takes[index].take));
      assert.deepEqual(pitches(1), expected);
      assert.deepEqual(pitches(0), [60], 'choosing a take keeps the accompaniment');
    }
    assert(loop.chooseTake(groups[0].group, groups[0].takes[1].take));
    const chosen = JSON.parse(JSON.stringify(loop.snapshot()));
    loop.clear(); assert(loop.load(chosen)); assert.equal(loop.state, 'paused');
    assert.deepEqual(loop.snapshot(), chosen);
    assert.deepEqual(pitches(1), [69, 71], 'reopening restores the chosen earlier performance');
    assert.deepEqual(loop.takes(1)[0].takes.map(t => t.active), [false, true, false]);
    cases++;
    loop.clear(); time = 0; loop.load(seed); loop.arm(1); loop.record();
    to(period - .25); loop.capture(true, 74, .7); to(period + .12);
    const held = loop.notes({all: true}).filter(n => n.track === 1);
    assert.equal(held.length, 1);
    assert(Math.abs(held[0].beat + held[0].duration - end) < 1e-9, 'held note closes at the exact musical boundary, independent of the late timer tick');
    assert.equal(loop.pass().length, 0, 'the completed take owns the held recording');
    assert.equal(loop.regions().find(r => r.live).start, start);
    to(period + .6); loop.capture(false, 74); loop.finish(); loop.stop();
    assert.equal(loop.notes({all: true}).filter(n => n.track === 1).length, 1, 'later release cannot create a duplicate in the new pass');
    assert.equal(loop.snapshot().layers.filter(layer => layer.track === 1).length, 1, 'empty passes do not create phantom layers');
    assert.equal(loop.takes(1).length, 0, 'a single completed pass remains a normal region without an unnecessary take group');
    cases++;
  } finally {loop.dispose(); assert.equal(timers.size, 0); assert.deepEqual(retained(), [0, 0, 0]);}
}
console.log(`PASS ${cases} actual-WASM cycle recording workflows: take boundaries, complete notes, timing, history, take choice and restore.`);
