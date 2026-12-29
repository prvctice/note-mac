/* Scene registry. Plain data plus pure functions; no DOM access. Single source of
   truth for scene ids, names, groups, posters, taglines, how-to-play copy, the
   looks per scene, and the settings each scene owns (defaults, ranges, options,
   migrations of old saves). Loaded in <head>, right after startup.js.

   A classic script (no import or export), so it still runs during parse: index.html's inline loading line reads
   window.NoteScenes before any module. Metadata and alias lookup stay synchronous;
   clamp, migration and matching policy is installed from Rust during module bootstrap.
   Its API's types are src/globals.d.ts (NoteScenesApi). */
(function (root: typeof globalThis) {
  'use strict';
  // A settings object as the migrations see it: flat scene keys, and each scene's remembered settings in worlds.
  interface Bag extends SceneSettingsBag { worlds?: Record<string, Bag | undefined> }

  function poster(id: string, ext?: string) {
    return 'assets/scenes/' + id + '.' + (ext || 'jpg') + '?v=2';
  }

  // Entries are grouped for reading; their orders are ORDER and PANEL below. `module` is the ES
  // module a scene loads from (main.js imports it when the scene opens; the release
  // build publishes it with everything it imports); scenes without one are page scripts.
  var SCENES = [
    // ---- Water ----
    {
      id: 'pool', name: 'Pool', group: 'Water', poster: poster('pool'), module: 'scenes/shared-pool/scene.js?v=logo-drag-1',
      tagline: 'Light through water', accent: '#8ecae6',
      howTo: 'Notes light the water. Drag to stir it or move the toy.'
    },
    {
      id: 'aquarium', name: 'Aquarium', group: 'Water', poster: poster('aquarium'), module: 'scenes/aquarium/app-scene.js?v=opal61',
      tagline: 'Light behind glass', accent: '#7fd3c4',
      howTo: 'Notes bend the glass; hold and drag to move the ripple.'
    },
    {
      id: 'cloud', name: 'Galaxy', group: 'Water', poster: poster('cloud'),
      tagline: 'Slow cosmic trails', accent: '#b9a4ff',
      howTo: 'Each note blooms a new color; drag to swirl the cloud.'
    },
    {
      id: 'blue-hour', name: 'Blue Hour', group: 'Water', poster: poster('blue-hour'), module: 'scenes/blue-hour/app-scene.js',
      tagline: 'Three seas in one exposure', accent: '#79c6eb',
      howTo: 'Play a note. The picture drifts out of tune, then settles.'
    },
    // ---- Film ----
    {
      id: 'signal', name: 'Signal', group: 'Film', poster: poster('signal'), module: 'scenes/signal/app-scene.js',
      tagline: 'Film in motion', accent: '#ff8a5c',
      howTo: 'Low notes drag, high notes shred; hard chords cut the shot.'
    },
    // Shimmer plays Signal's footage (its own clips, from Signal's folder: scenes/shimmer/app-scene.ts CLIPS).
    {
      id: 'shimmer', name: 'Shimmer', group: 'Film', poster: poster('shimmer'), module: 'scenes/shimmer/app-scene.js',
      tagline: 'Light caught in the wind', accent: '#f2c230',
      howTo: 'Each note is a gust; play harder for brighter streaks.'
    },
    {
      id: 'passage', name: 'Night Passage', group: 'Film', poster: poster('passage'), module: 'scenes/night-passage/app-scene.js',
      tagline: 'The city becomes light', accent: '#ffb347',
      howTo: 'Play harder for color; hold a chord to open the shutter.'
    },
    // ---- Worlds ----
    {
      id: 'overflow', name: 'Dance Floor', group: 'Worlds', poster: poster('overflow'),
      tagline: 'A room with rhythm', accent: '#ff7ac6',
      howTo: 'Every note drops one more onto the dance floor.'
    },
    {
      id: 'garden', name: 'Living Garden', group: 'Worlds', poster: poster('garden', 'png'), module: 'scenes/living-garden/app-scene.js',
      tagline: 'Flowers in the breeze', accent: '#f59aa0',
      howTo: 'Notes bring rain to the blooms; touch a flower to play it.'
    },
    // Cumulus: a sky of dotted poster-ink clouds that notes build and recolour until the sky turns over to a new ground
    // (scenes/clouds/sky-scene.ts; its four cloud templates are baked into scenes/clouds/sky-data, shipped with the app).
    // `name` is a working name: this is the one place it is set.
    {
      id: 'cumulus', name: 'Cumulus', group: 'Worlds', poster: poster('cumulus'), module: 'scenes/clouds/sky-scene.js',
      tagline: 'A sky that fills as you play', accent: '#8fc7e8',
      howTo: 'Notes build clouds. Keep playing to fill the sky with color.'
    },
    {
      id: 'murmuration', name: 'Murmuration', group: 'Worlds', poster: poster('murmuration'), module: 'scenes/murmuration/app-scene.js',
      tagline: 'A flock of swallows in flight', accent: '#ff6745',
      howTo: 'Strike to smear the paint. Hold a chord to turn the sky.'
    },
    // ---- Light ----
    {
      id: 'phosphor-cat', name: 'Whiskers', group: 'Light', poster: poster('phosphor-cat'), module: 'scenes/phosphor-cat/app-scene.js',
      tagline: 'A cat on an old black and white screen', accent: '#d9dde2',
      howTo: 'Play and it looks. Stop for a while and it falls asleep.'
    },
    {
      id: 'static', name: 'Static', group: 'Light', poster: poster('static'), module: 'scenes/static/app-scene.js',
      tagline: 'Analog video feedback', accent: '#8e9cff',
      howTo: 'Play a few chords to pull a new picture out of the static.'
    },
    {
      id: 'halation', name: 'Halation', group: 'Light', poster: poster('halation'), module: 'scenes/halation/app-scene.js',
      tagline: 'Stars on videotape', accent: '#ffa3bd',
      howTo: 'Play a low note and watch the flash melt into gold.'
    },
    {
      id: 'prism', name: 'Prism', group: 'Light', poster: poster('prism'),
      tagline: 'Reflections and refractions', accent: '#f0cf73',
      howTo: 'Touch anywhere to play; drag with a mouse to spin it.'
    },
    {
      id: 'constellation', name: 'Constellation', group: 'Light', poster: poster('constellation'), module: 'scenes/constellation/app-scene.js?v=drift2',
      tagline: 'Pure light in orbit', accent: '#8fb4ff',
      howTo: 'Every note stirs the globe; hold a chord to gather currents.'
    }
    // Ink and Nature (id skate) are not scenes any more.
  ] as CatalogSceneRecord[];

  // ---- Subjects ----
  // What is in the scene, chosen independently of its look: {key, label,
  // options:[{value, label, values?}]}. An option applies `values` when it has
  // them, else {[key]: value}. Looks never set a key any subject option sets,
  // so the subject stays put when the look changes.
  var SUBJECTS: Record<string, SceneSubject> = {
    // Pool's None switches the object off, so its options carry `values`.
    pool: {key: 'pet', label: 'Floating', options: [
      {value: 'none', label: 'None', values: {ducks: false}},
      {value: 'ducks', label: 'Duck', values: {ducks: true, pet: 'ducks'}},
      {value: 'ball', label: 'Beach ball', values: {ducks: true, pet: 'ball'}},
      {value: 'beams', label: 'Beams', values: {ducks: true, pet: 'beams'}},
      {value: 'duck-beams', label: 'Duck + beams', values: {ducks: true, pet: 'duck-beams'}}
    ]},
    overflow: {key: 'overflowContent', label: 'Dancers', options: [
      {value: 'tim', label: 'Tim'}, {value: 'balls', label: 'Disco balls'}
    ]},
    halation: {key: 'halationLights', label: 'Lights', options: [
      {value: 'shuffle', label: 'Shuffle'}, {value: 'all', label: 'All lights'},
      {value: 'rays', label: 'Sunburst'}, {value: 'prism', label: 'Soft focus'},
      {value: 'silver', label: 'Silver'}, {value: 'spray', label: 'Glitter'}
    ]},
    murmuration: {key: 'murmurationMood', label: 'Mood', options: [
      {value: 'one-wind', label: 'One Wind'}, {value: 'brass', label: 'Brass'},
      {value: 'paper-moon', label: 'Paper Moon'}, {value: 'after-hours', label: 'After Hours'},
      {value: 'flow', label: 'Flow'}
    ]},
    prism: {key: 'prismObject', label: 'Shape', options: [
      {value: 'star', label: 'Star'}, {value: 'heart', label: 'Heart'}, {value: 'halo', label: 'Ring'},
      {value: 'logo', label: 'Logo'}
    ]},
    constellation: {key: 'constellationCenter', label: 'Center', options: [
      {value: 'logo', label: 'NOTE logo'}, {value: 'tim', label: 'Tim'}, {value: 'none', label: 'None'}
    ]}
  };

  // ---- Looks ----
  // A look is a named, complete mood for one scene: every look in a scene sets
  // the same keys, so picking one never inherits leftovers from another, and no
  // look sets the scene's subject key. The first look is the default and
  // mirrors main.js DEFAULTS, so existing users see no change. Apply with
  // the instrument's applySceneSettings(id, Object.assign({}, getSceneSettings(id), look.values)).
  function look(id: string, name: string, values: SceneSettingsBag): SceneLook { return {id: id, name: name, values: values}; }
  function galaxy(id: string, name: string, colorMode: string, mono: boolean, glyph: boolean, trace: number, v: (number | string)[]) {
    return look(id, name, {
      preset: id, colorMode: colorMode, mono: mono, glyph: glyph, trace: trace,
      exposure: v[0], trails: v[1], size: v[2], drift: v[3], grain: v[4], cloud: v[5], print: v[6],
      colorDepth: v[7], colorRange: v[8], weather: v[9], weatherIntensity: v[10]
    });
  }
  var LOOKS: Record<string, SceneLook[]> = {
    pool: [
      look('original', 'Original', {roomLight: 0.8, exposure: 2.6, weather: 'auto', weatherIntensity: 0.5}),
      look('night-swim', 'Night swim', {roomLight: 0.12, exposure: 2.2, weather: 'rain', weatherIntensity: 0.9}),
      look('drizzle', 'Drizzle', {roomLight: 0.4, exposure: 2.2, weather: 'drizzle', weatherIntensity: 0.7})
    ],
    aquarium: [
      look('day', 'Day', {aquariumLook: 'opal', aquariumLight: 0.8, aquariumDepth: 0.95, aquariumGlass: 0, aquariumSoftness: 0.7, aquariumStretch: 0.78, aquariumPace: 0.85, aquariumWarmth: 0.18, aquariumFilm: 0.85, aquariumPrism: 0.65}),
      look('night', 'Night', {aquariumLook: 'original', aquariumLight: 0.7, aquariumDepth: 0.75, aquariumGlass: 0, aquariumSoftness: 0.42, aquariumStretch: 0.65, aquariumPace: 0.65, aquariumWarmth: 0.18, aquariumFilm: 0.3, aquariumPrism: 0.65})
    ],
    // Galaxy looks are the Look presets from main.js PRESETS, carried whole.
    cloud: [
      galaxy('flow', 'Flow', 'primary', false, false, 0.2, [2.6, 0.42, 2.0, 0.1, 0.06, 2.0, 0.07, 0.4, 1.0, 'auto', 0.5]),
      galaxy('pop', 'Pop', 'spectrum', false, false, 0.2, [2.6, 0.42, 2.0, 0.1, 0.06, 2.0, 0.07, 0.4, 1.0, 'auto', 0.5]),
      galaxy('deep', 'Deep', 'tide', false, false, 0, [1.4, 1.0, 2.2, 0.06, 0.08, 0.5, 0.05, 0.85, 0.35, 'rain', 0.8]),
      galaxy('trip', 'Trip', 'bloom', false, false, 0.85, [2.3, 0.8, 1.8, 0.35, 0.04, 1.1, 0, 0.2, 1.0, 'breeze', 0.6])
    ],
    // Signal and Living Garden offer no choices. Each shows the one look a fresh install showed (Signal's Liquid, the Garden's Breeze):
    // their keys are fixed below, so a look saved before plays as that default.
    signal: [],
    // Shimmer has no settings: its look follows the playing.
    shimmer: [],
    halation: [
      look('warm', 'Medium', {halationHeat: 1}),
      look('soft', 'Low', {halationHeat: .45}),
      look('hot', 'High', {halationHeat: 1.3})
    ],
    static: [],
    'phosphor-cat': [],
    'blue-hour': [],
    passage: [
      look('metro', 'Metro', {passageStock: 'metro', passageShutter: 0.64, passagePace: 0.45, passageFilm: 0.58}),
      look('sodium', 'Sodium', {passageStock: 'sodium', passageShutter: 0.85, passagePace: 0.3, passageFilm: 0.8}),
      look('nocturne', 'Nocturne', {passageStock: 'nocturne', passageShutter: 0.45, passagePace: 0.65, passageFilm: 0.35}),
      look('rush-hour', 'Rush hour', {passageStock: 'metro', passageShutter: 1, passagePace: 1, passageFilm: 0.4})
    ],
    // Dance Floor's only visual setting is what dances, which is its subject.
    overflow: [],
    garden: [],
    // Cumulus has no settings: its colours follow the playing.
    cumulus: [],
    murmuration: [],
    prism: [
      look('night', 'Night', {prismLighting: 'warm', prismMaterial: 'metal', prismGlass: 0.45}),
      look('gold', 'Gold', {prismLighting: 'daylight', prismMaterial: 'gold', prismGlass: 0.25}),
      look('neon-noir', 'Neon noir', {prismLighting: 'noir', prismMaterial: 'gold', prismGlass: 0.5}),
      look('ice', 'Ice', {prismLighting: 'cool', prismMaterial: 'metal', prismGlass: 0.8})
    ],
    constellation: [
      look('1972', '1972', {constellationStock: '1972', constellationPattern: 'auto', constellationGlow: 0.75, constellationExposures: 0.6, constellationRotation: 0.5, constellationDensity: 0.6, constellationFilm: 0.5}),
      look('aurora', 'Aurora', {constellationStock: 'aurora', constellationPattern: 'wavy', constellationGlow: 0.9, constellationExposures: 0.85, constellationRotation: 0.3, constellationDensity: 0.75, constellationFilm: 0.35}),
      look('blacklight', 'Blacklight', {constellationStock: 'blacklight', constellationPattern: 'loxodrome', constellationGlow: 1, constellationExposures: 0.4, constellationRotation: 0.7, constellationDensity: 0.85, constellationFilm: 0.4}),
      look('glacier', 'Glacier', {constellationStock: 'glacier', constellationPattern: 'latitude', constellationGlow: 0.55, constellationExposures: 0.5, constellationRotation: 0.2, constellationDensity: 0.45, constellationFilm: 0.7})
    ]
  };

  // ---- Settings ----
  // The keys each scene's renderer reads, owned here. num(default, min, max, step) is
  // a slider value, pick(default, options, fallback) a choice (an unknown saved value
  // reads as fallback where a migration says so), flag(default) on/off, value(default)
  // has no range, fixed(value) never changes. `world: true` keys follow the scene
  // you are in and are never taken from a look. A key one scene owns and another
  // lists under `shared` belongs to both (Pool shares Galaxy's exposure and weather).
  // main.js derives DEFAULTS, VISUAL_KEYS and its clamps from these; saves store
  // them flat in settings and per scene in settings.worlds[id], as always.
  function num(v: number, min: number, max: number, step: number): SceneSettingSpec { return {default: v, min: min, max: max, step: step}; }
  function pick(v: string, options: string[], fallback?: string): SceneSettingSpec { return {default: v, options: options, fallback: fallback == null ? v : fallback}; }
  function flag(v: boolean): SceneSettingSpec { return {default: v}; }
  function value(v: unknown): SceneSettingSpec { return {default: v}; }
  function fixed(v: unknown): SceneSettingSpec { return {default: v, fixed: true}; }
  var unit = function (v: number) { return num(v, 0, 1, .01); };
  var SETTINGS: Record<string, {own: Record<string, SceneSettingSpec>; shared?: string[]}> = {
    // Signal's look is fixed at Liquid (no choices); its source still follows its own actions.
    signal: {own: {signalBreakup: fixed(.78), signalMemory: fixed(.78), signalMotion: fixed(.65), signalTape: fixed(.6),
      signalMode: fixed('flow'),
      signalSource: pick('portfolio', ['portfolio'])}},
    passage: {own: {passageStock: pick('metro', ['metro', 'sodium', 'nocturne']), passageShutter: unit(.64), passagePace: unit(.45), passageFilm: unit(.58)}},
    constellation: {own: {
      constellationStock: pick('1972', ['1972', 'phosphor', 'ektachrome', 'poster', 'aurora', 'solar', 'blacklight', 'glacier', 'amber', 'sakura', 'drift']),
      constellationPattern: pick('auto', ['auto', 'meridians', 'latitude', 'loxodrome', 'wavy', 'shells', 'harmonic']),
      constellationCenter: pick('logo', ['logo', 'tim', 'none']),
      constellationGlow: unit(.75), constellationExposures: unit(.6), constellationRotation: unit(.5), constellationDensity: unit(.6), constellationFilm: unit(.5)}},
    aquarium: {own: {aquariumLook: pick('opal', ['original', 'opal']), aquariumFilm: unit(.85), aquariumPrism: unit(.65), aquariumDepth: unit(.95),
      aquariumLight: unit(.8), aquariumGlass: unit(0), aquariumSoftness: unit(.70), aquariumStretch: unit(.78), aquariumPace: num(.85, 0, 1.5, .01), aquariumWarmth: unit(.18)}},
    // Living Garden's look is fixed at Breeze (no choices).
    garden: {own: {gardenRain: fixed(.16), gardenSoftness: fixed(.14), gardenBreeze: fixed(.75)}},
    // Galaxy: the fluid light renderer (main.js), whose looks are its presets. The defaults
    // are the tuned Flow look: big dense cloud, short trails, light tracers.
    cloud: {own: {exposure: num(2.6, .4, 3.2, .05), trails: unit(.42), size: num(2.0, .5, 2.2, .05), drift: num(.1, 0, 2, .05), grain: num(.06, 0, .2, .005),
      print: unit(.07), cloud: num(2.0, 0, 2, .02), trace: unit(.2), mono: flag(false), glyph: flag(false),
      colorMode: pick('primary', ['cobalt', 'primary', 'spectrum', 'neon', 'tide', 'ember', 'bloom', 'scan']),
      colorDepth: unit(.4), colorRange: num(1.0, .15, 1, .01),
      weather: pick('auto', ['auto', 'still', 'breeze', 'mist', 'drizzle', 'rain']), weatherIntensity: unit(.5), preset: value('flow')}},
    pool: {own: {roomLight: unit(.8), pet: pick('beams', ['ducks', 'ball', 'beams', 'duck-beams'], 'ducks'), ducks: flag(true)},
      shared: ['exposure', 'weather', 'weatherIntensity']},
    // walkMode is 'overflow' while the Dance Floor shows (it follows the scene); the migrations read it to move Dance Floor
    // saves made when it was Nature's walk mode.
    overflow: {own: {overflowContent: pick('tim', ['tim', 'balls']), walkMode: {default: 'nature', options: ['nature', 'overflow'], fallback: 'nature', world: true}}},
    halation: {own: {halationLights: pick('shuffle', SUBJECTS.halation.options.map(o => o.value)), halationHeat: num(1, 0, 1.35, .05)}},
    murmuration: {own: {murmurationMood: pick('one-wind', SUBJECTS.murmuration.options.map(o => o.value))}},
    prism: {own: {prismObject: pick('logo', ['star', 'heart', 'halo', 'logo']), prismGlass: num(.45, 0, 1, .05),
      prismLighting: pick('warm', ['warm', 'daylight', 'cool', 'noir']), prismMaterial: pick('metal', ['metal', 'gold', 'glass'])}}
  };
  var SPECS: Record<string, SceneSettingSpec> = {};
  Object.keys(SETTINGS).forEach(function (id) { for (var key in SETTINGS[id].own) SPECS[key] = SETTINGS[id].own[key]; });
  // Every scene setting key, owned or shared.
  function settingKeys(id?: string | null) {
    if (id == null) return Object.keys(SPECS);
    var s = SETTINGS[id];
    return s ? Object.keys(s.own).concat(s.shared || []) : [];
  }
  function settingDefaults() {
    var d: SceneSettingsBag = {};
    for (var key in SPECS) d[key] = SPECS[key].default;
    return d;
  }
  function settingSpec(key: string) { return SPECS[key] || null; }
  // A value a look or draft may set: numbers kept to their range, choices to their
  // options, fixed keys to their value; undefined when it cannot be used.
  interface Policy {
    readonly backend: 'rust';
    clampSetting(key: string, value: unknown): unknown;
    forSceneLooks(merged: SceneSettingsBag, id: string, fn: (look: SceneSettingsBag) => void): void;
    migrateSettings<S extends SceneSettingsBag>(merged: S, saved: unknown, defaults: Readonly<SceneSettingsBag>): S;
    lookFor(id: unknown, values: SceneSettingsBag | null | undefined): string | null;
    subjectFor(id: unknown, values: SceneSettingsBag | null | undefined): string | null;
  }
  interface Source { spec(key: unknown): SceneSettingSpec | undefined; scene(id: unknown): CatalogSceneRecord | null }
  let installed: Policy | undefined, used = false;
  function policy(): Policy {
    if (!installed) throw new Error('Rust scene catalog policy has not been initialized.');
    used = true; return installed;
  }
  function installRustPolicy(make: (source: Source) => Policy): void {
    if (used) throw new Error('Rust scene catalog policy is already in use.');
    installed = make({spec: key => SPECS[key as string], scene: id => byId(id)});
  }
  function clampSetting(key: string, value: unknown) { return policy().clampSetting(key, value); }
  function fixedSettings() {
    var f: SceneSettingsBag = {};
    for (var key in SPECS) if (SPECS[key].fixed) f[key] = SPECS[key].default;
    return f;
  }

  // Ordered scene migrations and matching live in Rust after module bootstrap.
  // These stable wrappers remain safe to capture while the classic catalog loads.
  function forSceneLooks(merged: Bag, id: string, fn: (look: Bag) => void) { return policy().forSceneLooks(merged, id, fn); }
  function migrateSettings<S extends SceneSettingsBag>(merged: S, saved: unknown, defaults: Readonly<SceneSettingsBag>): S {
    const result = policy().migrateSettings(merged, saved, defaults);
    // The layered ocean replaces the earlier Blue Hour and its Sky picker.
    // Migrate both saved spellings before the host checks for unknown grounds.
    const state: Bag = result;
    if (state.world === 'open-water' || state.ground === 'open-water') {
      state.world = state.ground = 'blue-hour';
    }
    if (state.worlds) delete state.worlds['open-water'];
    forSceneLooks(result, 'blue-hour', look => { delete look.blueHourSky; });
    // Recover both the active and remembered light in older Halation previews.
    forSceneLooks(result, 'halation', look => {
      if (look.halationLights === 'foil') look.halationLights = SPECS.halationLights.default;
    });
    return result;
  }

  SCENES.forEach(function (s) {
    s.looks = LOOKS[s.id] || [];
    s.settings = settingKeys(s.id);
    if (SUBJECTS[s.id]) s.subject = SUBJECTS[s.id];
  });

  // The first visit follows this order: the scene a new page opens on is its first, and the welcome tour goes through it.
  var ORDER = ['murmuration', 'constellation', 'shimmer', 'static', 'halation', 'blue-hour', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow', 'phosphor-cat'];
  // The Visual panel's order, and next/previous: the newest first. A new visual goes to the front of this list.
  var PANEL = ['phosphor-cat', 'halation', 'static', 'blue-hour', 'murmuration', 'constellation', 'shimmer', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow'];
  // Keep existing set lists working when the panel moves. Append new MIDI assignments here.
  var PROGRAMS = ['constellation', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'shimmer', 'cloud', 'prism', 'overflow', 'cumulus', 'murmuration', 'blue-hour', 'static', 'halation', 'phosphor-cat'];
  SCENES.sort(function (a, b) { return ORDER.indexOf(a.id) - ORDER.indexOf(b.id); });

  var GROUP_NAMES = ['Water', 'Film', 'Worlds', 'Light'];
  var GROUPS = GROUP_NAMES.map(function (name) {
    return {name: name, scenes: SCENES.filter(function (s) { return s.group === name; })};
  });

  var BY_ID: Record<string, CatalogSceneRecord> = {};
  SCENES.forEach(function (s, i) { BY_ID[s.id] = s; s.index = i; });

  var ALIASES: Record<string, string> = {
    'open-water': 'blue-hour',
    'galaxy': 'cloud',
    'dance-floor': 'overflow',
    'dancefloor': 'overflow',
    'living-garden': 'garden',
    'night-passage': 'passage'
  };
  var LEGACY: Record<string, string> = {
    'dark': 'cloud',
    'shapes': 'overflow',
    'water': 'cloud'
  };

  function byId(id: unknown) {
    return BY_ID[id as string] || null;
  }

  function index(id: unknown) {
    var scene = byId(id);
    return scene ? scene.index : -1;
  }

  function resolve(idOrAlias: unknown) {
    if (typeof idOrAlias !== 'string' || !idOrAlias) return null;
    if (BY_ID[idOrAlias]) return BY_ID[idOrAlias];
    if (ALIASES[idOrAlias] && BY_ID[ALIASES[idOrAlias]]) return BY_ID[ALIASES[idOrAlias]];
    if (LEGACY[idOrAlias] && BY_ID[LEGACY[idOrAlias]]) return BY_ID[LEGACY[idOrAlias]];
    return null;
  }

  function posterUrl(id: unknown) {
    var scene = byId(id);
    return scene ? scene.poster : null;
  }

  function lookFor(id: unknown, values: SceneSettingsBag | null | undefined) { return policy().lookFor(id, values); }
  function subjectFor(id: unknown, values: SceneSettingsBag | null | undefined) { return policy().subjectFor(id, values); }

  const api = {
    groups: GROUPS,
    list: SCENES,
    panel: PANEL.map(function (id) { return BY_ID[id]; }),
    byId: byId,
    byProgram: (number: number) => Number.isInteger(number) && number >= 0 && number < PROGRAMS.length
      ? byId(PROGRAMS[number]) : null,
    index: index,
    resolve: resolve,
    posterUrl: posterUrl,
    lookFor: lookFor,
    subjectFor: subjectFor,
    settingKeys: settingKeys,
    settingDefaults: settingDefaults,
    settingSpec: settingSpec,
    clampSetting: clampSetting,
    fixedSettings: fixedSettings,
    forSceneLooks: forSceneLooks,
    migrateSettings: migrateSettings,
    installRustPolicy,
    get backend() { return installed?.backend; }
  };
  root.NoteScenes = api;
})(typeof window === 'object' ? window : globalThis);
