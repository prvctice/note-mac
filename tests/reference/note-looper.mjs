// Frozen behavioral reference. Test-only; never import from application source.
import { NoteTransport as T } from './audio-transport.mjs';
import { isTrack as trackBelow, trackCount } from '../../src/core/tracks.js';
import { LIMITS, GRID, perTrack, tidy, sanitize } from './loop-format.mjs';
import { persist, LOOP_TOO_LARGE } from '../../src/record/loop-autosave.js';
function create({ clock, tempo, noteOn, noteOff, onState, onChange = () => { }, cancel = () => { }, meter = () => 4, lookahead = 0, lead = 0, loop = true, interval = 10, click = null, countIn = () => 0, setTimer = setInterval, clearTimer = clearInterval, tracks }) {
    // TRACKS: how many tracks; every per-track array (muted, soloed, quant, inst) has one entry per track.
    const TRACKS = trackCount(tracks), flags = () => perTrack(TRACKS, () => false);
    // layers: [{track,notes}] in recording order. committed: notes() cache, null after a change.
    // held: sounding loop notes by key (track*128+midi) -> count. committedAll: notes({all:true}) cache.
    let layers = [], draft = [], input = new Map(), held = new Map(), events = [], length = 0, armed = 0, muted = flags(), committed = null, committedAll = null;
    // Cycle recording: recGroup the group being recorded (0: none yet), recTakes its takes kept, recStepped its
    // history step taken, passCycle the loop cycle the pass is in. inst: per-track instrument ids.
    let recGroup = 0, recTakes = 0, recStepped = false, passCycle = 0, nextGroup = 1, inst = perTrack(TRACKS, () => null);
    // quant: each track's grid in beats (0 off). spans: regions() cache (bar: the meter it was cut at). passStart:
    // where the pass being recorded began in the loop.
    let quant = perTrack(TRACKS, () => 0), spans = null, spanBar = 0, passStart = 0;
    // undos/redos: [{kind,state,size}] whole-loop states (layers, length, grids) to step to, size their note count.
    // nextId: the next note id.
    let soloed = flags(), undos = [], redos = [], nextId = 1;
    // batch(): depth>0 inside one; stepped: its history step is taken; dirty: a note changed in it.
    let depth = 0, stepped = false, dirty = false;
    let state = 'empty', beat = 0, lastTime = 0, timer = null, waiting = false, lastPublished = -1, looping = loop !== false;
    // ahead: beats already handed to the host. queued: emitted, not yet sounding (time order).
    // clickNext: the next whole beat to hand to click(); clickLast: the audio time of the last one handed over.
    let ahead = 0, queued = [], clickNext = 0, clickLast = -Infinity;
    // cyc: the cycle {start,end} in song beats, null to follow the song. countTo: the beat a count-in ends on.
    let cyc = null, countTo = null;
    // Playback runs in transport beats counted from loopLo() and, looping, wrapping every loopLen().
    const loopLo = () => looping && cyc ? cyc.start : 0, loopLen = () => looping && cyc ? cyc.end - cyc.start : length;
    const phase = (b) => { const L = loopLen(); return L ? (b % L + L) % L : b; };
    // The first take sets the length in whole bars (meter(): beats per bar, 4 unless a grid says otherwise).
    const bar = () => Math.min(16, Math.max(1, Math.round(Number(meter()) || 4)));
    const barLength = (beats) => { const m = bar(); return Math.max(m, Math.ceil(beats / m - 1e-6) * m); };
    const silent = (t) => muted[t] || soloed.some(Boolean) && !soloed[t];
    // A layer sounds unless its track is silent or it is a take that is not its group's active one.
    const audible = (l) => !silent(l.track) && (!l.group || l.active === true), KEY = 128;
    const isTrack = (t) => trackBelow(t, TRACKS), running = () => timer !== null && length > 0 && (state === 'playing' || state === 'overdubbing');
    // An overdub with the loop off runs on past the end instead of wrapping; its notes keep their beats.
    const linear = () => !looping && length > 0 && state === 'overdubbing', span = (d) => !length || linear() ? d : Math.min(d, loopLen());
    // Transport beats to song beats; a song beat looping: inside the cycle, its transport beat, else the cycle start.
    const toReal = (v) => !length || !looping ? v : loopLo() + phase(v), place = toReal;
    const inCycle = (real) => { if (!looping)
        return real; const lo = loopLo(); return real >= lo && real < lo + loopLen() ? real - lo : 0; };
    // The loop position right now, between timer ticks too.
    const liveBeat = () => beat + (timer !== null && !waiting ? Math.max(0, clock() - lastTime) * tempo() / 60 : 0);
    function trackInfo() {
        const info = perTrack(TRACKS, t => ({ notes: 0, layers: 0, muted: muted[t], soloed: soloed[t] }));
        for (const l of layers) {
            info[l.track].layers++;
            info[l.track].notes += l.notes.length;
        }
        return info;
    }
    const counting = () => countTo !== null && timer !== null && !waiting && (state === 'recording' || state === 'overdubbing') && beat < countTo;
    const cycleOf = () => cyc ? { start: cyc.start, end: cyc.end } : { start: 0, end: length };
    // Where the song stands, in song beats (see position).
    function realPos() {
        if (state === 'empty' || waiting)
            return 0;
        let b = timer !== null ? liveBeat() : beat;
        if (counting())
            b = countTo;
        b = Math.max(0, b);
        if (!length)
            return b;
        return looping ? toReal(b) : state === 'overdubbing' ? b : Math.min(b, length);
    }
    function publish(message = '') { onState({ state, layers: layers.length, beats: length, beat: realPos(), cycle: cycleOf(), waiting, countIn: counting(), message, armed, loop: looping, tracks: trackInfo() }); }
    // The host drops what has not sounded (notes and clicks) and the loop's held notes step back to now.
    function rewind() {
        const now = clock();
        if (!queued.length && !(clickLast > now))
            return;
        if (timer !== null && now > lastTime) {
            beat += (now - lastTime) * tempo() / 60;
            lastTime = now;
        }
        cancel(now);
        for (let i = queued.length - 1; i >= 0 && queued[i].when > now; i--) {
            const q = queued[i];
            if (q.prev)
                held.set(q.key, q.prev);
            else
                held.delete(q.key);
        }
        queued = [];
        ahead = Math.max(0, Math.min(ahead, beat));
        if (clickLast > now) {
            clickNext = Math.floor(beat) + 1;
            clickLast = -Infinity;
        }
    }
    // Hands click() every whole beat from clickNext up to the look-ahead, on the loop's bar lines. `beat` stands
    // at lastTime. Playback with the loop off ends at the length; a linear overdub and a first take run on.
    function clicks() {
        if (!click || timer === null || waiting || !(state === 'recording' || state === 'playing' || state === 'overdubbing'))
            return;
        const spb = 60 / tempo(), m = bar();
        let to = beat + lookahead / spb;
        if (!looping && state === 'playing' && length)
            to = Math.min(to, length - 1e-9);
        for (; clickNext <= to; clickNext++) {
            const b = clickNext, when = lastTime + (b - beat) * spb, count = countTo !== null && b < countTo, at = count ? toReal(countTo) - (countTo - b) : toReal(b);
            clickLast = when;
            click(when, ((at % m) + m) % m === 0, at, count);
        }
    }
    const off = (k, when) => noteOff(k % KEY, when, Math.floor(k / KEY));
    function release() { rewind(); for (const k of held.keys())
        off(k); held.clear(); }
    // Notes at or past the length (or, looping, outside the cycle) stay in their layers but are not played.
    function rebuild() {
        tidy(layers, recGroup);
        events = [];
        committed = committedAll = null;
        spans = null;
        const lo = loopLo(), L = loopLen();
        for (const layer of layers)
            if (audible(layer))
                for (const n of layer.notes) {
                    const v = n.beat - lo;
                    if (v < 0 || v >= L)
                        continue;
                    const track = layer.track, key = track * KEY + n.midi;
                    events.push({ beat: v, on: true, midi: n.midi, velocity: n.velocity, track, key });
                    const end = v + Math.min(n.duration, L);
                    events.push({ beat: end > L ? end - L : end, on: false, midi: n.midi, track, key });
                }
        events.sort((a, b) => a.beat - b.beat || Number(a.on) - Number(b.on));
    }
    function emit(e, when, now) {
        const count = held.get(e.key) || 0;
        if (when > now)
            queued.push({ when, key: e.key, prev: count });
        if (e.on) {
            held.set(e.key, count + 1);
            if (!count)
                noteOn(e.midi, e.velocity, when, e.track);
        }
        else if (count <= 1) {
            held.delete(e.key);
            if (count)
                noteOff(e.midi, when, e.track);
        }
        else
            held.set(e.key, count - 1);
    }
    // Make the sounding notes match the loop at position `at` (default: now); new ones start at `when`.
    function syncHeld(at, when) {
        rewind();
        if (at === undefined)
            at = beat;
        const now = clock(), lo = loopLo(), L = loopLen(), ph = phase(at), desired = new Map(), past = !looping && at >= length;
        for (const layer of layers)
            if (audible(layer) && !past)
                for (const n of layer.notes) {
                    const v = n.beat - lo;
                    if (v < 0 || v >= L)
                        continue;
                    const end = v + n.duration, key = layer.track * KEY + n.midi;
                    const sounding = n.duration >= L || (end > L ? ph >= v || ph < end - L : ph >= v && ph < end);
                    if (sounding) {
                        const current = desired.get(key);
                        desired.set(key, { count: (current?.count || 0) + 1, velocity: Math.max(current?.velocity || 0, n.velocity) });
                    }
                }
        for (const k of held.keys())
            if (!desired.has(k))
                off(k);
        for (const [k, n] of desired)
            if (!held.has(k)) {
                if (when > now)
                    queued.push({ when: when, key: k, prev: 0 });
                noteOn(k % KEY, n.velocity, when, Math.floor(k / KEY));
            }
        held = new Map([...desired].map(([k, n]) => [k, n.count]));
        ahead = at;
    }
    // Events in (from,to] beats; `now` is when the loop stands at `beat`.
    function consume(from, to, now) {
        const L = loopLen();
        if (!L)
            return;
        const spb = 60 / tempo(), first = Math.floor(from / L), last = Math.floor(to / L);
        for (let cycle = first; cycle <= last; cycle++) {
            const base = cycle * L;
            for (const e of events) {
                const at = base + e.beat;
                if (at > from && at <= to)
                    emit(e, now + (at - beat) * spb, now);
            }
        }
    }
    function advance() {
        const now = clock(), dt = now - lastTime;
        lastTime = now;
        if (dt > T.timing.STALE || dt < 0) {
            stop('Loop paused after an interruption.');
            return;
        }
        while (queued.length && queued[0].when <= now)
            queued.shift();
        if (waiting)
            return;
        beat += dt * tempo() / 60;
        if (state === 'overdubbing' && looping && length && Math.floor(beat / loopLen()) > passCycle)
            cut();
        // Not looping, playback ends at the length: nothing past it is scheduled, and the end stops it.
        // A linear overdub schedules nothing past the end either; it just runs on.
        if (!looping && state === 'playing' && length && beat >= length) {
            beat = length;
            stop();
            return;
        }
        if (state === 'playing' || state === 'overdubbing') {
            let to = beat + lookahead * tempo() / 60;
            if (!looping)
                to = Math.min(to, length - 1e-9);
            if (to > ahead) {
                const from = ahead;
                ahead = to;
                consume(from, to, now);
            }
        }
        clicks();
        const position = Math.floor(beat * 4);
        if (position !== lastPublished) {
            lastPublished = position;
            publish();
        }
    }
    function step() { advance(); if (linear() && beat >= LIMITS.beats)
        finish('Layer finished at the length limit.'); }
    // A (re)started loop: beat `at` sounds `lead` seconds from now, on the scheduled grid; with a count-in of `pre`
    // beats, that much later, its clicks first.
    function restart(at = 0, pre = 0) {
        const now = clock(), spb = 60 / tempo();
        lastTime = now;
        beat = at - pre - lead / spb;
        countTo = pre ? at : null;
        syncHeld(at, lead || pre ? now + lead + pre * spb : undefined);
        clickNext = Math.ceil(at - pre - 1e-9);
        clicks();
    }
    // Where play() goes on from: the paused transport beat, from 0 at the end with the loop off.
    const resumeAt = () => { const from = Math.max(0, beat); return looping ? phase(from) : from < length - 1e-9 ? from : 0; };
    function startTimer() { lastTime = clock(); if (timer === null)
        timer = setTimer(step, interval); }
    // Brings beat up to now (between ticks), dropping whatever the host has not sounded yet.
    function catchUp() { rewind(); if (timer !== null && !waiting) {
        const now = clock();
        if (now > lastTime)
            beat += (now - lastTime) * tempo() / 60;
        lastTime = now;
    } }
    // The playhead moves to `to` (after catchUp); held inputs and the pass move with it; a running loop resyncs.
    function jump(to) { const shift = to - beat; beat = to; countTo = null; if (length)
        passCycle = Math.floor(beat / loopLen()); for (const s of input.values())
        s.beat += shift; clickNext = Math.ceil(to - 1e-9); if (running()) {
        syncHeld();
        clicks();
    } }
    function cancelTimer() { if (timer !== null)
        clearTimer(timer); timer = null; }
    function closeInput() {
        for (const [midi, start] of input) {
            draft.push({ beat: place(start.beat), duration: Math.max(.02, span(beat - start.beat)), midi, velocity: start.velocity });
        }
        input.clear();
    }
    function capture(on, midi, velocity = .7) {
        if (state !== 'recording' && state !== 'overdubbing')
            return;
        advance();
        if (state !== 'recording' && state !== 'overdubbing')
            return;
        if (on) {
            if (waiting) {
                waiting = false;
                beat = 0;
                lastTime = clock();
                clickNext = 0;
                clicks();
                publish();
            }
            if (input.has(midi))
                capture(false, midi);
            // A note struck in the count-in starts on the record position (a first take's bar 1).
            input.set(midi, { beat: Math.max(countTo ?? 0, beat), velocity });
        }
        else if (input.has(midi)) {
            const start = input.get(midi);
            input.delete(midi);
            if (counting())
                return; // struck and lifted within the count-in: not part of the take
            draft.push({ beat: place(start.beat), duration: Math.max(.02, span(beat - start.beat)), midi, velocity: start.velocity });
        }
        if (draft.length >= 4096)
            finish('Layer finished at the note limit.');
    }
    function record() {
        if (state === 'recording' || state === 'overdubbing') {
            finish();
            return;
        }
        draft = [];
        input.clear();
        if (muted[armed])
            mute(armed, false);
        recGroup = recTakes = 0;
        recStepped = false;
        const pre = Math.max(0, Math.min(4, Math.round(Number(countIn()) || 0))) * bar();
        if (layers.length) {
            // From a stop the overdub counts in ahead of where the loop stands; running, it punches in at once.
            let from;
            if (state === 'paused') {
                from = resumeAt();
                release();
                state = 'overdubbing';
                waiting = false;
                startTimer();
                restart(from, pre);
            }
            else {
                state = 'overdubbing';
                from = Math.max(0, liveBeat());
            }
            passStart = toReal(from);
            passCycle = Math.floor(from / loopLen());
        }
        else {
            state = 'recording';
            length = 0;
            passStart = passCycle = 0;
            cyc = null;
            // With a count-in the take starts now, its bars ahead of bar 1 (the clicks count them); else on the first note.
            if (pre) {
                waiting = false;
                startTimer();
                beat = -pre - lead * tempo() / 60;
                countTo = 0;
                clickNext = -pre;
                clicks();
            }
            else {
                waiting = true;
                beat = 0;
                countTo = null;
                startTimer();
            }
        }
        publish();
    }
    // A pass's notes become a layer on the armed track: ids, the track's grid; in a cycle recording, a take.
    function addLayer(notes, take) {
        // Each note gets its id below.
        const l = { track: armed, notes: notes };
        for (const n of notes)
            n.id = nextId++;
        if (take) {
            if (!recGroup)
                recGroup = nextGroup++;
            l.group = recGroup;
            l.take = ++recTakes;
            l.active = false;
        }
        layers.push(l);
        if (quant[armed])
            snap(notes, quant[armed]);
    }
    // The first step a recording changes the loop is its one history step (a cycle recording's takes share it).
    function stepOnce(before) { if (!recStepped) {
        recStepped = true;
        remember('pass', before);
    } }
    // Loop on, an overdub that wraps keeps the pass so far as a take (silent while the group records) and the
    // next pass begins at this cycle's start. Notes held across the wrap end in the take.
    function cut() {
        passCycle = Math.floor(beat / length);
        closeInput();
        if (draft.length) {
            const before = recStepped ? null : save();
            addLayer(draft, true);
            stepOnce(before);
            draft = [];
            rebuild();
            onChange();
        }
        passStart = 0;
    }
    // Ends a cycle recording (true when it had takes): a lone take becomes a plain layer, else the newest is active.
    function settle() {
        if (!recGroup)
            return false;
        const group = layers.filter(l => l.group === recGroup);
        recGroup = recTakes = 0;
        group.forEach((l, i) => l.active = i === group.length - 1);
        tidy(layers, 0);
        return group.length > 0;
    }
    // Closes the pass into a layer (true when it added one). A first take sets the length in whole bars; a
    // linear pass that ran past the end extends it to whole bars.
    function commit() {
        const tape = linear();
        closeInput();
        const before = (draft.length || tape) && !recStepped ? save() : null, was = length;
        if (!length) {
            if (draft.length) {
                length = barLength(beat);
                draft = draft.map(n => ({ ...n, duration: Math.min(n.duration, length - n.beat) }));
            }
        }
        else if (tape) {
            let reach = beat;
            for (const n of draft)
                reach = Math.max(reach, n.beat + n.duration);
            if (reach > length + 1e-9)
                length = Math.min(LIMITS.beats, barLength(reach));
        }
        const added = draft.length > 0;
        if (added)
            addLayer(draft, !!recGroup);
        if (added || length !== was)
            stepOnce(before);
        const takes = settle();
        draft = [];
        return added || takes;
    }
    function finish(message = '') {
        if (state !== 'recording' && state !== 'overdubbing')
            return;
        if (waiting) {
            stop();
            return;
        }
        advance();
        if (state !== 'recording' && state !== 'overdubbing')
            return;
        if (state === 'overdubbing' && counting()) {
            catchUp();
            jump(countTo);
        } // ended in its count-in: play on from the record position
        const was = length, added = commit();
        if (!layers.length) {
            empty(message);
            return;
        } // an overdub on an emptied loop that kept no notes
        rebuild();
        // Start the next pass at its downbeat, including a note at beat zero.
        if (state === 'recording') {
            release();
            restart();
        }
        else {
            if (!looping)
                beat = Math.min(beat, length);
            syncHeld();
        } // not looping: the pass plays on to the end of the length
        state = layers.length ? 'playing' : 'empty';
        waiting = false;
        publish(message);
        if (added || length !== was)
            onChange();
    }
    // Plays on from where the loop stands: from 0 when it stands at the end with loop off.
    function play() {
        if (!layers.length)
            return;
        release();
        const at = resumeAt();
        state = 'playing';
        waiting = false;
        startTimer();
        restart(at);
        publish();
    }
    function stop(message = '') {
        let changed = false;
        if (state === 'recording' || state === 'overdubbing') {
            const was = length;
            if (commit() || length !== was) {
                rebuild();
                changed = true;
            }
        }
        if (!layers.length && length) {
            empty(message);
            return;
        } // an overdub on an emptied loop that kept no notes
        if (counting())
            beat = countTo; // stopped in a count-in: the playhead stays on the record position
        draft = [];
        input.clear();
        waiting = false;
        countTo = null;
        cancelTimer();
        release();
        state = layers.length ? 'paused' : 'empty';
        publish(message);
        if (changed)
            onChange();
    }
    // History. save(): a deep copy of what undo puts back; remember(): before a change, drops the redo steps.
    function save() { return { layers: layers.map(l => ({ ...l, notes: l.notes.map(n => ({ ...n })) })), length, quant: [...quant], cycle: cyc && { ...cyc } }; }
    const sizeOf = (saved) => saved.layers.reduce((n, l) => n + l.notes.length, 0), entry = (kind, saved) => ({ kind, state: saved, size: sizeOf(saved) });
    // Keeps the history within HISTORY: the oldest undo steps go first (the newest one always stays).
    function trim() {
        let kept = 0;
        for (const e of undos)
            kept += e.size;
        for (const e of redos)
            kept += e.size;
        while (undos.length > 1 && (undos.length > HISTORY.steps || kept > HISTORY.notes))
            kept -= undos.shift().size;
    }
    function remember(kind, before) { if (depth) {
        if (stepped)
            return;
        stepped = true;
    } redos = []; undos.push(entry(kind, before || save())); trim(); }
    // Puts a saved state back where the playhead stands; an empty one empties the looper (the history stays).
    function restore(saved, message) {
        layers = saved.layers;
        length = saved.length;
        quant = saved.quant;
        if ('cycle' in saved)
            cyc = saved.cycle;
        fixCycle();
        if (!layers.length) {
            empty(message);
            return;
        }
        if (state === 'empty') {
            state = 'paused';
            beat = 0;
        }
        rebuild();
        if (running())
            syncHeld();
        lastPublished = -1;
        publish(message);
        onChange();
    }
    // Overdubbing: drops the pass. Recording the first take: clears. Otherwise steps back one change; a loop
    // with no history (loaded) takes off its newest layer.
    function undo() {
        if (state === 'overdubbing') {
            if (counting()) {
                catchUp();
                jump(countTo);
            }
            draft = [];
            input.clear();
            if (settle()) {
                rebuild();
                if (running())
                    syncHeld();
                onChange();
            } // the takes before it stay
            if (!layers.length) {
                empty('Overdub undone.');
                return;
            } // the loop's notes were all deleted during the pass
            state = 'playing';
            publish('Overdub undone.');
            return;
        }
        if (state === 'recording') {
            empty('Take undone.');
            return;
        } // the history before the first take stays
        const last = undos.pop();
        if (last) {
            redos.push(entry(last.kind, save()));
            trim();
            restore(last.state, last.kind === 'pass' ? 'Last layer undone.' : 'Undone.');
            return;
        }
        if (!layers.length)
            return;
        redos.push(entry('pass', save()));
        trim();
        restore({ layers: layers.slice(0, -1), length, quant: [...quant] }, 'Last layer undone.');
    }
    function redo() {
        if (state === 'recording' || state === 'overdubbing' || !redos.length)
            return;
        const next = redos.pop();
        undos.push(entry(next.kind, save()));
        trim();
        restore(next.state, next.kind === 'pass' ? 'Layer redone.' : 'Redone.');
    }
    function wipe() { cancelTimer(); release(); layers = []; draft = []; input.clear(); events = []; committed = committedAll = null; spans = null; muted = flags(); soloed = flags(); quant = perTrack(TRACKS, () => 0); length = 0; beat = 0; waiting = false; state = 'empty'; recGroup = recTakes = 0; cyc = null; countTo = null; }
    // No notes left (undo, delete, clearTrack): empty, keeping the grids and the history.
    function empty(message = '') { const q = quant; wipe(); quant = q; if (depth) {
        dirty = true;
        return;
    } publish(message); onChange(); }
    function clear() { const had = layers.length > 0; wipe(); undos = []; redos = []; publish(); if (had)
        onChange(); }
    // Overdubbing: commits the pass, then keeps overdubbing into the new track. Recording the first
    // loop: only retargets the layer it will become. Arming a muted track unmutes it.
    function arm(track) {
        if (!isTrack(track))
            return;
        const flip = track !== armed && state === 'overdubbing';
        if (flip)
            finish();
        armed = track;
        if (muted[track])
            mute(track, false);
        if (flip && state === 'playing')
            record();
        else
            publish();
    }
    // A muted track's sounding notes stop now; unmuting brings in the ones that should be sounding.
    function mute(track, on = true) {
        if (!isTrack(track) || muted[track] === !!on)
            return;
        muted[track] = !!on;
        rebuild();
        if (running())
            syncHeld();
        publish();
        if (layers.length)
            onChange();
    }
    // While any track is soloed the others are silent; their mutes are kept apart.
    function solo(track, on = true) {
        if (!isTrack(track) || soloed[track] === !!on)
            return;
        soloed[track] = !!on;
        rebuild();
        if (running())
            syncHeld();
        publish();
        if (layers.length)
            onChange();
    }
    function clearTrack(track) {
        if (!isTrack(track))
            return;
        const keep = layers.filter(l => l.track !== track);
        if (keep.length === layers.length)
            return;
        remember('clearTrack');
        layers = keep;
        if (!keep.length && state !== 'overdubbing') {
            empty();
            return;
        }
        changed();
    }
    // After a note change: play from the new notes at once (nothing left hanging) and tell the host.
    function changed() { if (depth) {
        committed = committedAll = null;
        spans = null;
        dirty = true;
        return;
    } rebuild(); if (running())
        syncHeld(); publish(); onChange(); }
    // Runs fn (editNote/deleteNote/addNote calls) as one history step, replaying and telling the host once at
    // the end (even if fn throws). Inside a batch, batch just runs fn. Returns what fn returns.
    function batch(fn) {
        if (depth)
            return fn();
        depth = 1;
        stepped = false;
        dirty = false;
        try {
            return fn();
        }
        finally {
            depth = 0;
            if (dirty) {
                dirty = false;
                rebuild();
                if (running())
                    syncHeld();
                publish();
                onChange();
            }
        }
    }
    // [{id, beat?, midi?, duration?}] as one step; returns how many notes changed.
    function editNotes(list) { return batch(() => { let n = 0; for (const c of list || [])
        if (c && editNote(c.id, c))
            n++; return n; }); }
    function find(id) { for (const l of layers) {
        const i = l.notes.findIndex(n => n.id === id);
        if (i >= 0)
            return { l, i, n: l.notes[i] };
    } return null; }
    // Clamped: beat in [0,LIMITS.beats), midi 0-127, duration .02 up. A new beat is the note's played beat (raw);
    // on a quantized track it snaps to the grid.
    // (Each value is used only where Number.isFinite says it is a number.)
    function fit(n, { beat: b, midi, duration }, track) {
        if (Number.isFinite(midi))
            n.midi = Math.min(127, Math.max(0, Math.round(midi)));
        if (Number.isFinite(duration))
            n.duration = Math.min(LIMITS.beats, Math.max(.02, duration));
        if (Number.isFinite(b)) {
            b = Math.min(LIMITS.beats - .02, Math.max(0, b));
            if (quant[track]) {
                n.raw = b;
                snap([n], quant[track]);
            }
            else {
                n.beat = b;
                delete n.raw;
            }
        }
    }
    // change: any of {beat, midi, duration}. False when there is no such note or nothing to change.
    function editNote(id, change) {
        const hit = find(id);
        if (!hit || !change || ![change.beat, change.midi, change.duration].some(Number.isFinite))
            return false;
        remember('edit');
        fit(hit.n, change, hit.l.track);
        changed();
        return true;
    }
    // A layer left with no notes goes; so does the loop when it was the last note (unless an overdub is recording:
    // the pass runs on).
    function deleteNote(id) {
        const hit = find(id);
        if (!hit)
            return false;
        remember('delete');
        hit.l.notes.splice(hit.i, 1);
        if (!hit.l.notes.length)
            layers.splice(layers.indexOf(hit.l), 1);
        if (!layers.length && state !== 'overdubbing')
            empty();
        else
            changed();
        return true;
    }
    // Adds to the track's newest layer (a new layer when it has none). An empty looper gets a loop of whole bars
    // around the note, paused; past the length a note is kept but silent. Returns the new id, or null.
    function addNote(track, { beat: b, midi, duration = 1, velocity = .7 } = {}) {
        if (!isTrack(track) || state === 'recording' || !Number.isFinite(b) || !Number.isFinite(midi))
            return null;
        remember('add');
        const n = { beat: 0, duration: 1, midi: 60, velocity: Math.min(1, Math.max(0, Number.isFinite(velocity) ? velocity : .7)), id: nextId++ };
        fit(n, { beat: b, midi, duration }, track);
        if (!length)
            length = Math.min(Math.floor(LIMITS.beats / bar()) * bar(), barLength(n.beat + n.duration));
        let l = null;
        for (let i = layers.length - 1; i >= 0 && !l; i--)
            if (layers[i].track === track)
                l = layers[i];
        if (!l)
            layers.push(l = { track, notes: [] });
        l.notes.push(n);
        if (state === 'empty') {
            state = 'paused';
            beat = 0;
        }
        changed();
        return n.id;
    }
    // Flat notes for drawing; layer indexes recording order. Committed notes carry their id; a quantized one raw,
    // its played beat; a take's notes group, take and active. Only active takes' notes unless {all:true}: the same
    // array per mode until the loop changes (do not mutate it). notes(false) (or {pass:false}) is only those;
    // notes() adds pass(), the pass being recorded: draft:true notes and open:true held inputs (no ids yet), a new
    // array each call (the empty NONE when nothing records).
    const NONE = Object.freeze([]);
    function notes(opt) {
        const all = !!(opt && opt.all), withPass = opt !== false && !(opt && opt.pass === false);
        let list = all ? committedAll : committed;
        if (!list) {
            list = [];
            layers.forEach((l, layer) => {
                if (!all && l.group && !l.active)
                    return;
                for (const n of l.notes) {
                    const o = { id: n.id, beat: n.beat, duration: n.duration, midi: n.midi, velocity: n.velocity, track: l.track, layer };
                    if (n.raw !== undefined)
                        o.raw = n.raw;
                    if (l.group) {
                        o.group = l.group;
                        o.take = l.take;
                        o.active = l.active === true;
                    }
                    list.push(o);
                }
            });
            if (all)
                committedAll = list;
            else
                committed = list;
        }
        if (!withPass || !draft.length && !input.size)
            return list;
        return list.concat(pass());
    }
    function pass() {
        if (!draft.length && !input.size)
            return NONE;
        const track = armed, layer = layers.length, out = draft.map(n => ({ ...n, track, layer, draft: true }));
        if (input.size) {
            const now = liveBeat();
            for (const [midi, s] of input)
                out.push({ beat: place(s.beat), duration: span(Math.max(0, now - s.beat)), midi, velocity: s.velocity, track, layer, open: true });
        }
        return out;
    }
    // One {track,layer,start,end,group,take,takeCount,active} block per layer, in whole bars around its notes
    // (within the length); a plain layer has group and take null, takeCount 1, active true. Same array until the
    // loop changes. A pass being recorded adds live:true, from the bar it began in to the playhead (from the loop
    // start after a wrap; past the end on a linear overdub), as its group's next take.
    function regions() {
        const m = bar();
        if (!spans || spanBar !== m) {
            spanBar = m;
            const count = new Map();
            for (const l of layers)
                if (l.group)
                    count.set(l.group, (count.get(l.group) || 0) + 1);
            spans = layers.map((l, layer) => {
                let lo = Infinity, hi = 0;
                for (const n of l.notes) {
                    lo = Math.min(lo, n.beat);
                    hi = Math.max(hi, n.beat + n.duration);
                }
                const start = Math.min(length, Math.floor(lo / m) * m), g = l.group || null;
                return { track: l.track, layer, start, end: Math.max(start, Math.min(length, Math.ceil(hi / m - 1e-9) * m)), group: g, take: g && l.take, takeCount: g ? count.get(g) : 1, active: !g || l.active === true };
            });
        }
        if (state !== 'recording' && state !== 'overdubbing')
            return spans;
        const at = realPos(), live = { track: armed, layer: layers.length, start: 0, end: at, group: recGroup || null, take: recTakes + 1, takeCount: recTakes + 1, active: true, live: true };
        if (length)
            live.start = Math.floor(Math.min(passStart, at) / m) * m;
        return spans.concat(live);
    }
    // Snaps note starts to a grid of d beats (0: back to the played beats). A note snapped onto the end wraps to
    // 0 when looping, else stays on the last grid line; notes past the length snap where they are.
    function snap(list, d) {
        for (const n of list) {
            if (!d) {
                if (n.raw !== undefined) {
                    n.beat = n.raw;
                    delete n.raw;
                }
                continue;
            }
            if (n.raw === undefined)
                n.raw = n.beat;
            let b = Math.round(n.raw / d) * d;
            if (n.raw < length && b >= length)
                b = looping ? 0 : Math.floor((length - 1e-9) / d) * d;
            n.beat = b;
        }
    }
    function quantize(track, division) {
        const d = division ? Number(division) : 0;
        if (!isTrack(track) || !GRID.includes(d) || quant[track] === d)
            return;
        remember('quantize');
        quant[track] = d;
        let hit = false;
        for (const l of layers)
            if (l.track === track) {
                snap(l.notes, d);
                hit = true;
            }
        if (hit) {
            rebuild();
            if (running())
                syncHeld();
        }
        publish();
        if (layers.length)
            onChange();
    }
    // Whole bars, 1 bar to LIMITS.beats. Notes at or past the new length are kept, silent.
    function setLength(beats) {
        if (!layers.length || state === 'recording' || !Number.isFinite(beats))
            return;
        const m = bar(), next = Math.min(Math.floor(LIMITS.beats / m) * m, Math.max(m, Math.round(beats / m) * m));
        if (next === length)
            return;
        remember('length');
        catchUp();
        if (state === 'overdubbing')
            closeInput();
        const tape = linear(), at = tape ? beat : realPos();
        length = next;
        fixCycle();
        rebuild();
        jump(tape ? at : looping ? inCycle(at) : Math.min(at, length));
        lastPublished = -1;
        publish();
        onChange();
    }
    // Moves the playhead (song beats) within [0,length) (at or past the end: 0); looping, within the cycle (outside
    // it: its start). Running, its notes follow now; paused, play() starts here. An overdub's held notes end where
    // it moved from; a count-in ends.
    function locate(at) {
        if (!length || state === 'recording' || !Number.isFinite(at))
            return;
        catchUp();
        if (state === 'overdubbing')
            closeInput();
        jump(looping ? inCycle(Math.max(0, at)) : at >= length ? 0 : Math.max(0, at));
        lastPublished = -1;
        publish();
    }
    // A cycle end past the song end comes in to it; the cycle keeps at least a bar.
    function fixCycle() { if (!cyc)
        return; const m = bar(); if (cyc.end > length)
        cyc.end = length; if (cyc.start > cyc.end - m)
        cyc.start = Math.max(0, cyc.end - m); if (cyc.end <= cyc.start)
        cyc = null; }
    // Whole bars, end at least a bar past start; null (or no arguments) follows the song again. The song grows to
    // cover it. Not a history step; saved. The playhead keeps its song beat (looping: outside the cycle, its start).
    function setCycle(start, end) {
        if (!length || state === 'recording')
            return false;
        let next = null;
        if (start != null || end != null) {
            if (!Number.isFinite(start) || !Number.isFinite(end))
                return false;
            const m = bar(), top = Math.floor(LIMITS.beats / m) * m, s = Math.max(0, Math.round(start / m) * m);
            if (s >= top)
                return false;
            next = { start: s, end: Math.min(top, Math.max(s + m, Math.round(end / m) * m)) };
        }
        if (next?.start === cyc?.start && next?.end === cyc?.end)
            return false;
        catchUp();
        if (state === 'overdubbing')
            closeInput();
        const at = linear() ? beat : realPos();
        cyc = next;
        if (cyc && cyc.end > length)
            length = cyc.end;
        rebuild();
        jump(linear() ? at : inCycle(at));
        lastPublished = -1;
        publish();
        onChange();
        return true;
    }
    // ----- Regions: a layer is a region; a take's region is its whole group (none while that group records).
    function members(i) { const l = layers[i]; if (!l || l.group && l.group === recGroup)
        return null; return l.group ? layers.filter(x => x.group === l.group) : [l]; }
    const lead_ = (ms) => ms.find(l => l.active === true) || ms[ms.length - 1], total = () => layers.reduce((s, l) => s + l.notes.length, 0);
    // Whole bars around the notes, not clamped to the song.
    function bounds(ms) { const m = bar(); let lo = Infinity, hi = 0; for (const l of ms)
        for (const n of l.notes) {
            lo = Math.min(lo, n.beat);
            hi = Math.max(hi, n.beat + n.duration);
        } const start = Math.floor(lo / m) * m; return { start, end: Math.max(start + m, Math.ceil(hi / m - 1e-9) * m) }; }
    // The song grows (whole bars) to cover these notes.
    function cover(list) { let reach = 0; for (const n of list)
        reach = Math.max(reach, n.beat + n.duration); if (reach > length + 1e-9) {
        const m = bar();
        length = Math.min(Math.floor(LIMITS.beats / m) * m, barLength(reach));
    } }
    // Notes landing on a track take its grid (quantized: snapped from raw; not: as they sound, raw dropped).
    function retarget(list, t) { if (quant[t])
        snap(list, quant[t]);
    else
        for (const n of list)
            delete n.raw; }
    const fits = (list, d) => list.every(n => n.beat + d >= 0 && n.beat + d < LIMITS.beats);
    function copies(list, d) { return list.map(n => { const c = { id: nextId++, beat: n.beat + d, duration: n.duration, midi: n.midi, velocity: n.velocity }; if (n.raw !== undefined)
        c.raw = n.raw + d; return c; }); }
    // Moves the region's notes by dBeat (clamped so none starts before 0) and/or to another track.
    function regionMove(i, { dBeat = 0, track } = {}) {
        const ms = members(i);
        if (!ms)
            return false;
        const t = isTrack(track) ? track : layers[i].track, all = ms.flatMap(l => l.notes);
        let lo = Infinity, hi = 0;
        for (const n of all) {
            lo = Math.min(lo, n.beat);
            hi = Math.max(hi, n.beat);
        }
        const d = Math.min(LIMITS.beats - .02 - hi, Math.max(-lo, Number(dBeat) || 0));
        if (Math.abs(d) < 1e-12 && ms.every(l => l.track === t))
            return false;
        remember('move');
        for (const l of ms) {
            l.track = t;
            for (const n of l.notes) {
                n.beat += d;
                if (n.raw !== undefined)
                    n.raw += d;
            }
        }
        cover(all);
        retarget(all, t);
        changed();
        return true;
    }
    // Deletes the region (a take's: its whole group).
    function regionDelete(i) {
        const ms = members(i);
        if (!ms)
            return false;
        remember('delete');
        layers = layers.filter(l => !ms.includes(l));
        if (!layers.length && state !== 'overdubbing')
            empty();
        else
            changed();
        return true;
    }
    // A copy (of a take's region: its active take) as a new region, by default right after it; to: its start, in
    // song beats rounded to a bar. Returns the new layer index, or null.
    function regionDuplicate(i, { to, track } = {}) {
        const ms = members(i);
        if (!ms)
            return null;
        const src = lead_(ms), b = bounds(ms), m = bar(), at = Number.isFinite(to) ? Math.max(0, Math.round(to / m) * m) : b.end, d = at - b.start, t = isTrack(track) ? track : src.track;
        if (!fits(src.notes, d) || total() + src.notes.length > LIMITS.notes)
            return null;
        remember('duplicate');
        const list = copies(src.notes, d);
        layers.push({ track: t, notes: list });
        cover(list);
        retarget(list, t);
        changed();
        return layers.length - 1;
    }
    // Splits at a song beat: notes starting before it stay, the rest form a new region right after (a take group
    // splits into two groups, take for take). A note crossing the split stays whole on the left. False when one
    // side would be empty.
    function regionSplit(i, at) {
        const ms = members(i);
        if (!ms || !Number.isFinite(at))
            return false;
        const parts = ms.map(l => [l.notes.filter(n => n.beat < at), l.notes.filter(n => n.beat >= at)]);
        if (parts.every(([a]) => !a.length) || parts.every(([, b]) => !b.length))
            return false;
        remember('split');
        const g = ms[0].group ? nextGroup++ : 0;
        let pos = Math.max(...ms.map(l => layers.indexOf(l))) + 1;
        ms.forEach((l, k) => {
            const [a, b] = parts[k];
            if (!b.length)
                return;
            if (!a.length) {
                l.group = g;
                return;
            }
            l.notes = a;
            const r = { track: l.track, notes: b };
            if (g) {
                r.group = g;
                r.take = l.take;
                r.active = l.active;
            }
            layers.splice(pos++, 0, r);
        });
        changed();
        return true;
    }
    // GarageBand's loop handle: the region's notes repeat `times` more times right after it (every take of a
    // group), as real notes in the same region. False past the limits.
    function regionLoop(i, times) {
        const ms = members(i), k = Math.min(256, Math.floor(Number(times)));
        if (!ms || !(k >= 1))
            return false;
        const b = bounds(ms), w = b.end - b.start;
        let add = 0;
        for (const l of ms) {
            add += l.notes.length * k;
            if (!fits(l.notes, w * k))
                return false;
        }
        if (total() + add > LIMITS.notes)
            return false;
        remember('loop');
        const added = [];
        for (const l of ms) {
            const base = l.notes.slice();
            for (let j = 1; j <= k; j++) {
                const c = copies(base, j * w);
                l.notes.push(...c);
                added.push(...c);
            }
        }
        cover(added);
        for (const l of ms)
            retarget(l.notes, l.track);
        changed();
        return true;
    }
    // A clipboard of regions (a take's: its active take): plain data, beats from the earliest region's start.
    function regionsCopy(list) {
        const picked = [];
        for (const i of list || []) {
            const ms = members(i);
            if (!ms)
                continue;
            const src = lead_(ms);
            if (picked.some(p => p.src === src))
                continue;
            picked.push({ src, b: bounds(ms) });
        }
        if (!picked.length)
            return null;
        const origin = Math.min(...picked.map(p => p.b.start));
        return { kind: 'note-regions', version: 1, regions: picked.map(({ src, b }) => ({ track: src.track, start: b.start - origin, end: b.end - origin,
                notes: src.notes.map(n => ({ beat: n.beat - origin, duration: n.duration, midi: n.midi, velocity: n.velocity })) })) };
    }
    // Pastes a clipboard as new regions at `beat` (rounded to a bar; default: the playhead's bar). track: where its
    // top track lands (the others keep their offset). Returns the new layer indexes, or null.
    function regionsPaste(clip, { track, beat: b } = {}) {
        if (state === 'recording' || !clip || clip.kind !== 'note-regions' || !Array.isArray(clip.regions))
            return null;
        const m = bar(), at = Math.max(0, Number.isFinite(b) ? Math.round(b / m) * m : Math.floor(realPos() / m) * m);
        const ts = clip.regions.map(r => r && isTrack(r.track) ? r.track : 0), shift = isTrack(track) ? track - Math.min(...ts) : 0;
        const made = [];
        let count = 0;
        clip.regions.forEach((r, k) => {
            const list = (Array.isArray(r?.notes) ? r.notes : []).filter(n => n && [n.beat, n.duration, n.velocity].every(Number.isFinite) && Number.isInteger(n.midi) && n.midi >= 0 && n.midi <= 127 && n.beat >= 0 && n.beat + at < LIMITS.beats && n.duration > 0);
            if (list.length) {
                made.push({ track: Math.min(TRACKS - 1, Math.max(0, ts[k] + shift)), list });
                count += list.length;
            }
        });
        if (!made.length || total() + count > LIMITS.notes)
            return null;
        remember('paste');
        const out = [], all = [];
        for (const { track: t, list } of made) {
            const notes = list.map((n) => ({ id: nextId++, beat: n.beat + at, duration: Math.min(LIMITS.beats, Math.max(.02, n.duration)), midi: n.midi, velocity: Math.min(1, Math.max(0, n.velocity)) }));
            layers.push({ track: t, notes });
            out.push(layers.length - 1);
            all.push(...notes);
            retarget(notes, t);
        }
        cover(all);
        if (state === 'empty') {
            state = 'paused';
            beat = 0;
        }
        changed();
        return out;
    }
    // Many deletes as one step; returns how many went.
    function deleteNotes(ids) { return batch(() => { let n = 0; for (const id of ids || [])
        if (deleteNote(id))
            n++; return n; }); }
    // [{group, takes:[{take, layer, notes (how many), active}]}] for the track's take groups, in recording order.
    // The group being recorded has no active take yet.
    function takes(track) {
        const out = [], by = new Map();
        layers.forEach((l, layer) => {
            if (l.track !== track || !l.group)
                return;
            let g = by.get(l.group);
            if (!g) {
                by.set(l.group, g = { group: l.group, takes: [] });
                out.push(g);
            }
            g.takes.push({ take: l.take, layer, notes: l.notes.length, active: l.active === true });
        });
        return out;
    }
    // Plays and draws that take of the group (a history step); false for no such take, the active one, or the group
    // being recorded.
    function chooseTake(group, take) {
        if (!group || group === recGroup)
            return false;
        const pick = layers.find(l => l.group === group && l.take === take);
        if (!pick || pick.active)
            return false;
        remember('take');
        for (const l of layers)
            if (l.group === group)
                l.active = l === pick;
        changed();
        return true;
    }
    // A string id (at most 200 characters) or null for the global instrument; saved with the loop, not undone.
    function setInstrument(track, id) {
        if (!isTrack(track))
            return;
        id = typeof id === 'string' && id && id.length <= 200 ? id : null;
        if (inst[track] === id)
            return;
        inst[track] = id;
        publish();
        if (layers.length)
            onChange();
    }
    // Committed layers only; a layer still being recorded is not part of the loop yet (its kept takes are).
    function snapshot() { return layers.length ? { version: 2, length, ...(cyc ? { cycle: [cyc.start, cyc.end] } : {}), layers: layers.map(l => ({ track: l.track, ...(l.group ? { group: l.group, take: l.take, active: l.active === true } : {}), notes: l.notes.map(n => { const o = { id: n.id, beat: n.beat, duration: n.duration, midi: n.midi, velocity: n.velocity }; if (n.raw !== undefined)
                o.raw = n.raw; return o; }) })), muted: [...muted], soloed: [...soloed], quantize: [...quant], instruments: [...inst] } : null; }
    // Always arrives paused, with no history: a restored loop never plays until asked.
    function load(data, message = '') {
        const loop = sanitize(data, TRACKS);
        if (!loop)
            return false;
        cancelTimer();
        release();
        recGroup = recTakes = 0;
        layers = loop.layers;
        muted = loop.muted;
        soloed = loop.soloed;
        quant = loop.quantize;
        inst = loop.instruments;
        length = loop.length;
        cyc = loop.cycle ? { start: loop.cycle[0], end: loop.cycle[1] } : null;
        countTo = null;
        draft = [];
        input.clear();
        rebuild();
        nextId = 1;
        for (const l of layers)
            for (const n of l.notes)
                nextId = Math.max(nextId, n.id + 1);
        undos = [];
        redos = [];
        for (const l of layers)
            if (l.group)
                nextGroup = Math.max(nextGroup, l.group + 1);
        beat = 0;
        waiting = false;
        lastPublished = -1;
        state = 'paused';
        publish(message);
        onChange();
        return true;
    }
    // The playhead keeps its song beat: turning the loop off while running plays on from there to the song end;
    // on, it goes on inside the cycle (from its start when outside it). Turning it on during a linear overdub keeps
    // that pass (extending the length as finish() does) and goes on overdubbing, now looping.
    function setLoop(on) {
        on = !!on;
        if (on === looping)
            return;
        const tape = on && linear();
        if (tape)
            finish();
        catchUp();
        const at = realPos();
        looping = on;
        rebuild();
        jump(on ? inCycle(at) : at);
        if (tape && state === 'playing')
            record();
        else {
            lastPublished = -1;
            publish();
        }
    }
    return { record, finish, play, stop, undo, redo, clear, capture, snapshot, load, arm, mute, solo, clearTrack, notes, pass, regions, takes, chooseTake, setInstrument, trackInfo, setLoop, quantize, setLength, locate,
        editNote, editNotes, deleteNote, deleteNotes, addNote, batch, setCycle,
        regionMove, regionDelete, regionDuplicate, regionSplit, regionLoop, regionsCopy, regionsPaste,
        get cycle() { return cycleOf(); }, muted: (t) => !!muted[t], soloed: (t) => !!soloed[t], quantized: (t) => quant[t] || 0, instrument: (t) => inst[t] ?? null,
        // undo() does something: drops a pass under way, or steps back (a loaded loop: its newest layer).
        get canUndo() { return state === 'recording' || state === 'overdubbing' || undos.length > 0 || layers.length > 0; },
        get canRedo() { return redos.length > 0 && state !== 'recording' && state !== 'overdubbing'; },
        get loop() { return looping; },
        // Where the loop stands, in beats, running or not: 0 when empty or waiting for the first note; the first
        // take counts up; a loop, its phase (not looping, playback holds at the end and a linear overdub runs on
        // past it); a stopped one keeps its place; a count-in stands on the record position. Song beats.
        get position() { return realPos(); },
        get state() { return state; }, get tracks() { return TRACKS; }, get layerCount() { return layers.length; }, get length() { return length; }, get armed() { return armed; },
        // A count-in is running (beat is below the record position: a first take's bar 1 is 0).
        get countIn() { return counting(); },
        // Transport beats since the downbeat it counts from (the cycle start, looping), right now (between timer ticks
        // too); null unless the loop is running or the first take is under way (then length is still 0: guard on
        // length before taking a phase); below the record position during a count-in.
        get beat() { return timer !== null && (length || state === 'recording') && !waiting ? liveBeat() : null; } };
}
// HISTORY: undo steps kept, and notes kept across every saved step (each step is a whole-loop copy).
const HISTORY = { steps: 100, notes: 200000 };
const NoteLooper = { create, sanitize, persist, LIMITS, HISTORY, LOOP_TOO_LARGE };
export { create, sanitize, persist, LIMITS, HISTORY, NoteLooper };
