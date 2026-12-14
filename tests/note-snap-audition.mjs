// The note editor's Snap to grid and audition (docs: src/ui/note-timeline.ts, src/ui/note-audition.ts).
// Snap: the drag rule (⌥ inverts snap), the shipped Rust note editor driving the shipped Rust looper with snap off and
// on, the off-grid notes it stores, plays at their own time and keeps through a save and a reload.
// Audition: the one owner's every transition, with a fake sink and clock (no audio is played here).
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustTimelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
import {createNoteAudition, MIN_MS} from '../src/ui/note-audition.js';
import '../src/ui/note-deal.js';
const {NoteTimeline} = await import('../src/ui/note-timeline.js');

const {exports} = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url))));
installRustLoopFormat(createRustLoopFormatBackend(exports));
const editors = createRustTimelineNotesBackend(exports), Looper = createRustLooperBackend(exports);
const near = (a, b, label) => assert(Math.abs(a - b) < 1e-9, `${label}: ${a} != ${b}`);
const onGrid = (beat, grid) => Math.abs(beat / grid - Math.round(beat / grid)) < 1e-9;
let cases = 0;

// ===== Snap: the rule. A drag lands freely with snap off, or with ⌥ held while it is on: ⌥ inverts snap.
const {freeDrag} = NoteTimeline;
assert.equal(freeDrag(true, false), false, 'snap on: on the grid (today\'s behaviour)');
assert.equal(freeDrag(true, true), true, 'snap on, ⌥: free (today\'s ⌥)');
assert.equal(freeDrag(false, false), true, 'snap off: free');
assert.equal(freeDrag(false, true), false, 'snap off, ⌥: on the grid');
cases += 4;

// ===== Snap through the shipped editor and looper.
function rig() {
  const r = {time: 0, events: [], timers: new Map(), id: 0};
  r.loop = Looper({clock: () => r.time, tempo: () => 120, meter: () => 4, countIn: () => 0,
    noteOn: (...a) => r.events.push(['on', ...a]), noteOff: (...a) => r.events.push(['off', ...a]), cancel() {}, click() {},
    onState() {}, onChange() {}, setTimer: fn => { const id = ++r.id; r.timers.set(id, fn); return id; }, clearTimer: id => { r.timers.delete(id); }});
  r.step = seconds => { const n = Math.max(1, Math.ceil(seconds / .025)); for (let i = 0; i < n; i++) { r.time += seconds / n; for (const fn of [...r.timers.values()]) fn(); } };
  return r;
}
const SONG = {version: 2, length: 8, layers: [{track: 0, notes: [{id: 1, beat: 1, duration: 1, midi: 60, velocity: .7}, {id: 2, beat: 4, duration: 1, midi: 67, velocity: .6}]}]};
// One pointer drag of note 1 at 100 px a beat and 10 px a semitone (the grid there: a 16th, 0.25 beats). snap/alt:
// the band's Snap and ⌥ as the timeline passes them (free = freeDrag).
function drag(r, {dx, dy = 0, snap, alt = false, resize = false}) {
  const editor = editors.create();
  try {
    const notes = r.loop.notes(false);
    editor.sync(notes, {length: r.loop.length, loop: true, quantize: [0, 0], enabled: true, revision: 1, meter: 4});
    assert(editor.press(1, 200, 50, 100, 10, resize, false), 'the press begins a drag');
    for (const k of [.25, .5, 1]) editor.motion(200 + dx * k, 50 + dy * k, freeDrag(snap, alt));
    const commit = editor.finish();
    assert(commit && commit.edits.length, 'the drag commits an edit');
    assert(r.loop.editNotes(commit.edits) > 0, 'the looper takes it');
    return r.loop.notes(false).find(n => n.id === 1);
  } finally { editor.dispose(); }
}
for (const [label, options, expect] of [
  ['snap on: a move lands on the grid, as before', {dx: 37, snap: true}, {beat: 1.25}],
  ['snap on with ⌥: free, as before', {dx: 37, snap: true, alt: true}, {beat: 1.37}],
  ['snap off: a move lands where it is let go', {dx: 37, snap: false}, {beat: 1.37}],
  ['snap off: finer than any grid', {dx: 3.3, snap: false}, {beat: 1.033}],
  ['snap off with ⌥: on the grid', {dx: 37, snap: false, alt: true}, {beat: 1.25}],
  ['snap off: pitch moves by whole semitones', {dx: 21, dy: -24, snap: false}, {beat: 1.21, midi: 62}],
  ['snap on: a resize ends on the grid', {dx: 37, snap: true, resize: true}, {duration: 1.25}],
  ['snap off: a resize ends where it is let go', {dx: 37, snap: false, resize: true}, {duration: 1.37}],
  ['snap off with ⌥: a resize ends on the grid', {dx: 37, snap: false, alt: true, resize: true}, {duration: 1.25}],
]) {
  const r = rig();
  r.loop.load(structuredClone(SONG));
  const n = drag(r, options);
  for (const [key, value] of Object.entries(expect)) near(n[key], value, label + ' (' + key + ')');
  if (!options.resize) assert.equal(n.duration, 1, label + ': the length is kept');
  if (options.resize) assert.equal(n.beat, 1, label + ': the start is kept');
  if (expect.beat != null) assert.equal(onGrid(n.beat, .25), !freeDrag(options.snap, !!options.alt), label + ': on the grid exactly when snapped');
  r.loop.stop(); cases++;
}

