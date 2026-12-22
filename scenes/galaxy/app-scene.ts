/* Galaxy: the instrument's own fluid light, on the page's playing surface (#light-canvas). A registry scene like the
   others (src/core/scene-registry.js: frame, noteOn, noteOff, setActive, dispose), with two things only it has:

   - It is made at boot, not when it first shows: main.js imports this module, and createGalaxy() takes the WebGL 2
     context, compiles every program and sizes the fields before anything else draws (no WebGL 2 or float targets is
     the recovery screen, as before). The registry entry adopts the canvas and returns this scene.
   - Its note light is a note-bus destination (`noteLight`), subscribed by main.js before the scene host's, so it
     hears every note whichever scene shows: the strike, the held note breathing light into the water every 70 ms, a
     swirl where the light lifts, a canvas drag as a current, an audio pulse's splash. While another scene shows the
     splats are skipped but the colour dealing, the sustain intervals and the swirl's random draws still run, exactly
     as they did (the smoke harness seeds Math.random; the order of draws is part of every scene's picture).

   It also draws the Pool ground when Pool is not a scene of its own (?sharedPool=0): the simple Pool view, with the
   toys of pool-ducks.js. */
import type {HeldNote, LightEvent, DragEvent, NoteDestination, PulseEvent, PulseNote} from '../../src/core/note-bus.js';
import {createGalaxyGL, type GLStats} from './gl.js';
import {createPrograms} from './programs.js';
import {createSimulation} from './simulation.js';
import {createParticles} from './particles.js';
import {createRender} from './render.js';
import {createWeather, type Weather} from './weather.js';
import {createInkDealer, noteBrightness, type HSV} from './looks.js';
import type {GalaxySettings, PoolDuckApi, PoolDucks} from './types.js';

export {PRESETS, COLOR_MODES} from './looks.js';
export {WEATHER_ORDER, WEATHER_LABELS} from './weather.js';
export type {GalaxySettings} from './types.js';

// Note-light envelope: attack flashes, sustain holds a steady core that
// breathes, release lets the light drift and decay with the trail fade.
// With the particle cloud carrying the visible substance, the smooth field is a
// soft underglow rather than the whole picture.
export const ONSET_LIGHT = 0.22;
export const SUSTAIN_LIGHT = 0.04;
export const SUSTAIN_MS = 70;

/** The scene contract (src/core/scene-registry.js). */
export interface GalaxyScene {
  frame(seconds: number): void;
  /** The picture governor's scale (src/core/scene-quality.ts): the playing surface's resolution follows. */
  setRenderScale?(scale: number): void;
  noteOn(note: unknown): void;
  noteOff(id: number): void;
  setActive(on: boolean): void;
  dispose(): void;
}
export interface Timers {
  setInterval(fn: () => void, ms: number): ReturnType<typeof setInterval>;
  clearInterval(id: ReturnType<typeof setInterval> | undefined): void;
  now(): number;
}
export interface GalaxyOptions {
  canvas: HTMLCanvasElement;
  /** Shows the recovery screen and throws. */
  fatal(message: string): never;
  /** main.js's live settings (read on every use: a setup that opens replaces the object). */
  settings(): GalaxySettings;
  /** False while another scene shows: it owns the visible effects. */
  showing(): boolean;
  /** This frame on the main loop's clock: now (the frame's timestamp, ms) and dt (s, at most 1/30; 0 on the first). */
  clock(): {now: number; dt: number};
  /** The held notes (the note bus's): dense chords on the cloud ground share their light. */
  held(): Map<number, unknown>;
  /** Galaxy draws the Pool ground (Pool is not a scene of its own: ?sharedPool=0). */
  poolView: boolean;
  /** The simple Pool view's toy loaded ('ready') or could not ('failed': main.js turns the toys off). */
  onDucks?(state: 'ready' | 'failed'): void;
  /** Default Math.random, looked up on each call. */
  random?(): number;
  timers?: Timers;
  /** The picture governor's scale (default 1: the surface's own resolution). */
  renderScale?(): number;
}
export interface Galaxy {
  readonly scene: GalaxyScene;
  /** The note bus destination 'galaxy'. */
  readonly noteLight: NoteDestination;
  /** Sizes the playing surface to its box, the scene's opening (every frame, whichever scene shows, and on resize). */
  resize(): void;
  readonly glStats: GLStats;
  readonly weather: Weather;
  /** The simple Pool view's toy for the current pet, loaded on first need. */
  ensureDucks(): void;
  /** The toy picked up at (x, y) on the simple Pool view, or null. */
  duckAt(x: number, y: number): PoolDucks | null;
}

