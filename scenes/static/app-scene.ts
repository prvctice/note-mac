/* Static. A moving color signal distributed among independent phosphors.
   The fluid and the particle state advance on NOTE's scene clock. */
import type {SceneRegistryLoadHost, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {filmStage} from '../../src/core/film.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {createProgram, type Program} from '../gl/program.js';
import {fitSurface} from '../gl/surface.js';
import {bindTarget, createFullscreen, createTarget, createPingPong, FULLSCREEN_VERTEX, rgba8Nearest} from '../gl/targets.js';
import {StaticResponse} from './response.js';
import * as Tube from '../gl/analog.js';
import * as S from './shaders.js';

const WIDTH = 448, HEIGHT = 272;
const SLOTS = ['xy', 'zSpeed', 'velocity', 'pigment'] as const;

// Each bank writes the whole simulation in one pass. Draw buffers are
// part of the framebuffer's state and remain bound to that bank only.
function bank(ctx: GLContext) {
  const {gl} = ctx;
  const planes = SLOTS.map(() => createTarget(ctx, WIDTH, HEIGHT));
  const first = planes[0];
  gl.bindFramebuffer(gl.FRAMEBUFFER, first.framebuffer);
  const attachments = planes.map(({texture}, i) => {
    const which = gl.COLOR_ATTACHMENT0 + i;
    if (i) gl.framebufferTexture2D(gl.FRAMEBUFFER, which, gl.TEXTURE_2D, texture, 0);
    return which;
  });
  gl.drawBuffers(attachments);
  if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE)
    throw Error('Static particle buffers are unavailable.');
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  return {
    target: first,
    bind(program: Program) {
      SLOTS.forEach((key, i) => program.set(key, planes[i].bind(i)));
    }
  };
}

