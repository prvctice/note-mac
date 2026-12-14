// The compiled Rust schema is compared with the preserved production implementation.
import assert from 'node:assert/strict';
import {existsSync, readFileSync} from 'node:fs';
import {installRustLoopFormat, sanitize, tidy} from '../src/record/loop-format.js';
import {browserLoopFormat} from './reference/loop-format.mjs';
import {createRustLoopFormatBackend, readRustLoopFormatCore} from '../src/record/rust-loop-format.js';

const binary = new URL('../assets/wasm/note_core.wasm', import.meta.url);
if (!existsSync(binary)) {
  throw new Error('Build Rust first: npm run build');
}
const module = new WebAssembly.Module(readFileSync(binary));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const {exports} = new WebAssembly.Instance(module);
const rust = createRustLoopFormatBackend(exports);
const live = () => exports.note_loop_format_live_buffers();
let comparisons = 0;
function compare(data, tracks) {
  const expected = browserLoopFormat.sanitize(data, tracks), actual = rust.sanitize(data, tracks);
  assert.deepEqual(actual, expected, 'stored loop parity case ' + comparisons);
  assert.equal(JSON.stringify(actual), JSON.stringify(expected), 'stored property order case ' + comparisons);
  if (actual) {
    assert.deepEqual(Object.keys(actual), Object.keys(expected));
    actual.layers.forEach((layer, i) => {
      assert.deepEqual(Object.keys(layer), Object.keys(expected.layers[i]));
      layer.notes.forEach((note, j) => assert.deepEqual(Object.keys(note), Object.keys(expected.layers[i].notes[j])));
    });
  }
  assert.equal(live(), 0, 'format input/output buffers are reclaimed');
  comparisons++;
  return actual;
}
const n = (extra = {}) => ({beat: 0, duration: 1, midi: 60, velocity: .5, ...extra});
const base = (extra = {}) => ({version: 2, length: 4, layers: [{track: 0, notes: [n()]}], ...extra});

for (const value of [undefined, null, 1, true, 'x', [], {}, {version: 1}, {version: '2'}, base({layers: []})]) compare(value);
compare({version: 1, length: 4, layers: [[n()], [n({midi: 64})]]}, 3);
compare(base({layers: [{track: 1, notes: [n({id: 7}), n({id: 7}), n({id: 'x'}), n()]}]}));
compare(base({layers: [{track: 0, notes: [n(), n({id: 99})]}]}));
compare(base({layers: [{track: 0, notes: [n({id: Number.MAX_SAFE_INTEGER}), n(), n(), n()]}]}));
compare(base({layers: [{track: -0, notes: [n({beat: -0, midi: -0, velocity: -0, raw: -0})]}], cycle: [-0, 3], quantize: [1]}));

const odd = [undefined, null, NaN, Infinity, -Infinity, false, true, '', '1', [], {}, 1n, Symbol('x'), () => 1];
for (const key of ['version', 'length', 'layers', 'muted', 'soloed', 'quantize', 'instruments']) {
  for (const value of odd) compare(base({[key]: value}));
}
for (const key of ['id', 'beat', 'duration', 'midi', 'velocity', 'raw']) {
  for (const value of [...odd, -1, -0, 0, .25, 1, 127, 128, 4096, 4096 + 1e-6, 4096 + 2e-6, Number.MAX_SAFE_INTEGER]) {
    const note = n({[key]: value});
    compare(base({layers: [{track: 0, notes: [note]}]}));
    compare(base({layers: [{track: 0, notes: [note]}], quantize: [1, 0]}));
  }
}
for (const tracks of [undefined, 0, -1, NaN, Infinity, '3', null, 1, 2, 3, 4, 32]) {
  for (const track of [undefined, null, -0, -1, 0, 1, 2, 3, 31, .5, '0']) compare(base({layers: [{track, notes: [n()]}]}), tracks);
}
for (const value of [null, {}, base({length: 0}), base({layers: []}), base({muted: 'invalid'})]) compare(value, 0x100000000);
for (const value of [base(), base({layers: [{track: 0, notes: [n({midi: -1})]}]})]) {
  assert.throws(() => browserLoopFormat.sanitize(value, 0x100000000), RangeError);
  assert.throws(() => rust.sanitize(value, 0x100000000), RangeError);
  assert.equal(live(), 0, 'array-length failure still frees its buffer');
}
for (const cycle of [undefined, null, [], [0], [0, 4], [1, 3], [0, 4, 100], [1.5, 3], [-1, 4], [0, 5], ['0', 4], [0, Infinity]]) compare(base({cycle}));

