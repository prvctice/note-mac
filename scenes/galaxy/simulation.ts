/* Galaxy's water: the fluid and light fields with their size (the playing surface's), splats of velocity, light and
   surface ripple, and one simulation step (ambient stirrers, curl, vorticity, pressure, advection of velocity and
   light, the ripple waves). Moved from main.js unchanged. Splats are skipped while another scene shows. */
import type {DoubleFBO, FBO, GalaxyGL} from './gl.js';
import type {GalaxyPrograms} from './programs.js';
import type {GalaxySettings, PoolDucks} from './types.js';
import type {HSV} from './looks.js';

// ===== TUNING =====
export const SIM_RES = 192;             // velocity field resolution
export const DYE_RES = 1024;            // light field resolution
export const PRESSURE_ITERS = 18;
export const CURL_STRENGTH = 5;         // gentle swirl — masses, not smoke threads
export const VEL_DISSIPATION = 0.966;   // water calms gracefully
export const FIELD_DIFFUSE = 0.16;      // ink spreading into paper each step (airbrush softness)
export const DENSITY_CEIL = 2.5;        // HDR headroom; exposure + tonemap handle the top
export const DPR_CAP = 1.75;
export const RENDER_SCALE = 0.85;

export interface Fields {
  velocity: DoubleFBO; field: DoubleFBO; pressure: DoubleFBO; divergence: FBO; curlBuf: FBO; ripple: DoubleFBO;
  /** Double-buffered so mote light can persist and be advected (tracers). */
  cloudBuf: DoubleFBO;
  lightHalf: FBO; blurTmp: FBO; bloomBuf: FBO;
}
export interface Viewport { width: number; height: number; dpr: number }
export interface SimulationOptions {
  settings(): GalaxySettings;
  /** False while another scene shows: it owns the visible effects, so splats are skipped. */
  showing(): boolean;
  /** The simple Pool view's toys, when loaded (the ripple pass rocks the water under them). */
  ducks(): PoolDucks | null;
  viewport?(): Viewport;
  /** The picture governor's scale (0.25..1, default 1): multiplies the canvas's pixel ratio; at 1 it is exactly as before. */
  renderScale?(): number;
}
export interface Simulation {
  /** Valid after alloc(); replaced (not mutated) by a resize. */
  readonly fields: Fields;
  /** The first allocation, at boot (later ones follow resize()). */
  alloc(): void;
  /** Sizes the canvas to its viewport (the window unless given); a changed size reallocates the fields 150 ms after it settles. */
  resize(): void;
  splatVelocity(x: number, y: number, dx: number, dy: number, radius: number, radial?: number): void;
  splatRipple(x: number, y: number, amp: number, radius: number): void;
  splatLight(x: number, y: number, hsv: HSV, amount: number, radius: number): void;
  step(dt: number, time: number): void;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;
const windowViewport = (): Viewport => ({width: window.innerWidth, height: window.innerHeight, dpr: window.devicePixelRatio || 1});

export function createSimulation(g: GalaxyGL, progs: GalaxyPrograms, o: SimulationOptions): Simulation {
  const {gl, canvas} = g;
  const viewport = o.viewport || windowViewport;
  let fields: Fields | null = null;
  const f = (): Fields => fields as Fields;

  // ===== PROGRAMS & BUFFERS =====
  function alloc(): void {
    g.stats.allocs++;
    const hf = gl.HALF_FLOAT;
    const aspect = canvas.width / Math.max(1, canvas.height);
    const simH = SIM_RES, simW = Math.round(SIM_RES * aspect);
    const dyeW = Math.min(DYE_RES, Math.max(2, canvas.width));
    const dyeH = Math.round(dyeW / aspect);
    // The accumulated light and the mote tracers are the two a resize would
    // visibly erase — hold them back and copy them into the new pair. The rest
    // is rebuilt every frame (divergence, curl, the blur chain) or reconverges
    // within a few steps (pressure), so it starts blank.
    const old = fields;
    if (old) g.disposeFBOs([old.velocity, old.pressure, old.divergence, old.curlBuf, old.ripple, old.lightHalf, old.blurTmp, old.bloomBuf]);
    const velocity = g.createDoubleFBO(simW, simH, gl.RG16F, gl.RG, hf, gl.LINEAR);
    const field = g.createDoubleFBO(dyeW, dyeH, gl.RGBA16F, gl.RGBA, hf, gl.LINEAR);
    const pressure = g.createDoubleFBO(simW, simH, gl.R16F, gl.RED, hf, gl.NEAREST);
    const divergence = g.createFBO(simW, simH, gl.R16F, gl.RED, hf, gl.NEAREST);
    const curlBuf = g.createFBO(simW, simH, gl.R16F, gl.RED, hf, gl.NEAREST);
    const rw = Math.round(256 * aspect), rh2 = 256;
    const ripple = g.createDoubleFBO(rw, rh2, gl.RG16F, gl.RG, hf, gl.LINEAR);
    const cloudBuf = g.createDoubleFBO(dyeW, dyeH, gl.RGBA16F, gl.RGBA, hf, gl.LINEAR);
    const bw = Math.max(2, Math.round(dyeW / 2)), bh = Math.max(2, Math.round(dyeH / 2));
    const lightHalf = g.createFBO(bw, bh, gl.RGBA16F, gl.RGBA, hf, gl.LINEAR);
    const blurTmp = g.createFBO(bw, bh, gl.RGBA16F, gl.RGBA, hf, gl.LINEAR);
    const bloomBuf = g.createFBO(bw, bh, gl.RGBA16F, gl.RGBA, hf, gl.LINEAR);
    g.copyFBO(old && old.field.read, field.read);
    g.copyFBO(old && old.cloudBuf.read, cloudBuf.read);
    if (old) g.disposeFBOs([old.field, old.cloudBuf]);
    fields = {velocity, field, pressure, divergence, curlBuf, ripple, cloudBuf, lightHalf, blurTmp, bloomBuf};
  }

  let reallocTimer: ReturnType<typeof setTimeout> | null = null;
  function resize(): void {
    const v = viewport();
    const dpr = Math.min(v.dpr || 1, DPR_CAP) * RENDER_SCALE * (o.renderScale ? o.renderScale() : 1);
    const w = Math.max(2, Math.round(v.width * dpr));
    const h = Math.max(2, Math.round(v.height * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w; canvas.height = h;
      // A drag-resize walks through every intermediate size; reallocating at
      // each one thrashes the driver for frames nobody sees. Let it settle.
      // (Boot has no fields yet — the first alloc follows the first size.)
      if (!fields) return;
      if (reallocTimer) clearTimeout(reallocTimer);
      reallocTimer = setTimeout(() => { reallocTimer = null; alloc(); }, 150);
    }
  }

  // ===== SPLATS =====
  function correctRadius(r: number): number {
    const aspect = canvas.width / canvas.height;
    return aspect > 1 ? r : r / aspect;
  }
  function splatVelocity(x: number, y: number, dx: number, dy: number, radius: number, radial?: number): void {
    if (!o.showing()) return; // The shared scene owns these visible effects.
    const {velocity} = f(), u = progs.splat.uniforms;
    g.useProgram(progs.splat);
    gl.uniform1i(u.uTarget, velocity.read.attach(0));
    gl.uniform1f(u.aspectRatio, canvas.width / canvas.height);
    gl.uniform2f(u.point, x, y);
    gl.uniform3f(u.color, dx, dy, 0);
    gl.uniform1f(u.radius, correctRadius(radius));
    gl.uniform1f(u.radialStrength, radial || 0);
    gl.uniform1f(u.uDensityCeil, 0);
    gl.uniform1f(u.spray, 0);
    g.blit(velocity.write);
    velocity.swap();
  }
  // A strike on the water surface — pure refraction, no color.
  function splatRipple(x: number, y: number, amp: number, radius: number): void {
    if (!o.showing()) return; // The shared scene owns these visible effects.
    const settings = o.settings(), {ripple} = f(), u = progs.splat.uniforms;
    if (settings.ground === 'water' || settings.ground === 'pool') amp *= 0.24;
    if (settings.ground === 'pool') {
      const projection = 0.6 / Math.max(0.55, 1 - y * 0.38);
      x = (x - 0.5) * projection + 0.5;
      y *= projection;
      radius *= 0.36;
    }
    g.useProgram(progs.splat);
    gl.uniform1i(u.uTarget, ripple.read.attach(0));
    gl.uniform1f(u.aspectRatio, canvas.width / canvas.height);
    gl.uniform2f(u.point, x, y);
    gl.uniform3f(u.color, amp, 0, 0);
    gl.uniform1f(u.radius, correctRadius(radius));
    gl.uniform1f(u.radialStrength, 0);
    gl.uniform1f(u.uDensityCeil, 0);
    gl.uniform1f(u.spray, 0);
    g.blit(ripple.write);
    ripple.swap();
  }
  function splatLight(x: number, y: number, hsv: HSV, amount: number, radius: number): void {
    if (!o.showing()) return; // The shared scene owns these visible effects.
    const settings = o.settings(), {field} = f(), u = progs.splat.uniforms;
    const ang = hsv.h * Math.PI * 2;
    g.useProgram(progs.splat);
    gl.uniform1i(u.uTarget, field.read.attach(0));
    gl.uniform1f(u.aspectRatio, canvas.width / canvas.height);
    gl.uniform2f(u.point, x, y);
    gl.uniform3f(u.color, Math.sin(ang) * hsv.s * amount, Math.cos(ang) * hsv.s * amount, amount);
    gl.uniform1f(u.radius, correctRadius(radius));
    gl.uniform1f(u.radialStrength, 0);
    gl.uniform1f(u.uDensityCeil, DENSITY_CEIL);
    gl.uniform1f(u.spray, settings.print > 0.001 ? 0.35 + settings.print * 0.5 : 0);
    g.blit(field.write);
    field.swap();
  }

  // ===== SIMULATION STEP =====
  let waveAccumulator = 0;
  function step(dt: number, time: number): void {
    const settings = o.settings();
    // ambient drift: two slow orbiting stirrers keep the water alive
    const t = time * 0.13;
    const d = settings.drift * 16;
    if (d > 0.01) {
      splatVelocity(0.5 + 0.34 * Math.cos(t), 0.55 + 0.22 * Math.sin(t * 1.31), -Math.sin(t) * d, Math.cos(t) * d, 0.012, 0);
      splatVelocity(0.5 + 0.30 * Math.cos(-t * 0.77 + 2.1), 0.45 + 0.26 * Math.sin(-t * 0.61 + 1.2), Math.sin(t * 0.9) * d * 0.7, -Math.cos(t * 0.8) * d * 0.7, 0.014, 0);
    }
    const {velocity, field, pressure, divergence, curlBuf, ripple} = f();

    g.useProgram(progs.curl);
    gl.uniform2f(progs.curl.uniforms.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(progs.curl.uniforms.uVelocity, velocity.read.attach(0));
    g.blit(curlBuf);

    g.useProgram(progs.vorticity);
    gl.uniform2f(progs.vorticity.uniforms.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(progs.vorticity.uniforms.uVelocity, velocity.read.attach(0));
    gl.uniform1i(progs.vorticity.uniforms.uCurl, curlBuf.attach(1));
    gl.uniform1f(progs.vorticity.uniforms.curl, CURL_STRENGTH);
    gl.uniform1f(progs.vorticity.uniforms.dt, dt);
    g.blit(velocity.write);
    velocity.swap();

    g.useProgram(progs.divergence);
    gl.uniform2f(progs.divergence.uniforms.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(progs.divergence.uniforms.uVelocity, velocity.read.attach(0));
    g.blit(divergence);

    g.useProgram(progs.pressure);
    gl.uniform2f(progs.pressure.uniforms.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(progs.pressure.uniforms.uDivergence, divergence.attach(0));
    for (let i = 0; i < PRESSURE_ITERS; i++) {
      gl.uniform1i(progs.pressure.uniforms.uPressure, pressure.read.attach(1));
      g.blit(pressure.write);
      pressure.swap();
    }

    g.useProgram(progs.gradSub);
    gl.uniform2f(progs.gradSub.uniforms.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(progs.gradSub.uniforms.uPressure, pressure.read.attach(0));
    gl.uniform1i(progs.gradSub.uniforms.uVelocity, velocity.read.attach(1));
    g.blit(velocity.write);
    velocity.swap();

    const a = progs.advect.uniforms;
    g.useProgram(progs.advect);
    gl.uniform2f(a.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(a.uVelocity, velocity.read.attach(0));
    gl.uniform1i(a.uSource, velocity.read.attach(0));
    gl.uniform2f(a.sourceTexel, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1f(a.diffuse, 0.0);
    gl.uniform1f(a.dt, dt);
    gl.uniform1f(a.dissipation, VEL_DISSIPATION);
    g.blit(velocity.write);
    velocity.swap();

    // light rides the water; trails setting = how long the exposure holds
    const fade = lerp(0.96, 0.996, clamp(settings.trails, 0, 1));
    g.useProgram(progs.advect);
    gl.uniform2f(a.texelSize, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(a.uVelocity, velocity.read.attach(0));
    gl.uniform1i(a.uSource, field.read.attach(1));
    gl.uniform2f(a.sourceTexel, field.texelSizeX, field.texelSizeY);
    gl.uniform1f(a.diffuse, settings.preset === 'filament' && settings.ground === 'dark' ? .045 : FIELD_DIFFUSE);
    gl.uniform1f(a.dt, dt);
    gl.uniform1f(a.dissipation, fade);
    g.blit(field.write);
    field.swap();

    // A fixed 60 Hz wave clock makes water speed independent of display refresh.
    // Preserve the original wave response on the approved Night/Pop look.
    const coupled = settings.ground === 'water' || settings.ground === 'pool';
    waveAccumulator = coupled ? Math.min(waveAccumulator + dt, 4 / 60) : 0;
    const waveSteps = coupled ? Math.floor((waveAccumulator + 1e-8) * 60) : 1;
    if (coupled) waveAccumulator = Math.max(0, waveAccumulator - waveSteps / 60);
    const r = progs.ripple.uniforms;
    g.useProgram(progs.ripple);
    gl.uniform2f(r.texelSize, ripple.texelSizeX, ripple.texelSizeY);
    gl.uniform2f(r.velocityTexel, velocity.texelSizeX, velocity.texelSizeY);
    gl.uniform1i(r.uVelocity, velocity.read.attach(1));
    gl.uniform1f(r.uPool, settings.ground === 'pool' ? 1 : 0);
    gl.uniform1f(r.uCoupled, coupled ? 1 : 0);
    const ducks = o.ducks();
    const duckState = settings.ducks && settings.pet !== 'koi' && settings.ground === 'pool' && ducks && ducks.surfaceState;
    gl.uniform1f(r.uDucks, duckState ? 1 : 0);
    gl.uniform1f(r.uWaveTime, time);
    gl.uniform1i(r.uDuckState, (duckState || velocity.read).attach(2));
    for (let waveStep = 0; waveStep < waveSteps; waveStep++) {
      gl.uniform1i(r.uRipple, ripple.read.attach(0));
      g.blit(ripple.write);
      ripple.swap();
    }
  }

  return {get fields() { return f(); }, alloc, resize, splatVelocity, splatRipple, splatLight, step};
}
