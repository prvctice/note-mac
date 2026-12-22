// The Sound panel with the stock suite (desktop): on a fake DOM, src/ui/sound-controls.ts lists exactly the stock
// instruments (the library's bundled entries, from the real definitions in rust/instrument/suite/) then the player's own
// in their column, with no old built-in; the chosen one's pad and three knobs replace Release, Tone and Reverb, its knobs
// carry its own labels and readouts and a turn reaches the pad model; a capture with no controls keeps the old knobs.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path');
const fakeDom = require('./lib/fake-dom.cjs');
const NoteInstruments = require('../src/audio/audio-instruments.js');
const {ROOT_NAMES, SCALE_LABELS} = require('../src/core/music.js');
const {createSoundControls, knobWords, levelFromText, readoutText, readoutValue} = require('../src/ui/sound-controls.js');

const SUITE = ['note-overtone', 'note-piano', 'note-phase-77', 'note-electric-piano', 'note-organ', 'note-clav', 'note-bells', 'note-waves', 'note-bass', 'note-synth', 'note-strings', 'note-star-saw',
  'note-reed-71', 'note-pocket-bass', 'note-parlor-poly'];
const definition = id => JSON.parse(fs.readFileSync(path.join(__dirname, '..', 'rust', 'instrument', 'suite', id + '.json'), 'utf8'));
const controlsOf = def => !def.macros?.length ? [] : ['pad_x', 'pad_y', 'k1', 'k2', 'k3'].map(name => def.macros.find(m => m.name === name))
  .map(m => ({name: m.name, label: m.label, default: m.default, poles: m.poles || null,
    readout: m.readout ? {from: m.readout.from, to: m.readout.to, unit: m.readout.unit || '', exponential: m.readout.curve === 'exponential'} : null}));
const listing = [...SUITE.map(id => { const d = definition(id); return {id, name: d.name, description: d.description, bundled: true, controls: controlsOf(d)}; }),
  {id: 'porch-pluck', name: 'Porch pluck', description: 'Captured.', bundled: false, controls: []}];

// The instrument buttons dispatch note-manual-instrument on the window.
globalThis.window ??= new EventTarget();
const {document, el} = fakeDom();
const place = (id, parent, cls) => { const e = el(id); if (cls) e.className = cls; parent.append(e); return e; };
const editor = document.createElement('div'); editor.className = 'instrument-editor';
const subtitle = document.createElement('h3'); subtitle.className = 'space-subtitle'; editor.append(subtitle);
place('instrument-description', editor);
const character = document.createElement('div'); character.className = 'menu-character'; editor.append(character);
for (const id of ['set-attack', 'set-release', 'set-brightness', 'set-reverb', 'set-volume', 'set-k1', 'set-k2', 'set-k3']) {
  const row = document.createElement('div'); row.className = 'panel-row field-knob'; character.append(row);
  const label = document.createElement('label'); row.append(label);
  place(id, row); place(id + '-val', row, 'panel-val');
}
place('sound-pad', character, 'sound-pad');
for (const id of ['rotary', 'organ-registration', 'organ-chorus']) { const row = place(id + '-row', character, 'panel-row'); place(id + '-buttons', row, 'panel-segmented'); }

const settings = {instrument: 'note-piano', attackMs: 16, releaseMs: 700, brightness: 8500, reverb: .35, volume: .85,
  rotary: 'slow', organRegistration: 'original', organChorus: 'off', scale: 'chromatic', scaleMode: 'chromatic', root: 0, bpm: 100};
// The pad model as src/desktop/pad.ts keeps it: the chosen instrument's controls, the track's own values.
const values = {}, sets = [], listeners = [];
const pad = {
  controls() { const e = listing.find(r => r.id === settings.instrument); if (!e || !e.controls.length) return null;
    return e.controls.map(c => ({...c, value: values[e.id]?.[c.name] ?? c.default})); },
  set(v) { sets.push(v); values[settings.instrument] = {...values[settings.instrument], ...v}; listeners.forEach(fn => fn()); },
  onChange(fn) { listeners.push(fn); }};
const {createMixer, armedTrackLevel} = require('../src/audio/mixer.js');
const shape = require('../src/audio/audio-engine.js').mixerShape(6);
let armed = 0;
const writes = [], monitor = [];
settings.mixer = shape.normalize({});
const mixer = createMixer({shape, settings: () => settings, save() {},
  engine: {setMixer(channel, values) { writes.push([channel, values.level]); }},
  emit(type, e) { if (type === 'note-mixer' && e.channel === 'track' + armed) controls.renderLevel(); }});
const track = armedTrackLevel(mixer, () => armed);
place('restore-monitor', editor);
const controls = createSoundControls({
  ...track,
  document, settings: () => settings, save() {}, refresh: () => controls.render(),
  instruments: NoteInstruments, selectInstrument: id => { settings.instrument = id; controls.render(); },
  library: {list: () => listing, playable: () => true, word: () => ''}, pad,
  muted: () => false, setMuted() {}, engine: {setReverb() {}, setVolume(v) { monitor.push(v); }, setRotary() {}, setOrganChorus() {}},
  scales: ['chromatic'], scaleLabels: SCALE_LABELS, rootNames: ROOT_NAMES, setScale() {}, setScaleMode() {}, setRoot() {},
  click: {tap() {}, tapTempo() {}, showTempo() {}}, clampTempo: b => b});
controls.render();

