// Sealed imports for the original graph oracle; source mixer-shape SHA-256 5e7c47f682fc7a3f067e4c59679a4eb81463d20265afb2f4a568cb35c3f37677.
// Frozen browser mixer-shape oracle. Production does not import this file.
import {trackCount,trackIds,trackChannel} from "./graph-tracks.mjs";
import {NoteTransport} from "./audio-transport.mjs";
const BANDS = Object.freeze({ low: Object.freeze({ type: 'lowshelf', frequency: 120 }), mid: Object.freeze({ type: 'peaking', frequency: 1000, Q: .8 }),
    high: Object.freeze({ type: 'highshelf', frequency: 6000 }) });
const RANGES = Object.freeze({ level: Object.freeze([-60, 6]), pan: Object.freeze([-1, 1]), low: Object.freeze([-12, 12]), mid: Object.freeze([-12, 12]), high: Object.freeze([-12, 12]) });
const RAMP = .007; // parameter smoothing time constant: a change settles in ~20 ms, without zipper noise
function stripDefaults(channel) { return channel === 'master' ? { level: 0, low: 0, mid: 0, high: 0 } : { level: 0, pan: 0, low: 0, mid: 0, high: 0 }; }
const levelGain = (db) => db <= RANGES.level[0] ? 0 : Math.pow(10, db / 20);
function mixerShape(count) {
    const tracks = trackCount(count), trackStrips = Object.freeze(trackIds(tracks).map(trackChannel));
    const STRIPS = Object.freeze([...trackStrips, 'master']);
    // Where voices play: a track's strip, or 'backing' (no strip: straight to the room and the master strip).
    const CHANNELS = Object.freeze([...trackStrips, 'backing']);
    // A strip's values: `patch` over `base` (else the defaults), key by key, each clamped to its range. Keys the
    // strip does not have and values that are not numbers are ignored.
    function stripValues(channel, patch, base) {
        if (STRIPS.indexOf(channel) === -1)
            throw new Error('Unknown mixer channel: ' + channel);
        const out = stripDefaults(channel);
        [base, patch].forEach(function (from) {
            if (!from || typeof from !== 'object')
                return;
            Object.keys(out).forEach(function (key) {
                const v = from[key];
                if (typeof v === 'number' && !Number.isNaN(v))
                    out[key] = Math.min(RANGES[key][1], Math.max(RANGES[key][0], v));
            });
        });
        return out;
    }
    // The whole mixer from a saved (possibly missing, partial or older) settings.mixer: every strip, tracks first.
    function normalizeMixer(mixer) {
        const out = {};
        STRIPS.forEach(function (channel) { out[channel] = stripValues(channel, mixer && mixer[channel]); });
        return out;
    }
    // The channel a voice of `owner` plays through: loop track t -> 'track<t>', the backing -> 'backing', live play
    // -> the armed track's (what you hear while playing is what that track records). A track out of range: Track 1's.
    const trackOf = (t) => Number.isInteger(t) && t > 0 && t < tracks ? trackChannel(t) : trackChannel(0);
    function channelFor(owner, armed) {
        const parsed = NoteTransport.parse(owner || 'player');
        if (parsed.kind === 'loop')
            return trackOf(parsed.track);
        if (parsed.kind === 'demo')
            return 'backing';
        return trackOf(armed);
    }
    return Object.freeze({ tracks, strips: STRIPS, channels: CHANNELS, bands: BANDS, ranges: RANGES, defaults: stripDefaults, values: stripValues,
        normalize: normalizeMixer, gain: levelGain, channelFor: channelFor, RAMP: RAMP });
}

export {mixerShape};
