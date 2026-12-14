// The on-screen keys (src/ui/keyboard.ts) on the real normalizer and a fake DOM: one key per fingering for the octave
// shown (two octaves, one on a phone), keyed by the pitch each shows; labels on the C keys only; white keys share the
// width and black keys sit on the seams; keys outside the scale dim; a rebuilt keyboard lights what still sounds; the
// 'keys' destination lights and unlights; keyBounds is where a pitch's key is; the octave shift and its bounds.
const assert = require('node:assert/strict');
const fakeDom = require('./lib/fake-dom.cjs');
const notePath = require('./lib/note-path.cjs');
const {createKeyboardView, OCTAVE_MIN, OCTAVE_MAX} = require('../src/ui/keyboard.js');

function rig({root = 0, width = 1000, octaveBase = 48, scale = 'chromatic', scaleMode = 'chromatic'} = {}) {
  const dom = fakeDom(), path = notePath({settings: {root, scale, scaleMode}}), log = [];
  const settings = Object.assign(path.settings, {octaveBase});
  const held = new Map();
  const view = createKeyboardView({document: dom.document, normalizer: path.normalizer, settings: () => settings, viewportWidth: () => width, held: () => held,
    keyChanged: () => log.push('key'), releaseAll: () => log.push('release'), save: () => log.push('save'), prepare: () => log.push('prepare')});
  return {dom, view, settings, held, log, n: path.normalizer, keys: () => dom.el('keys').children};
}
// ---- Two octaves from the base, keyed by the pitch shown (root D: fingering 48 shows D3).
{
  const r = rig({root: 2});
  r.view.build();
  const keys = r.keys(), whites = keys.filter(k => k.classList.contains('white-key')), blacks = keys.filter(k => k.classList.contains('black-key'));
  assert.equal(keys.length, 25); assert.equal(whites.length, 15); assert.equal(blacks.length, 10);
  assert.deepEqual([r.n.keyLow, r.n.keyHigh], [48, 72], 'the normalizer has the keys\' range');
  assert.deepEqual([...r.view.keys.keys()].sort((a, b) => a - b), Array.from({length: 25}, (_, i) => 50 + i), 'keyed by the pitch each key shows');
  assert.equal(r.view.keys.get(50).dataset.midi, '48'); assert.equal(r.view.keys.get(50).dataset.pitch, '50');
  const labels = keys.filter(k => k.children.length).map(k => [k.dataset.midi, k.children[0].className, k.children[0].textContent]);
  assert.deepEqual(labels, [['48', 'key-label', 'D3'], ['60', 'key-label', 'D4'], ['72', 'key-label', 'D5']], 'only the C keys carry their octave, named as they sound');
  assert.equal(whites[0].style.left, 'calc(0% + 1px)'); assert.equal(whites[0].style.width, 'calc(' + 100 / 15 + '% - 2px)');
  const cs = r.view.keys.get(51); assert.equal(cs.style.width, 100 / 15 * .62 + '%'); assert.equal(cs.style.left, (100 / 15 - 100 / 15 * .62 / 2) + '%', 'C# sits on the C–D seam');
  assert.equal(r.log.filter(l => l === 'key').length, 1, 'the readout\'s key follows every build');
  assert.equal(r.dom.el('oct-down').disabled, false); assert.equal(r.dom.el('oct-up').disabled, false);
  // keyBounds: the key showing a pitch, or nothing.
  r.view.keys.get(62).rect = {left: 340, width: 40}; assert.deepEqual(r.view.keyBounds(62), {left: 340, width: 40}); assert.equal(r.view.keyBounds(20), undefined);
}
// ---- A phone: one octave.
{ const r = rig({width: 390}); r.view.build(); assert.equal(r.keys().length, 13); assert.equal(r.n.keyHigh, 60); }
// ---- In key: keys outside the scale dim; Free: none.
{
  const r = rig({root: 2, scale: 'major', scaleMode: 'scale'}); r.view.build();
  const out = [...r.view.keys].filter(([, el]) => el.classList.contains('out')).map(([p]) => p % 12).sort((a, b) => a - b);
  assert.deepEqual([...new Set(out)], [0, 3, 5, 8, 10], 'D major leaves C, D#, F, G#, A# dim');
  r.settings.scaleMode = 'chromatic'; r.view.rebuildScale();
  assert.ok([...r.view.keys.values()].every(el => !el.classList.contains('out')), 'Free: every key lit');
  r.dom.el('guide-lines').innerHTML = 'x'; r.view.rebuildScale(); assert.equal(r.dom.el('guide-lines').children.length, 0, 'the guide has no lines');
}
// ---- Lights: the 'keys' destination, and a rebuild relights what still sounds.
{
  const r = rig(); r.view.build();
  const note = {voices: new Map()};
  r.view.destination.lightOn(note, {midi: 60, velocity: .8});
  const key = r.view.keys.get(60);
  assert.ok(key.classList.contains('pressed')); assert.equal(key.style['--pressed-level'], '0.80'); assert.equal(note.keyEl, key);
  r.view.destination.lightOn({voices: new Map()}, {midi: 61, velocity: 1.7}); assert.equal(r.view.keys.get(61).style['--pressed-level'], '1.00', 'harder notes glow brighter, up to 1');
  r.view.destination.lightOff(note); assert.ok(!key.classList.contains('pressed'));
  const missing = {voices: new Map()}; r.view.destination.lightOn(missing, {midi: 100, velocity: .5}); assert.equal(missing.keyEl, undefined, 'a pitch without a key lights none');
  r.held.set(64, {voices: new Map()}); r.view.build();
  assert.equal(r.held.get(64).keyEl, r.view.keys.get(64)); assert.ok(r.view.keys.get(64).classList.contains('pressed'), 'a rebuilt keyboard lights the keys still sounding');
  assert.equal(r.view.keys.get(64).getAttribute('aria-pressed'), 'true');
}
// ---- Each key is a button named by the pitch it shows, the lowest the one tab stop; lit keys are pressed (Phase 4: was
// release-ui.js watching the keys).
{
  const r = rig(); r.view.build();
  const keys = [...r.view.keys.entries()].sort((a, b) => a[0] - b[0]);
  assert.ok(keys.every(([, k]) => k.getAttribute('role') === 'button' && k.getAttribute('aria-pressed') === 'false'));
  assert.equal(r.view.keys.get(48).getAttribute('aria-label'), 'C 3'); assert.equal(r.view.keys.get(61).getAttribute('aria-label'), 'C sharp 4');
  assert.deepEqual(keys.filter(([, k]) => k.tabIndex === 0).map(([m]) => m), [keys[0][0]], 'the lowest key is the one tab stop');
  const note = {voices: new Map()};
  r.view.destination.lightOn(note, {midi: 61, velocity: .5}); assert.equal(r.view.keys.get(61).getAttribute('aria-pressed'), 'true');
  r.view.destination.lightOff(note); assert.equal(r.view.keys.get(61).getAttribute('aria-pressed'), 'false');
  assert.equal(r.view.keys.get(48).children[0].tagName, 'SPAN', 'the C label is a span');
}
// ---- The octave shift: release first, then the base, save, rebuild, prepare; bounded C1..C4.
{
  const r = rig(); r.view.build(); r.log.length = 0;
  r.view.shiftOctave(1); assert.equal(r.settings.octaveBase, 60); assert.deepEqual(r.log, ['release', 'save', 'key', 'prepare']);
  assert.equal(r.dom.el('oct-up').disabled, true, 'at the top base the up chevron is off'); assert.equal(OCTAVE_MAX, 60);
  r.log.length = 0; r.view.shiftOctave(1); assert.deepEqual(r.log, [], 'past the top: nothing happens');
  r.settings.octaveBase = OCTAVE_MIN + 12; r.view.build(); r.view.shiftOctave(-1); assert.equal(r.settings.octaveBase, OCTAVE_MIN); assert.equal(r.dom.el('oct-down').disabled, true);
  r.log.length = 0; r.view.shiftOctave(-1); assert.deepEqual(r.log, []);
}
console.log('PASS keyboard keys: two octaves (one on a phone) keyed by the pitch shown, named buttons, C labels, seams, scale dimming, lights and relighting, keyBounds, octave shift and bounds');