// Play an electric part, then arm Piano. A turn and a reset must never touch output or another strip.
const level = el('set-volume'), turn = text => { level.value = String(levelFromText(text)); level.fire('input'); };
settings.instrument = 'note-phase-77'; controls.render(); turn('-3');
armed = 1; settings.instrument = 'note-piano'; controls.render();
assert.equal(+level.value, 0);
const before = structuredClone(settings.mixer);
writes.length = 0;
for (const [text, db] of [['−14 dB', -14], ['Off', -60], ['0', 0], ['300%', 6], ['100%', 0]]) {
  turn(text);
  assert.equal(mixer.get('track1').level, db);
  assert.equal(+level.value, db);
  assert.equal(settings.volume, .85);
  for (const id of Object.keys(before)) if (id !== 'track1') assert.deepEqual(settings.mixer[id], before[id]);
}
assert.deepEqual(writes, [-14, -60, 0, 6, 0].map(db => ['track1', db]));
assert.deepEqual(monitor, []);
mixer.set('track1', {level: -8});
assert.equal(el('set-volume-val').textContent, '−8 dB');
armed = 0; controls.renderLevel();
track.setTrackLevel('track1', -20);
assert.equal(+level.value, -3);
assert.equal(mixer.get('track1').level, -8);
el('restore-monitor').fire('note-restore-monitor');
assert.deepEqual(monitor, [1]);
assert.equal(el('restore-monitor').hidden, false);
assert.equal(el('restore-monitor').dataset.output, '0 dB');
assert.equal(+level.value, -3);
assert.ok(Number.isNaN(levelFromText('oops')));
controls.render();

const buttons = () => el('instrument-buttons').children;
assert.deepEqual(buttons().map(b => b.dataset.value), [...SUITE, 'porch-pluck'], 'exactly the suite, then the library');
assert.deepEqual(buttons().map(b => b.textContent || b.getAttribute('aria-label')).slice(0, 9), ['Studio Piano', 'Piano', 'Phase 77', 'Electric piano', 'Organ', 'Clav', 'Bells', 'Waves', 'Bass']);
assert.ok(buttons().every(b => !NoteInstruments.list.some(i => i.id === b.dataset.value)), 'no old built-in is offered');
assert.ok(buttons().at(-1).classList.contains('is-library') && !buttons()[0].classList.contains('is-library'));
assert.ok(el('instrument-buttons').classList.contains('is-suite'));
console.log('PASS the panel lists exactly the stock instruments, then the library\'s own in their column');

const shown = id => !el(id).closest('.panel-row').hidden;
for (const id of SUITE) {
  buttons().find(b => b.dataset.value === id).click();
  const def = definition(id), c = controlsOf(def);
  // The list names it: the name and line step aside (kept for a screen reader; the line describes the pad).
  assert.equal(subtitle.textContent, def.name);
  assert.equal(el('instrument-description').textContent, def.description);
  if (id === 'note-phase-77') {
    assert.ok(el('sound-pad').hidden, 'Phase 77 uses the Sound square');
    continue;
  }
  assert.ok(editor.classList.contains('is-played'), id + ': its name and line give the pad their room');
  assert.ok(!el('sound-pad').hidden, id + ' shows its pad');
  assert.ok(!shown('set-release') && !shown('set-brightness') && !shown('set-reverb'), id + ': the generic knobs give way');
  assert.ok(shown('set-volume'), 'Level stays');
  ['k1', 'k2', 'k3'].forEach((k, i) => {
    assert.ok(shown('set-' + k));
    assert.equal(el('set-' + k).closest('.panel-row').querySelector('label').textContent, knobWords(c[2 + i].label).name);
    assert.equal(el('set-' + k + '-val').textContent, readoutText({...c[2 + i], value: c[2 + i].default}));
  });
  assert.ok(character.classList.contains('is-played'));
  // A turn reaches the pad model, by name.
  el('set-k2').value = '0.9'; el('set-k2').fire('input');
  assert.deepEqual(sets.at(-1), {k2: 0.9});
  assert.equal(el('set-k2-val').textContent, readoutText({...c[3], value: 0.9}));
  el('set-k3').value = '0.89'; el('set-k3').fire('input');
  assert.deepEqual(sets.at(-1), {k3: 0.89});
  el('set-k3').fire('note-knob-reset');
  assert.deepEqual(sets.at(-1), {k3: c[4].default});
  assert.equal(values[id].k2, 0.9);
  assert.equal(mixer.get('track0').level, -3);
  assert.deepEqual(monitor, [1]);
}
console.log('PASS Phase 77 uses the Sound square and each other stock instrument exposes its pad and three knobs');

// The readout's typed inverse.
const decay = {name: 'k2', label: 'Decay', value: 0.5, default: 0.5, readout: {from: 1.5, to: 6, unit: 's', exponential: true}};
assert.equal(readoutText(decay), '3.0 s'); assert.ok(Math.abs(readoutValue(decay, '3.0') - 0.5) < 1e-9);
assert.equal(readoutText({...decay, readout: {from: 0, to: 100, unit: '%', exponential: false}}, 0.45), '45%');

// A capture with no controls: the old Release, Tone and Reverb, no pad.
buttons().find(b => b.dataset.value === 'porch-pluck').click();
assert.ok(el('sound-pad').hidden && !shown('set-k1'));
assert.ok(shown('set-release') && shown('set-brightness') && shown('set-reverb'));
assert.ok(!character.classList.contains('is-played'));
assert.ok(!editor.classList.contains('is-played'), 'a capture keeps its name and line');
assert.equal(subtitle.textContent, 'Porch pluck'); assert.equal(el('instrument-description').textContent, 'Captured.');
console.log('PASS a capture without player controls keeps Release, Tone and Reverb');
