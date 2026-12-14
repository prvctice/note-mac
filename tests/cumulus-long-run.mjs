// Cumulus (scenes/clouds/sky-scene.ts) still has a sky to play after hours on one layer.
//
// The owner's report (2026-11-22): after about 20 minutes the scene was a flat fill of its ground ink (magenta, a later
// layer's ground) and notes made nothing. Cause: every layer's wind carried all its dots by wind · mt, and mt (the
// layer's motion clock) only resets at a takeover, so a layer that lived long (silence, slow playing) drifted its whole
// sky out of the frame while the camera stayed put; a note then built its piece where nobody could see it.
//
// This runs the real scene on a recording fake WebGL 2 (no browser, no window): the baked templates, every frame through
// scene.frame(), the uniforms it sends. It checks that every uniform stays finite, that the wind's travel is exactly what
// it always was over a layer's first two minutes (the approved look), that it stays bounded after, and that the
// formation's dots (where the shader puts them: template position + the drift sent) still fill the frame after two hours
// about as well as they did at two minutes.
import assert from 'node:assert/strict';
import {existsSync, readFileSync} from 'node:fs';
import {basename} from 'node:path';
import {fileURLToPath} from 'node:url';

// Baked templates are fetched by URL (scenes/clouds/sky-data/*.bin); in node, read them from disk. The bake is
// Git-ignored, so a fresh checkout has none: then build the same bytes in memory, as sky-bake.mjs would write them
// (most of a minute per formation; node has no Worker for the scene's own fallback).
const built = new Map();
globalThis.fetch = async url => {
  const u = String(url);
  if (!u.startsWith('file:')) return {ok: false};
  const file = fileURLToPath(u);
  let b = built.get(file);
  if (b) {} else if (existsSync(file)) b = readFileSync(file);
  else {
    const {buildTemplate, encodeTemplate} = await import('../scenes/clouds/sky-templates.js');
    b = Buffer.from(encodeTemplate(buildTemplate(basename(file, '.bin'), () => Date.now())));
    built.set(file, b);
  }
  return {ok: true, arrayBuffer: async () => b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)};
};

const {create, FORMATIONS, requestTemplate, WIND_EASE_AFTER, windTravel} = await import('../scenes/clouds/sky-scene.js');
const {camOf, CAMS} = await import('../scenes/clouds/sky-templates.js');
const {viewProj} = await import('../scenes/clouds/looks.js');

/** A WebGL 2 stand-in that compiles anything and records the last value of every uniform. */
function fakeGL() {
  const C = {FLOAT: 0x1406, FLOAT_VEC2: 0x8b50, FLOAT_VEC3: 0x8b51, FLOAT_VEC4: 0x8b52, FLOAT_MAT4: 0x8b5c, INT: 0x1404, VERTEX_SHADER: 0x8b31,
    FRAGMENT_SHADER: 0x8b30, ACTIVE_UNIFORMS: 0x8b86, LINK_STATUS: 0x8b82, COMPILE_STATUS: 0x8b81, ARRAY_BUFFER: 0x8892, COLOR_BUFFER_BIT: 0x4000};
  const TYPES = {float: C.FLOAT, vec2: C.FLOAT_VEC2, vec3: C.FLOAT_VEC3, vec4: C.FLOAT_VEC4, mat4: C.FLOAT_MAT4, int: C.INT};
  const sources = new Map(), uniforms = {}, nonFinite = new Set();
  let draws = 0, clears = [];
  const uni = (loc, v) => { const a = Array.from(v); uniforms[loc.name] = a; if (!a.every(Number.isFinite)) nonFinite.add(loc.name); };
  const gl = {...C,
    createShader: () => ({}), shaderSource(s, src) { sources.set(s, src); }, compileShader() {}, getShaderParameter: () => true,
    createProgram: () => ({shaders: []}), attachShader(p, s) { p.shaders.push(s); }, linkProgram() {}, detachShader() {}, deleteShader() {},
    deleteProgram() {}, deleteBuffer() {}, deleteVertexArray() {},
    getProgramParameter(p, k) {
      if (k !== C.ACTIVE_UNIFORMS) return true;
      p.list = [];
      for (const s of p.shaders) for (const m of sources.get(s).matchAll(/^uniform\s+(\w+)\s+([^;]+);/gm))
        for (const part of m[2].split(',')) { const [, name, arr] = part.trim().match(/^(\w+)(\[\w+\])?/); p.list.push({name: name + (arr ? '[0]' : ''), type: TYPES[m[1]], size: 1}); }
      return p.list.length;
    },
    getActiveUniform: (p, i) => p.list[i], getUniformLocation: (_p, name) => ({name: name.replace(/\[0\]$/, '')}),
    isContextLost: () => false, getAttribLocation: () => 0, useProgram() {},
    uniform1fv: uni, uniform2fv: uni, uniform3fv: uni, uniform4fv: uni, uniformMatrix4fv: (l, _t, v) => uni(l, v), uniform1iv: uni,
    createBuffer: () => ({}), createVertexArray: () => ({}), bindBuffer() {}, bufferData() {}, bufferSubData() {}, bindVertexArray() {},
    enableVertexAttribArray() {}, vertexAttribPointer() {}, viewport() {}, disable() {}, clearColor(r, g, b) { clears = [r, g, b]; }, clear() {},
    drawArrays() { draws++; }};
  return {gl, uniforms, nonFinite, draws: () => draws, ground: () => clears};
}
function canvas(gl) {
  return {width: 1, height: 1, clientWidth: 1440, clientHeight: 810, style: {}, getContext: () => gl, addEventListener() {}, removeEventListener() {}};
}

