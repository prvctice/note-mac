/* NOTE's voices: one record per instrument. Adding a voice = one record here + its synthesis
   (audio-suite.js or its own file) + a measured trim in NoteAudioSuite.trims.
   engine: 'rhodes' builds rhodes-voice.js, 'suite' builds NoteAudioSuite.voice(id).
   bus: the mix path ('rhodes' = voice bus + bus compressor; 'suite' = suite bus, compressor, trim).
   samples: needs the piano sample set before it can sound.
   gm: the General MIDI program (0-based) nearest the voice, for DAW exports (note-session.js).
   soundDefaults: the attack/release/brightness/reverb a first selection starts from (null = app defaults).
   minAttackMs: the shortest attack the voice allows. controls: the sound controls it shows.
   releaseSeconds(r): the heard release for the clamped release setting r (seconds), exactly as the
   synthesis computes it; releaseFromDisplay(s) inverts it (written per record in seconds, returned in ms).
   sound(settings, id): the one resolver of the per-voice sound a voice of `id` plays with (below).

   An ES module: the modules that need a voice's record import it. */
const SOFT = { attackMs: 8, releaseMs: 900, brightness: 6200, reverb: .52 };
const RELEASE = ['release'], ORGAN = ['registration', 'chorus', 'rotary'];
const specs = [
    { id: 'piano', name: 'Grand piano', description: 'A clear, responsive stereo grand.', gm: 0, engine: 'suite', bus: 'suite', samples: true, controls: RELEASE, releaseSeconds: r => .12 + r * .2, releaseFromDisplay: s => (s - .12) / .2 },
    { id: 'rhodes', name: 'Rhodes', description: 'Warm tine piano with suitcase motion.', gm: 4, engine: 'rhodes', bus: 'rhodes', controls: RELEASE, releaseSeconds: r => Math.min(r, 1.2) * .55 + .06, releaseFromDisplay: s => (Math.min(s, .72) - .06) / .55 },
    { id: 'organ', name: 'Organ', description: 'Tonewheel registrations, legato percussion, and a rotating cabinet.', gm: 16, engine: 'suite', bus: 'suite', controls: ORGAN, releaseSeconds: () => .035, releaseFromDisplay: s => s },
    { id: 'lofi', name: 'Felt', description: 'Soft felt piano with a dark tone and a deep room.', gm: 0, engine: 'suite', bus: 'suite', samples: true, soundDefaults: SOFT, controls: RELEASE, releaseSeconds: r => .22 + r * .2, releaseFromDisplay: s => (s - .22) / .2 },
    { id: 'waves', name: 'Waves', description: 'A slowly opening analog pad.', gm: 89, engine: 'suite', bus: 'suite', minAttackMs: 120, controls: ['attack', 'release'], releaseSeconds: r => Math.max(.4, r), releaseFromDisplay: s => s },
    { id: 'glass', name: 'Glass', description: 'Clear, ringing tones with a gentle decay.', gm: 8, engine: 'suite', bus: 'suite', controls: RELEASE, releaseSeconds: r => Math.max(.2, r * .65), releaseFromDisplay: s => s / .65 },
    { id: 'wurlitzer', name: 'Wurlitzer', description: 'Modeled reed piano. Round at a soft touch, bright and reedy when played hard.', gm: 5, engine: 'suite', bus: 'suite', controls: RELEASE, releaseSeconds: r => .08 + r * .22, releaseFromDisplay: s => (s - .08) / .22 },
    { id: 'vibraphone', name: 'Vibraphone', description: 'Modeled metal bars with a soft mallet attack and gently pulsing sustain.', gm: 11, engine: 'suite', bus: 'suite', controls: RELEASE, releaseSeconds: r => .07 + r * .28, releaseFromDisplay: s => (s - .07) / .28 },
    { id: 'ice', name: 'Ice', description: 'Soft detuned strings, drifting tape, and a deep room.', gm: 49, engine: 'suite', bus: 'suite', soundDefaults: SOFT, controls: RELEASE, releaseSeconds: r => Math.min(r, 1.6) * .5 + .1, releaseFromDisplay: s => (Math.min(s, .9) - .1) / .5 },
];
const records = specs.map((record) => Object.freeze(Object.assign({ samples: false, soundDefaults: null, minAttackMs: 0 }, record, {
    controls: Object.freeze(record.controls.slice()),
    // Heard release in seconds -> release setting in ms (capped voices stop at their cap).
    releaseFromDisplay: (seconds) => record.releaseFromDisplay(seconds) * 1000
})));
const map = new Map(records.map(r => [r.id, r]));
const FALLBACK = 'rhodes';
function byId(id) {
    const record = map.get(id);
    if (!record)
        throw new Error('Unknown instrument: ' + id);
    return record;
}
// Settings can carry an id from an older or newer release: play the house sound and say so once.
const warned = new Set();
function resolve(id) {
    if (map.has(id))
        return map.get(id);
    if (!warned.has(id)) {
        warned.add(id);
        try {
            console.warn('NOTE: unknown instrument "' + id + '"; playing ' + map.get(FALLBACK).name + ' instead.');
        }
        catch (_) { }
    }
    return map.get(FALLBACK);
}
const list = Object.freeze(records), ids = records.map(r => r.id);
const has = (id) => map.has(id);
// Release setting in ms -> heard release in seconds, the clamp createVoice applies included.
const releaseTime = (id, releaseMs) => resolve(id).releaseSeconds(Math.max(.05, releaseMs / 1000));
// The sound settings a first selection of `id` starts from.
const soundDefaults = (id, appDefaults) => resolve(id).soundDefaults || appDefaults;
// Raise attack to the voice's minimum; returns the settings object.
function applyMinimums(settings) { const min = resolve(settings.instrument).minAttackMs; if (settings.attackMs < min)
    settings.attackMs = min; return settings; }
// The per-voice sound of `id` (several instruments can sound at once: one per loop track, plus live play).
// The selected instrument plays the live settings. Another plays what it was last left at
// (settings.instrumentSounds[id], stashed by src/audio/instruments.ts's select), else its first-selection defaults,
// else the live values, key by key. Attack is raised to the voice's minimum. Organ registration, chorus and
// rotary belong to the one organ, so they are always the live settings; reverb is not per voice (one room).
function sound(settings, id) {
    const record = resolve(id), live = record === resolve(settings.instrument);
    const stored = live ? settings : (settings.instrumentSounds && settings.instrumentSounds[record.id]) || record.soundDefaults || settings;
    const pick = (key) => (stored[key] !== undefined && stored[key] !== null ? stored : settings)[key];
    return { attackMs: Math.max(record.minAttackMs, pick('attackMs')), releaseMs: pick('releaseMs'), brightness: pick('brightness'),
        organRegistration: settings.organRegistration };
}
const NoteInstruments = { list, ids, FALLBACK, byId, resolve, has, releaseTime, soundDefaults, applyMinimums, sound };
export { list, ids, FALLBACK, byId, resolve, has, releaseTime, soundDefaults, applyMinimums, sound, NoteInstruments };
