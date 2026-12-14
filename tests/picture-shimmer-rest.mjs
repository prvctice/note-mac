// Shimmer at rest (scenes/shimmer/app-scene.ts render()): once the treatment's weight reaches the GPU as exactly 0.0
// (Math.fround(treat) === 0, about a minute after the last gust) the final pass draws exactly the plain footage, so the
// treatment's passes (emitters, blur, gusts, composite, halation: 8 of 16 draws) are skipped; the source, the analysis
// and the samples still run every frame. A note brings every pass back in the same frame. Its sample reads reuse their
// buffers and its blur kernels are made once per sigma (allocation counts with a fake WebGL).
// Pure Node on stand-ins (tests/lib/fake-media.mjs). Nothing is drawn or played.
//   node tests/picture-shimmer-rest.mjs
import assert from 'node:assert/strict';
import {installFakeMedia} from './lib/fake-media.mjs';
import * as shaders from '../scenes/shimmer/shaders.js';

const media = installFakeMedia();
const settle = () => new Promise(r => setTimeout(r, 0));
const {create} = await import('../scenes/shimmer/app-scene.js');

// ===== The passes skipped keep nothing from frame to frame: none reads its own output or a later pass's.
{
  const inputs = src => [...src.matchAll(/uniform sampler2D ([^;]+);/g)].flatMap(m => m[1].split(',').map(s => s.trim()));
  assert.deepEqual(inputs(shaders.EMIT_FRAGMENT), ['u_src', 'u_stats', 'u_tex', 'u_an', 'u_fieldA', 'u_fieldB']);
  assert.deepEqual(inputs(shaders.BLUR_FRAGMENT), ['u_in', 'u_orig']);
  assert.deepEqual(inputs(shaders.GUST_FRAGMENT), []);
  assert.deepEqual(inputs(shaders.COMPOSITE_FRAGMENT), ['u_src', 'u_stats', 'u_an', 'u_emit', 'u_gust', 'u_fieldA']);
  assert.deepEqual(inputs(shaders.BLOOM_DOWN_FRAGMENT), ['u_in']);
  assert.deepEqual(inputs(shaders.BLOOM_BLUR_FRAGMENT), ['u_in']);
  // The final pass: below a weight of 1 it is mix(plain, treated, u_treat); at exactly 0.0 that is plain.
  assert.match(shaders.FINAL_FRAGMENT, /if \(u_treat < 1\.0\) \{\s*vec3 plain = [^;]+;\s*v = mix\(plain, v, u_treat\);\s*\}\s*o = vec4\(floor\(clamp\(v, 0\.0, 1\.0\) \* 255\.0\) \/ 255\.0, 1\.0\);/);
  console.log('PASS the skipped passes keep no state; at u_treat 0.0 the final pass is the plain footage');
}

// ===== Draws per frame at rest and with a note; allocations per frame.
{
  const canvas = media.canvas();
  const host = {canvas, settings: () => ({}), notes: () => null, expression: () => null, tempo: () => 100, quality: {scale: 1, cap: () => 1}, surface: null, signal: null, contexts: 'replace'};
  const scene = create(host, {clips: ['a', 'b'], clipSeconds: 600, mediaBase: 'file:///clips/'});
  for (const v of media.videos) v.arrive();
  for (const i of media.images) i.arrive();
  await scene.ready; scene.setActive(true);
  let draws = 0;
  media.record = name => { if (name === 'drawArrays') draws++; };
  const frame = () => { draws = 0; scene.frame(1 / 60); return draws; };
  frame(); frame();
  // A note: the full pipeline.
  scene.noteOn({midi: 60, vel: .8});
  const playing = frame();
  assert.equal(playing, 16, 'with the treatment showing: every pass (16 draws)');
  scene.noteOff(60);
  // The gust releases, the treatment fades (tau 0.6 s); until its weight is exactly 0.0 on the GPU every pass still runs.
  let t = 0, firstIdle = null;
  while (t < 120) { const d = frame(); t += 1 / 60; if (d < 16 && firstIdle === null) { firstIdle = t; break; } }
  assert.ok(firstIdle !== null, 'it comes to rest');
  assert.equal(Math.fround(scene.stats.treat), 0, 'at rest the weight rounds to 0.0 as a 32-bit float');
  assert.ok(firstIdle > 55 && firstIdle < 75, 'about a minute after the last note (' + firstIdle.toFixed(1) + ' s)');
  const rest = frame();
  assert.equal(rest, 8, 'at rest: source, 5 analysis passes, the final pass and the samples (8 draws, was 16)');
  assert.ok(scene.stats.idle > 0);
  // Allocations: typed arrays made per frame (the sample read runs every frame here: the fake fence is always signalled).
  const Real = globalThis.Float32Array;
  const count = n => {
    let made = 0;
    globalThis.Float32Array = new Proxy(Real, {construct(target, args, nt) { made++; return Reflect.construct(target, args, nt); }});
    try { for (let i = 0; i < n; i++) frame(); } finally { globalThis.Float32Array = Real; }
    return made;
  };
  assert.equal(count(60), 0, 'at rest no Float32Array is made per frame (was 5 per sample read and 6 kernels a frame)');
  scene.noteOn({midi: 64, vel: .5});
  assert.equal(frame(), 16, 'a note brings every pass back in the same frame');
  scene.noteOff(64);
  const fading = count(60);
  assert.ok(fading <= 60, 'while the treatment shows, at most one a frame: the emitters\' kernel, whose sigma follows the look (' + fading + ')');
  media.record = null;
  scene.dispose();
  console.log('PASS Shimmer at rest draws 8 passes instead of 16, every pass with a note; no typed arrays per frame');
}
