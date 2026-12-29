// Frozen pre-Rust catalog; classic source evaluated only by differential tests.
/* Scene registry. Plain data plus pure functions; no DOM access. Single source of
   truth for scene ids, names, groups, posters, taglines, how-to-play copy, the
   looks per scene, and the settings each scene owns (defaults, ranges, options,
   migrations of old saves). Loaded in <head>, right after startup.js.

   A classic script (no import or export), so it still runs during parse: index.html's inline loading line reads
   window.NoteScenes before any module. Its API's types are src/globals.d.ts (NoteScenesApi). */
(function (root) {
    'use strict';
    function poster(id, ext) {
        return 'assets/scenes/' + id + '.' + (ext || 'jpg') + '?v=2';
    }
    // Entries are grouped for reading; the tray order is ORDER below. `module` is the ES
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
    ];
    // ---- Subjects ----
    // What is in the scene, chosen independently of its look: {key, label,
    // options:[{value, label, values?}]}. An option applies `values` when it has
    // them, else {[key]: value}. Looks never set a key any subject option sets,
    // so the subject stays put when the look changes.
    var SUBJECTS = {
        // Pool's None switches the object off, so its options carry `values`.
        pool: { key: 'pet', label: 'Floating', options: [
                { value: 'none', label: 'None', values: { ducks: false } },
                { value: 'ducks', label: 'Duck', values: { ducks: true, pet: 'ducks' } },
                { value: 'ball', label: 'Beach ball', values: { ducks: true, pet: 'ball' } },
                { value: 'beams', label: 'Beams', values: { ducks: true, pet: 'beams' } },
                { value: 'duck-beams', label: 'Duck + beams', values: { ducks: true, pet: 'duck-beams' } }
            ] },
        overflow: { key: 'overflowContent', label: 'Dancers', options: [
                { value: 'tim', label: 'Tim' }, { value: 'balls', label: 'Disco balls' }
            ] },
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
        prism: { key: 'prismObject', label: 'Shape', options: [
                { value: 'star', label: 'Star' }, { value: 'heart', label: 'Heart' }, { value: 'halo', label: 'Ring' },
                { value: 'logo', label: 'Logo' }
            ] },
        constellation: { key: 'constellationCenter', label: 'Center', options: [
                { value: 'logo', label: 'NOTE logo' }, { value: 'tim', label: 'Tim' }, { value: 'none', label: 'None' }
            ] }
    };
    // ---- Looks ----
    // A look is a named, complete mood for one scene: every look in a scene sets
    // the same keys, so picking one never inherits leftovers from another, and no
    // look sets the scene's subject key. The first look is the default and
    // mirrors main.js DEFAULTS, so existing users see no change. Apply with
    // the instrument's applySceneSettings(id, Object.assign({}, getSceneSettings(id), look.values)).
    function look(id, name, values) { return { id: id, name: name, values: values }; }
    function galaxy(id, name, colorMode, mono, glyph, trace, v) {
        return look(id, name, {
            preset: id, colorMode: colorMode, mono: mono, glyph: glyph, trace: trace,
            exposure: v[0], trails: v[1], size: v[2], drift: v[3], grain: v[4], cloud: v[5], print: v[6],
            colorDepth: v[7], colorRange: v[8], weather: v[9], weatherIntensity: v[10]
        });
    }
    var LOOKS = {
        pool: [
            look('original', 'Original', { roomLight: 0.8, exposure: 2.6, weather: 'auto', weatherIntensity: 0.5 }),
            look('night-swim', 'Night swim', { roomLight: 0.12, exposure: 2.2, weather: 'rain', weatherIntensity: 0.9 }),
            look('drizzle', 'Drizzle', { roomLight: 0.4, exposure: 2.2, weather: 'drizzle', weatherIntensity: 0.7 })
        ],
        aquarium: [
            look('day', 'Day', { aquariumLook: 'opal', aquariumLight: 0.8, aquariumDepth: 0.95, aquariumGlass: 0, aquariumSoftness: 0.7, aquariumStretch: 0.78, aquariumPace: 0.85, aquariumWarmth: 0.18, aquariumFilm: 0.85, aquariumPrism: 0.65 }),
            look('night', 'Night', { aquariumLook: 'original', aquariumLight: 0.7, aquariumDepth: 0.75, aquariumGlass: 0, aquariumSoftness: 0.42, aquariumStretch: 0.65, aquariumPace: 0.65, aquariumWarmth: 0.18, aquariumFilm: 0.3, aquariumPrism: 0.65 })
        ],
        // Galaxy looks are the Look presets from main.js PRESETS, carried whole.
        cloud: [
            galaxy('flow', 'Flow', 'primary', false, false, 0.2, [2.6, 0.42, 2.0, 0.1, 0.06, 2.0, 0.07, 0.4, 1.0, 'auto', 0.5]),
            galaxy('pop', 'Pop', 'spectrum', false, false, 0.2, [2.6, 0.42, 2.0, 0.1, 0.06, 2.0, 0.07, 0.4, 1.0, 'auto', 0.5]),
            galaxy('deep', 'Deep', 'tide', false, false, 0, [1.4, 1.0, 2.2, 0.06, 0.08, 0.5, 0.05, 0.85, 0.35, 'rain', 0.8]),
            galaxy('trip', 'Trip', 'bloom', false, false, 0.85, [2.3, 0.8, 1.8, 0.35, 0.04, 1.1, 0, 0.2, 1.0, 'breeze', 0.6])
        ],
        signal: [],
        shimmer: [],
        halation: [
          look('warm', 'Medium', {halationHeat: 1}),
          look('soft', 'Low', {halationHeat: .45}),
          look('hot', 'High', {halationHeat: 1.3})
        ],
        static: [],
        'phosphor-cat': [],
        cumulus: [],
        murmuration: [],
        'blue-hour': [],
        passage: [
            look('metro', 'Metro', { passageStock: 'metro', passageShutter: 0.64, passagePace: 0.45, passageFilm: 0.58 }),
            look('sodium', 'Sodium', { passageStock: 'sodium', passageShutter: 0.85, passagePace: 0.3, passageFilm: 0.8 }),
            look('nocturne', 'Nocturne', { passageStock: 'nocturne', passageShutter: 0.45, passagePace: 0.65, passageFilm: 0.35 }),
            look('rush-hour', 'Rush hour', { passageStock: 'metro', passageShutter: 1, passagePace: 1, passageFilm: 0.4 })
        ],
        // Dance Floor's only visual setting is what dances, which is its subject.
        overflow: [],
        garden: [],
        prism: [
            look('night', 'Night', { prismLighting: 'warm', prismMaterial: 'metal', prismGlass: 0.45 }),
            look('gold', 'Gold', { prismLighting: 'daylight', prismMaterial: 'gold', prismGlass: 0.25 }),
            look('neon-noir', 'Neon noir', { prismLighting: 'noir', prismMaterial: 'gold', prismGlass: 0.5 }),
            look('ice', 'Ice', { prismLighting: 'cool', prismMaterial: 'metal', prismGlass: 0.8 })
        ],
        constellation: [
            look('1972', '1972', { constellationStock: '1972', constellationPattern: 'auto', constellationGlow: 0.75, constellationExposures: 0.6, constellationRotation: 0.5, constellationDensity: 0.6, constellationFilm: 0.5 }),
            look('aurora', 'Aurora', { constellationStock: 'aurora', constellationPattern: 'wavy', constellationGlow: 0.9, constellationExposures: 0.85, constellationRotation: 0.3, constellationDensity: 0.75, constellationFilm: 0.35 }),
            look('blacklight', 'Blacklight', { constellationStock: 'blacklight', constellationPattern: 'loxodrome', constellationGlow: 1, constellationExposures: 0.4, constellationRotation: 0.7, constellationDensity: 0.85, constellationFilm: 0.4 }),
            look('glacier', 'Glacier', { constellationStock: 'glacier', constellationPattern: 'latitude', constellationGlow: 0.55, constellationExposures: 0.5, constellationRotation: 0.2, constellationDensity: 0.45, constellationFilm: 0.7 })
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
    function num(v, min, max, step) { return { default: v, min: min, max: max, step: step }; }
    function pick(v, options, fallback) { return { default: v, options: options, fallback: fallback == null ? v : fallback }; }
    function flag(v) { return { default: v }; }
    function value(v) { return { default: v }; }
    function fixed(v) { return { default: v, fixed: true }; }
    var unit = function (v) { return num(v, 0, 1, .01); };
    var SETTINGS = {
        signal: { own: { signalBreakup: fixed(.78), signalMemory: fixed(.78), signalMotion: fixed(.65), signalTape: fixed(.6),
                signalMode: fixed('flow'),
                signalSource: pick('portfolio', ['portfolio']) } },
        passage: { own: { passageStock: pick('metro', ['metro', 'sodium', 'nocturne']), passageShutter: unit(.64), passagePace: unit(.45), passageFilm: unit(.58) } },
        constellation: { own: {
                constellationStock: pick('1972', ['1972', 'phosphor', 'ektachrome', 'poster', 'aurora', 'solar', 'blacklight', 'glacier', 'amber', 'sakura', 'drift']),
                constellationPattern: pick('auto', ['auto', 'meridians', 'latitude', 'loxodrome', 'wavy', 'shells', 'harmonic']),
                constellationCenter: pick('logo', ['logo', 'tim', 'none']),
                constellationGlow: unit(.75), constellationExposures: unit(.6), constellationRotation: unit(.5), constellationDensity: unit(.6), constellationFilm: unit(.5)
            } },
        aquarium: { own: { aquariumLook: pick('opal', ['original', 'opal']), aquariumFilm: unit(.85), aquariumPrism: unit(.65), aquariumDepth: unit(.95),
                aquariumLight: unit(.8), aquariumGlass: unit(0), aquariumSoftness: unit(.70), aquariumStretch: unit(.78), aquariumPace: num(.85, 0, 1.5, .01), aquariumWarmth: unit(.18) } },
        garden: { own: { gardenRain: fixed(.16), gardenSoftness: fixed(.14), gardenBreeze: fixed(.75) } },
        // Galaxy: the fluid light renderer (main.js), whose looks are its presets. The defaults
        // are the tuned Flow look: big dense cloud, short trails, light tracers.
        cloud: { own: { exposure: num(2.6, .4, 3.2, .05), trails: unit(.42), size: num(2.0, .5, 2.2, .05), drift: num(.1, 0, 2, .05), grain: num(.06, 0, .2, .005),
                print: unit(.07), cloud: num(2.0, 0, 2, .02), trace: unit(.2), mono: flag(false), glyph: flag(false),
                colorMode: pick('primary', ['cobalt', 'primary', 'spectrum', 'neon', 'tide', 'ember', 'bloom', 'scan']),
                colorDepth: unit(.4), colorRange: num(1.0, .15, 1, .01),
                weather: pick('auto', ['auto', 'still', 'breeze', 'mist', 'drizzle', 'rain']), weatherIntensity: unit(.5), preset: value('flow') } },
        pool: { own: { roomLight: unit(.8), pet: pick('beams', ['ducks', 'ball', 'beams', 'duck-beams'], 'ducks'), ducks: flag(true) },
            shared: ['exposure', 'weather', 'weatherIntensity'] },
        overflow: { own: { overflowContent: pick('tim', ['tim', 'balls']), walkMode: { default: 'nature', options: ['nature', 'overflow'], fallback: 'nature', world: true } } },
        halation: {own: {halationLights: pick('shuffle', SUBJECTS.halation.options.map(o => o.value)), halationHeat: num(1, 0, 1.35, .05)}},
        murmuration: {own: {murmurationMood: pick('one-wind', SUBJECTS.murmuration.options.map(o => o.value))}},
        prism: { own: { prismObject: pick('logo', ['star', 'heart', 'halo', 'logo']), prismGlass: num(.45, 0, 1, .05),
                prismLighting: pick('warm', ['warm', 'daylight', 'cool', 'noir']), prismMaterial: pick('metal', ['metal', 'gold', 'glass']) } }
    };
    var SPECS = {};
    Object.keys(SETTINGS).forEach(function (id) { for (var key in SETTINGS[id].own)
        SPECS[key] = SETTINGS[id].own[key]; });
    // Every scene setting key, owned or shared.
    function settingKeys(id) {
        if (id == null)
            return Object.keys(SPECS);
        var s = SETTINGS[id];
        return s ? Object.keys(s.own).concat(s.shared || []) : [];
    }
    function settingDefaults() {
        var d = {};
        for (var key in SPECS)
            d[key] = SPECS[key].default;
        return d;
    }
    function settingSpec(key) { return SPECS[key] || null; }
    // A value a look or draft may set: numbers kept to their range, choices to their
    // options, fixed keys to their value; undefined when it cannot be used.
    function clampSetting(key, v) {
        var spec = SPECS[key];
        if (!spec || v === undefined)
            return v;
        if (spec.fixed)
            return spec.default;
        if (typeof spec.min === 'number')
            return typeof v === 'number' && isFinite(v) ? Math.min(spec.max, Math.max(spec.min, v)) : undefined;
        if (spec.options)
            return spec.options.indexOf(v) !== -1 ? v : undefined;
        return v;
    }
    function fixedSettings() {
        var f = {};
        for (var key in SPECS)
            if (SPECS[key].fixed)
                f[key] = SPECS[key].default;
        return f;
    }
    // ---- Migrations ----
    // Old saves, oldest change first. migrateSettings(merged, saved, defaults) runs
    // these in order on merged (defaults laid under the save) before main.js runs its
    // own (sound, keyboard, opening scene); `saved` is the save as stored. Each step
    // touches only scene settings, so the two lists never depend on each other's
    // order. Append new steps; never reorder or edit old ones.
    // fn(look) for the live settings and the scene's remembered settings, when present.
    function forSceneLooks(merged, id, fn) {
        [merged, merged.worlds && merged.worlds[id]].forEach(function (look) { if (look)
            fn(look); });
    }
    function retire(merged, defaults) { merged.ground = defaults.ground; merged.world = defaults.world; }
    var MIGRATIONS = [
        // Signal plays the mixed footage reel only; older single-collection picks reopen on it.
        function (merged) { forSceneLooks(merged, 'signal', function (look) { if (look.signalSource !== 'portfolio')
            look.signalSource = 'portfolio'; }); },
        // Retired scene saves reopen the default world: Spectrum and Liquid.
        function (merged, saved, defaults) {
            if (merged.ground === 'spectrum' || merged.world === 'spectrum' || merged.ground === 'liquid' || merged.world === 'liquid')
                retire(merged, defaults);
            if (merged.worlds) {
                delete merged.worlds.spectrum;
                delete merged.worlds.liquid;
            }
            delete merged.liquidMotion;
            delete merged.liquidClarity;
            delete merged.liquidColor;
            delete merged.spectrumSpread;
            delete merged.spectrumAfterglow;
        },
        // Shapes became Dance Floor's disco balls.
        function (merged) { if (merged.ground === 'shapes') {
            merged.ground = 'overflow';
            merged.world = 'overflow';
            merged.overflowContent = 'balls';
        } },
        // Paper now lives inside Ink (one unified drawing scene).
        function (merged) { if (merged.ground === 'paper' || merged.world === 'paper') {
            merged.ground = 'ink';
            merged.world = 'ink';
        } },
        // Impression (sketch) and Daydream are retired.
        function (merged, saved, defaults) { if (merged.ground === 'sketch' || merged.world === 'sketch')
            retire(merged, defaults); },
        function (merged, saved, defaults) {
            if (merged.ground === 'daydream' || merged.world === 'daydream')
                retire(merged, defaults);
            if (merged.worlds)
                delete merged.worlds.daydream;
            ['daydreamStock', 'daydreamWarmth', 'daydreamBreeze', 'daydreamExposure', 'daydreamFilm', 'daydreamDepth', 'daydreamSpread'].forEach(function (key) { delete merged[key]; });
        },
        function (merged) { merged.overflowContent = merged.overflowContent === 'balls' ? 'balls' : 'tim'; },
        // Dance Floor was Nature's overflow walk mode; it is its own scene now.
        function (merged) {
            merged.walkMode = merged.walkMode === 'overflow' ? 'overflow' : 'nature';
            if (merged.ground === 'skate' && merged.walkMode === 'overflow') {
                merged.ground = 'overflow';
                merged.world = 'overflow';
            }
            if (merged.worlds && merged.worlds.skate && merged.worlds.skate.walkMode === 'overflow' && !merged.worlds.overflow)
                merged.worlds.overflow = Object.assign({}, merged.worlds.skate, { ground: 'overflow' });
        },
        // Nature (skate) is retired; its Dance Floor saves moved above.
        function (merged, saved, defaults) {
            if (merged.ground === 'skate' || merged.world === 'skate')
                retire(merged, defaults);
            if (merged.worlds)
                delete merged.worlds.skate;
            ['walkSpeed', 'trekCharacter', 'trekStyle', 'trekTime', 'trekWeather'].forEach(function (key) { delete merged[key]; });
        },
        // Ink (and its old name Paper) is not in the app: its saves take the default
        // visual and its remembered settings go (the core's scenes step, run on every load).
        function (merged, saved, defaults) {
            ['ink', 'paper'].forEach(function (id) {
                if (merged.ground === id || merged.world === id)
                    retire(merged, defaults);
                if (merged.worlds)
                    delete merged.worlds[id];
            });
        },
        // Move the old room-light default to 80%, retaining custom light levels.
        function (merged, saved, defaults) {
            if (saved.roomLightV2)
                return;
            forSceneLooks(merged, 'pool', function (look) { if (look.roomLight === undefined || look.roomLight === 1)
                look.roomLight = defaults.roomLight; });
            merged.roomLightV2 = true;
        },
        function (merged) { if (SPECS.pet.options.indexOf(merged.pet) === -1)
            merged.pet = SPECS.pet.fallback; },
        // The first print build shipped a heavy 0.6 overlay that some saves captured; the print
        // stage is a different, gentler thing now (v2), and the particle cloud carries texture (v3).
        function (merged, saved, defaults) { if (!saved.printV2) {
            merged.print = defaults.print;
            merged.printV2 = true;
        } },
        function (merged, saved, defaults) { if (!saved.printV3) {
            merged.print = defaults.print;
            merged.printV3 = true;
        } },
        // The water ground became Galaxy's Flow.
        function (merged) { if (merged.ground === 'water') {
            merged.ground = 'dark';
            merged.preset = 'flow';
        } },
        // Move existing house Flow saves to the richer palette, including inactive Galaxy.
        function (merged, saved) {
            if (saved.flowColorV1)
                return;
            forSceneLooks(merged, 'cloud', function (look) { if (look.preset === 'flow' && look.colorMode === 'spectrum')
                look.colorMode = 'primary'; });
            merged.flowColorV1 = true;
        },
        // Prism's Logo opened in daylight before the Pool opening (poolOpeningV1, set by main.js).
        function (merged, saved) {
            if (saved.poolOpeningV1)
                return;
            forSceneLooks(merged, 'prism', function (look) { if (look.prismObject === 'logo' && look.prismLighting === 'daylight')
                look.prismLighting = 'warm'; });
        },
        function (merged, saved, defaults) {
            forSceneLooks(merged, 'prism', function (look) {
                if (SPECS.prismObject.options.indexOf(look.prismObject) === -1)
                    look.prismObject = SPECS.prismObject.fallback;
                if (SPECS.prismLighting.options.indexOf(look.prismLighting) === -1)
                    look.prismLighting = defaults.prismLighting;
                if (SPECS.prismMaterial.options.indexOf(look.prismMaterial) === -1)
                    look.prismMaterial = SPECS.prismMaterial.fallback;
            });
        },
        // The NOTE logo is Constellation's default centre; move the older default once.
        function (merged, saved) {
            if (saved.constellationLogoV1)
                return;
            forSceneLooks(merged, 'constellation', function (look) { if (look.constellationCenter === 'tim')
                look.constellationCenter = 'logo'; });
            merged.constellationLogoV1 = true;
        },
        function (merged) {
            if (merged.world === 'open-water' || merged.ground === 'open-water')
                merged.world = merged.ground = 'blue-hour';
            if (merged.worlds) delete merged.worlds['open-water'];
            forSceneLooks(merged, 'blue-hour', function (look) { delete look.blueHourSky; });
        },
        function (merged) {
            forSceneLooks(merged, 'halation', function (look) {
                if (look.halationLights === 'foil') look.halationLights = SPECS.halationLights.default;
            });
        }
    ];
    function migrateSettings(merged, saved, defaults) {
        MIGRATIONS.forEach(function (step) { step(merged, saved, defaults); });
        return merged;
    }
    SCENES.forEach(function (s) {
        s.looks = LOOKS[s.id] || [];
        s.settings = settingKeys(s.id);
        if (SUBJECTS[s.id])
            s.subject = SUBJECTS[s.id];
    });
    // Scene picker and tour order.
    var ORDER = ['murmuration', 'constellation', 'shimmer', 'static', 'halation', 'blue-hour', 'cumulus', 'aquarium', 'garden', 'pool', 'passage', 'signal', 'cloud', 'prism', 'overflow', 'phosphor-cat'];
    SCENES.sort(function (a, b) { return ORDER.indexOf(a.id) - ORDER.indexOf(b.id); });
    var GROUP_NAMES = ['Water', 'Film', 'Worlds', 'Light'];
    var GROUPS = GROUP_NAMES.map(function (name) {
        return { name: name, scenes: SCENES.filter(function (s) { return s.group === name; }) };
    });
    var BY_ID = {};
    SCENES.forEach(function (s, i) { BY_ID[s.id] = s; s.index = i; });
    var ALIASES = {
        'open-water': 'blue-hour',
        'galaxy': 'cloud',
        'dance-floor': 'overflow',
        'dancefloor': 'overflow',
        'living-garden': 'garden',
        'night-passage': 'passage'
    };
    var LEGACY = {
        'dark': 'cloud',
        'shapes': 'overflow',
        'water': 'cloud'
    };
    function byId(id) {
        return BY_ID[id] || null;
    }
    function index(id) {
        var scene = byId(id);
        return scene ? scene.index : -1;
    }
    function step(id, delta) {
        var i = index(id);
        if (i === -1)
            return null;
        var n = SCENES.length;
        var next = ((i + delta) % n + n) % n;
        return SCENES[next];
    }
    function resolve(idOrAlias) {
        if (typeof idOrAlias !== 'string' || !idOrAlias)
            return null;
        if (BY_ID[idOrAlias])
            return BY_ID[idOrAlias];
        if (ALIASES[idOrAlias] && BY_ID[ALIASES[idOrAlias]])
            return BY_ID[ALIASES[idOrAlias]];
        if (LEGACY[idOrAlias] && BY_ID[LEGACY[idOrAlias]])
            return BY_ID[LEGACY[idOrAlias]];
        return null;
    }
    function posterUrl(id) {
        var scene = byId(id);
        return scene ? scene.poster : null;
    }
    function same(a, b) {
        return typeof a === 'number' ? typeof b === 'number' && Math.abs(a - b) <= 0.001 : a === b;
    }
    // The settings a subject option applies.
    function optionValues(subject, option) {
        if (option.values)
            return option.values;
        var v = {};
        v[subject.key] = option.value;
        return v;
    }
    // Every key any of the scene's subject options sets.
    function subjectKeys(scene) {
        var keys = {};
        if (scene.subject) {
            keys[scene.subject.key] = true;
            scene.subject.options.forEach(function (o) { for (var k in optionValues(scene.subject, o))
                keys[k] = true; });
        }
        return keys;
    }
    // Id of the first look whose every value matches `values` (numbers within
    // 0.001, everything else exactly), or null. Subject keys never count.
    function lookFor(sceneId, values) {
        var scene = byId(sceneId);
        if (!scene || !values)
            return null;
        var skip = subjectKeys(scene);
        for (var i = 0; i < scene.looks.length; i++) {
            var want = scene.looks[i].values, match = true;
            for (var key in want) {
                if (!Object.prototype.hasOwnProperty.call(want, key) || skip[key])
                    continue;
                if (!same(want[key], values[key])) {
                    match = false;
                    break;
                }
            }
            if (match)
                return scene.looks[i].id;
        }
        return null;
    }
    // The value of the first subject option whose settings all match `values`,
    // or null when the scene has no subject or nothing matches.
    function subjectFor(sceneId, values) {
        var scene = byId(sceneId);
        if (!scene || !scene.subject || !values)
            return null;
        var options = scene.subject.options;
        for (var i = 0; i < options.length; i++) {
            var want = optionValues(scene.subject, options[i]), match = true;
            for (var key in want) {
                if (!same(want[key], values[key])) {
                    match = false;
                    break;
                }
            }
            if (match)
                return options[i].value;
        }
        return null;
    }
    root.NoteScenes = {
        groups: GROUPS,
        list: SCENES,
        byId: byId,
        index: index,
        step: step,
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
        migrateSettings: migrateSettings
    };
})(typeof window === 'object' ? window : globalThis);
