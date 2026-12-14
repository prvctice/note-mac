// The web host's state lane (src/web/state-lane.js) gives the page exactly what it gave when every poll rebuilt every
// lane: a scripted session (a long song loaded, drums, the Mixer, the click, playing, a recording pass with keys held,
// undo and redo, a track removed and restored, a tempo change, cleared) is read both ways after every step, through
// the song control over the built note_core.wasm (src/web/control.js), and the lanes and the deltas compared exactly.
// Pure Node: no browser, no audio.
//   NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs tests/state-lane.mjs
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createSongControl} from '../src/web/control.js';
import {createControlLanes, createStateLane} from '../src/web/state-lane.js';

const core = (await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url)))).instance.exports;
let now = 1;
const control = createSongControl(core, {now, selection: 'note-piano'});
const ok = out => { assert.equal(out.error, null, out.error); return out; };

// The host's small lanes (changed in place, as host.js changes S.soundFields).
const small = {health: {phase: 'ready', ready: true}, soundFields: {revision: 1, tracks: [{}, {}, {}, {}]}};
const smallList = () => [['health', small.health], ['soundFields', small.soundFields]];

// The way it was (host.js at 418ebe00): every lane whole, compared by its JSON, every change copied.
function legacyLane() {
  let revision = 0, previousRevision = 0, lastChanges = [];
  const seen = new Map(), values = new Map();
  return {delta(after) {
    const lanes = control.lanes(now);
    const list = [...smallList(), ['click', lanes.click], ['loop', lanes.loop], ['transport', lanes.transport], ['drums', lanes.drums]];
    const changes = [];
    for (const [type, value] of list) {
      const change = {type, value}, key = JSON.stringify(value);
      if (seen.get(type) === key) continue;
      seen.set(type, key); values.set(type, structuredClone(change)); changes.push(structuredClone(change));
    }
    if (changes.length) { previousRevision = revision; revision++; lastChanges = changes; }
    const full = after === 0 || (after !== revision && after !== previousRevision);
    return {version: 1, revision, baseRevision: after, full, changes: full ? [...values.values()].map(c => structuredClone(c)) : after === revision ? [] : structuredClone(lastChanges)};
  }};
}
const controlLanes = createControlLanes(since => control.lanesSince(since, now));
const lane = createStateLane({version: 1, list: () => {
  const {lanes, versions} = controlLanes.read();
  return [...smallList(), ['click', lanes.click, versions.click], ['loop', lanes.loop, versions.loop], ['transport', lanes.transport, versions.transport], ['drums', lanes.drums, versions.drums]];
}});
const legacy = legacyLane();

// Two pages polling (the main window, one a few polls behind: deltas from an older base, then full snapshots).
let at = 0, oldAt = 0, behind = 0, steps = 0, quiet = 0;
const parts = [];
function check(step) {
  steps++;
  const before = controlLanes.held;
  const delta = lane.delta(at), old = legacy.delta(oldAt);
  assert.deepEqual(delta, old, step + ': the delta');
  at = delta.revision; oldAt = old.revision;
  // The composed lanes are the whole lanes, now.
  const whole = control.lanes(now);
  for (const name of ['loop', 'transport', 'click', 'drums', 'mixer']) assert.deepEqual(controlLanes.lanes[name], whole[name], step + ': ' + name);
  // What the control sent this poll.
  const held = controlLanes.held;
  parts.push(Object.keys(held).filter(k => held[k] !== before[k]));
  if (!delta.changes.length) quiet++;
  // A page that polls every third step only.
  if (steps % 3 === 0) {
    const late = lane.delta(behind), lateOld = legacy.delta(behind);
    assert.deepEqual(late, lateOld, step + ': a page behind');
    behind = late.revision;
  }
  return parts[parts.length - 1];
}
const pump = (n, step = 0.01) => { for (let k = 0; k < n; k++) { now += step; ok(control.pump(now)); } };
const loop = (action, track, value) => ok(control.message({type: 'loop', action, track, value, ticket: null}, now));

check('start');
assert.deepEqual(check('nothing changed'), [], 'a poll with nothing changed sends no part');
const layers = [];
for (let track = 0; track < 4; track++)
  for (let start = 0; start < 256; start += 32)
    layers.push({track, span: [start, start + 32], notes: Array.from({length: 64}, (_, k) => ({beat: start + k * 0.5, midi: 40 + track * 9 + (k * 5 % 12), duration: 0.45, velocity: 0.7}))});
assert.equal(ok(control.load({version: 2, length: 256, layers}, now)).result, true);
check('loaded');
ok(control.message({type: 'drumKits', ids: ['note-kit-basement']}, now));
ok(control.message({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 8], on: true, velocity: null}, gesture: 1}, now));
check('drums');
ok(control.message({type: 'mixer', strip: 2, key: 'pan', value: 0.25}, now));
ok(control.message({type: 'click', action: 'set', enabled: true}, now));
check('mixer and click');
assert.deepEqual(check('quiet again'), []);
// Stopped with nothing running: no timer to pump for.
assert.equal(ok(control.pump(now)).next, null, 'stopped: nothing is due');
loop('play');
const next = ok(control.pump(now)).next;
assert.ok(next > now && next <= now + 0.025 + 1e-9, 'playing: the looper tick is due within 25 ms (' + (next - now) + ')');
for (let k = 0; k < 30; k++) { pump(10); const sent = check('playing ' + k); assert.ok(!sent.includes('song') && !sent.includes('draft'), 'playing sends no song: ' + sent); }
loop('stop');
check('stopped');
loop('arm', 2);
loop('record');
check('record');
for (let k = 0; k < 30; k++) {
  const midi = 50 + k % 10;
  ok(control.capture({on: true, midi, velocity: 0.7, heard: now}, now));
  pump(10); check('key down ' + k);
  pump(10); const held = check('key held ' + k);
  assert.ok(!held.includes('draft') && !held.includes('song'), 'a held key resends no drafted note: ' + held);
  ok(control.capture({on: false, midi, velocity: 0, heard: now}, now));
  pump(10); check('key up ' + k);
}
assert.ok(control.lanes(now).transport.pass.length >= 30, 'the pass holds the notes');
for (let k = 0; k < 10; k++) { pump(10); const sent = check('pass ' + k); assert.deepEqual(sent.filter(s => s === 'song' || s === 'draft'), [], 'only the playhead moved'); }
loop('stop');
check('recorded');
loop('undo'); check('undo');
loop('redo'); check('redo');
loop('removeTrack', 1); check('track removed');
loop('undo'); check('removal undone');
ok(control.message({type: 'tempo', bpm: 132}, now)); check('tempo');
small.soundFields.revision++; small.soundFields.tracks[1].attitude = {character: 'tape', axes: [0.2, 0.4]};
check('the host changed a small lane in place');
loop('clear'); check('cleared');
// A fresh page (after 0) gets the full state.
assert.deepEqual(lane.delta(0), legacy.delta(0), 'a fresh page');
control.free();
console.log(`state lane: ${steps} steps compared with the whole lanes; ${quiet} polls with nothing changed sent nothing`);
