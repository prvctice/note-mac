// Frozen original engine meter at 3cf631a. Source function SHA-256 77001833d7c1235ea47bf998b8939268dbab0f0ba8d131b4712703288b78abd2.
// TypeScript 5.9.3 emission; original lazy graph wiring and analysis are unchanged.
export function originalMeter(ctx,graph,STRIPS) {
function meter(channel) {
    if (!graph || STRIPS.indexOf(channel) === -1)
        return { peak: -Infinity, rms: -Infinity };
    const strip = graph.nodes.strips[channel];
    if (!strip.meter) {
        const analyser = ctx.createAnalyser();
        analyser.fftSize = 2048;
        if (channel === 'master')
            strip.level.connect(analyser);
        // A track's meter first holds only its input (instances made later connect to it), then gets its analyser.
        else {
            const sum = ctx.createGain();
            sum.connect(analyser);
            strip.instances.forEach(nodes => nodes.level.connect(sum));
            strip.meter = { input: sum };
        }
        strip.meter = Object.assign(strip.meter || {}, { analyser, samples: new Float32Array(analyser.fftSize) });
    }
    const m = strip.meter;
    m.analyser.getFloatTimeDomainData(m.samples);
    let peak = 0, sum = 0;
    for (let i = 0; i < m.samples.length; i++) {
        const x = Math.abs(m.samples[i]);
        if (x > peak)
            peak = x;
        sum += x * x;
    }
    const db = (x) => x > 0 ? 20 * Math.log10(x) : -Infinity;
    return { peak: db(peak), rms: db(Math.sqrt(sum / m.samples.length)) };
}

return meter;
}
