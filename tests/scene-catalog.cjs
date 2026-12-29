/* Verifies scene-catalog.js against itself (shape, aliasing, looks, lookFor, declared
   settings: every look and subject value inside its setting's declared range, step or options) and against main.ts's
   settings (src/core/app-settings.ts: DEFAULTS and VISUAL_KEYS derived from the catalog, applySceneSettings) and Galaxy (PRESETS, weather and colour modes:
   scenes/galaxy/). The catalog is the one source of the scenes' ranges and options: the retired scene panel's sliders
   and lists (#panel-visual) are gone. */
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const root = path.join(__dirname, '..');

// ---- Load the catalog ----
const catalogContext = vm.createContext({});
const NoteScenes = require('./lib/catalog.cjs')(catalogContext);
assert.ok(NoteScenes, 'src/core/scene-catalog.js must expose NoteScenes on window/globalThis');

// ---- DEFAULTS and VISUAL_KEYS as main.ts derives them from the catalog (src/core/app-settings.ts's model) ----
const defaultsContext = vm.createContext({localStorage: {getItem: () => null, setItem() {}}});
require('./lib/catalog.cjs')(defaultsContext);
const settingsRig = require('./lib/app-settings.cjs')(defaultsContext);
const DEFAULTS = defaultsContext.DEFAULTS;
assert.ok(DEFAULTS && typeof DEFAULTS === 'object', 'main.ts has DEFAULTS');
const VISUAL_KEYS = Array.from(defaultsContext.VISUAL_KEYS);
assert.ok(VISUAL_KEYS.length > 50, 'could not derive VISUAL_KEYS');

// ---- applySceneSettings accepts exactly the catalog's scenes ----
defaultsContext.visualWorld = () => defaultsContext.settings.world;
{
  const before = JSON.stringify(defaultsContext.settings);
  for (const id of ['paper', 'sketch', 'nope', 'dark']) settingsRig.facade.applySceneSettings(id, {});
  assert.equal(JSON.stringify(defaultsContext.settings), before, 'applySceneSettings ignores anything but a catalog scene');
  for (const scene of NoteScenes.list) {
    settingsRig.facade.applySceneSettings(scene.id, settingsRig.facade.getSceneSettings(scene.id));
    assert.equal(defaultsContext.settings.world, scene.id, 'applySceneSettings accepts ' + scene.id);
  }
}
const APPLY_SCENE_WHITELIST = NoteScenes.list.map(s => s.id);

// ---- Galaxy's PRESETS and weather (scenes/galaxy/looks.ts, weather.ts; emitted beside each) ----
const {PRESETS, COLOR_MODES} = require('../scenes/galaxy/looks.js');
const {WEATHER_ORDER} = require('../scenes/galaxy/weather.js');
assert.ok(Array.isArray(PRESETS) && PRESETS.length, 'Galaxy has presets');
// Same patch __vizi.getScenePreset(id) builds: the preset's look, visual keys only.
function presetPatch(id) {
  const p = PRESETS.find(x => x.id === id);
  if (!p) return null;
  const patch = {preset: id, colorMode: p.colorMode, mono: false, glyph: false, trace: 0};
  Object.keys(p.values).forEach(k => { if (VISUAL_KEYS.indexOf(k) !== -1) patch[k] = p.values[k]; });
  return patch;
}