// The wind's travel (seconds of wind) for a layer's motion clock: exactly the clock over the approved first two minutes,
// continuous (no jump, no reversal) and bounded after; finite for any clock.
for (let mt = 0; mt <= WIND_EASE_AFTER; mt += 0.5) assert.equal(windTravel(mt), mt, 'unchanged over the first minutes at ' + mt);
let prev = 0, cap = 0;
for (let mt = 0; mt <= 1e7; mt = mt < 2000 ? mt + 0.25 : mt * 1.5) {
  const w = windTravel(mt);
  assert.ok(Number.isFinite(w) && w >= prev - 1e-9 && w - prev <= (mt < 2000 ? 0.25 + 1e-9 : Infinity), 'continuous and onward at ' + mt);
  prev = w; cap = Math.max(cap, w);
}
assert.ok(cap <= 2 * WIND_EASE_AFTER, 'bounded: ' + cap);
assert.equal(windTravel(NaN), 0); assert.ok(Number.isFinite(windTravel(Infinity)) && windTravel(Infinity) <= 2 * WIND_EASE_AFTER);

/** Share of the frame the formation's dots cover (built or not: where a note can build), placed as the vertex shader
    places them (its motions for the motion clock sent, without the rows' lift, then the drift sent). */
function coverage(t, drift, mt, vp) {
  const W = 1440, H = 810, cam = camOf(t.cam), focal = (H / 2) / Math.tan(cam.fovY / 2);
  let area = 0;
  for (let i = 0; i < t.n; i += 3) {
    const kind = Math.round(t.M[i * 4 + 1]), q = i * 4;
    if (kind >= 6) continue;
    let x = t.P[q], y = t.P[q + 1], z = t.P[q + 2];
    if (kind === 1) { const f = ((t.M[q + 2] * 3.7 + 0.22 * mt) % 1 + 1) % 1; x = t.A[q]; y = t.A[q + 2] + f * (t.A[q + 3] - t.A[q + 2]); z = t.A[q + 1]; }
    else if (kind === 2) { const T = Math.max(t.A[q + 1], 1e-3), tau = ((t.A[q] / T + 0.8 * mt / T) % 1) * T; x = t.X1[q] + t.X2[q] * tau; y = t.X1[q + 1] + t.X2[q + 1] * tau - t.X1[q + 3] * tau * tau; z = t.X1[q + 2] + t.X2[q + 2] * tau; }
    else if (kind === 5) { const z0 = t.X1[q], len = t.X1[q + 1]; z = t.X1[q + 3] - (z0 + ((((t.A[q] - z0 - t.X1[q + 2] * mt) % len) + len) % len)); }
    x += drift[0]; y += drift[1]; z += drift[2];
    const X = vp[0] * x + vp[4] * y + vp[8] * z + vp[12], Y = vp[1] * x + vp[5] * y + vp[9] * z + vp[13], w = vp[3] * x + vp[7] * y + vp[11] * z + vp[15];
    if (!(w > 0.5 && Math.abs(X / w) < 1 && Math.abs(Y / w) < 1)) continue;
    const px = Math.min(0.0039 * W, Math.max(0.0012 * W, t.P[q + 3] * focal / w));
    area += px * px;
  }
  return area * 3 / (W * H);
}

