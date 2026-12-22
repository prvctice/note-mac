// Run on the exact pair in a Play release, with no audio device or local server.
// node tests/web/recall.mjs [path/to/site]
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {createSongControl} from '../../src/web/control.js';
import {EngineSession} from '../../src/web/engine-session.js';

const site = process.argv[2] || '.';
const wasm = name => new WebAssembly.Instance(new WebAssembly.Module(readFileSync(join(site, 'assets/wasm', name + '.wasm'))));
const engine = new EngineSession(wasm('note_engine'), 48000);
const core = wasm('note_core').exports;
assert.deepEqual(engine.instruments.slice(0, 3).map(i => i.id), ['note-overtone', 'note-piano', 'note-phase-77']);
assert.equal(engine.instruments.length, 15);
assert.deepEqual(engine.instruments.slice(12).map(i => i.id), ['note-reed-71', 'note-pocket-bass', 'note-parlor-poly']);
assert.equal(engine.kits.length, 4);
const control = createSongControl(core, {selection: engine.instruments[0].id});
const now = () => engine.frame() / 48000;
const lanes = () => control.lanes(now());
let next = null;
function ok(out) {
  assert.equal(out.error, null);
  assert(engine.apply({type: 'batch', call: engine.frame(), ops: out.ops}));
  next = out.next;
  return out.result;
}
const send = message => ok(control.message(message, now()));
const loop = action => send({type: 'loop', action});
const msg = (kind, token, range) => ({type: 'recall', instrument: 'Phase 77', action: {kind, token, range}});
const recall = (...args) => send(msg(...args));
const refusal = (...args) => control.message(msg(...args), now()).error;
const left = new Float32Array(128), right = left.slice();
function run(seconds) {
  const end = now() + seconds;
  let peak = 0;
  while (now() < end) {
    if (next != null && now() >= next) ok(control.pump(now()));
    assert.equal(engine.render(left, right), 0);
    for (const x of left) peak = Math.max(peak, Math.abs(x));
  }
  return peak;
}
function play(type, key, down) {
  assert(engine.apply({type, key, down, velocity: 0.72, track: 0, heard: now()}));
  for (const c of engine.captures() || []) ok(control.capture(c, now()));
}
run(0.3);
send({type: 'instrument', id: 'note-phase-77'});
assert(engine.apply({type: 'select', track: 0, index: engine.instruments.findIndex(i => i.id === 'note-phase-77')}));
run(0.1);
assert.match(refusal('open'), /Play a few notes/);
play('on', 51);
run(0.1);
play('off', 51);
run(2.4);
play('pedal', null, true);
play('on', 60);
run(0.08);
play('on', 64);
play('off', 60);
run(0.15);
play('off', 64);
run(0.3);
play('pedal', null, false);
const first = recall('open');
assert.equal(first.track, 0);
assert.equal(first.count, 3);
assert(first.seconds > 3.01 && first.seconds < 3.06, 'pedal releases end the phrase');
assert.equal(lanes().transport.state.layers, 0);
assert.equal(recall('select', first.token, 'fifteen').count, 3);
const {token} = recall('open');
assert.notEqual(token, first.token);
assert.match(refusal('keep', first.token), /changed/);
recall('close', first.token);
const file = recall('midi', token);
assert.equal(file.file, 'NOTE Recall.mid');
assert.equal(Buffer.from(file.bytes).subarray(0,4).toString(), 'MThd');
assert(Buffer.from(file.bytes).includes('Phase 77'));
run(4);
recall('listen', token);
assert(next > now());
assert(run(3.2) > 0.01, 'the preview sounds through the web engine');
assert.equal(next, null);
assert.equal(engine.captures(), null, 'listening cannot record itself');
// An overlapping live key survives stopping the preview.
recall('listen', token);
play('on', 60);
run(0.1);
recall('stop', token);
assert.equal(engine.captures(), null);
assert(engine.apply({type: 'off', key: 60, heard: now()}));
const off = engine.captures();
assert.equal(off.length, 1);
assert.equal(off[0].on, false);
ok(control.capture(off[0], now()));
assert.deepEqual(recall('midi', token), file, 'later playing cannot change an open selection');
assert.equal(recall('keep', token).track, 0);
const doc = lanes().loop.document;
assert.equal(doc.instruments[0], 'note-phase-77');
assert.deepEqual(doc.layers[0].notes.map(n => n.midi), [51,60,64]);
assert.equal(lanes().transport.canUndo, true);
loop('undo');
assert.equal(lanes().transport.state.layers, 0);
loop('redo');
assert.equal(lanes().transport.state.layers, 1);
const saved = control.saveSong(now());
assert.equal(saved.error, null);
assert(!JSON.stringify(saved.result).includes('recall'), 'no volatile history in a song');
assert.equal(recall('open').track, 1);
ok(control.openSong(saved.result, now()));
assert.match(refusal('open'), /Play a few notes/);
loop('clear');
loop('record');
assert.match(refusal('open'), /Finish recording/);
play('on', 55);
run(0.2);
play('off', 55);
loop('stop');
assert.match(refusal('open'), /Play a few notes/, 'a recording belongs solely to the track');
loop('clear');
play('on', 67);
run(0.2);
play('off', 67);
const stale = recall('open');
send({type: 'tempo', bpm: 120});
assert.match(refusal('keep', stale.token), /changed/);
for (let t = 0; t < ENGINE_TRACK_COUNT; t++) {
  const v = recall('open');
  assert.equal(v.track, t);
  recall('keep', v.token);
}
const full = recall('open');
assert.equal(full.track, null);
assert.match(refusal('keep', full.token), /empty MIDI track/);
assert(recall('midi', full.token).bytes.length > 45);
recall('forget');
assert.match(refusal('open'), /Play a few notes/);
assert.equal(lanes().transport.state.layers, ENGINE_TRACK_COUNT);
assert.equal(engine.refused, 0);
control.free();
console.log('PASS web Recall · Phase 77, pedal, selection, audible playback, independent keys, MIDI, Keep, undo/redo, reload, recording, stale edits, full tracks and Forget');
