// Frozen voiceEnvelope from audio-suite.js; test-only, never a shipped voice path.
// The closure's audio context, timers and onEnded are supplied by each fixture.
export function referenceEnvelope({ctx, setTimeout, clearTimeout, onEnded, now, attack, level, release, sources, nodes, output, detach}) {
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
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
  return voiceEnvelope(now, attack, level, release, sources, nodes, output, detach);
}
