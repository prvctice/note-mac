import { SHOWN_TRACKS } from '../../src/core/tracks.js';
// The band draws a lane per track it shows (src/core/tracks.ts SHOWN_TRACKS: the first two today; the looper may have
// more). lane(t): the lane a track's notes are drawn in (a track it does not show folds onto the first, as before).
export const LANES = SHOWN_TRACKS;
export const lane = (t) => Number.isInteger(t) && t > 0 && t < LANES ? t : 0;
export const clamp = (v, a, b) => v < a ? a : v > b ? b : v;
/** The looper has method k (the band works with loopers that lack the newer calls). */
export const fn = (o, k) => !!o && typeof o[k] === 'function';
export const EPS = 1e-3;
// ===== The command layer. Every change is one looper call (a batch when it is several): one undo step. Planning is
// pure, so node tests run these against a real NoteLooper. notes: the looper's committed notes ({id, beat, midi,
// duration, velocity, track}); a region is the looper's layer index.
export const Edit = {
    // A track's grid in beats: its quantize, else a 16th.
    grid(looper, t) { const q = fn(looper, 'quantized') ? +looper.quantized(t) || 0 : 0; return q > 0 ? q : .25; },
    // A move by (dBeat, dPitch), held so every start stays in [0, length) and every pitch in 0..127.
    clampMove(notes, dBeat, dPitch, length) {
        if (!notes.length)
            return { dBeat: 0, dPitch: 0 };
        let lo = Infinity, hi = -Infinity, ml = 127, mh = 0;
        for (const n of notes) {
            lo = Math.min(lo, n.beat);
            hi = Math.max(hi, n.beat);
            ml = Math.min(ml, n.midi);
            mh = Math.max(mh, n.midi);
        }
        if (lo + dBeat < 0)
            dBeat = -lo;
        if (length && hi + dBeat > length - EPS)
            dBeat = Math.max(-lo, length - EPS - hi);
        return { dBeat, dPitch: clamp(Math.round(dPitch), -ml, 127 - mh) };
    },
    // A drag's move: the grabbed note's start lands on the grid (free: where dragged), the rest keep their offsets;
    // rows: how many semitones up.
    dragMove(anchor, beats, rows, grid, free) { const to = free ? anchor.beat + beats : Math.round((anchor.beat + beats) / grid) * grid; return { dBeat: to - anchor.beat, dPitch: Math.round(rows) }; },
    // A drag of a note's right edge: the end lands on the grid (free: where dragged); at least a grid step (free: a 32nd).
    dragResize(note, beats, grid, free) { const end = note.beat + note.duration + beats, to = free ? end : Math.round(end / grid) * grid; return Math.max(free ? 1 / 32 : grid, to - note.beat); },
    // A region's drag: whole steps of `step` beats (a bar, or a beat when zoomed in; free: as dragged), the region
    // held at or after the start.
    dragRegion(start, beats, step, free) { const d = free ? beats : Math.round(beats / step) * step; return Math.max(-start, d); },
    // The loop handle: how many whole repeats a drag of `beats` past the region's end asks for (0 or more).
    loopTimes(span, beats) { return span > 0 ? Math.max(0, Math.round(beats / span)) : 0; },
    // A cycle drawn or dragged: whole bars, at least one, from 0.
    cycleBars(a, b, bar) { let s = Math.floor(Math.min(a, b) / bar + 1e-9) * bar, e = Math.ceil(Math.max(a, b) / bar - 1e-9) * bar; s = Math.max(0, s); if (e - s < bar)
        e = s + bar; return { start: s, end: e }; },
    move(looper, notes, dBeat, dPitch) {
        const c = Edit.clampMove(notes, dBeat, dPitch, looper.length || 0);
        if (Math.abs(c.dBeat) < 1e-9 && !c.dPitch)
            return 0;
        return looper.editNotes(notes.map(n => ({ id: n.id, beat: n.beat + c.dBeat, midi: n.midi + c.dPitch })));
    },
    resize(looper, note, duration) { return Math.abs(duration - note.duration) > 1e-6 ? looper.editNotes([{ id: note.id, duration }]) : 0; },
    remove(looper, ids) {
        if (!ids.length)
            return 0;
        if (fn(looper, 'deleteNotes'))
            return looper.deleteNotes(ids);
        return looper.batch(() => { let k = 0; for (const id of ids)
            if (looper.deleteNote(id))
                k++; return k; });
    },
    // A new note, one grid step long, at the step under beat (inside the loop), on midi. Its id, or null.
    add(looper, t, beat, midi, grid) {
        const L = looper.length || 0;
        if (!L || midi == null)
            return null;
        return looper.addNote(t, { beat: clamp(Math.floor(beat / grid + 1e-9) * grid, 0, Math.max(0, L - grid)), midi, duration: grid, velocity: .8 });
    },
    // Notes laid down at `at` on track t, keeping their offsets ([{beat (from 0), midi, duration, velocity}]): their ids.
    place(looper, t, clip, at) {
        if (!clip.length)
            return [];
        return looper.batch(() => clip.map(n => looper.addNote(t, { beat: at + n.beat, midi: n.midi, duration: n.duration, velocity: n.velocity })).filter(id => id != null));
    },
    // Notes as a clip: offsets from the first start, and the span to the last end.
    clip(notes) {
        if (!notes.length)
            return { notes: [], span: 0 };
        const lo = Math.min(...notes.map(n => n.beat)), hi = Math.max(...notes.map(n => n.beat + n.duration));
        return { notes: notes.map(n => ({ beat: n.beat - lo, midi: n.midi, duration: n.duration, velocity: n.velocity })), span: hi - lo, from: lo };
    },
    // The arrow keys: ←/→ a grid step (the first note's track), ↑/↓ a semitone, an octave with big.
    nudge(looper, notes, key, big) {
        const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[key];
        if (!d || !notes.length)
            return 0;
        return Edit.move(looper, notes, d[0] * Edit.grid(looper, lane(notes[0].track)), d[1] * (big ? 12 : 1));
    },
    clearTrack(looper, t) { const had = (looper.trackInfo()[t] || {}).notes > 0; if (had)
        looper.clearTrack(t); return had; },
    // Regions (the looper's layers). Each is one looper call.
    regionMove(looper, layer, dBeat, track) { return looper.regionMove(layer, { dBeat, ...(track == null ? {} : { track }) }); },
    regionDelete(looper, layer) { return looper.regionDelete(layer); },
    // The copy goes right after the region; its new layer index (or null).
    regionDuplicate(looper, layer) { return looper.regionDuplicate(layer); },
    regionSplit(looper, layer, beat) { return looper.regionSplit(layer, beat); },
    regionLoop(looper, layer, times) { return times > 0 ? looper.regionLoop(layer, times) : false; }
};
