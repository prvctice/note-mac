// Frozen NOTE impulse generator from audio-engine.ts at c64cd52.
// Original function SHA-256: 0b0ea4336761eb1b0c466c5530940e839f58b4593b98cb3a762cb9f6d846a650
function createImpulseResponse(ctx) {
  // A damped stereo room: short pre-delay, early reflections and a diffuse
  // tail whose high frequencies decay faster than its body.
  var len = Math.floor(ctx.sampleRate * 2.4), buf = ctx.createBuffer(2, len, ctx.sampleRate);
  var seed = 127;
  function noise() { seed = (Math.imul(seed, 1664525) + 1013904223) | 0; return (seed >>> 0) / 2147483648 - 1; }
  for (var ch = 0; ch < 2; ch++) {
    var data = buf.getChannelData(ch), low = 0, dc = 0;
    for (var i = Math.floor(ctx.sampleRate * .016); i < len; i++) {
      var t = i / ctx.sampleRate - .016, n = noise();
      low += .19 * (n - low); dc += .004 * (low - dc);
      data[i] = ((low-dc) * Math.exp(-t*3.6) + (n-low) * .15 * Math.exp(-t*7)) * Math.min(1,t/.03);
    }
    [0.027,0.041,0.067,0.093].forEach(function (t,j) {
      data[Math.floor((t+ch*.003)*ctx.sampleRate)] += .12 / (j+1);
    });
  }
  return buf;
}

export {createImpulseResponse};
