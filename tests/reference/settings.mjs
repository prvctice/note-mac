// Frozen browser settings schema. Production does not import this file.
/* The settings schema: how a stored settings blob becomes the settings main.js plays with.

   Loading is one ordered pipeline (SETTINGS_STEPS). Most steps are normalizations that run on every load (session-only
   values, clamps, retired keys, the scene catalog's own migrations). The numbered steps are one-time migrations: each
   ran once for every old save and left a flag in the settings (`chromaticDefaultV1`, …), and each is numbered. The
   stored blob carries `schemaVersion` (the highest number it has been through), so a save written by this code skips
   the migrations by number; a save from before the numbers (no schemaVersion: every `vizi-light-v1` blob and every
   setup snapshot) skips each one by its flag, exactly as the old loader did. The flags stay in the settings: the
   setup snapshots in the library carry them, and a rollback reads them.

   The result of loading any blob is the object (same keys, same order, same values) that main.js's loader produced
   before this file existed; tests/settings-migrations.cjs holds that loader verbatim and compares the two on a corpus.
   One difference, on purpose: a ground no scene renders now opens Galaxy (known-ground), the scene that drew it.

   Rules: append a migration with the next number and a flag; never reorder, renumber or edit an old one. The scene
   settings' own migrations stay with the scenes in scene-catalog.js (append-only too) and run as the `scenes` step.

   The defaults and three helpers come from the page (the scene catalog and two audio modules are classic page scripts
   loaded before main.js), so this module is pure and runs the same in Node. */
export const isMigration = (step) => typeof step.version === 'number';
const isLook = (v) => !!v && typeof v === 'object';
const worldsOf = (merged) => isLook(merged.worlds) ? merged.worlds : null;
export const SETTINGS_STEPS = [
    // Scene settings first (scene-catalog.js), then the instrument's own.
    { id: 'scenes', run: c => { c.deps.migrateScenes(c.merged, c.saved, c.defaults); } },
    // A ground no scene renders (a save from elsewhere, a hand edit) opens Galaxy, the scene that drew it before.
    { id: 'known-ground', run: c => { if (c.deps.isGround && !c.deps.isGround(c.merged.ground)) {
            c.merged.world = 'cloud';
            c.merged.ground = 'dark';
        } } },
    // Playback is session-only: a restored flag must not claim silent audio is on.
    { id: 'metronome-off', run: c => {
      c.merged.metronomeOn = false;
      const level = c.merged.metronomeVolume;
      if (!Number.isInteger(level) || level < 0 || level > 100) c.merged.metronomeVolume = 25;
    } },
    { id: 'count-in', run: c => { c.merged.countIn = [0, 1, 2].indexOf(c.merged.countIn) >= 0 ? c.merged.countIn : 1; } },
    { id: 'backing-volume', run: c => {
            const v = c.merged.accompanimentVolume;
            c.merged.accompanimentVolume = Number.isFinite(v) ? Math.max(0, Math.min(3, v)) : 1.5;
        } },
    { id: 'retired-layer', run: c => { delete c.merged.layerInstrument; delete c.merged.layerBlend; } },
    { id: 'organ', run: c => {
            if (!['original', 'jazz', 'gospel', 'mellow'].includes(c.merged.organRegistration))
                c.merged.organRegistration = 'original';
            if (!['off', 'warm', 'wide'].includes(c.merged.organChorus))
                c.merged.organChorus = 'off';
        } },
    // The mixer (audio-engine.js has its shape): kept only once it has been touched; missing means all flat.
    { id: 'mixer', run: c => { if (c.merged.mixer !== undefined)
            c.merged.mixer = c.deps.normalizeMixer(c.merged.mixer); } },
    // 1. Update the former opening key once; retain other saved musical choices.
    { version: 1, id: 'chromatic-default', flag: 'chromaticDefaultV1', pending: c => !c.saved.chromaticDefaultV1, run: c => {
            const m = c.merged;
            if (m.root === 0 && m.scale === 'minorPentatonic' && m.scaleMode === 'chromatic')
                m.scale = 'chromatic';
            m.chromaticDefaultV1 = true;
        } },
    { id: 'keyboard', run: c => { c.merged.keyboardLayout = 'standard'; c.merged.showStats = false; } },
    { id: 'instrument-minimums', run: c => { c.deps.applyMinimums(c.merged); } },
    // 2. Apply the new opening defaults once (Flow in primary colours, beams); later choices stay saved.
    { version: 2, id: 'cloud-rhodes', flag: 'cloudRhodesV1', pending: c => !c.saved.cloudRhodesV1, run: c => {
            const m = c.merged, s = c.saved;
            if (!s.world && !s.ground) {
                m.world = c.defaults.world;
                m.ground = c.defaults.ground;
            }
            m.preset = 'flow';
            m.colorMode = 'primary';
            m.pet = 'beams';
            m.ducks = true;
            const pool = worldsOf(m)?.pool;
            if (pool) {
                pool.pet = 'beams';
                pool.ducks = true;
            }
            m.cloudRhodesV1 = true;
        } },
    // 3. Update the former opening scene (Galaxy) to Pool once; later scene choices stay saved.
    { version: 3, id: 'pool-opening', flag: 'poolOpeningV1', pending: c => !c.saved.poolOpeningV1, run: c => {
            const m = c.merged, s = c.saved;
            if (!s.world && !s.ground && m.world === 'cloud' && m.ground === 'dark') {
                const pool = worldsOf(m)?.pool;
                if (pool)
                    Object.assign(m, pool);
                m.world = 'pool';
                m.ground = 'pool';
                m.pet = 'beams';
                m.ducks = true;
            }
            m.poolOpeningV1 = true;
        } },
    // 4. Felt Tape's sound moved; a saved Felt Tape takes its new attack, release, brightness and room once.
    { version: 4, id: 'felt-tape', flag: 'feltTapeV1', pending: c => !c.merged.feltTapeV1, run: c => {
            const m = c.merged;
            if (m.instrument === 'lofi')
                Object.assign(m, { attackMs: 8, releaseMs: 900, brightness: 6200, reverb: .52 });
            m.feltTapeV1 = true;
        } },
    // 5. Felt Tape became Ice: a tuned Felt Tape (and its stashed sound) carries over to Ice once.
    { version: 5, id: 'ice-voice', flag: 'iceVoiceV1', pending: c => !c.merged.iceVoiceV1, run: c => {
            const m = c.merged;
            m.instrumentSounds = m.instrumentSounds || {};
            const sounds = m.instrumentSounds;
            if (m.instrument === 'lofi' && c.saved.feltTapeV1) {
                sounds.ice = { attackMs: m.attackMs, releaseMs: m.releaseMs, brightness: m.brightness, reverb: m.reverb };
                m.instrument = 'ice';
            }
            else if (sounds.lofi && c.saved.feltTapeV1) {
                sounds.ice = Object.assign({}, sounds.lofi);
            }
            delete sounds.lofi;
            m.iceVoiceV1 = true;
        } },
];
/** The migrations, in order. */
export const SETTINGS_MIGRATIONS = SETTINGS_STEPS.filter(isMigration);
/** The highest migration number: what a save written now has been through. */
export const SETTINGS_SCHEMA_VERSION = SETTINGS_MIGRATIONS.reduce((n, m) => Math.max(n, m.version), 0);
/** A stored blob as the old loader read it: JSON.parse, any object kept (arrays too), anything else (null, a number,
    invalid JSON, nothing stored) is {}. Never throws. */
