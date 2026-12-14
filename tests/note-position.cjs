// Where a note blooms (src/core/note-normalizer.ts position and normalize): above the on-screen key showing its pitch,
// else by the keyboard's reconstructed spacing; and plan fix 1, a MIDI note is placed on the key it sounds (and that
// key is the one main.js lights: keyElements is keyed by the pitch a key shows). The lit key and the scene position in
// the page are checked by tests/note-path.mjs.
const assert = require('node:assert/strict');
const notePath = require('./lib/note-path.cjs');
const WHITE = [0, 2, 4, 5, 7, 9, 11];

// --- The original checks: visible key centre, hidden spacing, octave and transposition keep a key's place.
{
  const keys = new Map(), {normalizer: n, settings} = notePath({keys, width: 600, compact: true});
  n.setKeys(48, 60);
  keys.set(55, {left: 340, width: 40});
  assert.equal(n.position(55).x, .6, 'visible key center maps to its actual screen coordinate');
  keys.set(55, {left: 0, width: 0});
  let previous = 0; for (let m = 48; m <= 60; m++) { const x = n.position(m).x; assert.ok(x > previous && x < 1, 'hidden keyboard retains left-to-right pitch spacing'); previous = x; }
  const x = n.position(55).x; n.setKeys(60, 72);
  assert.equal(n.position(67).x, x, 'octave changes preserve relative key position');
  settings.root = 2;
  assert.equal(n.position(69).x, x, 'transposition preserves the source key position');
  const y = n.position(69).y; assert.ok(y >= .34 && y <= .64); assert.equal(n.position(69).y, y, 'y is stable per pitch');
  console.log('PASS note position: visible key centre, hidden spacing, octave and transposition');
}

// --- Fix 1. The keyboard as main.js builds it: one key per fingering low..high, keyed by the pitch it shows
// (transpose(fingering)); white keys share the width, black keys sit on the seams.
function keyboard(n, low, high, width) {
  const keys = new Map(), whites = [];
  for (let m = low; m <= high; m++) if (WHITE.includes(m % 12)) whites.push(m);
  const w = width / whites.length;
  whites.forEach((m, i) => keys.set(n.transpose(m), {left: i * w, width: w, finger: m}));
  for (let m = low; m <= high; m++) if (!WHITE.includes(m % 12)) {
    const lower = whites.filter(x => x < m).length - 1, centre = (lower + 1) * w;
    keys.set(n.transpose(m), {left: centre - w * .31, width: w * .62, finger: m});
  }
  return keys;
}
{
  const width = 1200, live = new Map();
  const path = notePath({keys: live, width, settings: {root: 2, scale: 'major', scaleMode: 'scale'}});
  const {normalizer: n, bus} = path;
  // The octave shifted down once (Z): fingerings C3..C5 (48 -> 36 .. 60).
  n.setKeys(36, 60); n.rebuild();
  for (const [pitch, rect] of keyboard(n, 36, 60, width)) live.set(pitch, rect);
  const centre = pitch => { const r = live.get(pitch); return r ? Math.min(.97, Math.max(.03, (r.left + r.width / 2) / width)) : null; };
  const rows = [];
  const check = (label, raw, want) => {
    const note = bus.on(raw); bus.off({source: raw.source, midi: note.midi});
    const lit = live.has(note.midi) ? note.midi : null, placedOn = want.placedOn;
    rows.push({input: label, sounds: note.midi, lights: lit, x: +note.x.toFixed(4), placedOnKeyShowing: placedOn});
    assert.equal(note.midi, want.sounds, label + ' sounds ' + want.sounds);
    assert.equal(lit, want.lights, label + ' lights the key showing ' + want.lights);
    if (placedOn != null) assert.equal(note.x, centre(placedOn), label + ' is placed over the key showing ' + placedOn);
    else assert.equal(note.x, n.position(note.midi).x, label + ' off the keyboard: placed by the keyboard\'s spacing');
  };
  // MIDI notes sound unshifted by the on-screen octave: transposed to D, snapped In key; placed on the key they light.
  check('MIDI 60 (C4, the top key)', {source: 'midi', note: 60, velocity: 100}, {sounds: 62, lights: 62, placedOn: 62});
  check('MIDI 49 (C#3, out of D major)', {source: 'midi', note: 49, velocity: 100}, {sounds: 52, lights: 52, placedOn: 52});
  check('MIDI 41 (F2)', {source: 'midi', note: 41, velocity: 100}, {sounds: 43, lights: 43, placedOn: 43});
  check('MIDI 30 (F#1, below the keys)', {source: 'midi', note: 30, velocity: 100}, {sounds: 33, lights: null, placedOn: null});
  check('MIDI 72 (C5, above the keys)', {source: 'midi', note: 72, velocity: 100}, {sounds: 74, lights: null, placedOn: null});
  // On-screen keys (unchanged): the touched key's fingering transposed; an out-of-scale key snaps (the scale pitch
  // lights) but blooms above the key under the finger.
  check('key C4 (fingering 48 after Z)', {source: 'keys', key: 48, touch: .5}, {sounds: 50, lights: 50, placedOn: 50});
  check('key C#3 (fingering 37, out of D major)', {source: 'keys', key: 37, touch: .5}, {sounds: 40, lights: 40, placedOn: 39});
  check('computer A (lowest key, fingering 36)', {source: 'computer', offset: 0}, {sounds: 38, lights: 38, placedOn: 38});
  check('computer W (fingering 37)', {source: 'computer', offset: 1}, {sounds: 40, lights: 40, placedOn: 39});
  // Before the fix a MIDI note bloomed over the key showing its raw number: MIDI 49 over the key showing 49 (fingering
  // 47), three semitones left of the key it lit.
  assert.notEqual(centre(49), centre(52));
  console.table(rows);
  console.log('PASS fix 1: a MIDI note (root D, In key, octave shifted) is placed on the key it sounds and lights; on-screen keys unchanged');
}
