// Frozen behavioral reference. Test-only; never import from application source.
/* NOTE's transport: the one home of the audio-clock scheduling constants, the tempo range, and the host
   queue that backing (demo-player.js), loop (note-looper.js) and metronome (metronome.js) schedule through
   ("a tale of two clocks": timers wake early, every event carries its exact audio time).

   NoteTransport.timing      LOOKAHEAD, TICK_MS, LEAD, PREBUILD, STALE, START, CLICK_AHEAD (below)
   NoteTransport.clampTempo(bpm), TEMPO {min, max}
   NoteTransport.queue({clock})  time-ordered host queue (also NoteDemo.queue)
   NoteTransport.create({clock, ready, voice, start, stop, grid, tempo}) -> transport
     noteOn(owner, midi, vel, at)   builds the voice now if `at` is far enough ahead (voice(owner, midi, vel, at)),
                                    then runs start(owner, midi, vel, voice, at) when the clock gets there; a built
                                    voice that start() does not adopt (returns false) is stopped
     noteOff(owner, midi, at)       runs stop(owner, midi, at) at its time
     schedule(owner, at, run, drop) any callback on the clock; cancel(owner, now) runs what is due and drops the rest
     canceller(owner)               now => cancel(owner, now), the shape demo-player/looper take
     grid()                         the backing's beat grid {start, bpm, meter} or null; tempo() the clamped tempo
   Owners: 'player', 'demo', 'metronome', and per track 'loop:0', 'loop:1' (owner(kind, track)). An owner is a scope
   for what it names and everything under it: cancel('loop') drops both tracks, cancel('loop:1') only Track 2.
     NoteTransport.owner(kind, track) -> 'kind:track' ('kind' when track is null)
     NoteTransport.parse(owner)       -> {kind, track} (track null when the owner has none)
     NoteTransport.owns(scope, owner) -> true when owner is scope or under it

   An ES module: everything that schedules on the audio clock imports it. */
const browserTiming = Object.freeze({
    LOOKAHEAD: .1, // backing and loop hand notes over this far ahead of the audio clock (s)
    TICK_MS: 25, // scheduler wake-up interval
    LEAD: .012, // live onsets (and the loop's first downbeat) land this far ahead, on a sample boundary
    PREBUILD: .002, // a scheduled voice is built ahead only when it starts at least this far off
    STALE: .5, // a tick later than this (suspended or background tab) stops instead of replaying a burst
    START: .05, // backing's first beat after Play
    CLICK_AHEAD: .12 // metronome horizon: clicks are scheduled up to this far ahead
});
let timing = browserTiming;
const TEMPO = Object.freeze({ min: 40, max: 220 });
const browserClampTempo = (bpm) => Math.min(TEMPO.max, Math.max(TEMPO.min, bpm));
const clampTempo = (bpm) => backend ? backend.clampTempo(bpm) : browserClampTempo(bpm);
const owner = (kind, track) => track == null ? kind : kind + ':' + track;
function parse(name) {
    const i = String(name).indexOf(':');
    return i < 0 ? { kind: String(name), track: null } : { kind: name.slice(0, i), track: Number(name.slice(i + 1)) };
}
const owns = (scope, name) => name === scope || (typeof name === 'string' && name.startsWith(scope + ':'));
// Host side of look-ahead scheduling. add() runs each callback when the audio clock reaches
// its time, strictly in time order across every transport. cancel(owner,now) runs whatever is
// already due and drops the rest of that owner's scope (owns), calling its drop (e.g. to silence a voice built ahead).
// (clearTimeout takes the null an unscheduled item carries as a no-op.)
function browserQueue({ clock, setTimer = setTimeout, clearTimer = clearTimeout }) {
    let items = [];
    function due(until) {
        while (items.length && items[0].when <= until) {
            const item = items.shift();
            clearTimer(item.timer);
            try {
                item.run();
            }
            catch (error) {
                console.error(error);
            }
        }
    }
    function add(when, owner, run, drop = () => { }) {
        const item = { when, owner, run, drop, timer: null };
        let i = items.length;
        while (i > 0 && items[i - 1].when > when)
            i--;
        items.splice(i, 0, item);
        const now = clock();
        if (when <= now) {
            due(now);
            return;
        }
        item.timer = setTimer(() => due(item.when), (when - now) * 1000);
    }
    function cancel(owner, now = clock()) {
        due(now);
        items = items.filter(item => {
            if (!owns(owner, item.owner))
                return true;
            clearTimer(item.timer);
            try {
                item.drop();
            }
            catch (error) {
                console.error(error);
            }
            return false;
        });
    }
    return { add, cancel, get size() { return items.length; } };
}
// Notes arrive up to LOOKAHEAD early with their exact audio time. The voice is built at once so it
// starts on that sample; the rest of the note (light, scenes, take log) runs as it sounds.
function browserCreate({ clock, ready = () => { }, voice, start, stop, grid = () => null, tempo = () => 100, setTimer, clearTimer }) {
    const q = browserQueue({ clock, setTimer, clearTimer });
    function noteOn(owner, midi, velocity, at) {
        ready();
        // An `at` left out compares false (undefined > n): its voice is built when it starts.
        const built = at > clock() + browserTiming.PREBUILD ? voice(owner, midi, velocity, at) : null;
        q.add(at || 0, owner, () => { if (start(owner, midi, velocity, built, at) === false && built)
            built.stop(); }, () => { if (built)
            built.stop(); });
    }
    function noteOff(owner, midi, at) { q.add(at || 0, owner, () => stop(owner, midi, at)); }
    function cancel(owner, now) { q.cancel(owner, now); }
    function schedule(owner, at, run, drop) { q.add(at, owner, run, drop); }
    return { noteOn, noteOff, cancel, schedule, canceller: owner => now => cancel(owner, now), grid: () => grid() || null,
        tempo: () => browserClampTempo(tempo()), timing: browserTiming, get size() { return q.size; } };
}
let backend = null, started = false;
/** Installed by the Rust entry before any app transport or NoteDemo queue is created. */
export function installRustTransport(next) {
    if (started)
        throw new Error('The Rust transport must load before the instrument starts.');
    backend = next;
    timing = next.timing;
}
// Stable functions: NoteDemo.queue captures this identity while its module evaluates.
function queue(options) { started = true; return backend ? backend.queue(options) : browserQueue(options); }
function create(options) {
    started = true;
    return backend ? backend.create(options) : browserCreate(options);
}
/** The production implementation stays directly runnable for differential acceptance. */
export const browserTransport = { timing: browserTiming, TEMPO, clampTempo: browserClampTempo,
    queue: browserQueue, create: browserCreate, owner, parse, owns };
const NoteTransport = { get timing() { return timing; }, TEMPO, clampTempo, queue, create, owner, parse, owns };
export { timing, TEMPO, clampTempo, queue, create, owner, parse, owns, NoteTransport };
