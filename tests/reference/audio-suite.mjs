// Frozen browser synthesis oracle for Rust DSP comparisons; never a runtime backend.
/* NOTE's acoustic and sustained voices (the Rhodes is rhodes-voice.js).
   create(ctx, destination, onEnded): destination is a node, or route(kind) -> node, the bus each instrument's
   voices play into; a voice's options.destination overrides it (audio-engine.js gives every mixer channel's
   instrument its own bus). Each organ destination has its own rotary cabinet (and its own single-trigger
   percussion), shared by every organ voice playing into it: two organ tracks are two organs.

   An ES module (audio-engine.js and the take log import it). */
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const frequency = (midi) => 440 * 2 ** ((midi - 69) / 12);
const layers = [3, 7, 11, 15];
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const sampleRoot = (midi) => clamp(21 + Math.round((midi - 21) / 3) * 3, 21, 108);
function create(ctx, destination, onEnded, sampleBase) {
    const route = typeof destination === 'function' ? destination : () => destination;
    const buffers = new Map(), pending = new Map();
    const MAX_CACHE_BYTES = 192 * 1024 * 1024;
    let cacheBytes = 0;
    const bufferBytes = (buffer) => buffer.length * buffer.numberOfChannels * 4;
    // Rotary cabinets by destination ({input, slow, fast, dry, wet, scanDepth}) and each organ's held keys.
    const rotors = new Map(), organKeysBy = new Map();
    let rotorSpeed = 'slow', organChorus = 'off';
    let clickBuffer;
    const registrations = {
        original: [.55, .14, 1, .5, .22, .13, .055, .04, .025],
        jazz: [1, 1, 1, .06, 0, 0, 0, 0, 0],
        gospel: [1, .5, 1, .8, .5, .35, .2, .15, .1],
        mellow: [.4, 0, 1, .25, 0, .08, 0, 0, 0]
    };
    const gain = (value) => { const g = ctx.createGain(); g.gain.value = value; return g; };
    function filter(type, hz, q = 0.707) {
        const f = ctx.createBiquadFilter();
        f.type = type;
        f.frequency.value = Math.min(hz, ctx.sampleRate * .45);
        f.Q.value = q;
        return f;
    }
    function load(midi, layer) {
        const note = sampleRoot(midi), key = note + ':' + layer;
        if (buffers.has(key)) {
            const b = buffers.get(key);
            buffers.delete(key);
            buffers.set(key, b);
            return Promise.resolve(b);
        }
        if (!sampleBase) return Promise.reject(new Error('Provide sampleBase or preload this reference voice with its test PCM.'));
        if (!pending.has(key)) {
            const file = names[note % 12] + (Math.floor(note / 12) - 1) + 'v' + layer + '.flac';
            const controller = new AbortController(), timeout = setTimeout(() => controller.abort(), 30000);
            pending.set(key, fetch(new URL(file, sampleBase), { signal: controller.signal }).then(r => {
                if (!r.ok)
                    throw new Error('Piano sample unavailable: ' + file);
                return r.arrayBuffer();
            }).then(data => ctx.decodeAudioData(data)).then(buffer => {
                buffers.set(key, buffer);
                cacheBytes += bufferBytes(buffer);
                // Bound decoded memory as well as count. Playing sources keep their buffers.
                while (buffers.size > 64 || cacheBytes > MAX_CACHE_BYTES) {
                    const oldest = buffers.keys().next().value;
                    cacheBytes -= bufferBytes(buffers.get(oldest));
                    buffers.delete(oldest);
                }
                return buffer;
            }).finally(() => { clearTimeout(timeout); pending.delete(key); }));
        }
        return pending.get(key);
    }
    async function prepare(low = 48, high = 84) {
        const jobs = [];
        for (let m = sampleRoot(low); m <= sampleRoot(high); m += 3)
            for (const v of layers)
                jobs.push([m, v]);
        // Bound simultaneous decoding, especially alongside the water renderer.
        let index = 0;
        await Promise.all(Array.from({ length: 4 }, async () => {
            while (index < jobs.length) {
                const [m, v] = jobs[index++];
                await load(m, v);
            }
        }));
    }
    function connectVoiceOutput(output, destination, nodes, options) {
        const volume = gain(options.volume === undefined ? 1 : options.volume);
        output.connect(volume);
        volume.connect(destination);
        nodes.push(volume);
        output.noteVolume = volume;
    }
    function voiceEnvelope(now, attack, level, release, sources, nodes, output, detach) {
        let finished = false, released = false, timer;
        let pitchBend = 0;
        const baseDetunes = new Map();
        let fadeStart = null, fadeEnd = 0, fadeLevel = 0;
        output.gain.setValueAtTime(0, now);
        output.gain.linearRampToValueAtTime(level, now + attack);
        function clean() {
            if (finished)
                return;
            finished = true;
            clearTimeout(timer);
            sources.forEach(s => { try {
                s.stop();
                s.disconnect();
            }
            catch (_) { } });
            nodes.forEach(n => { try {
                n.disconnect();
            }
            catch (_) { } });
            if (detach)
                detach();
            if (onEnded)
                onEnded(api);
        }
        function end(at, duration) {
            if (finished)
                return;
            const t = Math.max(at, now);
            const held = fadeStart !== null && t >= fadeStart
                ? fadeLevel * clamp((fadeEnd - t) / (fadeEnd - fadeStart), 0, 1)
                : level * clamp((t - now) / attack, 0, 1);
            // Cancel-and-hold preserves the instantaneous value, including a note
            // released during its attack. After a completed attack it need not add
            // an event at t: explicitly anchor the new ramp or it reaches back to
            // the attack endpoint and drops the sounding voice in one sample.
            output.gain.cancelAndHoldAtTime(t);
            output.gain.setValueAtTime(held, t);
            output.gain.linearRampToValueAtTime(0, t + duration);
            fadeStart = t;
            fadeEnd = t + duration;
            fadeLevel = held;
            sources.forEach(s => { try {
                s.stop(t + duration + .02);
            }
            catch (_) { } });
            clearTimeout(timer);
            timer = setTimeout(clean, Math.max(0, t + duration + .08 - ctx.currentTime) * 1000);
        }
        const api = {
            setPitchBend(semitones) {
                if (released || finished)
                    return;
                pitchBend = clamp(semitones, -2, 2);
                sources.forEach(s => {
                    if (!s.detune)
                        return;
                    if (!baseDetunes.has(s))
                        baseDetunes.set(s, s.detune.value);
                    s.detune.setTargetAtTime(baseDetunes.get(s) + pitchBend * 100, ctx.currentTime, .025);
                });
            },
            get pitchBend() { return pitchBend; },
            setVolume(value) { if (!finished && output.noteVolume)
                output.noteVolume.gain.setTargetAtTime(value, ctx.currentTime, .03); },
            release(at = ctx.currentTime) { if (released)
                return; released = true; end(at, release); },
            stop() { released = true; end(ctx.currentTime, .008); },
            get ended() { return finished; },
            get released() { return released || finished; },
            clean
        };
        return api;
    }
    function piano(midi, velocity, now, options, felt) {
        const v = clamp(velocity, .01, 1), note = sampleRoot(midi);
        // Blend neighboring recorded dynamics, retaining their natural levels.
        const position = clamp((v * 16 - 3) / 4, 0, 3);
        const lower = Math.floor(position), upper = Math.min(3, lower + 1), blend = position - lower;
        const pair = lower === upper ? [[layers[lower], 1]] : [[layers[lower], 1 - blend], [layers[upper], blend]];
        const sources = [], nodes = [], out = gain(0);
        const tone = filter('lowpass', (felt ? 1700 + v * v * 2600 : 6500 + v * v * 12000) * options.brightness);
        const body = filter('lowshelf', 220);
        body.gain.value = felt ? 1.5 : 0;
        const level = (felt ? .9 : .82) * (.5 + .5 * v);
        tone.connect(body);
        body.connect(out);
        connectVoiceOutput(out, options.destination, nodes, options);
        nodes.push(tone, body, out);
        const api = voiceEnvelope(now, felt ? .006 : .0015, level, (felt ? .22 : .12) + options.release * .2, sources, nodes, out);
        function start(loaded) {
            if (api.released)
                return;
            const t = Math.max(now, ctx.currentTime);
            loaded.forEach((buffer, i) => {
                if (pair[i][1] < .001)
                    return;
                const s = ctx.createBufferSource();
                s.buffer = buffer;
                s.playbackRate.value = 2 ** ((midi - note) / 12);
                const g = gain(pair[i][1]);
                s.connect(g);
                g.connect(tone);
                sources.push(s);
                nodes.push(g);
                // The recordings have a short pre-strike lead-in. Keep the hammer
                // transient, but remove 4 ms of recording pre-roll.
                s.start(t, .004);
            });
            let remaining = sources.length;
            api.setPitchBend(api.pitchBend);
            sources.forEach(s => { s.onended = () => { if (--remaining === 0)
                api.clean(); }; });
        }
        const cached = pair.map(([layer]) => buffers.get(note + ':' + layer));
        if (cached.every(Boolean))
            start(cached);
        else
            Promise.all(pair.map(([layer]) => load(note, layer))).then(start).catch(() => api.clean());
        return api;
    }
    // Original Felt voice recovered from the pre-sampler instrument: shared tape
    // movement, detuned strings, dark decaying harmonics and a soft felt strike.
    let tapeMod, tapeCurve, feltNoise;
    function getTapeCurve() {
        if (tapeCurve)
            return tapeCurve;
        tapeCurve = new Float32Array(2048);
        for (let i = 0; i < tapeCurve.length; i++)
            tapeCurve[i] = Math.tanh(1.35 * (i / (tapeCurve.length - 1) * 2 - 1)) / Math.tanh(1.35);
        return tapeCurve;
    }
    function ensureTape() {
        if (tapeMod)
            return;
        tapeMod = gain(1);
        [[.45, 5.5], [6.3, 1.6]].forEach(([hz, cents]) => {
            const oscillator = ctx.createOscillator(), depth = gain(cents);
            oscillator.frequency.value = hz;
            oscillator.connect(depth);
            depth.connect(tapeMod);
            oscillator.start();
        });
        feltNoise = ctx.createBuffer(1, Math.floor(ctx.sampleRate * .05), ctx.sampleRate);
        const data = feltNoise.getChannelData(0);
        let seed = 127;
        for (let i = 0; i < data.length; i++) {
            seed = (Math.imul(seed, 1664525) + 1013904223) | 0;
            data[i] = (seed / 2147483648) * Math.pow(1 - i / data.length, 2.2);
        }
    }
    function iceVoice(midi, velocity, now, options) {
        ensureTape(); // tapeMod and feltNoise exist from here on
        const freq = frequency(midi), rel = options.release, brightMul = options.brightness;
        var v = clamp(velocity, 0, 1);
        var v2 = v * v;
        var pitchT = clamp((midi - 36) / 48, 0, 1);
        var decayT = 9 + (2.8 - 9) * pitchT;
        const sources = [], nodes = [];
        const own = (node) => { nodes.push(node); return node; };
        var mix = own(ctx.createGain());
        function osc(type, f, cents) {
            var o = ctx.createOscillator();
            o.type = type;
            o.frequency.value = f;
            o.detune.value = cents;
            tapeMod.connect(o.detune);
            o.start(now);
            sources.push(o);
            return o;
        }
        // three strings, slightly out of tune with each other — an old upright
        var hash = Math.sin(midi * 12.9898 + 7 * 78.233) * 43758.5453;
        var age = (hash - Math.floor(hash) - .5) * 1.2;
        var strings = [-1.7 + age, 0.2, 1.5 - age];
        strings.forEach(function (c, i) {
            var g = own(ctx.createGain());
            g.gain.value = i === 1 ? 0.34 : 0.26;
            osc('triangle', freq, c).connect(g);
            var s = osc('sawtooth', freq, c);
            var sg = own(ctx.createGain());
            sg.gain.value = 0.09 + v2 * 0.09;
            s.connect(sg);
            sg.connect(g);
            g.connect(mix);
        });
        var body = osc('sine', freq, 0);
        var bodyG = own(ctx.createGain());
        bodyG.gain.value = 0.5;
        body.connect(bodyG);
        bodyG.connect(mix);
        var inh = osc('sine', freq * 2.006, 0);
        var inhG = own(ctx.createGain());
        inhG.gain.setValueAtTime(0.10 + v2 * 0.08, now);
        inhG.gain.exponentialRampToValueAtTime(0.0005, now + 0.9);
        inh.connect(inhG);
        inhG.connect(mix);
        var thump = ctx.createBufferSource();
        thump.buffer = feltNoise;
        var tlp = own(ctx.createBiquadFilter());
        tlp.type = 'lowpass';
        tlp.frequency.value = 420 + v * 380;
        var tG = own(ctx.createGain());
        tG.gain.value = (0.18 + v * 0.3) * 0.6;
        thump.connect(tlp);
        tlp.connect(tG);
        tG.connect(mix);
        thump.start(now);
        sources.push(thump);
        // harmonics die faster than the fundamental
        var tone = own(ctx.createBiquadFilter());
        tone.type = 'lowpass';
        tone.Q.value = 0.6;
        var cutHi = clamp((900 + v2 * 2200) * brightMul, 400, 7000);
        var cutLo = clamp(420 + v * 360, 300, 2000);
        tone.frequency.setValueAtTime(cutHi, now);
        tone.frequency.exponentialRampToValueAtTime(cutLo, now + 1.2);
        // amp: piano decay while held, near-zero sustain
        var amp = own(ctx.createGain());
        var peak = 0.2 + v * 0.26;
        amp.gain.setValueAtTime(0.0001, now);
        amp.gain.exponentialRampToValueAtTime(peak, now + 0.008);
        amp.gain.exponentialRampToValueAtTime(peak * 0.42, now + decayT * 0.3);
        amp.gain.exponentialRampToValueAtTime(peak * 0.03, now + decayT);
        // tape
        var drive = own(ctx.createGain());
        drive.gain.value = 0.9 + v * 0.5;
        var shaper = own(ctx.createWaveShaper());
        shaper.curve = getTapeCurve();
        shaper.oversample = '2x';
        var post = own(ctx.createGain());
        post.gain.value = 0.62;
        var hicut = own(ctx.createBiquadFilter());
        hicut.type = 'highshelf';
        hicut.frequency.value = 2900;
        hicut.gain.value = -10;
        var locut = own(ctx.createBiquadFilter());
        locut.type = 'highpass';
        locut.frequency.value = 70;
        var out = own(ctx.createGain());
        mix.connect(tone);
        tone.connect(amp);
        amp.connect(drive);
        drive.connect(shaper);
        shaper.connect(post);
        post.connect(hicut);
        hicut.connect(locut);
        locut.connect(out);
        connectVoiceOutput(out, options.destination, nodes, options);
        // Match the old Rhodes bus headroom in the newer acoustic-voice mixer.
        return voiceEnvelope(now, .002, .4, Math.min(rel, 1.6) * .5 + .1, sources, nodes, out, () => {
            sources.forEach(source => { if (source.detune) {
                try {
                    tapeMod.disconnect(source.detune);
                }
                catch (_) { }
            } });
        });
    }
    function rotary(destination) {
        if (rotors.has(destination))
            return rotors.get(destination);
        const input = gain(.65), low = filter('lowpass', 800), high = filter('highpass', 800);
        const scanner = ctx.createDelay(.02), scanLfo = ctx.createOscillator(), scanDepth = gain(.00035);
        const dry = gain(1), wet = gain(0);
        scanner.delayTime.value = .003;
        scanLfo.frequency.value = 6.8;
        scanLfo.connect(scanDepth);
        scanDepth.connect(scanner.delayTime);
        input.connect(dry);
        input.connect(scanner);
        scanner.connect(wet);
        dry.connect(low);
        dry.connect(high);
        wet.connect(low);
        wet.connect(high);
        scanLfo.start();
        const slow = ctx.createOscillator(), fast = ctx.createOscillator();
        slow.frequency.value = .65;
        fast.frequency.value = .82;
        // Independent bass drum and treble horn, with restrained Doppler and
        // amplitude modulation. Rotation is shared across all keys, never reset.
        [[low, slow, .18, .00015], [high, fast, .55, .00045]].forEach(([band, lfo, width, depth]) => {
            const delay = ctx.createDelay(.03);
            delay.delayTime.value = .008;
            const doppler = gain(depth);
            lfo.connect(doppler);
            doppler.connect(delay.delayTime);
            const pan = ctx.createStereoPanner(), movement = gain(width);
            lfo.connect(movement);
            movement.connect(pan.pan);
            const amp = gain(.85), modulation = gain(.12);
            lfo.connect(modulation);
            modulation.connect(amp.gain);
            band.connect(delay);
            delay.connect(amp);
            amp.connect(pan);
            pan.connect(destination);
        });
        slow.start();
        fast.start();
        const rotor = { input, slow, fast, dry, wet, scanDepth };
        rotors.set(destination, rotor);
        chorusOn(rotor);
        spin(rotor);
        return rotor;
    }
    function chorusOn(rotor) {
        const amount = organChorus === 'wide' ? .5 : organChorus === 'warm' ? .3 : 0;
        rotor.dry.gain.setTargetAtTime(1 - amount, ctx.currentTime, .03);
        rotor.wet.gain.setTargetAtTime(amount, ctx.currentTime, .03);
        rotor.scanDepth.gain.setTargetAtTime(organChorus === 'wide' ? .00065 : .0003, ctx.currentTime, .03);
    }
    function spin(rotor) {
        const fast = rotorSpeed === 'fast', stopped = rotorSpeed === 'still';
        rotor.slow.frequency.setTargetAtTime(stopped ? 0 : fast ? 5.2 : .65, ctx.currentTime, .7);
        rotor.fast.frequency.setTargetAtTime(stopped ? 0 : fast ? 6.7 : .82, ctx.currentTime, .35);
    }
    function setOrganChorus(value) { organChorus = value; rotors.forEach(chorusOn); }
    function setRotary(speed) { rotorSpeed = speed; rotors.forEach(spin); }
    function organ(midi, velocity, now, options) {
        const sources = [], nodes = [], out = gain(0), sum = gain(1);
        if (!organKeysBy.has(options.destination))
            organKeysBy.set(options.destination, new Set());
        const organKeys = organKeysBy.get(options.destination);
        // 16', 5 1/3', 8', 4', 2 2/3', 2', 1 3/5', 1 1/3', 1'.
        const ratios = [.5, 1.5, 1, 2, 3, 4, 5, 6, 8], drawbars = registrations[options.registration] || registrations.original;
        // Keep chord level comparable across registrations.
        const registrationGain = 2.66 / drawbars.reduce((a, b) => a + b, 0);
        const tone = filter('lowpass', 5800 * options.brightness);
        ratios.forEach((ratio, i) => {
            let hz = frequency(midi) * ratio;
            // Upper tonewheel foldback instead of inaudible/aliased harmonics.
            while (hz > Math.min(5900, ctx.sampleRate * .42))
                hz /= 2;
            const o = ctx.createOscillator(), g = gain(drawbars[i] * .15 * registrationGain);
            o.frequency.value = hz;
            o.connect(g);
            g.connect(sum);
            o.start(now);
            sources.push(o);
            nodes.push(g);
        });
        // Single-trigger percussion: legato notes do not reset the attack.
        const trigger = ![...organKeys].some(key => key.on <= now && key.off > now);
        if (trigger) {
            const percussion = ctx.createOscillator(), pg = gain(.055);
            percussion.frequency.value = Math.min(frequency(midi) * 3, ctx.sampleRate * .42);
            pg.gain.setValueAtTime(.055, now);
            pg.gain.exponentialRampToValueAtTime(.00001, now + .18);
            percussion.connect(pg);
            pg.connect(sum);
            percussion.start(now);
            percussion.stop(now + .2);
            sources.push(percussion);
            nodes.push(pg);
        }
        if (options.registration && options.registration !== 'original') {
            if (!clickBuffer) {
                clickBuffer = ctx.createBuffer(1, Math.ceil(ctx.sampleRate * .012), ctx.sampleRate);
                const data = clickBuffer.getChannelData(0);
                let seed = 87;
                for (let i = 0; i < data.length; i++) {
                    seed = (Math.imul(seed, 1664525) + 1013904223) | 0;
                    data[i] = (seed / 2147483648) * Math.exp(-i / (ctx.sampleRate * .002));
                }
            }
            const click = ctx.createBufferSource(), cg = gain(.025), cf = filter('highpass', 900);
            click.buffer = clickBuffer;
            click.connect(cf);
            cf.connect(cg);
            cg.connect(sum);
            click.start(now);
            sources.push(click);
            nodes.push(cg, cf);
        }
        sum.connect(tone);
        tone.connect(out);
        connectVoiceOutput(out, rotary(options.destination).input, nodes, options);
        nodes.push(sum, tone, out);
        const key = { on: now, off: Infinity };
        organKeys.add(key);
        const api = voiceEnvelope(now, .004, 1.2, .035, sources, nodes, out, () => organKeys.delete(key));
        const release = api.release, stop = api.stop;
        api.release = (at = ctx.currentTime) => { key.off = Math.min(key.off, Math.max(now, at)); release(at); };
        api.stop = () => { key.off = Math.min(key.off, ctx.currentTime); stop(); };
        return api;
    }
    function struck(kind, midi, velocity, now, options) {
        const v = clamp(velocity, .01, 1), hz = frequency(midi), sources = [], nodes = [], out = gain(0), sum = gain(1);
        const reed = kind === 'wurlitzer', pitch = clamp((midi - 36) / 48, 0, 1);
        // Reed piano uses stronger odd modes and a short velocity-dependent bark.
        // Vibes use the bar's widely spaced modes, each with its own decay.
        const modes = reed ? [[1, .7, 4.8], [2, .12 + v * v * .22, 1.3], [3, .08 + v * v * .3, .48], [4, .035 + v * v * .08, .2]]
            : [[1, .8, 5.8], [4, .12 + v * .13, 1.1], [9.8, .025 + v * v * .055, .22]];
        modes.forEach(([ratio, level, decay]) => {
            if (hz * ratio >= ctx.sampleRate * .42)
                return;
            const osc = ctx.createOscillator(), amp = gain(0);
            osc.frequency.value = hz * ratio;
            amp.gain.setValueAtTime(0, now);
            amp.gain.linearRampToValueAtTime(level, now + .003);
            amp.gain.exponentialRampToValueAtTime(.00001, now + decay * (1.3 - pitch * .65));
            osc.connect(amp);
            amp.connect(sum);
            osc.start(now);
            sources.push(osc);
            nodes.push(amp);
        });
        const tone = filter('lowpass', (reed ? 1800 + v * v * 4200 : 6500 + v * 5000) * options.brightness);
        const trem = gain(reed ? .9 : .8), lfo = ctx.createOscillator(), depth = gain(reed ? .1 : .2);
        lfo.frequency.value = reed ? 4.7 : 5.2;
        lfo.connect(depth);
        depth.connect(trem.gain);
        lfo.start(now);
        nodes.push(depth, trem, tone, sum, out);
        // Modulation stays at its own rate when the played pitch bends.
        sum.connect(tone);
        tone.connect(trem);
        trem.connect(out);
        connectVoiceOutput(out, options.destination, nodes, options);
        const api = voiceEnvelope(now, .004, (reed ? .42 : .46) * (.25 + .75 * v), reed ? .08 + options.release * .22 : .07 + options.release * .28, sources, nodes, out, () => { try {
            lfo.stop();
            lfo.disconnect();
        }
        catch (_) { } });
        // A held struck note becomes silent naturally; reclaim it even with the pedal down.
        const last = sources[0];
        sources.forEach(s => s.stop(now + 9));
        last.onended = () => api.clean();
        return api;
    }
    function texture(kind, midi, velocity, now, options) {
        const sources = [], nodes = [], out = gain(0), sum = gain(1), v = clamp(velocity, .01, 1), hz = frequency(midi);
        const tone = filter('lowpass', clamp(hz * (kind === 'waves' ? 4 + v * 10 : 12 + v * 18) * options.brightness, 500, 16000), .6);
        const pan = ctx.createStereoPanner();
        pan.pan.value = clamp((midi - 60) / 80, -.35, .35);
        function oscillator(type, ratio, level, cents) {
            const o = ctx.createOscillator(), g = gain(level);
            o.type = type;
            o.frequency.value = hz * ratio;
            o.detune.value = cents;
            o.connect(g);
            g.connect(sum);
            o.start(now);
            sources.push(o);
            nodes.push(g);
            return g;
        }
        if (kind === 'waves') {
            oscillator('sawtooth', 1, .13, -5);
            oscillator('sawtooth', 1, .13, 5);
            oscillator('triangle', 1, .36, 0);
            oscillator('sine', .5, .15, 0);
            tone.frequency.setValueAtTime(Math.max(240, tone.frequency.value * .3), now);
            tone.frequency.exponentialRampToValueAtTime(clamp(hz * (4 + v * 10) * options.brightness, 500, 16000), now + .7);
        }
        else {
            // A struck harmonic glass voice, with upper modes fading independently.
            [[1, .42, 5], [2.002, .17, 2.2], [3.997, .07, .9], [6.02, .025, .4]].forEach(([ratio, level, decay]) => {
                if (hz * ratio > ctx.sampleRate * .42)
                    return;
                const g = oscillator('sine', ratio, level, 0);
                g.gain.setValueAtTime(level, now);
                g.gain.exponentialRampToValueAtTime(.00001, now + decay);
            });
        }
        sum.connect(tone);
        tone.connect(pan);
        pan.connect(out);
        connectVoiceOutput(out, options.destination, nodes, options);
        nodes.push(sum, tone, pan, out);
        return voiceEnvelope(now, kind === 'waves' ? Math.max(.12, options.attack) : .004, .28 + v * .32, kind === 'waves' ? Math.max(.4, options.release) : Math.max(.2, options.release * .65), sources, nodes, out);
    }
    return {
        prepare, setRotary, setOrganChorus,
        voice(kind, midi, velocity, now, options) {
            options = Object.assign({}, options, { destination: options && options.destination || route(kind) });
            // options.destination is resolved from here on.
            if (kind === 'piano')
                return piano(midi, velocity, now, options, false);
            if (kind === 'ice')
                return iceVoice(midi, velocity, now, options);
            if (kind === 'lofi')
                return piano(midi, velocity, now, options, true);
            if (kind === 'organ')
                return organ(midi, velocity, now, options);
            if (kind === 'wurlitzer' || kind === 'vibraphone')
                return struck(kind, midi, velocity, now, options);
            return texture(kind, midi, velocity, now, options);
        },
        get cacheSize() { return buffers.size; },
        get cacheBytes() { return cacheBytes; }
    };
}
function outputGuard(ctx) {
    // Unity below -3 dBFS, a smooth safety knee above it. Oversampling reduces
    // saturation aliasing; the ceiling leaves margin for encoded playback.
    const node = ctx.createWaveShaper(), curve = new Float32Array(8193);
    for (let i = 0; i < curve.length; i++) {
        const x = i / (curve.length - 1) * 2 - 1, a = Math.abs(x);
        curve[i] = Math.sign(x) * (a <= .7 ? a : .7 + .19 * Math.tanh((a - .7) / .19));
    }
    node.curve = curve;
    node.oversample = '4x';
    return node;
}
// Output trims in dB, applied after each bus compressor so compression, tone and
// velocity response are untouched. `balance` loudness-matches the voices at
// velocity 0.6 (C3–C5); `headroom` keeps a forte chord over a default-level
// backing below -1 dBFS into the output guard. Measured silently by
// tests/gain-staging-run.mjs; see docs/gain-staging.md before changing them.
const balance = { piano: 3.3, rhodes: 1.8, organ: 1.1, lofi: 3.6, waves: -1, glass: 2.7, wurlitzer: .4, vibraphone: -1.1, ice: -3.5 }, headroom = -4.7;
const outputTrim = (kind) => 10 ** (((balance[kind] || 0) + headroom) / 20);
const NoteAudioSuite = { create, outputGuard, outputTrim, trims: { balance, headroom } };
export { create, outputGuard, outputTrim, balance, headroom, NoteAudioSuite };