function renderer(ctx: GLContext) {
  const {gl, canvas} = ctx;
  // Preserve the exact bytes of packed coordinates in the simulation passes.
  gl.disable(gl.DITHER);
  const screen = createFullscreen(ctx);
  const points = ctx.createVertexArray();
  const pass = (key: string, shader: string) => createProgram(ctx, 'static.' + key, FULLSCREEN_VERTEX, shader);
  const flow = pass('advection', S.CURRENT), divergence = pass('divergence', S.DIVERGENCE);
  const pressure = pass('pressure', S.PRESSURE), project = pass('projection', S.PROJECT);
  const carry = pass('transport', S.TRANSPORT);
  const integrate = pass('particles', S.PARTICLES);
  const splat = createProgram(ctx, 'static.phosphors', S.DOTS, S.APERTURE);
  const pickup = pass('pickup', Tube.PICKUP);
  const levels = pass('levels', Tube.LEVELS), receive = pass('signal', Tube.RECEIVE);
  const encode = pass('encode', Tube.COMPOSITE), decode = pass('decode', Tube.DECODE);
  const diffuse = pass('diffusion', S.DIFFUSE), print = pass('glass', S.PRINT);
  const linear = {...rgba8Nearest(gl), filter: gl.LINEAR};
  const current = createTarget(ctx, 144, 96, linear);
  const pigmentFlow = createPingPong(ctx, 256, 160, linear);
  const advected = createTarget(ctx, 144, 96, linear);
  const solve = createPingPong(ctx, 144, 96);
  const image = createTarget(ctx, 1, 1, linear);
  const storage = createPingPong(ctx, 1, 1, linear);
  const lines = createTarget(ctx, 1, 1, linear);
  const composite = createTarget(ctx, 1, 1);
  const decoded = createTarget(ctx, 1, 1, linear);
  const signal = createPingPong(ctx, 1, 1, linear);
  let fresh = true;
  const soft = createTarget(ctx, 1, 1, linear);
  const haze = createTarget(ctx, 1, 1, linear);
  const halo = createTarget(ctx, 1, 1, linear);
  let read = bank(ctx), write = bank(ctx), first = true;

  function advance(m: StaticResponse, dt: number) {
    const aspect = Math.max(.4, Math.min(2.8, canvas.width / canvas.height));
    for (const step of [flow, integrate]) {
      step.use();
      step.set('time', m.time);
      step.set('dt', dt);
      step.set('light', m.light);
      step.set('kick', m.impact);
      step.set('aspect', aspect);
      step.set('first', first ? 1 : 0);
    }
    bindTarget(gl, advected, canvas);
    flow.use();
    flow.set('scan', m.scan);
    flow.set('previous', current.bind(0));
    flow.set('count', m.count);
    flow.set('notes', m.field);
    flow.set('jets', m.jets);
    screen.draw();

    bindTarget(gl, solve.write, canvas);
    divergence.use();
    divergence.set('field', advected.bind(0));
    screen.draw();
    solve.swap();
    pressure.use();
    for (let i = 0; i < 8; i++) {
      bindTarget(gl, solve.write, canvas);
      pressure.set('previous', solve.read.bind(0));
      screen.draw();
      solve.swap();
    }
    bindTarget(gl, current, canvas);
    project.use();
    project.set('field', advected.bind(0));
    project.set('pressure', solve.read.bind(1));
    screen.draw();

    // Carry the dye with the projected fluid before the individual
    // phosphors sample it. Particle and camera transforms stay separate.
    bindTarget(gl, pigmentFlow.write, canvas);
    carry.use();
    carry.set('previous', pigmentFlow.read.bind(0));
    carry.set('current', current.bind(1));
    carry.set('dt', dt);
    carry.set('aspect', aspect);
    carry.set('first', first ? 1 : 0);
    carry.set('drift', m.drift);
    carry.set('bleed', m.bleed);
    screen.draw();
    pigmentFlow.swap();

    bindTarget(gl, write.target, canvas);
    integrate.use();
    read.bind(integrate);
    integrate.set('bands', m.bands);
    integrate.set('sources', m.sources);
    integrate.set('grain', m.grain);
    integrate.set('form', m.form);
    integrate.set('overload', m.overload);
    integrate.set('current', current.bind(4));
    integrate.set('transport', pigmentFlow.read.bind(5));
    integrate.set('drift', m.drift);
    screen.draw();
    [read, write] = [write, read];
    first = false;
  }

  function resizeTube(samples: number, linesCount: number) {
    storage.resize(samples, linesCount);
    lines.resize(1, linesCount);
    composite.resize(samples, linesCount);
    decoded.resize(samples, linesCount);
  }

  function resizePicture(width: number, height: number) {
    if (image.width === width && image.height === height) return;
    image.resize(width, height);
    signal.resize(width, height);
    fresh = true;
    soft.resize(Math.ceil(width / 3), Math.ceil(height / 3));
    haze.resize(Math.ceil(width / 9), Math.ceil(height / 9));
    halo.resize(Math.ceil(width / 23), Math.ceil(height / 23));
  }

  function paint(m: StaticResponse, seconds: number) {
    const {width, height} = canvas;
    resizePicture(width, height);
    if (fresh) resizeTube(Tube.SAMPLES, Tube.LINES);
    bindTarget(gl, image, canvas);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    splat.use();
    read.bind(splat);
    splat.set('time', m.time);
    splat.set('surface', [width, height]);
    splat.set('kick', m.impact);
    splat.set('bloom', m.bloom + .27 * (1 - m.bleed));
    splat.set('push', m.push);
    splat.set('overload', m.overload);
    splat.set('drift', m.drift);
    splat.set('bleed', m.bleed);
    splat.set('transport', pigmentFlow.read.bind(4));
    splat.set('light', m.light);
    gl.bindVertexArray(points);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    gl.drawArrays(gl.POINTS, 0, WIDTH * HEIGHT);
    gl.disable(gl.BLEND);

    bindTarget(gl, storage.write, canvas);
    pickup.use();
    pickup.set('first', fresh ? 1 : 0);
    pickup.set('previous', storage.read.bind(1));
    pickup.set('dots', image.bind(0));
    pickup.set('overload', m.overload);
    pickup.set('dt', seconds);
    screen.draw();
    storage.swap();

    bindTarget(gl, lines, canvas);
    levels.use();
    levels.set('time', m.time);
    levels.set('dots', storage.read.bind(0));
    levels.set('overload', m.overload);
    levels.set('drive', m.drive);
    screen.draw();

    bindTarget(gl, composite, canvas);
    encode.use();
    encode.set('dots', storage.read.bind(0));
    encode.set('overload', m.overload);
    encode.set('lines', lines.bind(1));
    encode.set('time', m.time);
    encode.set('drive', m.drive);
    screen.draw();

    bindTarget(gl, decoded, canvas);
    decode.use();
    decode.set('composite', composite.bind(0));
    decode.set('time', m.time);
    screen.draw();

    bindTarget(gl, signal.write, canvas);
    receive.use();
    receive.set('dots', image.bind(0));
    receive.set('lines', lines.bind(1));
    receive.set('previous', signal.read.bind(2));
    receive.set('first', fresh ? 1 : 0);
    receive.set('decoded', decoded.bind(3));
    receive.set('motion', current.bind(4));
    receive.set('bias', m.bias);
    receive.set('highlight', m.highlight);
    receive.set('drive', m.drive);
    receive.set('dt', seconds);
    receive.set('energy', m.overload);
    screen.draw();
    signal.swap();
    fresh = false;

    diffuse.use();
    bindTarget(gl, soft, canvas);
    diffuse.set('picture', signal.read.bind(0));
    diffuse.set('stride', [2.5, 1.45]);
    screen.draw();
    bindTarget(gl, haze, canvas);
    diffuse.set('picture', soft.bind(0));
    diffuse.set('stride', [3.6, 2.47]);
    screen.draw();
    bindTarget(gl, halo, canvas);
    diffuse.set('picture', haze.bind(0));
    diffuse.set('stride', [3.3, 2.55]);
    screen.draw();
    bindTarget(gl, null, canvas);
    print.use();
    print.set('bleed', m.bleed);
    print.set('energy', m.overload);
    print.set('accents', m.reactions);
    print.set('signal', signal.read.bind(0));
    print.set('kick', m.impact + .47 * (1 - m.bleed));
    print.set('drive', m.drive);
    print.set('light', .8 + .2 * m.light);
    print.set('scatter', soft.bind(1));
    print.set('glow', haze.bind(2));
    print.set('halo', halo.bind(3));
    screen.draw();
  }

  return {
    advance, paint,
    reset() {
      first = fresh = true;
      // The first pickup and receiver after a reset both ignore their history.
      if (ctx.lost) return;
      resizePicture(1, 1);
      resizeTube(1, 1);
    }
  };
}

