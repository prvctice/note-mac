/* Galaxy's particle cloud: 65k motes stored in float textures (state: x, y, life 1->0, lifeMax; color: rgb, size).
   Updated on the GPU by sampling the water's velocity, respawned through a ring buffer window each frame, drawn as
   additive soft points into the cloud light (which persists and rides the water as tracers). Moved from main.js
   unchanged. */
import type {GalaxyGL, MRT} from './gl.js';
import type {GalaxyPrograms} from './programs.js';
import type {Simulation} from './simulation.js';
import type {GalaxySettings} from './types.js';
import type {RGB} from './looks.js';

// ===== PARTICLE CLOUD =====
export const PARTICLE_TEX = 256;
export const PARTICLE_COUNT = PARTICLE_TEX * PARTICLE_TEX;
export const PARTICLE_DRIFT = 0.05;     // brownian wander, uv units / s — dust, not a sheet

export interface ParticleOptions {
  settings(): GalaxySettings;
  showing(): boolean;
  viewportWidth?(): number;
}
export interface Particles {
  /** Queues a burst of motes (at most 8 emitters are spawned per frame, in order). */
  emit(x: number, y: number, radius: number, count: number, rgb: RGB): void;
  step(dt: number, time: number): void;
  /** Advects yesterday's mote light (trace) and draws today's motes on top of it. */
  draw(dt: number, time: number): void;
  readonly queued: number;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

export function createParticles(g: GalaxyGL, progs: GalaxyPrograms, sim: Simulation, o: ParticleOptions): Particles {
  const {gl, canvas} = g;
  const viewportWidth = o.viewportWidth || (() => window.innerWidth);
  // PARTICLE_TEX squared, so these do not depend on the canvas — allocated
  // once, which also means a resize never wipes the mote cloud.
  let pStateA: MRT = g.createMRT(PARTICLE_TEX, PARTICLE_TEX);
  let pStateB: MRT = g.createMRT(PARTICLE_TEX, PARTICLE_TEX);
  const emitQueue: Array<{x: number; y: number; r: number; n: number; rgb: RGB}> = [];
  let spawnCursor = 0;
  const emitPosArr = new Float32Array(32), emitColArr = new Float32Array(32);
  const filament = (s: GalaxySettings): boolean => s.preset === 'filament' && s.ground === 'dark';

  function emit(x: number, y: number, radius: number, count: number, rgb: RGB): void {
    if (!o.showing()) return; // The shared scene owns these visible effects.
    const settings = o.settings();
    if (settings.cloud <= 0.001) return;
    emitQueue.push({x, y, r: radius, n: Math.max(1, Math.round(count * settings.cloud)), rgb});
  }

  function step(dt: number, time: number): void {
    const settings = o.settings(), {velocity} = sim.fields;
    const lookProgram = settings.preset === 'pop' && settings.ground === 'dark' ? progs.originalUpdate : progs.pUpdate;
    const batch = emitQueue.splice(0, 8);
    let total = 0;
    batch.forEach(e => { total += e.n; });
    total = Math.min(total, PARTICLE_COUNT - 1);
    let cum = 0;
    for (let i = 0; i < 8; i++) {
      const e = batch[i];
      if (e) {
        cum += e.n / Math.max(total, 1);
        emitPosArr.set([e.x, e.y, e.r, Math.min(cum, 1)], i * 4);
        emitColArr.set([e.rgb.r, e.rgb.g, e.rgb.b, 1], i * 4);
      } else {
        emitPosArr.set([0, 0, 0, 1], i * 4);
        emitColArr.set([0, 0, 0, 0], i * 4);
      }
    }
    const start = spawnCursor;
    const end = (spawnCursor + total) % PARTICLE_COUNT;
    if (total > 0) spawnCursor = end;
    const u = lookProgram.uniforms;
    g.useProgram(lookProgram);
    gl.uniform1i(u.uState, pStateA.attachState(0));
    gl.uniform1i(u.uColor, pStateA.attachColor(1));
    gl.uniform1i(u.uVelocity, velocity.read.attach(2));
    gl.uniform2f(u.velTexel, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1f(u.dt, dt);
    gl.uniform1f(u.uTime, time);
    gl.uniform1f(u.uAspect, canvas.width / canvas.height);
    gl.uniform1f(u.uDrift, PARTICLE_DRIFT);
    gl.uniform1f(u.uFilament, filament(settings) ? 1 : 0);
    gl.uniform1i(u.uCount, PARTICLE_COUNT);
    gl.uniform1i(u.uSpawnStart, start);
    gl.uniform1i(u.uSpawnEnd, end);
    gl.uniform1i(u.uEmitterCount, batch.length);
    gl.uniform4fv(u['uEmitPos[0]'], emitPosArr);
    gl.uniform4fv(u['uEmitColor[0]'], emitColArr);
    g.blit(pStateB);
    const tmp = pStateA; pStateA = pStateB; pStateB = tmp;
  }

  function draw(dt: number, time: number): void {
    const settings = o.settings(), {velocity, field, ripple, cloudBuf} = sim.fields;
    const lookProgram = settings.preset === 'pop' && settings.ground === 'dark' ? progs.originalDraw : progs.pDraw;
    // Trace: yesterday's mote light persists, fades, and rides the water — light
    // tracers that bend with the current. trace 0 = a clean slate every frame.
    const trace = clamp(settings.trace, 0, 1);
    const persist = trace <= 0.001 ? 0.0 : lerp(0.80, 0.986, trace);
    const a = progs.advect.uniforms;
    g.useProgram(progs.advect);
    gl.uniform2f(a.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(a.uVelocity, velocity.read.attach(0));
    gl.uniform1i(a.uSource, cloudBuf.read.attach(1));
    gl.uniform2f(a.sourceTexel, cloudBuf.texelSizeX, cloudBuf.texelSizeY);
    gl.uniform1f(a.diffuse, trace > 0.001 ? (filament(settings) ? .012 : .10) : 0.0);
    gl.uniform1f(a.dt, dt);
    gl.uniform1f(a.dissipation, persist);
    g.blit(cloudBuf.write);
    // fresh motes on top of the persisted light
    gl.bindFramebuffer(gl.FRAMEBUFFER, cloudBuf.write.fbo);
    gl.viewport(0, 0, cloudBuf.width, cloudBuf.height);
    const u = lookProgram.uniforms;
    g.useProgram(lookProgram);
    gl.uniform1i(u.uState, pStateA.attachState(0));
    gl.uniform1i(u.uColor, pStateA.attachColor(1));
    gl.uniform2i(u.uTexSize, PARTICLE_TEX, PARTICLE_TEX);
    gl.uniform1i(u.uRipple, ripple.read.attach(2));
    gl.uniform1i(u.uField, field.read.attach(3));
    gl.uniform2f(u.uRippleTexel, ripple.texelSizeX, ripple.texelSizeY);
    gl.uniform1f(u.uTime, time);
    const devPerCss = cloudBuf.width / Math.max(1, viewportWidth());
    const submerged = settings.ground === 'pool';
    const glyph = !!settings.glyph && !submerged;
    gl.uniform1f(u.uSubmerged, submerged ? 1 : 0);
    gl.uniform1f(u.uFilament, filament(settings) ? 1 : 0);
    gl.uniform1i(u.uVelocity, velocity.read.attach(4));
    gl.uniform1f(u.uPointSize, (glyph ? 9.0 : 2.25) * devPerCss * (0.85 + settings.size * 0.25));
    gl.uniform1f(u.uGain, (glyph ? 0.9 : 0.6) * settings.cloud);
    gl.uniform1f(u.uGlyph, glyph ? 1 : 0);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    gl.bindVertexArray(progs.particleVAO);
    g.stats.draws++; gl.drawArrays(gl.POINTS, 0, PARTICLE_COUNT);
    gl.disable(gl.BLEND);
    gl.bindVertexArray(g.quadVAO);
    cloudBuf.swap();
  }

  return {emit, step, draw, get queued() { return emitQueue.length; }};
}