// The keys each scene's renderer actually reads. A look may only set these.
const SCENE_KEYS = {
  pool: ['pet', 'ducks', 'roomLight', 'exposure', 'weather', 'weatherIntensity'],
  aquarium: ['aquariumLook', 'aquariumFilm', 'aquariumPrism', 'aquariumDepth', 'aquariumLight', 'aquariumGlass', 'aquariumSoftness', 'aquariumStretch', 'aquariumPace', 'aquariumWarmth'],
  cloud: ['preset', 'colorMode', 'mono', 'glyph', 'trace', 'exposure', 'trails', 'size', 'drift', 'grain', 'print', 'cloud', 'colorDepth', 'colorRange', 'weather', 'weatherIntensity'],
  signal: ['signalBreakup', 'signalMemory', 'signalMotion', 'signalTape', 'signalMode'], // signalSource is fixed to 'portfolio'
  passage: ['passageStock', 'passageShutter', 'passagePace', 'passageFilm'],
  overflow: ['overflowContent'],
  garden: ['gardenRain', 'gardenSoftness', 'gardenBreeze'],
  murmuration: ['murmurationMood'],
  halation: ['halationLights', 'halationHeat'],
  prism: ['prismObject', 'prismLighting', 'prismMaterial', 'prismGlass'],
  constellation: ['constellationStock', 'constellationPattern', 'constellationCenter', 'constellationGlow', 'constellationExposures', 'constellationRotation', 'constellationDensity', 'constellationFilm'],
  ink: ['inkMotion']
};

// A numeric setting's declared range, and the valid values of a choice setting (Galaxy's own lists for its keys).
function rangeOf(key) { const spec = NoteScenes.settingSpec(key); return spec && typeof spec.min === 'number' ? {min: spec.min, max: spec.max, step: spec.step} : null; }
const BOOLEAN_KEYS = ['ducks', 'mono', 'glyph'];
function choiceValues(key) {
  if (key === 'weather') return WEATHER_ORDER;
  if (key === 'preset') return PRESETS.map(p => p.id);
  const spec = NoteScenes.settingSpec(key);
  return spec && spec.options ? Array.from(spec.options) : null;
}

// ================= Shape checks =================
assert.equal(NoteScenes.list.length, 16, 'catalog must have 16 scenes');
const ids = NoteScenes.list.map(s => s.id);
assert.equal(new Set(ids).size, ids.length, 'scene ids must be unique');
assert.equal(ids.indexOf('skate'), -1, 'Nature is taken out');
assert.equal(ids.indexOf('daydream'), -1, 'Daydream is retired');
assert.equal(ids.indexOf('ink'), -1, 'Ink is taken out');