export function create(host: SceneRegistryLoadHost, outputLevel: () => number = () => 0): SceneRegistryScene {
  const {canvas} = host;
  const music = new StaticResponse();
  let context: GLContext | null = null;
  let draw: ReturnType<typeof renderer> | undefined;
  let active = false, disposed = false, printed = 0;

  function build() {
    if (disposed || host.signal?.aborted) return;
    context?.dispose();
    draw = undefined;
    context = createGLContext(canvas, {onRestored: host.contexts === 'replace' ? undefined : build});
    if (!context) throw Error('Static needs WebGL 2.');
    try {
      draw = renderer(context);
    } catch (error) {
      context.dispose();
      throw error;
    }
  }

  build();
  return {
    ready: Promise.resolve(),
    setActive(on) {
      active = on && !disposed;
      canvas.style.display = active ? 'block' : 'none';
      if (!active) { music.clear(); draw?.reset(); }
    },
    noteOn(note) { if (active) music.on(note); },
    noteOff(id) { music.off(id); },
    filmFrame: () => printed,
    frame(seconds) {
      if (!active || !draw || context?.lost) return;
      fitSurface(canvas, {cap: 2, maxMegapixels: 2.4, scale: host.quality.scale});
      const elapsed = Number.isFinite(seconds) ? Math.min(.1, Math.max(0, seconds)) : 0;
      const steps = Math.max(1, Math.ceil(elapsed * 60 - 1e-7));
      const dt = elapsed / steps;
      const level = filmStage()?.active ? 0 : outputLevel();
      for (let i = 0; i < steps; i++) {
        music.step(dt, level);
        draw.advance(music, dt);
      }
      draw.paint(music, elapsed);
      printed++;
    },
    stats: {
      particles: () => WIDTH * HEIGHT, gl: () => context?.counts(),
      light: () => music.light, strokes: () => music.count,
      palette: () => music.palette, grain: () => Array.from(music.grain), form: () => Array.from(music.form), overload: () => music.overload,
      drift: () => music.drift, bleed: () => music.bleed, push: () => music.push
    },
    dispose() {
      active = false;
      disposed = true;
      draw = undefined;
      context?.dispose();
    }
  };
}
