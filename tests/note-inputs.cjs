// The on-screen keys' pointer input (src/input/keyboard.ts), the computer keys (computer-keys.ts) and keyboard
// activation of a focused key (key-activation.ts), each on the real note path with fake DOM events. The same inputs in
// the page are driven by tests/note-path.mjs.
const assert = require('node:assert/strict');
const notePath = require('./lib/note-path.cjs');
const {attachKeyboard: createKeyboard} = require('../src/input/keyboard.js');
const ownedKeyboards = [];
function attachKeyboard(...args) { const keys = createKeyboard(...args); ownedKeyboards.push(keys); return keys; }
const {attachComputerKeys, KEYMAP} = require('../src/input/computer-keys.js');
const {createKeyActivation: createActivation} = require('../src/input/key-activation.js');
const ownedActivations = [];
function createKeyActivation(...args) { const keys = createActivation(...args); ownedActivations.push(keys); return keys; }
const ok = m => console.log('PASS ' + m);
const target = () => { const on = {}; return {on, addEventListener(type, fn) { on[type] = fn; }}; };

try {
// --- On-screen keys: press, touch-height velocity, glissando, release; nothing outside a key
{
  const {bus, heard, settings, normalizer} = notePath({settings: {root: 5}});
  // Keys 100 px wide from x = 0, fingerings 48.. ; 200 px tall from y = 100.
  const keyEl = finger => ({dataset: {midi: String(finger)}, getBoundingClientRect: () => ({top: 100, height: 200, left: (finger - 48) * 100, width: 100})});
  const doc = {elementFromPoint: (x, y) => y >= 100 && y < 300 && x >= 0 ? keyEl(48 + Math.floor(x / 100)) : {dataset: {}}};
  const surface = Object.assign(target(), {ownerDocument: doc, captured: [], setPointerCapture(id) { this.captured.push(id); }});
  let audio = 0; const keys = attachKeyboard(surface, bus, {ensureAudio() { audio++; }});
  const ev = (x, y, id = 1) => ({pointerId: id, clientX: x, clientY: y, prevented: false, preventDefault() { this.prevented = true; }});
  const down = ev(50, 300 - 1e-9); surface.on.pointerdown(down);
  assert.equal(audio, 1); assert.deepEqual(surface.captured, [1]); assert.ok(down.prevented);
  const first = heard.find(e => e.hook === 'press').args[0];
  assert.equal(first.midi, 53, 'the key\'s fingering, in the key of F'); assert.ok(Math.abs(first.velocity - 1) < 1e-9, 'bottom of the key: full velocity');
  assert.equal(first.source, 'keys');
  surface.on.pointermove(ev(60, 120)); assert.deepEqual([...bus.held.keys()], [53], 'moving within a key plays nothing new');
  heard.length = 0; surface.on.pointermove(ev(150, 100));
  assert.deepEqual(heard.filter(e => e.hook === 'press' || e.hook === 'release').map(e => [e.hook, e.args[0].midi]), [['release', 53], ['press', 54]], 'glissando: the next key takes over');
  assert.equal(heard.find(e => e.hook === 'press').args[0].velocity, .35, 'top of the key: soft');
  assert.deepEqual([...keys.held], [[1, 54]]);
  surface.on.pointerdown(ev(250, 200, 2)); assert.deepEqual([...bus.held.keys()], [54, 55], 'a second finger');
  surface.on.pointerup(ev(250, 200, 2)); surface.on.pointercancel(ev(150, 200)); assert.equal(bus.held.size, 0); assert.equal(keys.held.size, 0);
  const miss = ev(50, 20); surface.on.pointerdown(miss); assert.equal(audio, 3, 'audio wakes on any press'); assert.equal(miss.prevented, false); assert.equal(bus.held.size, 0);
  settings.scaleMode = 'scale'; settings.scale = 'major'; normalizer.rebuild(); heard.length = 0;
  surface.on.pointerdown(ev(150, 200)); surface.on.pointermove(ev(250, 200));
  assert.deepEqual([...bus.held.keys()], [55], 'In key: two keys that snap to one pitch do not retrigger it');
  keys.reset(); assert.equal(keys.held.size, 0);
  ok('keys: press, touch-height velocity, glissando, multi-finger, cancel, misses, In key snapping, reset');
}
// --- Computer keys: the map, modifiers, fields, Esc, octave keys, a key keeps its pitch across an octave shift
{
  const {bus, normalizer} = notePath();
  normalizer.setKeys(48, 72);
  const win = target(), calls = [];
  const keys = attachComputerKeys(win, bus, {ensureAudio: () => calls.push('audio'), escape: () => calls.push('esc'), octave: d => { calls.push('oct' + d); normalizer.setKeys(normalizer.keyLow + 12 * d, normalizer.keyHigh + 12 * d); }});
  const key = (k, extra = {}) => Object.assign({key: k, repeat: false, metaKey: false, ctrlKey: false, altKey: false, target: {closest: () => null}}, extra);
  assert.equal(KEYMAP.get('a'), 0); assert.equal(KEYMAP.get('k'), 12); assert.equal(KEYMAP.get("'"), 17); assert.equal(KEYMAP.size, 18);
  win.on.keydown(key('a')); assert.deepEqual([...bus.held.keys()], [48]); assert.equal(bus.held.get(48).vel, .7);
  win.on.keydown(key('a', {repeat: true})); win.on.keydown(key('A')); assert.equal(bus.held.size, 1, 'repeats and the held key do not retrigger');
  win.on.keydown(key('g', {repeat: true})); assert.equal(bus.held.size, 1, 'a key\'s auto-repeat never plays, even for a key not held (its first press went elsewhere)');
  win.on.keydown(key('x')); assert.deepEqual(calls, ['audio', 'oct1']);
  win.on.keydown(key('s')); assert.deepEqual([...bus.held.keys()], [48, 62], 'after X the keys count from an octave up');
  win.on.keyup(key('a')); assert.deepEqual([...bus.held.keys()], [62], 'a key releases the pitch it started, across the shift');
  win.on.keyup(key('S')); assert.equal(bus.held.size, 0, 'released whatever its case');
  for (const mod of ['metaKey', 'ctrlKey', 'altKey']) win.on.keydown(key('d', {[mod]: true}));
  win.on.keydown(key('d', {target: {closest: sel => sel.includes('input') ? {} : null}}));
  assert.equal(bus.held.size, 0, 'Cmd/Ctrl/Alt and typing in a field never play');
  win.on.keydown(key('Escape')); win.on.keydown(key('z')); assert.deepEqual(calls.slice(-2), ['esc', 'oct-1']);
  win.on.keydown(key('q')); assert.equal(bus.held.size, 0, 'unmapped keys are quiet');
  win.on.keydown(key('j')); keys.reset(); win.on.keyup(key('j')); assert.equal(bus.held.size, 1, 'reset forgets (releaseAllNotes released it already)');
  ok('computer keys: home-row map, velocity 0.7, repeats, modifiers, fields, Esc, Z/X, pitch kept across a shift, reset');
}
// --- Keyboard activation (a11y): Enter/Space on a focused key
{
  const {bus, heard} = notePath({settings: {root: 2, scale: 'major', scaleMode: 'scale'}});
  let ready = false, audio = 0;
  const keys = createKeyActivation(bus, {ready: () => ready, ensureAudio: () => audio++});
  const c = {dataset: {midi: '61'}}, d = {dataset: {midi: '62'}};
  keys.press(c); assert.equal(bus.held.size, 0, 'not before the instrument is ready'); assert.equal(audio, 0);
  ready = true; keys.press(c); keys.press(c);
  assert.deepEqual([...bus.held.keys()], [64], 'C# fingering in D major: D# snaps up to E'); assert.equal(audio, 1);
  const p = heard.find(e => e.hook === 'press').args[0]; assert.deepEqual([p.source, p.velocity, p.player, p.x], ['a11y', .7, true, undefined]);
  keys.press(d); assert.equal(keys.held.get(d), 64, 'the D fingering sounds E as well');
  keys.release(c); assert.equal(bus.held.size, 0, 'the player has one voice per pitch: either key\'s release ends it, as before');
  keys.releaseAll(); assert.equal(bus.held.size, 0); assert.equal(keys.held.size, 0); keys.release(c);
  ok('key activation: ready gate, In key pitch, velocity 0.7, player source, one press per key, release, release all');
}
// --- A destination that throws as a note lights (lightOn) still lets each input's release end the voice it started:
// the input holds the sounded pitch before the note plays (master set its map before noteOn). Root D, so the pitch it
// holds is not the key it was given.
{
  const throwing = () => {
    const path = notePath({settings: {root: 2}});
    path.normalizer.setKeys(48, 72);
    path.bus.subscribe({name: 'throws', lightOn() { throw new Error('a scene broke'); }});
    return path;
  };
  const strike = fn => assert.throws(fn, /a scene broke/, 'the destination\'s error reaches the input');
  const live = voices => voices.filter(v => !v.released).map(v => v.midi);
  // On-screen keys.
  {
    const {bus, voices} = throwing();
    const keyEl = {dataset: {midi: '60'}, getBoundingClientRect: () => ({top: 100, height: 200, left: 0, width: 100})};
    const surface = Object.assign(target(), {ownerDocument: {elementFromPoint: () => keyEl}, setPointerCapture() {}});
    const keys = attachKeyboard(surface, bus, {ensureAudio() {}});
    const ev = {pointerId: 7, clientX: 50, clientY: 200, preventDefault() {}};
    strike(() => surface.on.pointerdown(ev));
    assert.deepEqual(live(voices), [62], 'C fingering sounds D'); assert.equal(keys.held.get(7), 62, 'the key holds the pitch it sounded');
    surface.on.pointerup(ev);
    assert.deepEqual(live(voices), [], 'lifting the finger ends it'); assert.equal(bus.held.size, 0);
  }
  // Computer keys.
  {
    const {bus, voices} = throwing(), win = target();
    attachComputerKeys(win, bus, {ensureAudio() {}, escape() {}, octave() {}});
    const key = k => ({key: k, repeat: false, metaKey: false, ctrlKey: false, altKey: false, target: {closest: () => null}});
    strike(() => win.on.keydown(key('a')));
    assert.deepEqual(live(voices), [50], 'A sounds D'); win.on.keyup(key('a'));
    assert.deepEqual(live(voices), [], 'its key-up ends it'); assert.equal(bus.held.size, 0);
  }
  // Key activation.
  {
    const {bus, voices} = throwing(), keys = createKeyActivation(bus, {ready: () => true, ensureAudio() {}});
    const c = {dataset: {midi: '60'}};
    strike(() => keys.press(c)); assert.deepEqual(live(voices), [62]); keys.release(c);
    assert.deepEqual(live(voices), [], 'its release ends it'); assert.equal(bus.held.size, 0);
  }
  // MIDI.
  {
    const h = require('./lib/midi-host.cjs')();
    h.settings.root = 2; h.normalizer.rebuild();
    h.bus.subscribe({name: 'throws', lightOn() { throw new Error('a scene broke'); }});
    strike(() => h.send(0x90, 60, 100));
    assert.deepEqual(live(h.voices), [62], 'MIDI 60 sounds D'); h.send(0x80, 60, 0);
    assert.deepEqual(live(h.voices), [], 'its note-off ends it'); assert.equal(h.bus.held.size, 0);
  }
  ok('a destination that throws on lightOn leaves no stuck voice: keys, computer keys, key activation and MIDI release the pitch they sounded');
}
// --- The keys' cost while a finger slides: a move that stays on its pitch reads no layout (as before the note bus), and
// a move to a new key costs what a press costs (one normalisation: the touch height and the key's place).
{
  let reads = 0;
  const keys = new Map(Array.from({length: 25}, (_, i) => [48 + i, {left: i * 100, width: 100}]));
  const counted = {get(p) { reads++; return keys.get(p); }};
  const {bus} = notePath({keys: counted});
  const keyEl = finger => ({dataset: {midi: String(finger)}, getBoundingClientRect: () => { reads++; return {top: 100, height: 200, left: (finger - 48) * 100, width: 100}; }});
  const surface = Object.assign(target(), {ownerDocument: {elementFromPoint: x => keyEl(48 + Math.floor(x / 100))}, setPointerCapture() {}});
  attachKeyboard(surface, bus, {ensureAudio() {}});
  const ev = (x, y) => ({pointerId: 3, clientX: x, clientY: y, preventDefault() {}});
  reads = 0; surface.on.pointerdown(ev(50, 200)); const press = reads;
  assert.ok(press > 0, 'a press reads the key (touch height, place)');
  reads = 0; for (let i = 0; i < 100; i++) surface.on.pointermove(ev(10 + (i % 80), 120 + i));
  assert.equal(reads, 0, '100 moves on the same key read no layout');
  assert.deepEqual([...bus.held.keys()], [48]);
  reads = 0; surface.on.pointermove(ev(150, 200));
  assert.equal(reads, press, 'a move to the next key costs what a press costs'); assert.deepEqual([...bus.held.keys()], [49]);
  surface.on.pointerup(ev(150, 200)); assert.equal(bus.held.size, 0);
  ok('keys: a slide reads no layout until the pitch changes, and a key change costs a press');
}

} finally {
  let cleanupError;
  for (const keys of [...ownedKeyboards, ...ownedActivations]) { try { keys.dispose?.(); } catch (error) { cleanupError ||= error; } }
  if (cleanupError) throw cleanupError;
}