assert.equal(NoteScenes.groups.length, 4, 'catalog must have 4 groups');
// Values crossing the vm boundary are plain strings/arrays but not the same
// Array constructor as this realm, so compare via JSON rather than deepEqual.
assert.equal(JSON.stringify(NoteScenes.groups.map(g => g.name)), JSON.stringify(['Water', 'Film', 'Worlds', 'Light']));
// The first visit and the welcome tour have their own order.
assert.equal(JSON.stringify(ids), JSON.stringify(['murmuration', 'constellation', 'shimmer', 'static', 'halation', 'blue-hour', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow', 'phosphor-cat']));
assert.equal(NoteScenes.groups.reduce((n, g) => n + g.scenes.length, 0), ids.length, 'every scene belongs to one group');
// The Visual panel lists the same scenes, the newest first.
assert.equal(JSON.stringify(NoteScenes.panel.map(s => s.id)), JSON.stringify(['phosphor-cat', 'halation', 'static', 'blue-hour', 'murmuration', 'constellation', 'shimmer', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow']));
assert.equal(NoteScenes.panel.length, ids.length);
assert.ok(NoteScenes.panel.every(s => NoteScenes.byId(s.id) === s));

// MIDI assignments stay stable across display reorders.
const programs = ['constellation', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'shimmer', 'cloud', 'prism', 'overflow', 'cumulus', 'murmuration', 'blue-hour', 'static', 'halation', 'phosphor-cat'];
assert.deepEqual(programs.map((_, n) => NoteScenes.byProgram(n).id), programs);
for (const n of [-1, 0.5, programs.length, NaN]) assert.equal(NoteScenes.byProgram(n), null);
NoteScenes.list.forEach(function (s, i) { assert.equal(NoteScenes.index(s.id), i); });

NoteScenes.list.forEach(function (scene) {
  assert.ok(scene.howTo.length <= 60, scene.id + ' howTo must be <=60 chars, was ' + scene.howTo.length);
  assert.equal(scene.macros, undefined, scene.id + ' must not carry retired rail macros');
  // Poster file must exist on disk.
  const posterPath = path.join(root, scene.poster.split('?')[0]);
  assert.ok(fs.existsSync(posterPath), scene.id + ' poster file missing: ' + posterPath);
});

// ================= Looks =================
const NO_LOOKS = ['overflow', 'signal', 'shimmer', 'static', 'blue-hour', 'garden', 'cumulus', 'murmuration', 'phosphor-cat'];
const close = (a, b) => typeof a === 'number' && typeof b === 'number' && Math.abs(a - b) <= 0.001;
// The settings a subject option applies: its `values`, else {[key]: value}.
function optionValues(subject, option) {
  if (option.values) return Object.assign({}, option.values);
  const v = {}; v[subject.key] = option.value; return v;
}
// Every key a scene's subject controls: the subject key plus any key an option sets.
function subjectControlled(scene) {
  if (!scene.subject) return [];
  const keys = new Set([scene.subject.key]);
  Array.from(scene.subject.options).forEach(o => Object.keys(optionValues(scene.subject, o)).forEach(k => keys.add(k)));
  return Array.from(keys);
}
NoteScenes.list.forEach(function (scene) {
  const looks = Array.from(scene.looks || []);
  const where = scene.id + ' looks';
  const controlled = subjectControlled(scene);
  if (looks.length === 0) {
    // These scenes have no looks; every other scene needs 2-4.
    assert.ok(NO_LOOKS.indexOf(scene.id) !== -1, where + ': only ' + NO_LOOKS.join('/') + ' may have no looks');
    return;
  }
  assert.ok(looks.length >= 2 && looks.length <= 4, where + ' must number 2-4, found ' + looks.length);
  assert.equal(new Set(looks.map(l => l.id)).size, looks.length, where + ' ids must be unique');
  const sceneKeys = SCENE_KEYS[scene.id];
  assert.ok(sceneKeys, scene.id + ' has no SCENE_KEYS entry in this test');
  const keySet = Object.keys(looks[0].values).sort().join(',');

  looks.forEach(function (look) {
    const at = scene.id + '/' + look.id;
    assert.match(look.id, /^[a-z0-9]+(-[a-z0-9]+)*$/, at + ' id must be kebab-case');
    assert.match(look.name, /^[A-Z0-9][a-z0-9]*( [a-z0-9]+)?$/, at + ' name must be 1-2 words in sentence case');
    assert.ok(look.name.length <= 12, at + ' name must be <=12 chars so it never wraps');
    const keys = Object.keys(look.values);
    assert.ok(keys.length > 0, at + ' must set at least one value');
    // Every look in a scene sets the same keys, so a look never inherits leftovers.
    assert.equal(keys.slice().sort().join(','), keySet, at + ' must set the same keys as the other ' + scene.id + ' looks');

    keys.forEach(k => assert.ok(controlled.indexOf(k) === -1, at + ' must not set ' + k + ', which the subject controls'));
    keys.forEach(function (key) {
      const value = look.values[key];
      assert.ok(VISUAL_KEYS.indexOf(key) !== -1, at + ' key ' + key + ' must be in VISUAL_KEYS');
      assert.ok(sceneKeys.indexOf(key) !== -1, at + ' key ' + key + ' is not a ' + scene.id + ' setting');
      assert.ok(key !== 'ground' && key !== 'walkMode', at + ' must not set ' + key + ' (applySceneSettings ignores it)');
      assert.ok(Object.prototype.hasOwnProperty.call(DEFAULTS, key), at + ' key ' + key + ' missing from DEFAULTS');
      assert.equal(typeof value, typeof DEFAULTS[key], at + ' ' + key + ' must have the same type as DEFAULTS');
      if (BOOLEAN_KEYS.indexOf(key) !== -1) return;
      if (typeof value === 'number') {
        const attrs = rangeOf(key);
        assert.ok(attrs, at + ' ' + key + ' has no declared range');
        assert.ok(value >= attrs.min - 1e-9 && value <= attrs.max + 1e-9, at + ' ' + key + '=' + value + ' outside [' + attrs.min + ', ' + attrs.max + ']');
        // Galaxy looks carry Galaxy's PRESETS verbatim (checked below), some of which sit between steps.
        const steps = (value - attrs.min) / attrs.step;
        if (scene.id !== 'cloud') assert.ok(Math.abs(steps - Math.round(steps)) < 1e-6, at + ' ' + key + '=' + value + ' is off the step grid (' + attrs.step + ')');
      } else {
        const valid = choiceValues(key);
        assert.ok(valid && valid.length, at + ' ' + key + ' has no known option source');
        assert.ok(valid.indexOf(value) !== -1, at + ' ' + key + '="' + value + '" is not one of ' + valid.join('/'));
      }
    });
  });

  // No two looks in a scene are the same state.
  const states = looks.map(l => JSON.stringify(Object.keys(l.values).sort().map(k => l.values[k])));
  assert.equal(new Set(states).size, looks.length, where + ' must all differ');

  // The first look is today's default, so existing users see no change.
  if (looks.length) Object.keys(looks[0].values).forEach(function (key) {
    const a = looks[0].values[key], b = DEFAULTS[key];
    assert.ok(typeof a === 'number' ? close(a, b) : a === b, scene.id + ' first look ' + key + '=' + a + ' must match DEFAULTS (' + b + ')');
  });
});

// Galaxy looks are Galaxy's Look presets (scenes/galaxy/looks.ts), carried whole.
NoteScenes.byId('cloud').looks.forEach(function (look) {
  const patch = presetPatch(look.id);
  assert.ok(patch, 'cloud look ' + look.id + ' must be a PRESETS id');
  assert.equal(look.values.preset, look.id, 'cloud look ' + look.id + ' must select its preset');
  const ground = PRESETS.find(p => p.id === look.id).ground;
  assert.equal(ground, 'dark', 'cloud look ' + look.id + ' needs ground ' + ground + ', which applySceneSettings cannot set');
  Object.keys(patch).forEach(function (key) {
    const a = look.values[key], b = patch[key];
    assert.ok(typeof b === 'number' ? close(a, b) : a === b, 'cloud look ' + look.id + ' ' + key + '=' + a + ' must match PRESETS (' + b + ')');
  });
});

// ================= Subjects =================
assert.equal(typeof NoteScenes.subjectFor, 'function', 'NoteScenes.subjectFor must exist');
NoteScenes.list.forEach(function (scene) {
  const subject = scene.subject;
  if (!subject) { assert.equal(NoteScenes.subjectFor(scene.id, DEFAULTS), null, scene.id + ' has no subject'); return; }
  const at = scene.id + ' subject';
  assert.ok(VISUAL_KEYS.indexOf(subject.key) !== -1, at + ' key ' + subject.key + ' must be in VISUAL_KEYS');
  assert.ok((SCENE_KEYS[scene.id] || []).indexOf(subject.key) !== -1, at + ' key ' + subject.key + ' is not a ' + scene.id + ' setting');
  assert.match(subject.label, /^[A-Z][a-z]*( [a-z]+)?$/, at + ' label must be short sentence case');
  const options = Array.from(subject.options);
  assert.ok(options.length >= 2, at + ' needs at least two options');
  const values = options.map(o => o.value);
  assert.equal(new Set(values).size, values.length, at + ' option values must be unique');
  options.forEach(function (o) {
    assert.ok(o.label.length <= 12 && o.label.trim().split(/\s+/).length <= 3, at + ' option label "' + o.label + '" must be short (<=12 chars)');
    assert.ok(/^[A-Z]/.test(o.label), at + ' option label "' + o.label + '" must start with a capital');
    // Every key the option applies is a real, valid setting of this scene.
    const applied = optionValues(subject, o);
    assert.ok(Object.keys(applied).length, at + ' option "' + o.value + '" must apply something');
    Object.keys(applied).forEach(function (key) {
      const v = applied[key];
      assert.ok(VISUAL_KEYS.indexOf(key) !== -1, at + ' option "' + o.value + '" key ' + key + ' must be in VISUAL_KEYS');
      assert.ok((SCENE_KEYS[scene.id] || []).indexOf(key) !== -1, at + ' option "' + o.value + '" key ' + key + ' is not a ' + scene.id + ' setting');
      assert.equal(typeof v, typeof DEFAULTS[key], at + ' option "' + o.value + '" ' + key + ' must have the DEFAULTS type');
      if (BOOLEAN_KEYS.indexOf(key) !== -1) return;
      const valid = choiceValues(key);
      assert.ok(valid && valid.length, at + ' ' + key + ' has no known option source');
      assert.ok(valid.indexOf(v) !== -1, at + ' option "' + o.value + '" ' + key + '="' + v + '" is not one of ' + valid.join('/'));
    });
    if (!o.values) assert.ok(choiceValues(subject.key).indexOf(o.value) !== -1, at + ' option "' + o.value + '" is not a real ' + subject.key);
  });
  // The default subject is today's default.
  assert.equal(NoteScenes.subjectFor(scene.id, DEFAULTS), DEFAULTS[subject.key], at + ' must read DEFAULTS as its default');
  const controlled = subjectControlled(scene);
  options.forEach(function (o) {
    // Round trip: applying an option over any look reads back as that option, and the look is unchanged.
    [null].concat(Array.from(scene.looks)).forEach(function (look) {
      const settings = Object.assign({}, DEFAULTS, look ? look.values : {}, optionValues(subject, o));
      assert.equal(NoteScenes.subjectFor(scene.id, settings), o.value, at + ' must report ' + o.value + (look ? ' over ' + look.id : ''));
      if (scene.looks.length) assert.equal(NoteScenes.lookFor(scene.id, settings), look ? look.id : scene.looks[0].id, at + ' ' + o.value + ' must not affect lookFor');
    });
  });
  // Changing any subject-controlled key alone never changes the look.
  controlled.forEach(function (key) {
    if (!scene.looks.length) return;
    const settings = Object.assign({}, DEFAULTS); settings[key] = typeof DEFAULTS[key] === 'boolean' ? !DEFAULTS[key] : 'not-a-real-option';
    assert.equal(NoteScenes.lookFor(scene.id, settings), scene.looks[0].id, at + ' key ' + key + ' must be ignored by lookFor');
  });
  const bogus = Object.assign({}, DEFAULTS); bogus[subject.key] = 'not-a-real-option';
  assert.equal(NoteScenes.subjectFor(scene.id, bogus), null, at + ' unknown values read as null');
});
// Owner decisions: no choices for Signal and Living Garden, no Sphere in Prism, Day/Night Aquarium.
for (const id of ['signal', 'shimmer', 'static', 'blue-hour', 'garden', 'cumulus', 'phosphor-cat']) {
  assert.equal(NoteScenes.byId(id).subject, undefined, id + ' has no subject');
  assert.equal(NoteScenes.byId(id).looks.length, 0, id + ' has no looks');
}
assert.equal(NoteScenes.byId('blue-hour').group, 'Water');
assert.equal(NoteScenes.byId('blue-hour').name, 'Blue Hour');
assert.equal(NoteScenes.byId('blue-hour').module, 'scenes/blue-hour/app-scene.js');
assert.match(NoteScenes.posterUrl('blue-hour'), /^assets\/scenes\/blue-hour\.jpg(?:\?|$)/);
assert.equal(NoteScenes.settingKeys('blue-hour').length, 0);
assert.equal(NoteScenes.subjectFor('halation', DEFAULTS), 'shuffle');
assert.equal(NoteScenes.lookFor('halation', DEFAULTS), 'warm');
assert.deepEqual(Array.from(NoteScenes.byId('halation').looks, l => [l.id, l.name, l.values.halationHeat]),
  [['warm', 'Medium', 1], ['soft', 'Low', .45], ['hot', 'High', 1.3]], 'intensity labels keep the stored identifiers and strengths');
assert.deepEqual(Array.from(NoteScenes.byId('halation').subject.options, option => option.value),
  ['shuffle', 'all', 'rays', 'prism', 'silver', 'spray']);
{
  const old = {halationLights: 'foil', halationHeat: .45};
  const restored = defaultsContext.loadSettings({...old, worlds: {halation: {...old}}});
  assert.equal(restored.halationLights, 'shuffle');
  assert.equal(restored.worlds.halation.halationLights, 'shuffle');
  assert.equal(restored.worlds.halation.halationHeat, .45);
}
{
  const {facade} = settingsRig;
  facade.applySceneSettings('halation', {halationHeat: .45, halationLights: 'silver'});
  defaultsContext.switchWorld('pool');
  defaultsContext.settings = defaultsContext.loadSettings(JSON.parse(JSON.stringify(defaultsContext.settings)));
  defaultsContext.switchWorld('halation');
  const played = facade.getSceneSettings('halation');
  assert.equal(NoteScenes.subjectFor('halation', played), 'silver');
  assert.equal(NoteScenes.lookFor('halation', played), 'soft');
}
assert.equal(NoteScenes.subjectFor('blue-hour', DEFAULTS), null);
assert.equal(NoteScenes.settingSpec('blueHourSky'), null);
assert.equal(NoteScenes.subjectFor('murmuration', DEFAULTS), 'one-wind');
assert.equal(NoteScenes.clampSetting('murmurationMood', 'unknown'), undefined);
for (const mood of ['brass', 'paper-moon', 'after-hours', 'flow', 'one-wind']) {
  const {facade} = settingsRig;
  facade.applySceneSettings('murmuration', {...facade.getSceneSettings('murmuration'), murmurationMood: mood});
  assert.equal(defaultsContext.settings.murmurationMood, mood);
  defaultsContext.switchWorld('cumulus');
  defaultsContext.settings = defaultsContext.loadSettings(JSON.parse(JSON.stringify(defaultsContext.settings)));
  defaultsContext.switchWorld('murmuration');
  assert.equal(facade.getSceneSettings('murmuration').murmurationMood, mood, 'remember the mood across scenes and reload');
}
assert.equal(NoteScenes.clampSetting('signalMode', 'rupture'), 'flow', 'Signal plays Liquid whatever was saved');
assert.equal(NoteScenes.clampSetting('gardenRain', 1), .16, 'Living Garden plays Breeze whatever was saved');
assert.equal(JSON.stringify(NoteScenes.byId('prism').subject.options.map(o => o.value)), JSON.stringify(['star', 'heart', 'halo', 'logo']));
assert.equal(JSON.stringify(NoteScenes.byId('aquarium').looks.map(l => l.id + ':' + l.values.aquariumLook)), JSON.stringify(['day:opal', 'night:original']));
// Pool: None switches the object off whatever pet is remembered.
assert.equal(NoteScenes.subjectFor('pool', Object.assign({}, DEFAULTS, {ducks: false, pet: 'ball'})), 'none');
assert.equal(NoteScenes.subjectFor('pool', Object.assign({}, DEFAULTS, {ducks: true, pet: 'ball'})), 'ball');
assert.equal(JSON.stringify(NoteScenes.byId('pool').subject.options.map(o => o.label)), JSON.stringify(['None', 'Duck', 'Beach ball', 'Beams', 'Duck + beams']));
assert.equal(NoteScenes.subjectFor('nope', DEFAULTS), null);
assert.equal(NoteScenes.subjectFor('pool', null), null);

// ================= lookFor() =================
assert.equal(typeof NoteScenes.lookFor, 'function', 'NoteScenes.lookFor must exist');
NoteScenes.list.forEach(function (scene) {
  if (!scene.looks.length) { assert.equal(NoteScenes.lookFor(scene.id, DEFAULTS), null, scene.id + ' has no looks'); return; }
  // Fresh settings are the default look.
  assert.equal(NoteScenes.lookFor(scene.id, Object.assign({}, DEFAULTS)), scene.looks[0].id, scene.id + ' DEFAULTS must read as the first look');
  scene.looks.forEach(function (look) {
    // What __vizi.applySceneSettings produces: current settings with the look laid over.
    const applied = Object.assign({}, DEFAULTS, look.values);
    assert.equal(NoteScenes.lookFor(scene.id, applied), look.id, scene.id + '/' + look.id + ' must be found after applying it');
    // Numbers match within 0.001, not beyond.
    const numeric = Object.keys(look.values).find(k => typeof look.values[k] === 'number');
    if (numeric) {
      const nudged = Object.assign({}, applied);
      nudged[numeric] = look.values[numeric] + 0.0004;
      assert.equal(NoteScenes.lookFor(scene.id, nudged), look.id, scene.id + '/' + look.id + ' must tolerate float noise');
      nudged[numeric] = look.values[numeric] + 0.02 * (look.values[numeric] > 0.5 ? -1 : 1);
      assert.notEqual(NoteScenes.lookFor(scene.id, nudged), look.id, scene.id + '/' + look.id + ' must not match a hand-tuned value');
    }
    const choice = Object.keys(look.values).find(k => typeof look.values[k] === 'string');
    if (choice) {
      const other = Object.assign({}, applied);
      other[choice] = 'not-a-real-option';
      assert.equal(NoteScenes.lookFor(scene.id, other), null, scene.id + '/' + look.id + ' strings must match exactly');
    }
  });
});
assert.equal(NoteScenes.lookFor('pool', Object.assign({}, DEFAULTS, {roomLight: 0.33})), null, 'a custom tweak reads as no look');
assert.equal(NoteScenes.lookFor('pool', {}), null, 'missing values do not match');
assert.equal(NoteScenes.lookFor('pool', null), null);
assert.equal(NoteScenes.lookFor('nope', DEFAULTS), null);
assert.equal(NoteScenes.lookFor('daydream', DEFAULTS), null);
assert.equal(NoteScenes.lookFor('prism', Object.assign({}, DEFAULTS, {prismMaterial: 'gold', prismLighting: 'daylight', prismGlass: 0.25})), 'gold');

// ================= Cross-checked against main.js =================
// Every catalog id must be one applySceneSettings actually accepts.
NoteScenes.list.forEach(function (scene) {
  assert.ok(APPLY_SCENE_WHITELIST.indexOf(scene.id) !== -1, scene.id + ' must be in applySceneSettings\' whitelist');
});

// ================= resolve()/step()/byId()/index() =================
assert.equal(NoteScenes.byId('aquarium').name, 'Aquarium');
assert.equal(NoteScenes.byId('nope'), null);
assert.equal(NoteScenes.index('nope'), -1);

const aliasMap = {
  'open-water': 'blue-hour',
  galaxy: 'cloud',
  'dance-floor': 'overflow',
  dancefloor: 'overflow',
  'living-garden': 'garden',
  'night-passage': 'passage'
};
Object.keys(aliasMap).forEach(function (alias) {
  const resolved = NoteScenes.resolve(alias);
  assert.ok(resolved, 'resolve(' + alias + ') should not be null');
  assert.equal(resolved.id, aliasMap[alias], 'resolve(' + alias + ') should map to ' + aliasMap[alias]);
});

const legacyMap = {dark: 'cloud', shapes: 'overflow', water: 'cloud'};
assert.equal(NoteScenes.resolve('paper'), null, 'Paper (Ink) is taken out');
assert.equal(NoteScenes.resolve('ink'), null, 'Ink is taken out');
assert.equal(NoteScenes.resolve('skate'), null, 'Nature is taken out');
assert.equal(NoteScenes.resolve('nature'), null, 'Nature is taken out');
Object.keys(legacyMap).forEach(function (legacy) {
  const resolved = NoteScenes.resolve(legacy);
  assert.ok(resolved, 'resolve(' + legacy + ') should not be null');
  assert.equal(resolved.id, legacyMap[legacy], 'resolve(' + legacy + ') should map to ' + legacyMap[legacy]);
});

['sketch', 'spectrum', 'liquid', 'daydream', '', null, undefined, 'garbage-scene'].forEach(function (bad) {
  assert.equal(NoteScenes.resolve(bad), null, 'resolve(' + bad + ') should be null');
});

// ids resolve to themselves
NoteScenes.list.forEach(function (scene) {
  assert.equal(NoteScenes.resolve(scene.id).id, scene.id);
});

// posterUrl()
assert.equal(NoteScenes.posterUrl('pool'), NoteScenes.byId('pool').poster);
assert.equal(NoteScenes.posterUrl('nope'), null);

// ================= Declared settings =================
// Each scene declares the keys its renderer reads; ranges are sound and options hold their default and fallback.
NoteScenes.list.forEach(function (scene) {
  const declared = Array.from(NoteScenes.settingKeys(scene.id));
  assert.equal(JSON.stringify(Array.from(scene.settings)), JSON.stringify(declared));
  (SCENE_KEYS[scene.id] || []).forEach(k => assert.ok(declared.indexOf(k) !== -1, scene.id + ' must declare ' + k));
});
Array.from(NoteScenes.settingKeys()).forEach(function (key) {
  const spec = NoteScenes.settingSpec(key);
  assert.ok(Object.prototype.hasOwnProperty.call(DEFAULTS, key) && DEFAULTS[key] === spec.default, key + ' default must reach DEFAULTS');
  if (typeof spec.min === 'number') {
    assert.ok(spec.min < spec.max && spec.step > 0 && spec.default >= spec.min && spec.default <= spec.max, key + ' range is sound and holds its default');
    assert.equal(NoteScenes.clampSetting(key, spec.max + 1), spec.max);assert.equal(NoteScenes.clampSetting(key, spec.min - 1), spec.min);
    assert.equal(NoteScenes.clampSetting(key, 'x'), undefined);
  } else if (spec.options) {
    if (key === 'weather') assert.deepEqual(Array.from(spec.options), WEATHER_ORDER, 'weather options are Galaxy\'s');
    if (key === 'colorMode') Array.from(spec.options).forEach(v => assert.ok(COLOR_MODES[v], 'colour mode ' + v + ' is one of Galaxy\'s'));
    assert.ok(spec.options.indexOf(spec.default) !== -1 && spec.options.indexOf(spec.fallback) !== -1, key + ' default and fallback are options');
    assert.equal(NoteScenes.clampSetting(key, 'not-a-real-option'), undefined);
  }
});
assert.equal(JSON.stringify(NoteScenes.fixedSettings()), JSON.stringify({signalBreakup: .78, signalMemory: .78, signalMotion: .65, signalTape: .6, signalMode: 'flow', gardenRain: .16, gardenSoftness: .14, gardenBreeze: .75}));
assert.ok(VISUAL_KEYS.length === NoteScenes.settingKeys().length + 1 && VISUAL_KEYS.indexOf('ground') !== -1, 'VISUAL_KEYS are the scene settings plus ground');

console.log('PASS scene-catalog: ' + NoteScenes.list.length + ' scenes, subjects, looks, settings, aliases, legacy values and the two orders.');
