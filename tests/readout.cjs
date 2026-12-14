// The readout (src/ui/readout.ts) and the names it reads (src/core/music.ts): one or two notes name the last note
// struck, three or more the chord (slash chords when the bass is not the root); the first note out of silence reads at
// once, later ones after the 60 ms settle; with nothing sounding for 1.2 s the name goes; key and sound announce only
// changes; every announcement is a note-readout event and the store's session.readout. The fingertip tag, the pitch
// guide while a finger is on the canvas, and the hint that goes on the first note.
const assert = require('node:assert/strict');
const fakeDom = require('./lib/fake-dom.cjs');
const music = require('../src/core/music.js');
const {createReadout, createHint, READOUT_SETTLE_MS, READOUT_SILENCE_MS} = require('../src/ui/readout.js');

// ---- Names.
assert.equal(music.noteName(60), 'C4'); assert.equal(music.noteName(61), 'C♯4'); assert.equal(music.noteName(21), 'A0');
assert.equal(music.keyName({root: 2, scaleMode: 'chromatic', scale: 'major'}), 'D', 'Free: the root alone');
assert.equal(music.keyName({root: 9, scaleMode: 'scale', scale: 'minorPentatonic'}), 'A min pent');
assert.equal(music.keyName({root: 14, scaleMode: 'scale', scale: 'chromatic'}), 'D');
for (const [notes, name] of [[[60, 64, 67], 'C'], [[57, 60, 64], 'Am'], [[60, 64, 70], 'C7'], [[64, 67, 72], 'C/E'], [[60, 62, 67], 'Csus2'], [[62, 67, 72], 'Gsus4/D'],
  [[60, 63, 66, 69], 'Cdim7'], [[60, 64, 67, 71, 74], 'Cmaj9'], [[60, 61, 62], null], [[60, 72, 84], null], [[60, 64], null]]) assert.equal(music.chordName(notes), name, notes.join(' '));
assert.equal(music.SCALE_KEY_MODE.naturalMinor, 'minor'); assert.equal(music.SCALE_KEY_MODE.chromatic, undefined);

// ---- The readout on manual timers.
const dom = fakeDom(), events = [], store = {session: {readout: {note: '', bpm: null, key: '', sound: ''}}, get() { return {session: this.session}; }, setSession(p) { this.session = {...this.session, ...p}; }};
let now = 0, id = 0; const timers = new Map();
const clock = {setTimeout: (f, ms) => { timers.set(++id, {f, at: now + ms}); return id; }, clearTimeout: i => timers.delete(i)};
const run = ms => { const end = now + ms; for (;;) { const due = [...timers].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0]; if (!due) break; timers.delete(due[0]); now = due[1].at; due[1].f(); } now = end; };
const held = new Map(); let pointers = 0;
const readout = createReadout({document: dom.document, held: () => held, pointers: () => pointers, emit: (n, d) => events.push([n, d]), store, timers: clock});
const strike = m => { held.set(m, {}); readout.destination.lightOn({}, {midi: m}); };
const lift = m => { held.delete(m); readout.destination.lightOff({}, m); };
const notes = () => events.filter(e => e[0] === 'note-readout' && 'note' in e[1]).map(e => e[1].note);
strike(60);
assert.deepEqual(notes(), ['C4'], 'the first note out of silence reads at once'); assert.equal(dom.el('note-tag').textContent, 'C4'); assert.equal(store.session.readout.note, 'C4');
strike(64); assert.deepEqual(notes(), ['C4'], 'later notes wait for the chord to settle');
run(READOUT_SETTLE_MS - 1); assert.deepEqual(notes(), ['C4']);
strike(67); run(READOUT_SETTLE_MS); assert.deepEqual(notes(), ['C4', 'C'], 'three notes name the chord'); assert.equal(readout.note, 'C');
lift(60); run(READOUT_SETTLE_MS); assert.deepEqual(notes(), ['C4', 'C', 'G4'], 'two notes name the last struck');
lift(64); lift(67); run(READOUT_SETTLE_MS); assert.equal(dom.el('note-tag').textContent, 'G4', 'nothing sounding: the last label stays to fade');
run(READOUT_SILENCE_MS - READOUT_SETTLE_MS - 1); assert.equal(readout.note, 'G4');
run(1); assert.deepEqual(notes().at(-1), '', 'after 1.2 s of silence the Display lets the name go'); assert.equal(store.session.readout.note, '');
strike(62); lift(62); strike(62); run(READOUT_SILENCE_MS); assert.equal(readout.note, 'D4', 'a note sounding keeps its name');
// Key and sound: announced only when they change; the session keeps every field.
events.length = 0; readout.key('D minor'); readout.key('D minor'); readout.sound('Rhodes'); readout.sound('Rhodes'); readout.sound('Organ'); readout.publish({bpm: 96}); readout.publish({bpm: 96});
assert.deepEqual(events.map(e => e[1]), [{key: 'D minor'}, {sound: 'Rhodes'}, {sound: 'Organ'}, {bpm: 96}, {bpm: 96}], 'the tempo is announced as it is told');
assert.deepEqual(store.session.readout, {note: 'D4', bpm: 96, key: 'D minor', sound: 'Organ'});
// The fingertip tag and the pitch guide.
readout.moveTag(120, 340); assert.equal(dom.el('note-tag').style.left, '120px'); assert.equal(dom.el('note-tag').style.top, '340px');
pointers = 1; readout.update(false); assert.ok(dom.el('pitch-guide').classList.contains('show'), 'a finger on the canvas shows the guide');
pointers = 0; readout.update(false); assert.ok(!dom.el('pitch-guide').classList.contains('show'));
// The hint goes for good on the first note.
const hint = createHint(dom.document); hint.destination.lightOn(); hint.destination.lightOn();
assert.ok(dom.el('hint').classList.contains('gone')); assert.equal(hint.destination.name, 'hint'); assert.equal(readout.destination.name, 'readout');
console.log('PASS readout: note and chord names (slash chords), first note at once then a 60 ms settle, 1.2 s silence, key/sound on change, session, tag, guide, hint');