// Off-grid notes play at their own time, and keep it through a save and a reload.
{
  const r = rig();
  r.loop.load(structuredClone(SONG));
  const moved = drag(r, {dx: 37, snap: false});
  near(moved.beat, 1.37, 'stored off the grid');
  const resized = drag(r, {dx: -38.7, snap: false, resize: true});
  near(resized.duration, .613, 'resized off the grid');
  // Play from the start: note 1 sounds 1.37 beats in (0.685 s at 120 bpm), 1.13 beats before note 2.
  r.loop.locate(0); r.loop.play(); r.step(3);
  const on = midi => r.events.find(e => e[0] === 'on' && e[1] === midi);
  const off = midi => r.events.find(e => e[0] === 'off' && e[1] === midi);
  assert(on(60) && on(67), 'both notes sound');
  near(on(67)[3] - on(60)[3], (4 - 1.37) * .5, 'the off-grid start is played at its own time');
  near(off(60)[2] - on(60)[3], .613 * .5, 'the off-grid length is played as stored');
  r.loop.stop();
  // A save is the looper's snapshot (the website's IndexedDB copy, the desktop's song JSON): through text and back.
  const saved = JSON.parse(JSON.stringify(r.loop.snapshot()));
  const back = rig();
  back.loop.load(saved);
  const reloaded = back.loop.notes(false).find(n => n.midi === 60);
  near(reloaded.beat, 1.37, 'the start survives a reload');
  near(reloaded.duration, .613, 'the length survives a reload');
  assert.equal(JSON.stringify(back.loop.snapshot()), JSON.stringify(saved), 'a second save changes nothing');
  back.loop.stop(); cases += 2;
}

