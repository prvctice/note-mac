// Product requirements independent of the frozen looper's historical behavior.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';

const {exports: wasm} = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url))));
installRustLoopFormat(createRustLoopFormatBackend(wasm));
const create = createRustLooperBackend(wasm);
const retained = () => [wasm.note_looper_live_loopers(), wasm.note_looper_live_operations(), wasm.note_looper_live_buffers()];
let scenarios = 0;
function scenario(run) {
  let time = 0, next = 0;
  const timers = new Map(), events = [];
  const loop = create({clock: () => time, tempo: () => 120, meter: () => 4, countIn: () => 0,
    noteOn: (...args) => events.push(['on', ...args]), noteOff: (...args) => events.push(['off', ...args]),
    cancel() {}, onState() {}, onChange() {},
    setTimer(fn) {const id = ++next; timers.set(id, fn); return id;}, clearTimer: id => timers.delete(id)});
  const step = seconds => {
    const ticks = Math.ceil(seconds / .025);
    for (let i = 0; i < ticks; i++) {time += seconds / ticks; for (const fn of [...timers.values()]) fn();}
  };
  try {run(loop, step, events); scenarios++;}
  finally {loop.dispose(); assert.equal(timers.size, 0); assert.deepEqual(retained(), [0, 0, 0]);}
}
const note = (beat, midi, duration = .37) => ({beat, midi, duration, velocity: .7});
const document = () => ({version: 2, length: 8, layers: [{track: 0, notes: [note(.13, 60)]}, {track: 1, notes: [note(1.18, 67)]}],
  muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['rhodes', 'vibraphone']});

for (const repeat of [false, true]) for (const held of [false, true]) scenario((loop, step) => {
  loop.setLoop(repeat); loop.setInstrument(0, 'rhodes'); loop.setInstrument(1, 'vibraphone');
  loop.record(); loop.capture(true, 60, .6); step(.2);
  if (!held) loop.capture(false, 60);
  const before = loop.position;
  loop.arm(1);
  const first = loop.notes(false);
  assert.equal(first.length, 1, 'switching targets commits the existing first part');
  assert.equal(first[0].track, 0, 'the earlier part belongs to its original recording target');
  assert.equal(first[0].midi, 60); assert.equal(loop.state, 'overdubbing');
  assert(Math.abs(loop.position - before) < 1e-10, 'target change preserves timeline position');
  assert.equal(loop.pass().length, 0);
  if (held) loop.capture(false, 60);
  loop.capture(true, 67, .8); step(.2); loop.capture(false, 67); loop.finish();
  let notes = loop.notes(false);
  assert.equal(notes.length, 2);
  const second = notes.find(n => n.track === 1);
  assert.equal(second.midi, 67); assert(Math.abs(second.beat - before) < 1e-10);
  assert(Math.abs(second.duration - .4) < 1e-10);
  const saved = JSON.parse(JSON.stringify(loop.snapshot()));
  assert.deepEqual(saved.instruments, ['rhodes', 'vibraphone']);
  loop.undo(); notes = loop.notes(false); assert.equal(notes.length, 1); assert.equal(notes[0].track, 0);
  loop.redo(); assert.equal(loop.notes(false).length, 2);
  loop.clear(); assert(loop.load(saved)); assert.equal(loop.state, 'paused');
  assert.deepEqual(loop.snapshot(), saved, 'both parts and assignments survive document restoration');
});

scenario((loop, step) => {
  loop.record(); step(.2); loop.arm(1);
  assert.equal(loop.notes(false).length, 0); assert.equal(loop.state, 'recording'); assert.equal(loop.position, 0);
  loop.capture(true, 72, .7); step(.2); loop.capture(false, 72); loop.finish();
  const notes = loop.notes(false); assert.equal(notes.length, 1); assert.equal(notes[0].track, 1); assert.equal(notes[0].beat, 0);
});

scenario(loop => {
  loop.load(document()); const original = loop.snapshot();
  for (const grid of [.25, .5, 1, .25, 0]) {
    loop.quantize(0, grid);
    const notes = loop.notes(false);
    assert.equal(notes.find(n => n.track === 1).beat, 1.18);
    assert.equal(notes.find(n => n.track === 0).duration, .37);
  }
  assert.deepEqual(loop.snapshot(), original, 'quantize Off restores original timing after several grid changes');
});

scenario((loop, step, events) => {
  loop.load(document()); const before = loop.snapshot(); loop.play();
  for (let pass = 0; pass < 3; pass++) {
    loop.capture(true, 72, .9); step(.3); loop.capture(false, 72); step(3.8);
  }
  loop.stop(); assert(events.some(e => e[0] === 'on'));
  assert.deepEqual(loop.snapshot(), before, 'audition and playback outside Record never change the document');
});
console.log(`PASS ${scenarios} independent shared-WASM track workflows; no retained loopers, operations or buffers.`);