export interface RestorableGalaxyOptions extends GalaxyOptions {
  /** The context was lost and the browser did not give it back in time (or Galaxy could not be rebuilt on it): the
      recovery screen, the last resort. */
  unrecoverable(): void;
  /** How long a lost context may take to come back (ms, default 5000). */
  giveUpMs?: number;
  /** Another healthy scene is carrying ordinary playback. Let this surface
      restore in the background until the renderer needs it again. */
  deferTimeout?(): boolean;
  /** Builds one Galaxy (default createGalaxy; tests hand in a stand-in). */
  make?(o: GalaxyOptions): Galaxy;
  setTimeout?(fn: () => void, ms: number): unknown;
  clearTimeout?(id: unknown): void;
}
export interface RestorableGalaxy extends Galaxy {
  /** Between webglcontextlost and Galaxy rebuilt on the restored context. */
  readonly lost: boolean;
  /** This surface's lost context is Galaxy's to recover (the recovery screen leaves it alone). */
  recovers(target: unknown): boolean;
}

/** Galaxy on the playing surface, surviving a lost WebGL context: while the context is lost it draws nothing (the loop
    and everything else carry on); when the browser restores it, Galaxy is built again on it (every program and field;
    the water starts fresh). If the context does not come back within giveUpMs, or Galaxy cannot be built on it, the
    recovery screen is the last resort. When an inactive surface may wait, its next frame restarts the deadline.
    The scene, note light and methods it hands out stay the same objects, so the
    scene host and the note bus keep them across a rebuild. A superseded Galaxy's held-note timers stop splatting
    (its showing() turns false). */
