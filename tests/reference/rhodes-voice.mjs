/* Rhodes electric piano voice, moved verbatim from main.js. Same shape as the NoteAudioSuite voices:
   NoteRhodesVoice.create(ctx, destination, onEnded).voice(midi, velocity, now, {release, brightness, volume, destination})
   (a voice's destination overrides the one given at create: audio-engine.js routes each mixer channel's Rhodes)
   returns {release(at), stop(), setPitchBend(semitones), setVolume(value), ended, released}.
   Four sources per note, all velocity-shaped:
     tonebar  — pure fundamental with a long ring (longer in the bass)
     tine     — FM pair (mod 14:1) whose index rings down fast; velocity = bite
     bell     — slightly inharmonic 3.98x partial, brief, brighter when hit hard
     hammer   — a filtered noise thump
   The sum runs through velocity-driven soft saturation (the "bark" of a hard
   hit), a velocity-tracking lowpass, and the suitcase-amp stereo tremolo.
   The tremolo/chorus LFOs, hammer noise and saturation curve are shared by every voice of one context
   and made on its first note, as before.

   An ES module (audio-engine.js imports it). */
function create(ctx, destination, onEnded) {
    var audioCtx = ctx, voiceBus = destination, dropReleasing = onEnded || function () { };
    var clamp = function (v, lo, hi) { return Math.min(hi, Math.max(lo, v)); };
    var lerp = function (a, b, t) { return a + (b - a) * t; };
    var rhodesNoise = null, rhodesCurve = null, tremLfo = null, tremDepth = null;
    function getRhodesNoise() {
        if (rhodesNoise)
            return rhodesNoise;
        var len = Math.floor(audioCtx.sampleRate * 0.06);
        var b = audioCtx.createBuffer(1, len, audioCtx.sampleRate);
        var d = b.getChannelData(0);
        for (var i = 0; i < len; i++)
            d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / len, 1.6);
        rhodesNoise = b;
        return b;
    }
    // Tube-style curve: gently asymmetric so hard hits add even harmonics
    // (warmth) before odd ones (bark) — the Billy Preston suitcase-through-a-
    // Twin sound rather than a modern DI.
    function getRhodesCurve() {
        if (rhodesCurve)
            return rhodesCurve;
        var n = 2049, c = new Float32Array(n), k = 1.8;
        for (var i = 0; i < n; i++) {
            var x = (i / (n - 1)) * 2 - 1;
            var xa = x + 0.14 * x * x; // asymmetric, with an exact zero-input center
            c[i] = Math.tanh(k * xa) / Math.tanh(k);
        }
        rhodesCurve = c;
        return c;
    }
    var chorusLfo = null, chorusDepth = null;
    function ensureTremolo() {
        if (tremLfo)
            return;
        tremLfo = audioCtx.createOscillator();
        tremLfo.type = 'sine';
        tremLfo.frequency.value = 3.9; // slower, lusher suitcase pan
        tremDepth = audioCtx.createGain();
        tremDepth.gain.value = 0.62;
        tremLfo.connect(tremDepth);
        tremLfo.start();
        // shared slow chorus LFO for the 70s shimmer
        chorusLfo = audioCtx.createOscillator();
        chorusLfo.type = 'sine';
        chorusLfo.frequency.value = 0.38;
        chorusDepth = audioCtx.createGain();
        chorusDepth.gain.value = 0.0016;
        chorusLfo.connect(chorusDepth);
        chorusLfo.start();
    }
    function createRhodesVoice(midi, velocity, now, freq, rel, brightMul, volume, destination) {
        ensureTremolo(); // tremDepth and chorusDepth exist from here on
        var v = clamp(velocity, 0, 1);
        var v2 = v * v;
        var pitchT = clamp((midi - 36) / 48, 0, 1);
        var decayT = lerp(8.5, 2.4, pitchT);
        var mix = audioCtx.createGain();
        var nodes = [];
        function osc(type, f) { var o = audioCtx.createOscillator(); o.type = type; o.frequency.value = f; o.start(now); nodes.push(o); return o; }
        var tone = osc('sine', freq);
        var toneG = audioCtx.createGain();
        toneG.gain.setValueAtTime(0.0001, now);
        toneG.gain.exponentialRampToValueAtTime(1.0, now + 0.005);
        toneG.gain.exponentialRampToValueAtTime(0.36, now + decayT * 0.35);
        toneG.gain.exponentialRampToValueAtTime(0.05, now + decayT);
        tone.connect(toneG);
        toneG.connect(mix);
        var car = osc('sine', freq);
        var mod = osc('sine', freq * 14.02);
        var modG = audioCtx.createGain();
        var index = freq * (0.3 + v2 * 3.2);
        modG.gain.setValueAtTime(index, now);
        modG.gain.exponentialRampToValueAtTime(Math.max(index * 0.03, 0.01), now + 0.14 + v * 0.22);
        mod.connect(modG);
        modG.connect(car.frequency);
        var carG = audioCtx.createGain();
        carG.gain.setValueAtTime(0.0001, now);
        carG.gain.exponentialRampToValueAtTime(0.26 + v * 0.3, now + 0.004);
        carG.gain.exponentialRampToValueAtTime(0.12, now + 0.5);
        carG.gain.exponentialRampToValueAtTime(0.008, now + decayT * 0.8);
        car.connect(carG);
        carG.connect(mix);
        var bell = osc('sine', freq * 3.98);
        var bellG = audioCtx.createGain();
        bellG.gain.setValueAtTime(0.0001, now);
        bellG.gain.exponentialRampToValueAtTime(0.03 + v2 * 0.2, now + 0.002);
        bellG.gain.exponentialRampToValueAtTime(0.0005, now + 0.5 + (1 - pitchT) * 0.6);
        bell.connect(bellG);
        bellG.connect(mix);
        var hammer = audioCtx.createBufferSource();
        hammer.buffer = getRhodesNoise();
        var hbp = audioCtx.createBiquadFilter();
        hbp.type = 'bandpass';
        hbp.frequency.value = 1500 + v * 1800;
        hbp.Q.value = 1.0;
        var hG = audioCtx.createGain();
        hG.gain.value = (0.08 + v2 * 0.42) * 0.4;
        hammer.connect(hbp);
        hbp.connect(hG);
        hG.connect(mix);
        hammer.start(now);
        nodes.push(hammer);
        var drive = audioCtx.createGain();
        // Keep the fundamental inside the shaper's input range, especially in the
        // bass. Add bite with velocity without flattening every low-note peak.
        drive.gain.value = lerp(.18 + v2 * .18, .32 + v2 * .55, pitchT);
        var shaper = audioCtx.createWaveShaper();
        shaper.curve = getRhodesCurve();
        shaper.oversample = '2x';
        // Asymmetry generates signal-dependent DC even with a zero-centered curve.
        // Remove it before the amp and compressor without thinning the played bass.
        var dcBlock = audioCtx.createBiquadFilter();
        dcBlock.type = 'highpass';
        dcBlock.frequency.value = 12;
        dcBlock.Q.value = Math.SQRT1_2;
        // the saturator flattens peaks, so only mild compensation — a hard hit must
        // still be LOUDER than a soft one, not just brighter
        var post = audioCtx.createGain();
        post.gain.value = .55 * (.35 + v * .65);
        // darker, rounder: the amp's tone stack — body around 180 Hz, a tape-like
        // roll-off up top, and a velocity-tracking lowpass that stays warm
        var body = audioCtx.createBiquadFilter();
        body.type = 'lowshelf';
        body.frequency.value = 180;
        body.gain.value = .5;
        var air = audioCtx.createBiquadFilter();
        air.type = 'highshelf';
        air.frequency.value = 4600;
        air.gain.value = -6.5;
        var filter = audioCtx.createBiquadFilter();
        filter.type = 'lowpass';
        filter.Q.value = 0.9;
        filter.frequency.value = clamp((1000 + v2 * 3800) * brightMul, 400, 12000);
        // 70s shimmer: one short modulated delay, mixed under the dry signal
        var chorus = audioCtx.createDelay(0.05);
        chorus.delayTime.value = 0.011;
        chorusDepth.connect(chorus.delayTime);
        var chorusG = audioCtx.createGain();
        chorusG.gain.value = 0.28;
        var pan = audioCtx.createStereoPanner();
        tremDepth.connect(pan.pan);
        var out = audioCtx.createGain();
        out.gain.setValueAtTime(0.0001, now);
        out.gain.exponentialRampToValueAtTime(1.0, now + 0.002);
        mix.connect(drive);
        drive.connect(shaper);
        shaper.connect(dcBlock);
        dcBlock.connect(post);
        post.connect(body);
        body.connect(air);
        air.connect(filter);
        filter.connect(pan);
        filter.connect(chorus);
        chorus.connect(chorusG);
        chorusG.connect(pan);
        pan.connect(out);
        var noteVolume = audioCtx.createGain();
        noteVolume.gain.value = volume;
        // With neither a voice nor a create destination, connect throws, as it always did.
        out.connect(noteVolume);
        noteVolume.connect((destination || voiceBus));
        nodes.push(noteVolume);
        var stopped = false, ended = false, released = false;
        function cleanup() {
            if (ended)
                return;
            ended = true;
            nodes.forEach(function (o) { try {
                o.disconnect();
            }
            catch (e) { } });
            try {
                tremDepth.disconnect(pan.pan);
                chorusDepth.disconnect(chorus.delayTime);
                out.disconnect();
            }
            catch (e) { }
            dropReleasing(api);
        }
        var api = {
            get ended() { return ended; },
            get released() { return released || ended; },
            setPitchBend: function (semitones) {
                if (stopped)
                    return;
                nodes.forEach(function (o) {
                    if (o.frequency && o.detune)
                        o.detune.setTargetAtTime(clamp(semitones, -2, 2) * 100, audioCtx.currentTime, .025);
                });
            },
            setVolume: function (value) { noteVolume.gain.setTargetAtTime(value, audioCtx.currentTime, .03); },
            release: function (at) {
                if (released || ended)
                    return;
                released = true;
                // onsets are scheduled SCHEDULE_AHEAD out, so a tap shorter than that
                // would otherwise release before it attacks — hold the ramp until the
                // attack has landed, and start it from where the attack left off.
                // `at`: a note-off scheduled ahead on the audio clock (backing/loop); left out it compares false.
                var ct = audioCtx.currentTime, t = Math.max(at > ct ? at : ct, now + 0.003);
                var r = Math.min(rel, 1.2) * 0.55 + 0.06; // damper felt: quick but not a click
                out.gain.cancelScheduledValues(t);
                out.gain.setValueAtTime(t > ct ? 1.0 : Math.max(out.gain.value, 0.0001), t);
                out.gain.exponentialRampToValueAtTime(0.0001, t + r);
                // The note volume gain has no stop(): that call throws and is caught, as it always was.
                nodes.forEach(function (o) { try {
                    o.stop(t + r + 0.1);
                }
                catch (e) { } });
                setTimeout(cleanup, (t - ct + r + 0.25) * 1000);
            },
            // force-finish when the releasing queue is full: a few ms to zero, never a
            // bare disconnect on a sounding node — that clicks.
            stop: function () {
                if (stopped || ended)
                    return;
                released = true;
                stopped = true;
                var t = audioCtx.currentTime;
                try {
                    out.gain.cancelScheduledValues(t);
                    out.gain.setValueAtTime(Math.max(out.gain.value, 0.0001), t);
                    out.gain.exponentialRampToValueAtTime(0.0001, t + 0.006);
                }
                catch (e) { }
                nodes.forEach(function (o) { try {
                    o.stop(t + 0.008);
                }
                catch (e) { } });
                setTimeout(cleanup, 40);
            },
        };
        return api;
    }
    return {
        voice: function (midi, velocity, now, options) {
            return createRhodesVoice(midi, velocity, now, 440 * Math.pow(2, (midi - 69) / 12), options.release, options.brightness, options.volume === undefined ? 1 : options.volume, options.destination);
        }
    };
}
const NoteRhodesVoice = { create: create };
export { create, NoteRhodesVoice };
