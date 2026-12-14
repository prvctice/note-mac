// Frozen original Web Audio builder at 9f840bd. Original TypeScript SHA-256 d7d7177f453abbfb829b6c5c1c138e51ef906ae963f70bae4a7933a6b1d484bf.
// Function emitted by TypeScript 5.9.3; DSP equations and wiring are unchanged.
import {NoteAudioSuite} from './audio-suite.mjs';
import {NoteRhodesVoice} from './rhodes-voice.mjs';
import {NoteInstruments} from './audio-instruments.mjs';
import {mixerShape} from './graph-mixer-shape.mjs';
import {createImpulseResponse} from './room-impulse.mjs';
const BANDS=mixerShape().bands,levelGain=mixerShape().gain;
function buildGraph(audioCtx, settings, options) {
    options = options || {};
    var muted = !!options.muted, onEnded = options.onEnded || function () { };
    var shape = mixerShape(options.tracks), mix = shape.normalize(settings.mixer), CHANNELS = shape.channels;
    var dryGain, wetGain, convolver, masterGain, preMaster, metroGain, audioSuite, rhodesVoices, recordingInput, externalBus;
    dryGain = audioCtx.createGain();
    dryGain.gain.value = 1 - settings.reverb;
    wetGain = audioCtx.createGain();
    wetGain.gain.value = settings.reverb;
    masterGain = audioCtx.createGain();
    masterGain.gain.value = muted ? 0 : settings.volume;
    convolver = audioCtx.createConvolver();
    convolver.normalize = true;
    convolver.buffer = createImpulseResponse(audioCtx);
    // preMaster sits before mute/volume: recordings tap here, so a muted 2 AM
    // session still records with full sound. The metronome connects only to
    // masterGain — the click is a practice aid, never part of a take (nor of the master strip).
    preMaster = audioCtx.createGain();
    // The instruments' chains, one per instrument, built on first use (engine.warm builds those in use ahead).
    var chains = new Map();
    function chain(id) {
        var record = NoteInstruments.resolve(id), c = chains.get(record.id);
        if (c)
            return c;
        var bus = audioCtx.createGain(), compressor, trim, lowpass = null;
        if (record.bus === 'rhodes') {
            // Rhodes' own tone and compression path.
            bus.gain.value = .6;
            lowpass = audioCtx.createBiquadFilter();
            lowpass.type = 'lowpass';
            lowpass.frequency.value = 8500;
            compressor = audioCtx.createDynamicsCompressor();
            compressor.threshold.value = -12;
            compressor.knee.value = 12;
            compressor.ratio.value = 4;
            compressor.attack.value = .001;
            compressor.release.value = .15;
            trim = audioCtx.createGain();
            trim.gain.value = .6 * NoteAudioSuite.outputTrim('rhodes');
            bus.connect(lowpass);
            lowpass.connect(compressor);
            compressor.connect(trim);
        }
        else {
            // The acoustic and sustained voices: a wider-band, gentler bus with their own chord headroom.
            bus.gain.value = .8;
            compressor = audioCtx.createDynamicsCompressor();
            compressor.threshold.value = -14;
            compressor.knee.value = 12;
            compressor.ratio.value = 2;
            compressor.attack.value = .025;
            compressor.release.value = .2;
            trim = audioCtx.createGain();
            trim.gain.value = NoteAudioSuite.outputTrim(record.id);
            bus.connect(compressor);
            compressor.connect(trim);
        }
        // The trim sits after the compressor: compression, tone and velocity response are untouched by it.
        trim.connect(dryGain);
        trim.connect(convolver);
        c = { instrument: record.id, bus: bus, lowpass: lowpass, compressor: compressor, trim: trim };
        chains.set(record.id, c);
        return c;
    }
    // A strip's nodes: stereo from its input on (a mono voice is upmixed exactly as the buses, room and guard always
    // did), so pan 0 is a pass-through rather than an equal-power -3 dB.
    function stripNodes(values, destination) {
        var input = audioCtx.createGain(), node = input;
        input.channelCount = 2;
        input.channelCountMode = 'explicit';
        input.channelInterpretation = 'speakers';
        // The three bands in BANDS' order (low, mid, high), each into the next.
        var bands = Object.keys(BANDS).map(function (band) {
            var b = BANDS[band], f = audioCtx.createBiquadFilter();
            f.type = b.type;
            f.frequency.value = b.frequency;
            if (b.Q)
                f.Q.value = b.Q;
            f.gain.value = values[band];
            node.connect(f);
            node = f;
            return f;
        });
        // Tracks pan; the master strip has no panner.
        var pan = null;
        if ('pan' in values) {
            pan = audioCtx.createStereoPanner();
            pan.pan.value = values.pan;
            node.connect(pan);
            node = pan;
        }
        var level = audioCtx.createGain();
        level.gain.value = levelGain(values.level);
        node.connect(level);
        level.connect(destination);
        return { input: input, pan: pan, low: bands[0], mid: bands[1], high: bands[2], level: level };
    }
    // Track strips: their current values, one set of nodes per instrument playing on the track (at most 9), and a
    // meter (made on the first read) that hears them all.
    // The master strip joins below, once the output guard is made.
    var strips = {};
    shape.strips.forEach(function (channel) { if (channel !== 'master')
        strips[channel] = { values: mix[channel], instances: new Map(), meter: null }; });
    function trackInput(channel, id) {
        var strip = strips[channel], record = NoteInstruments.resolve(id), instance = strip.instances.get(record.id);
        if (!instance) {
            instance = stripNodes(strip.values, chain(record.id).bus);
            if (strip.meter)
                instance.level.connect(strip.meter.input);
            strip.instances.set(record.id, instance);
        }
        return instance.input;
    }
    // Where a voice of instrument `id` on `channel` plays: its track's strip, or (the backing) the instrument's chain.
    function input(channel, id) {
        if (CHANNELS.indexOf(channel) === -1)
            throw new Error('Unknown mixer channel: ' + channel);
        return channel === 'backing' ? chain(id).bus : trackInput(channel, id);
    }
    // Every voice names where it plays (engine.voice); the defaults below are only for callers that do not.
    audioSuite = NoteAudioSuite.create(audioCtx, function (kind) { return chain(kind).bus; }, onEnded, options.sampleBase);
    rhodesVoices = NoteRhodesVoice.create(audioCtx, null, onEnded);
    audioSuite.setRotary(settings.rotary);
    audioSuite.setOrganChorus(settings.organChorus);
    metroGain = audioCtx.createGain();
    metroGain.gain.value = 0.5;
    var outputGuard = NoteAudioSuite.outputGuard(audioCtx);
    convolver.connect(wetGain);
    recordingInput = audioCtx.createGain();
    externalBus = audioCtx.createGain();
    // The room and the sampler pads / song sum into the master strip, then the output guard.
    strips.master = stripNodes(mix.master, outputGuard);
    strips.master.values = mix.master;
    strips.master.meter = null;
    dryGain.connect(strips.master.input);
    wetGain.connect(strips.master.input);
    externalBus.connect(strips.master.input);
    outputGuard.connect(preMaster);
    preMaster.connect(masterGain);
    metroGain.connect(masterGain);
    // The speaker side. Under hard silence nothing is ever connected to the destination.
    var output = audioCtx.createGain();
    masterGain.connect(output);
    if (!options.silent)
        output.connect(audioCtx.destination);
    return {
        nodes: { dryGain: dryGain, wetGain: wetGain, convolver: convolver, masterGain: masterGain, preMaster: preMaster, metroGain: metroGain,
            strips: strips, chains: chains, outputGuard: outputGuard, recordingInput: recordingInput, externalBus: externalBus, output: output },
        suite: audioSuite, rhodes: rhodesVoices, chain: chain, input: input, mixer: shape
    };
}
export {buildGraph};