export function createRestorableGalaxy(o: RestorableGalaxyOptions): RestorableGalaxy {
  const make = o.make || createGalaxy, canvas = o.canvas, giveUpMs = o.giveUpMs ?? 5000;
  const later = o.setTimeout || ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const cancel = o.clearTimeout || ((id: unknown) => clearTimeout(id as ReturnType<typeof setTimeout>));
  let generation = 0, lost = false, timer: unknown = null, failed = false;
  // The picture governor's scale, kept here so a Galaxy rebuilt on a restored context draws at it too.
  let renderScale = 1;
  function build(): Galaxy {
    const mine = ++generation;
    return make({...o, showing: () => mine === generation && !lost && o.showing(), renderScale: () => renderScale});
  }
  let inner = build();
  function giveUp(): void {
    if (failed) return;
    failed = true;
    o.unrecoverable();
  }
  function armDeadline(): void {
    if (timer !== null || failed) return;
    timer = later(() => {
      timer = null;
      if (lost && !o.deferTimeout?.()) giveUp();
    }, giveUpMs);
  }
  canvas.addEventListener('webglcontextlost', event => {
    // Without preventDefault the browser never restores the context.
    event.preventDefault();
    lost = true;
    if (timer !== null) { cancel(timer); timer = null; }
    armDeadline();
  });
  canvas.addEventListener('webglcontextrestored', () => {
    if (!lost || failed) return;
    if (timer !== null) { cancel(timer); timer = null; }
    try { inner = build(); lost = false; } catch (_) { giveUp(); }
  });
  const scene: GalaxyScene = {
    // The host also draws this surface as a fallback. Arm on a real frame
    // request, even if the selected scene has a different name.
    frame(seconds) {
      if (lost) armDeadline();
      else inner.scene.frame(seconds);
    },
    noteOn(note) { inner.scene.noteOn(note); },
    noteOff(id) { inner.scene.noteOff(id); },
    setActive(on) { inner.scene.setActive(on); },
    dispose() { inner.scene.dispose(); },
    // The surface resizes to it now (its fields reallocate once the size settles, as for a window resize).
    setRenderScale(scale) { renderScale = Math.min(1, Math.max(.25, Number(scale) || 1)); if (!lost) inner.resize(); },
  };
  // The note light the note bus subscribes once: the same methods, always on the current Galaxy.
  const noteLight = {name: inner.noteLight.name} as NoteDestination & Record<string, unknown>;
  for (const key of Object.keys(inner.noteLight) as (keyof NoteDestination)[]) {
    if (typeof inner.noteLight[key] === 'function') {
      (noteLight as Record<string, unknown>)[key] = (...args: unknown[]) => (inner.noteLight[key] as (...a: unknown[]) => unknown)(...args);
    }
  }
  return {
    scene, noteLight,
    get weather() { return inner.weather; },
    resize() { if (!lost) inner.resize(); },
    get glStats() { return inner.glStats; },
    ensureDucks() { if (!lost) inner.ensureDucks(); },
    duckAt(x, y) { return lost ? null : inner.duckAt(x, y); },
    get lost() { return lost; },
    recovers: target => target === canvas && !failed,
  };
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;
const defaultTimers: Timers = {
  setInterval: (fn, ms) => setInterval(fn, ms), clearInterval: id => clearInterval(id), now: () => performance.now(),
};

interface GalaxyNote extends HeldNote { hsv?: HSV; intervalId?: ReturnType<typeof setInterval> }

export function createGalaxy(o: GalaxyOptions): Galaxy {
  const settings = o.settings, random = o.random || (() => Math.random()), timers = o.timers || defaultTimers;
  const {canvas} = o;
  const g = createGalaxyGL(canvas, o.fatal);
  let poolDucks: PoolDucks | null = null, duckLoading = false;
  const petCache: Record<string, PoolDucks> = {};

  // The quad, every program, the particles' state, then the fields at the surface's first size.
  g.setupQuad();
  const progs = createPrograms(g);
  // The surface is the scene's opening, not the window (instrument-frame.css; the split view moves it): the fields size
  // from its CSS box (read each frame: a box that changed reallocates once it settles), the motes and the cells by its width.
  const cssWidth = (): number => canvas.clientWidth || window.innerWidth;
  const viewport = () => ({width: cssWidth(), height: canvas.clientHeight || window.innerHeight, dpr: window.devicePixelRatio || 1});
  const simulation = createSimulation(g, progs, {settings, showing: o.showing, ducks: () => poolDucks, viewport, renderScale: o.renderScale});
  const particles = createParticles(g, progs, simulation, {settings, showing: o.showing, viewportWidth: cssWidth});
  simulation.resize();
  simulation.alloc();
  const render = createRender(g, progs, simulation, {settings, viewportWidth: cssWidth});
  const weather = createWeather({settings, aspect: () => canvas.width / canvas.height, random,
    splatRipple: simulation.splatRipple, splatVelocity: simulation.splatVelocity});
  const noteColorFor = createInkDealer(settings);
  const {splatLight, splatVelocity, splatRipple} = simulation;
  const emitParticles = particles.emit;

  function ensureDucks(): void {
    const s = settings();
    if (!o.poolView || !s.ducks || s.ground !== 'pool' || duckLoading) return;
    const kind = s.pet === 'ball' ? 'ball' : 'ducks';
    if (poolDucks && poolDucks.kind === kind) return;
    if (petCache[kind]) { poolDucks = petCache[kind]; return; }
    duckLoading = true;
    const api: PoolDuckApi = {kind, gl: g.gl, canvas, quadVAO: g.quadVAO, createProgram: g.createProgram, createDoubleFBO: g.createDoubleFBO,
      createFBO: g.createFBO, useProgram: g.useProgram, blit: g.blit};
    import('./pool-ducks.js').then(module => {
      const ducks = module.createPoolDucks(api);
      poolDucks = ducks;
      return ducks.load().then(() => ducks);
    }).then(ducks => { petCache[kind] = ducks; duckLoading = false; o.onDucks?.('ready'); }, () => {
      duckLoading = false; poolDucks = null; o.onDucks?.('failed');
    });
  }

  // Galaxy's frame: the water, its particles and the light on #light-canvas.
  function frame(): void {
    const clock = o.clock(), dt = clock.dt || 1 / 60, time = clock.now / 1000, s = settings();
    weather.tick(clock.now, dt);
    simulation.step(dt, time);
    if (s.ducks && s.ground === 'pool') { ensureDucks(); if (poolDucks) poolDucks.step(dt, time, simulation.fields.velocity); }
    particles.step(dt, time);
    particles.draw(dt, time);
    render(time);
    if (s.ducks && s.ground === 'pool' && poolDucks) poolDucks.render(time, simulation.fields.ripple, canvas.width / canvas.height, simulation.fields.cloudBuf.read);
  }

  // Galaxy's water: the strike, the held note breathing light into it while Galaxy shows, a swirl where the light
  // lifts; a canvas drag is a current; an audio pulse splashes.
  const noteLight: NoteDestination = {name: 'galaxy',
    lightOn(held: HeldNote, e: LightEvent): void {
      const note = held as GalaxyNote, s = settings();
      const midi = e.midi, velocity = e.velocity, x = note.x, y = note.y;
      const pick = noteColorFor(midi);
      const hsv = pick.hsv;
      const bright = noteBrightness(midi);
      let radius = (0.0035 + velocity * 0.002) * s.size;
      const filament = s.preset === 'filament' && s.ground === 'dark';
      const register = clamp((midi - 48) / 36, 0, 1);
      const axis = Math.atan2(y - .5, (x - .5) * canvas.width / canvas.height) + Math.PI / 2;
      if (filament) radius *= lerp(1.6, .55, register);

      // ignition: a bright flash of light plus a real strike into the water —
      // including the surface itself (a refraction ring spreads from the note)
      splatLight(x, y, hsv, ONSET_LIGHT * (0.22 + 1.28 * Math.pow(velocity, 1.6)) * (filament ? lerp(.65, .28, register) : 1) * bright, radius);
      if (filament) splatVelocity(x, y, Math.cos(axis) * (90 + velocity * 240), Math.sin(axis) * (90 + velocity * 240), radius * 2.2, 35 * velocity);
      else splatVelocity(x, y, 0, 0, radius * 2.2, 380 * (0.3 + velocity));
      splatRipple(x, y, 0.16 + velocity * 0.18, 0.0006 + velocity * 0.0004);
      // the strike throws a cloud of motes into the water
      emitParticles(x, y, (0.07 + velocity * 0.04) * (filament ? lerp(1.3, .6, register) : 1), (240 + velocity * 180) * (filament ? .5 : 1), pick.rgb);

      const start = timers.now();
      const id = timers.setInterval(() => {
        if (!o.showing()) return;
        const s2 = settings();
        const t = (timers.now() - start) / 1000;
        const breathe = 0.82 + 0.18 * Math.sin(t * 2 * Math.PI * 0.5);
        const settle = 0.4 + 0.6 * Math.exp(-t / 7);
        const travel = filament ? Math.min(.075, t * .012) : 0;
        const jx = clamp(x + Math.cos(axis) * travel + (random() - 0.5) * 0.012, 0, 1);
        const jy = clamp(y + Math.sin(axis) * travel + (random() - 0.5) * 0.012, 0, 1);
        // Dense held chords retain individual colors instead of filling the field with light.
        const density = s2.ground === 'cloud' ? 1 / Math.sqrt(Math.max(1, o.held().size)) : 1;
        splatLight(jx, jy, hsv, SUSTAIN_LIGHT * (0.22 + 1.28 * Math.pow(velocity, 1.3)) * (filament ? .42 : 1) * bright * breathe * density * (s2.ground === 'cloud' ? settle : 1), radius * 0.8);
        if (filament) splatVelocity(jx, jy, Math.cos(axis) * 14 * velocity, Math.sin(axis) * 14 * velocity, radius * 1.6, 4 * velocity);
        else splatVelocity(jx, jy, 0, 0, radius * 1.6, 26 * velocity * breathe * settle);
        emitParticles(jx, jy, (0.045 + velocity * 0.02) * (filament ? .5 : 1), 7 * breathe * density * (filament ? .6 : 1), pick.rgb);
      }, SUSTAIN_MS);
      note.hsv = hsv; note.intervalId = id;
    },
    lightOff(held: HeldNote): void {
      const note = held as GalaxyNote;
      timers.clearInterval(note.intervalId);
      // lifting the brush: a soft swirl where the light was
      splatVelocity(note.x, note.y, (random() - 0.5) * 60, (random() - 0.5) * 60, 0.008, 0);
    },
    // manipulating live water: the drag IS a current
    drag(e: DragEvent): void { splatVelocity(e.x, e.y, e.dx * 5200, e.dy * 5200, 0.0042, 0); },
    pulseOn(pulse: PulseNote, e: PulseEvent): void {
      const x = e.x, y = e.y, v = e.velocity;
      const pick = noteColorFor(48 + e.band * 4), radius = .004 * settings().size;
      splatLight(x, y, pick.hsv, ONSET_LIGHT * v, radius);
      splatVelocity(x, y, 0, 0, radius * 2, 230 * v);
      splatRipple(x, y, .22 * v, .0007);
      emitParticles(x, y, .06, 100 * v, pick.rgb);
      pulse.hsv = pick.hsv;
    }};

  // The registry adopts #light-canvas for this scene; the notes reach Galaxy through `noteLight`, not noteOn.
  const scene: GalaxyScene = {frame, noteOn() {}, noteOff() {}, setActive() {}, dispose() {}};

  return {
    scene, noteLight, weather,
    resize: () => simulation.resize(),
    get glStats() { return {...g.stats}; },
    ensureDucks,
    duckAt(x: number, y: number): PoolDucks | null {
      const s = settings();
      return s.ducks && s.ground === 'pool' && s.pet !== 'koi' && poolDucks && poolDucks.beginDrag(x, y) ? poolDucks : null;
    },
  };
}
