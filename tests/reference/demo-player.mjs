// Frozen pre-Rust score sequencer, retained only as the differential oracle (rust/native-window/verify*.mjs).
import { NoteTransport as T } from './audio-transport.mjs';
// Timing constants and the host queue live in audio-transport.js.
function create({ loop = false, load, prepare, clock, noteOn, noteOff, onState, cancel = () => { }, lookahead = 0, interval = 10, setTimer = setInterval, clearTimer = clearInterval }) {
    let generation = 0, timer = null, state = 'idle', score = null, index = 0, start = 0, lastTick = 0, lastSecond = -1, cycle = 0;
    const held = new Map();
    // Emitted but not yet sounding, in time order: enough to undo them exactly.
    let queued = [];
    function publish(elapsed = 0, error = '') {
        onState({ state, elapsed, duration: score ? score.events.at(-1)[0] * 60 / score.bpm : 0, error });
    }
    function emit(on, midi, velocity, when, now, at) {
        if (when > now)
            queued.push({ when, midi, prev: held.get(midi), index: at, cycle });
        if (on) {
            held.set(midi, velocity);
            noteOn(midi, velocity, when);
        }
        else {
            held.delete(midi);
            noteOff(midi, when);
        }
    }
    // The host drops what has not sounded; the score steps back to the first such event.
    function rewind() {
        if (!queued.length)
            return;
        const now = clock();
        cancel(now);
        let first = null;
        for (let i = queued.length - 1; i >= 0 && queued[i].when > now; i--) {
            const q = queued[i];
            first = q;
            if (q.prev === undefined)
                held.delete(q.midi);
            else
                held.set(q.midi, q.prev);
        }
        if (first) {
            index = first.index;
            cycle = first.cycle;
        }
        queued = [];
    }
    function stop(finished = false) {
        generation++;
        if (timer !== null)
            clearTimer(timer);
        timer = null;
        rewind();
        for (const midi of held.keys())
            noteOff(midi);
        held.clear();
        state = finished ? 'finished' : 'idle';
        publish();
    }
    async function play() {
        stop();
        const request = ++generation;
        state = 'loading';
        publish();
        try {
            const loaded = await load();
            if (request !== generation)
                return;
            await prepare(loaded);
            if (request !== generation)
                return;
            if (loop && !(Number.isFinite(loaded.loopBeats) && loaded.loopBeats > 0))
                throw new Error('Missing loop boundary');
            score = loaded;
            cycle = 0;
            index = 0;
            start = clock() + T.timing.START;
            lastTick = clock();
            lastSecond = -1;
            state = 'playing';
            publish();
            timer = setTimer(tick, interval);
        }
        catch (e) {
            if (request === generation) {
                state = 'idle';
                publish(0, 'Could not load the accompaniment. Try again.');
            }
        }
    }
    function tick() {
        const now = clock();
        // A suspended/background tab must not replay a backlog in a burst.
        if (now - lastTick > T.timing.STALE) {
            stop();
            return;
        }
        lastTick = now;
        while (queued.length && queued[0].when <= now)
            queued.shift();
        // Playing: score is the loaded one (loopBeats is there whenever loop is on).
        const events = score.events, spb = 60 / score.bpm, horizon = now + lookahead;
        // Times come from the original audio-clock origin: timer jitter cannot accumulate.
        for (let pass = 0; pass < 64; pass++) {
            const base = start + (loop ? cycle * score.loopBeats : 0) * spb, until = (horizon - base) / spb;
            while (index < events.length && events[index][0] <= until && (!loop || events[index][0] < score.loopBeats)) {
                const at = index++, [beat, on, midi, velocity] = events[at], when = base + beat * spb;
                if (on) {
                    if (held.has(midi))
                        emit(false, midi, 0, when, now, at);
                    emit(true, midi, velocity, when, now, at);
                }
                else if (held.has(midi))
                    emit(false, midi, 0, when, now, at);
            }
            if (!loop || until < score.loopBeats)
                break;
            const end = base + score.loopBeats * spb;
            for (const midi of [...held.keys()])
                emit(false, midi, 0, end, now, index);
            cycle++;
            index = 0;
        }
        if (!loop && index === events.length && !queued.length) {
            stop(true);
            return;
        }
        const elapsed = Math.max(0, now - start);
        if (Math.floor(elapsed) !== lastSecond) {
            lastSecond = Math.floor(elapsed);
            publish(elapsed);
        }
    }
    function retune(update) {
        rewind();
        for (const midi of held.keys())
            noteOff(midi);
        update();
        for (const [midi, velocity] of held)
            noteOn(midi, velocity);
    }
    return { play, stop, retune, get state() { return state; },
        get beatGrid() { return state === 'playing' && score.meter ? { start, bpm: score.bpm, meter: score.meter } : null; } };
}
// The host queue moved to audio-transport.js; NoteDemo.queue stays as its alias.
const NoteDemo = { create, queue: T.queue };
const queue = T.queue;
export { create, queue, NoteDemo };
