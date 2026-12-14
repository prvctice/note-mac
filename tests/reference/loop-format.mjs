// Frozen behavioral reference. Test-only; never import from application source.
/* The looper's stored format: a loop as note-looper.ts saves it (version 2) and as it reads one back from storage or a
   file (version 1 or 2), checked field by field by sanitize(). The looper loads through it, its autosave
   (loop-autosave.ts) refuses to save a loop it would not read back, and the tests feed it corrupt and foreign loops.
   Pure: no state, no DOM. */
import { trackCount } from '../../src/core/tracks.js';
/** Most beats and notes a loop may hold. */
export const LIMITS = { beats: 4096, notes: 65536 };
/** The quantize divisions (beats; 0 is off). */
export const GRID = [0, 1, .5, .25];
/** One value per track. */
export const perTrack = (n, fn) => Array.from({ length: n }, (_, t) => fn(t));
// Take groups made whole (skipping the one being recorded): one take left is a plain layer; otherwise exactly
// one active take, the last flagged (the newest when none is).
function browserTidy(layers, skip) {
    const groups = new Map();
    for (const l of layers)
        if (l.group && l.group !== skip) {
            const g = groups.get(l.group);
            if (g)
                g.push(l);
            else
                groups.set(l.group, [l]);
        }
    for (const g of groups.values()) {
        if (g.length === 1) {
            delete g[0].group;
            delete g[0].take;
            delete g[0].active;
            continue;
        }
        let pick = null;
        for (const l of g)
            if (l.active === true)
                pick = l;
        pick = pick || g[g.length - 1];
        for (const l of g)
            l.active = l === pick;
    }
}
// Returns a clean version 2 copy of a stored loop, or null for anything corrupt, foreign or oversized.
// Version 1 (layers as bare note arrays) loads onto track 0 with nothing muted or quantized. Version 2 may
// keep notes past its length (after a shorter setLength) and raw beats on a quantized track's notes; an
// unknown grid is off, and raw on a track that is not quantized is dropped. Note ids: a missing, bad or
// repeated one gets a fresh id above the others. Missing solos mean none. Takes: a bad group makes a plain layer,
// and groups are made whole (tidy). Instruments: optional, each a string id or null. cycle: optional [start, end]
// whole beats within the length (anything else: follow the song).
// tracks: the looper's track count (default the instrument's, trackCount()): a layer on a track past it is foreign; the per-track
// arrays come back with one entry per track (missing entries off, extra ones dropped).
function browserSanitize(data, tracks) {
    const n = trackCount(tracks);
    if (!data || typeof data !== 'object' || (data.version !== 1 && data.version !== 2) || !Array.isArray(data.layers))
        return null;
    // length: checked to be a whole number of beats next.
    const v2 = data.version === 2, length = data.length, reach = v2 ? LIMITS.beats : length;
    if (!Number.isInteger(length) || length < 1 || length > LIMITS.beats || !data.layers.length)
        return null;
    if (v2 && ['muted', 'soloed', 'quantize', 'instruments'].some(k => data[k] !== undefined && !Array.isArray(data[k])))
        return null;
    const quantize = perTrack(n, t => { const d = v2 ? data.quantize?.[t] : 0; return GRID.includes(d) ? d : 0; });
    let count = 0, top = 0;
    const layers = [], ids = new Set();
    for (const layer of data.layers) {
        const notes = v2 ? layer && !Array.isArray(layer) && layer.notes : layer, track = v2 ? layer?.track : 0;
        if (!Array.isArray(notes) || !notes.length || typeof track !== 'number' || !Number.isInteger(track) || track < 0 || track >= n || (count += notes.length) > LIMITS.notes)
            return null;
        const clean = [];
        for (const n of notes) {
            if (!n || typeof n !== 'object')
                return null;
            const { beat, duration, midi, velocity } = n, raw = v2 && quantize[track] ? n.raw : undefined;
            if (![beat, duration, velocity].every(Number.isFinite) || !Number.isInteger(midi) || midi < 0 || midi > 127)
                return null;
            if (beat < 0 || beat > reach || duration < 0 || duration > reach + 1e-6)
                return null;
            if (raw !== undefined && (!Number.isFinite(raw) || raw < 0 || raw > reach))
                return null;
            const id = Number.isSafeInteger(n.id) && n.id > 0 && !ids.has(n.id) ? n.id : 0;
            if (id) {
                ids.add(id);
                top = Math.max(top, id);
            }
            const c = { id, beat, duration, midi, velocity: Math.min(1, Math.max(0, velocity)) };
            if (raw !== undefined)
                c.raw = raw;
            clean.push(c);
        }
        const l = { track, notes: clean }, group = v2 ? layer.group : undefined;
        if (Number.isSafeInteger(group) && group > 0) {
            l.group = group;
            l.take = Number.isSafeInteger(layer.take) && layer.take > 0 ? layer.take : layers.length + 1;
            l.active = layer.active === true;
        }
        layers.push(l);
    }
    browserTidy(layers, 0);
    for (const l of layers)
        for (const n of l.notes)
            if (!n.id)
                n.id = ++top;
    const flags = (k) => perTrack(n, t => v2 && data[k]?.[t] === true);
    const instruments = perTrack(n, t => { const id = v2 ? data.instruments?.[t] : null; return typeof id === 'string' && id && id.length <= 200 ? id : null; });
    const c = v2 && Array.isArray(data.cycle) ? data.cycle : null, cycle = c && Number.isInteger(c[0]) && Number.isInteger(c[1]) && c[0] >= 0 && c[0] < c[1] && c[1] <= length ? [c[0], c[1]] : null;
    return { version: 2, length, layers, muted: flags('muted'), soloed: flags('soloed'), quantize, instruments, ...(cycle ? { cycle } : {}) };
}
export const browserLoopFormat = Object.freeze({ sanitize: browserSanitize, tidy: browserTidy });

export {browserSanitize as sanitize, browserTidy as tidy};