for (const instrument of ['', 'piano', 'a'.repeat(200), 'a'.repeat(201), '🦆'.repeat(100), '🦆'.repeat(101), '\ud800', '\udc00', 'x\ud800y', '\ud800'.repeat(200), '\ud800'.repeat(201), '{"__noteNegativeZero":true}', ...odd]) {
  compare(base({instruments: [instrument, 'rhodes']}));
}
// Extra fields (including cycles and toJSON hooks) are not part of the stored schema.
const extra = base(); extra.unrelated = extra; extra.toJSON = () => { throw Error('unrelated hook'); };
compare(extra);
const arrayNote = []; Object.assign(arrayNote, n());
compare(base({layers: [{track: 0, notes: [arrayNote]}]}));
const arrayRoot = []; Object.assign(arrayRoot, base()); compare(arrayRoot);

let random = 0x95a13;
function rng() { random ^= random << 13; random ^= random >>> 17; random ^= random << 5; return (random >>> 0) / 0x100000000; }
const pick = list => list[Math.floor(rng() * list.length)];
for (let test = 0; test < 2500; test++) {
  const tracks = pick([1, 2, 3, 4]);
  const groups = [undefined, -1, 1, 3, Number.MAX_SAFE_INTEGER];
  const layers = Array.from({length: 1 + Math.floor(rng() * 5)}, (_, layer) => ({
    track: Math.floor(rng() * tracks), group: pick(groups), take: pick([undefined, 1, 2, -1, 4]), active: pick([true, false, undefined, 1]),
    notes: Array.from({length: 1 + Math.floor(rng() * 8)}, (_, i) => n({
      id: pick([undefined, i + 1, layer * 100 + i + 1, 0, 'invalid']),
      beat: Math.round(rng() * 2000) / 4, duration: Math.round(rng() * 200) / 4,
      midi: Math.floor(rng() * 128), velocity: rng() * 2 - .5, raw: pick([undefined, 0, 1.25, 4096, 'invalid']),
    })),
  }));
  compare(base({length: 4 + Math.floor(rng() * 1020), layers,
    muted: Array.from({length: tracks + 1}, () => pick([true, false, null, 1])),
    soloed: Array.from({length: tracks + 1}, () => pick([true, false, null, 1])),
    quantize: Array.from({length: tracks + 1}, () => pick([0, 1, .5, .25, .3, '1'])),
    instruments: ['piano', null, '🦆'.repeat(100)], cycle: pick([undefined, [0, 4], [1, 3], [3, 1]])}), tracks);
}
compare(base({layers: [{track: 0, notes: Array.from({length: 65536}, () => n())}]}));
compare(base({layers: [{track: 0, notes: Array.from({length: 65537}, () => n())}]}));

let tidyCases = 0;
for (const skip of [0, 1, 3, NaN, Infinity, -Infinity]) {
  for (let test = 0; test < 50; test++) {
    const source = Array.from({length: Math.floor(rng() * 15)}, (_, i) => ({track: i % 3, notes: [n()],
      group: pick([undefined, -0, 1, 3, -1, .5, NaN, Infinity, -Infinity]), take: i + 1,
      active: pick([true, false, undefined]), custom: {i}}));
    const expected = structuredClone(source), actual = structuredClone(source);
    const identities = actual.map(l => [l, l.notes, l.custom]);
    browserLoopFormat.tidy(expected, skip); rust.tidy(actual, skip);
    assert.deepEqual(actual, expected);
    actual.forEach((l, i) => assert.deepEqual([l === identities[i][0], l.notes === identities[i][1], l.custom === identities[i][2]], [true, true, true]));
    assert.equal(live(), 0); tidyCases++;
  }
}
// Allocation ownership survives decoder or host-view failures, not just success.
const failing = createRustLoopFormatBackend({...exports, note_loop_format_output: () => 0xffffffff});
assert.throws(() => failing.sanitize(base())); assert.equal(live(), 0);
assert.throws(() => readRustLoopFormatCore({}), /missing/);
assert.throws(() => readRustLoopFormatCore({...exports, note_loop_format_version: () => 99}), /version/);
const handle = exports.note_loop_format_new(1);
new Uint8Array(exports.memory.buffer, exports.note_loop_format_input(handle), 1)[0] = 255;
assert.equal(exports.note_loop_format_run(handle, 0), 0);
exports.note_loop_format_free(handle); exports.note_loop_format_free(handle); assert.equal(live(), 0);

installRustLoopFormat(rust);
assert.deepEqual(sanitize(base()), browserLoopFormat.sanitize(base()));
const layers = [{track: 0, notes: [n()], group: 1, take: 2, active: true}];
tidy(layers, 0); assert.equal(layers[0].group, undefined);
assert.throws(() => installRustLoopFormat(rust), /before the instrument/);
console.log(`PASS Rust loop format: ${comparisons} schema comparisons, ${tidyCases} take-group mutations, limits, v1 upgrades, IDs, UTF-16 strings and buffer cleanup`);