// ===== Audition: one note at a time through its track, released on every exit.
function audition({allowed = () => true} = {}) {
  const calls = [], timers = new Map(); let clock = 0, next = 0;
  const a = createNoteAudition({on: (t, m, v) => calls.push(['on', t, m, v]), off: (t, m) => calls.push(['off', t, m])},
    {allowed: () => allowed(), now: () => clock, later: (fn, ms) => { const id = ++next; timers.set(id, {fn, at: clock + ms}); return id; }, cancelLater: id => { timers.delete(id); }});
  const advance = ms => { clock += ms; for (const [id, t] of [...timers]) if (t.at <= clock) { timers.delete(id); t.fn(); } };
  return {a, calls, timers, advance};
}
{
  // A press starts the note on its own track at its velocity; let go after MIN_MS it stops at once.
  const {a, calls, timers, advance} = audition();
  assert(a.press(1, 64, .8));
  assert.deepEqual(calls, [['on', 1, 64, .8]]);
  assert.deepEqual(a.sounding, {track: 1, midi: 64, velocity: .8}); assert(a.held);
  advance(MIN_MS + 10); a.release();
  assert.deepEqual(calls.at(-1), ['off', 1, 64]); assert.equal(a.sounding, null); assert.equal(timers.size, 0);
  cases++;
}
{
  // Retrigger only on a pitch change: the same pitch (a move in time) does nothing; a new one stops the old first.
  const {a, calls} = audition();
  a.press(0, 60, .5);
  assert.equal(a.pitch(60), false);
  assert.deepEqual(calls, [['on', 0, 60, .5]], 'a move in time alone does not retrigger');
  assert(a.pitch(62));
  assert.deepEqual(calls.slice(1), [['off', 0, 60], ['on', 0, 62, .5]], 'the old pitch stops, the new one plays');
  assert.equal(a.pitch(62), false); a.pitch(59);
  assert.deepEqual(calls.slice(3), [['off', 0, 62], ['on', 0, 59, .5]]);
  a.release(); a.pitch(70);
  assert(!calls.some(c => c[2] === 70), 'no pitch follows once let go');
  a.stop(); cases++;
}
{
  // A click is heard: let go early, it sounds out to MIN_MS, then stops; a new press ends it at once.
  const {a, calls, timers, advance} = audition();
  a.press(0, 60, .5); advance(20); a.release();
  assert.equal(calls.length, 1, 'still sounding'); assert(!a.held); assert(a.sounding);
  advance(MIN_MS - 30); assert.equal(calls.length, 1);
  advance(20); assert.deepEqual(calls.at(-1), ['off', 0, 60]); assert.equal(a.sounding, null); assert.equal(timers.size, 0);
  a.press(0, 60, .5); advance(10); a.release(); a.press(1, 72, .9);
  assert.deepEqual(calls.slice(-2), [['off', 0, 60], ['on', 1, 72, .9]], 'the sounding-out note stops before the next');
  assert.equal(timers.size, 0, 'its timer is gone'); a.stop(); cases++;
}
{
  // Every other exit (pointer cancel, lost capture, Escape, blur, the band closing, a track change: the timeline's
  // cancel) stops it at once, held or sounding out, and twice is harmless.
  for (const early of [false, true]) {
    const {a, calls, timers, advance} = audition();
    a.press(0, 60, .5); if (early) { advance(5); a.release(); }
    a.stop(); a.stop();
    assert.deepEqual(calls, [['on', 0, 60, .5], ['off', 0, 60]]); assert.equal(timers.size, 0); assert.equal(a.sounding, null);
  }
  const {a, calls} = audition();
  a.press(0, 60, .5); a.dispose();
  assert.deepEqual(calls.at(-1), ['off', 0, 60]); assert.equal(a.press(0, 61, .5), false, 'nothing after dispose');
  cases++;
}
{
  // No preview during a recording pass: refused at the press and at a pitch change, and a pass that begins while one
  // sounds stops it (observe, on every publish).
  let open = false;
  const {a, calls} = audition({allowed: () => open});
  assert.equal(a.press(0, 60, .5), false); assert.deepEqual(calls, [], 'refused while a pass runs');
  open = true; a.press(0, 60, .5);
  a.observe(); assert.equal(calls.length, 1, 'an open gate keeps it');
  open = false; a.observe();
  assert.deepEqual(calls.at(-1), ['off', 0, 60], 'a pass that begins stops it'); assert.equal(a.sounding, null);
  open = true; a.press(0, 60, .5); open = false;
  assert.equal(a.pitch(64), false); assert.deepEqual(calls.at(-1), ['off', 0, 60], 'no new pitch in a pass, and the old one stops');
  cases++;
}
{
  // Invalid notes never sound; velocity is clamped to 0–1; a sink that throws never strands a note here.
  const {a, calls} = audition();
  assert.equal(a.press(0, 128, .5), false); assert.equal(a.press(-1, 60, .5), false); assert.equal(a.press(0, 60, NaN), false);
  assert.deepEqual(calls, []);
  a.press(0, 60, 3); assert.deepEqual(calls, [['on', 0, 60, 1]]); a.stop();
  const broken = createNoteAudition({on() { throw Error('busy'); }, off() {}}, {allowed: () => true});
  assert.throws(() => broken.press(0, 60, .5), /busy/); assert.equal(broken.sounding, null);
  cases++;
}
console.log(`PASS note editor: snap to grid and audition, ${cases} cases`);