// Dense music can cross the original 120-ink boundary many times. Every sky needs
// five distinct foreground inks even when the new ground is the old winner.
const {cyclingInk, openChain} = await import('../scenes/clouds/ink-deals.js');
for (const ground of ['crimson', 'grass', 'orange', 'pink', 'skyblue']) {
  const chain = openChain(ground, 731, 120).inks;
  const at = cyclingInk(chain);
  assert.equal(at(0), ground);
  for (let i = 0; i < 4096; i++) {
    const palette = Array.from({length: 6}, (_, j) => at(i + j));
    assert.equal(new Set(palette).size, 6, ground + ' lost ink at layer ' + i);
  }
}

const HOURS = 2, DT = 0.25;
for (const formation of FORMATIONS) {
  const f = fakeGL();
  const scene = create({canvas: canvas(f.gl), quality: {scale: 1, cap: d => d}, settings() {}, notes() {}, expression() {}, tempo() {}, surface: null, signal: null},
    {formation});
  await scene.ready;
  assert.equal(await scene.actions.prepare(), true);
  // A few notes, then the layer lives on (silence and the odd note, never enough for a takeover).
  let at2min = null, t = 0, maxDrift = 0;
  const vp = viewProj(camOf(CAMS[formation]), 16 / 9);
  for (let step = 0; t < HOURS * 3600; step++, t += DT) {
    if (step % 2400 === 5) { scene.noteOn({midi: 48 + (step / 2400 % 24), vel: 0.7}); }
    if (step % 2400 === 9) scene.noteOff(48 + ((step - 4) / 2400 % 24));
    scene.frame(DT);
    if (f.nonFinite.size) assert.fail(formation + ': non-finite uniforms ' + [...f.nonFinite].join(', ') + ' at ' + t + ' s');
    const d = f.uniforms.u_drift;
    maxDrift = Math.max(maxDrift, Math.hypot(d[0], d[1], d[2]));
    if (at2min === null && t >= 120) at2min = {drift: d.slice(), mt: f.uniforms.u_mt[0]};
  }
  const take = scene.actions.take();
  assert.equal(take.takeovers.length, 0, formation + ': one layer for the whole run');
  assert.ok(f.draws() > 0);
  const tt = await requestTemplate(formation);
  const c2 = coverage(tt, at2min.drift, at2min.mt, vp), cEnd = coverage(tt, f.uniforms.u_drift, f.uniforms.u_mt[0], vp);
  console.log(`  ${formation}: wind travel ${maxDrift.toFixed(0)} units at most; dots cover ${(c2 * 100).toFixed(0)} % of the frame at 2 min, ${(cEnd * 100).toFixed(0)} % after ${HOURS} h`);
  assert.ok(cEnd >= 0.5 * c2, formation + ': the sky drifted out of the frame (' + cEnd.toFixed(3) + ' of ' + c2.toFixed(3) + ')');
  if (formation === FORMATIONS[0]) {
    // Exercise real layer replacement and the uniforms sent past the old limit.
    for (let m = 1; m <= 128; m++) {
      scene.actions.takeover();
      for (let i = 0; i < 16 && scene.actions.take().m < m; i++) scene.frame(DT);
      const layer = scene.actions.take();
      assert.equal(layer.m, m);
      assert.equal(new Set([layer.ground, ...layer.inks]).size, 6, 'foreground lost at ' + m);
    }
    assert.equal(f.nonFinite.size, 0);
    console.log('PASS 128 successive Cumulus transitions keep all five cloud inks distinct from the ground');
  }
  scene.dispose();
}
console.log('PASS Cumulus keeps its sky in the frame and every uniform finite through ' + HOURS + ' hours on one layer');