export function parseSettings(text) {
    let saved = {};
    try {
        if (text) {
            const parsed = JSON.parse(text);
            if (parsed && typeof parsed === 'object')
                saved = parsed;
        }
    }
    catch (_) {
        saved = {};
    }
    return saved;
}
/** The schemaVersion a stored blob carries and the blob without it (or its legacyPrint). 0, and the blob as it is, for
    a save from before the numbers (or one whose schemaVersion is not a version: no save ever had such a key, so it
    stays a setting). */
export function splitVersion(saved) {
    const version = Array.isArray(saved) ? undefined : saved.schemaVersion;
    if (!Number.isSafeInteger(version) || version < 1)
        return { version: 0, saved };
    const { schemaVersion: _version, legacyPrint: _print, ...rest } = saved;
    return { version: version, saved: rest };
}
/** The settings a stored blob loads to (a new object; `stored` is not changed). */
export function loadSettings(stored, deps) {
    const { version, saved } = splitVersion(stored);
    const merged = Object.assign({}, deps.defaults, saved);
    const c = { merged, saved: saved, defaults: deps.defaults, deps };
    for (const step of SETTINGS_STEPS) {
        if (isMigration(step) && (version >= step.version || !step.pending(c)))
            continue;
        step.run(c);
    }
    return merged;
}
/** The stored form: the settings with the schema version they are at, first; then, when the previous release's copy
    was written beside it (storage.ts: the settings' mirror), that copy's fingerprint. */
export function encodeSettings(settings, legacyPrint) {
    return JSON.stringify(Object.assign({ schemaVersion: SETTINGS_SCHEMA_VERSION }, legacyPrint ? { legacyPrint } : {}, settings));
}
/** The previous release's form (its saveSettings: the settings object as JSON), which it reads from vizi-light-v1. */
export function encodeLegacySettings(settings) {
    return JSON.stringify(settings);
}
/** The fingerprint of the previous release's copy a stored blob was written beside, or null. */
export function legacyPrintOf(text) {
    try {
        const v = JSON.parse(text);
        const p = v && typeof v === 'object' ? v.legacyPrint : null;
        return typeof p === 'string' ? p : null;
    }
    catch (_) {
        return null;
    }
}
