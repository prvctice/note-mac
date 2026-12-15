// Frozen application settings and scene switching; test-only oracle.
import { loadSettings, parseSettings } from './settings.mjs';
/** The instrument's own settings and their defaults. */
export const INSTRUMENT_DEFAULTS = {
    reverb: 0.35,
    volume: 0.85,
    accompanimentVolume: 1.5,
    attackMs: 16,
    releaseMs: 700,
    brightness: 8500,
    rotary: 'slow',
    organRegistration: 'original',
    organChorus: 'off',
    instrument: 'piano',
    scale: 'chromatic',
    root: 0, // key root, 0 = C
    scaleMode: 'chromatic', // 'chromatic' plays everything; 'scale' snaps every source to the key
    octaveBase: 48, // lowest key (C); shiftable C1..C4 -> keyboard spans 2 octaves
    keyboardMin: false,
    keyboardLayout: 'standard',
    metronomeOn: false,
    metronomeVolume: 25,
    countIn: 1, // bars of clicks before a take that starts from a stop (0, 1 or 2), click on or off
    bpm: 100,
    showStats: false,
    world: 'murmuration',
    ground: 'murmuration', // the scene on screen ('dark' = Galaxy)
};
export function createSettingsModel(host) {
    const catalog = host.catalog;
    // Every scene's settings (defaults, ranges, options and the migrations of old saves)
    // are declared with the scene in scene-catalog.ts; the instrument's are above.
    const defaults = Object.assign(catalog.settingDefaults(), INSTRUMENT_DEFAULTS);
    const visualKeys = catalog.settingKeys().concat('ground');
    // A stored settings blob (or a setup's snapshot) through the schema in settings.ts: the every-load normalizations
    // and the numbered one-time migrations, in their order. The scene steps and two clamps come from the page.
    function schema() {
        return {
            defaults: defaults,
            migrateScenes: function (merged, saved, d) { return catalog.migrateSettings(merged, saved, d); },
            normalizeMixer: function (mixer) { return host.normalizeMixer(mixer); },
            applyMinimums: function (s) { return host.applyMinimums(s); },
            // Every catalog scene's id is its ground; Galaxy's looks are grounds of their own (dark, light).
            isGround: function (g) { return typeof g === 'string' && (g === 'dark' || g === 'light' || !!catalog.byId(g)); }
        };
    }
    function load(snapshot) {
        let saved;
        try {
            saved = snapshot ? parseSettings(JSON.stringify(snapshot)) : host.storage.read('settings');
        }
        catch (e) {
            saved = {};
        }
        return loadSettings(saved, schema());
    }
    function snapshot(source) {
        const result = {};
        visualKeys.forEach(function (key) { result[key] = source[key]; });
        return Object.assign(result, catalog.fixedSettings());
    }
    return { defaults, visualKeys, schema, load, snapshot };
}
export function createSceneSwitch(host) {
    const { catalog, model } = host;
    // New contract (state-machine pass 6): one switch applies at a time. A switch or apply asked for from inside
    // another's host callbacks waits, in order, until that one has finished; a failed switch drops those waiting.
    let applying = false;
    const waiting = [];
    function turn(start) {
        if (applying) { waiting.push(start); return; }
        applying = true;
        try { start(); } catch (error) { applying = false; waiting.length = 0; throw error; }
        applying = false;
        try { while (waiting.length) { applying = true; waiting.shift()(); applying = false; } }
        catch (error) { applying = false; waiting.length = 0; throw error; }
    }
    function switchWorld(world, automatic) {
        const welcome = host.welcome();
        if (!automatic && welcome)
            welcome.stop();
        const settings = host.settings(), current = host.visualWorld();
        if (world === current)
            return;
        settings.worlds = settings.worlds || {};
        settings.worlds[current] = model.snapshot(settings);
        Object.assign(settings, settings.worlds[world] || model.snapshot(model.defaults));
        settings.ground = world === 'cloud' ? 'dark' : world;
        settings.world = world;
        settings.walkMode = world === 'overflow' ? 'overflow' : 'nature';
        host.save();
        host.applyGround();
        host.refreshControls();
    }
    return {
        switchWorld: (world, automatic) => turn(() => switchWorld(world, automatic)),
        getSceneSettings: function (world) {
            const settings = host.settings();
            return model.snapshot(Object.assign({}, model.defaults, world === host.visualWorld() ? settings : settings.worlds && settings.worlds[world]));
        },
        applySceneSettings: (world, draft) => turn(() => applySceneSettings(world, draft))
    };
    function applySceneSettings(world, draft) {
            if (!catalog.byId(world))
                return;
            switchWorld(world);
            const settings = host.settings();
            // A draft sets scene settings only, each kept to its declared range or options.
            model.visualKeys.forEach(function (key) { const spec = catalog.settingSpec(key), v = key === 'ground' || spec && spec.world ? undefined : catalog.clampSetting(key, draft[key]); if (v !== undefined)
                settings[key] = v; });
            Object.assign(settings, catalog.fixedSettings());
            host.save();
            host.applyGround();
            host.ensureDucks();
            host.refreshControls();
    }
}
