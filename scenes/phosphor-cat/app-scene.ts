/* Whiskers: a cat too close to the glass, on a black and white screen of light spots. head.ts works out the cat, one
   tone for each spot; screen.ts lights the spots with three beams, which is where the color around a note comes from;
   cat.ts is how it behaves and play.ts what the notes do. No photograph, drawing or footage is involved. */
import type {SceneRegistryLoadHost, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {createProgram, type UniformValue} from '../gl/program.js';
import {fitSurface} from '../gl/surface.js';
import {bindTarget, createFullscreen, createPingPong, createTarget, FULLSCREEN_VERTEX, rgba8Nearest, type Target} from '../gl/targets.js';
import {HEAD} from './head.js';
import {FILM, GLOW, PANEL, SCATTER} from './screen.js';
import {HIGH} from './letters.js';
import {MOST, Play, SHEET, viewOf} from './play.js';

/* How long each beam's light stays: red is gone by the next frame, green and blue trail behind a quick eye. */
const TRAILS = [.022, .042, .050];
/* Pixels of the cat for each spot of the screen. */
const FINE = 2.4;

function renderer(ctx: GLContext) {
  const {gl, canvas} = ctx;
  if (!gl.getExtension('EXT_color_buffer_float') && !gl.getExtension('EXT_color_buffer_half_float')) throw Error('Whiskers needs a deeper picture buffer than this browser has.');
  gl.disable(gl.DITHER);
  const screen = createFullscreen(ctx);
  const pass = (name: string, source: string) => {
    const program = createProgram(ctx, 'phosphor-cat.' + name, FULLSCREEN_VERTEX, source);
    return (to: Target | null, values: Record<string, UniformValue>) => {
      bindTarget(gl, to, canvas);
      program.use();
      for (const [key, value] of Object.entries(values)) program.set(key, value);
      screen.draw();
    };
  };
  const cat = pass('cat', HEAD), trail = pass('trail', GLOW), panel = pass('panel', PANEL), scatter = pass('scatter', SCATTER), film = pass('film', FILM);
  const deep = {...rgba8Nearest(gl), internalFormat: gl.RGBA16F, type: gl.HALF_FLOAT, filter: gl.LINEAR};
  const tone = createTarget(ctx, 1, 1, deep), glow = createPingPong(ctx, 1, 1, deep);
  const picture = createTarget(ctx, 1, 1, deep), near = createTarget(ctx, 1, 1, deep), far = createTarget(ctx, 1, 1, deep);
  const letters = ctx.createTexture();
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.bindTexture(gl.TEXTURE_2D, letters);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, SHEET * MOST, HIGH, 0, gl.RED, gl.UNSIGNED_BYTE, new Uint8Array(SHEET * MOST * HIGH));
  for (const side of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, side, gl.NEAREST);
  for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE);
  let fresh = true;

  return {
    /** The next picture has nothing to trail from. */
    reset() { fresh = true; },
    paint(play: Play, seconds: number) {
      const {view, pose, time} = play, {width, height, pitch} = view, k = FINE / pitch;
      const size = [Math.round(width * k), Math.round(height * k)] as const;
      tone.resize(...size);
      if (glow.resize(...size)) fresh = true;
      picture.resize(width, height);
      near.resize(Math.round(width / 4), Math.round(height / 4));
      far.resize(Math.round(width / 16), Math.round(height / 16));
      if (play.written) {
        play.written = false;
        gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, letters);
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, SHEET * MOST, HIGH, gl.RED, gl.UNSIGNED_BYTE, play.sheet);
      }
      play.write();
      cat(tone, {frame: view.frame, aim: view.aim, turn: [pose.yaw, pose.pitch, pose.roll], shift: pose.shift, gaze: pose.gaze, open: pose.open, pupil: pose.pupil,
        ears: pose.ears, sniff: pose.sniff, jaw: pose.jaw, whisker: pose.whiskers, touch: play.touch});
      trail(glow.write, {tone: tone.bind(0), last: glow.read.bind(1), keep: TRAILS.map(tau => fresh ? 0 : Math.exp(-seconds / tau))});
      glow.swap(); fresh = false;
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, letters);
      panel(picture, {tone: glow.read.bind(0), names: 1, surface: [width, height], pitch, tick: Math.floor(time * 24) % 997,
        slots: play.slots, states: play.states, pulls: play.pulls, stain: play.stain});
      scatter(near, {picture: picture.bind(0), stride: [2.5, 2.5]});
      scatter(far, {picture: near.bind(0), stride: [7, 7]});
      film(null, {picture: picture.bind(0), near: near.bind(1), far: far.bind(2), tick: Math.floor(time * 60) % 997});
    }
  };
}

export function create(host: SceneRegistryLoadHost): SceneRegistryScene {
  const {canvas} = host, play = new Play();
  let context: GLContext | null = null;
  let draw: ReturnType<typeof renderer> | undefined;
  let active = false, disposed = false;

  function build() {
    if (disposed || host.signal?.aborted) return;
    context?.dispose();
    draw = undefined;
    context = createGLContext(canvas, {onRestored: host.contexts === 'replace' ? undefined : build});
    if (!context) throw Error('Whiskers needs WebGL 2.');
    try {
      draw = renderer(context);
      play.written = true;
    } catch (error) {
      context.dispose();
      throw error;
    }
  }
  function fit() {
    const {width, height} = fitSurface(canvas, {cap: 2, maxMegapixels: 5.2, scale: host.quality.scale});
    if (play.view.width !== width || play.view.height !== height) play.view = viewOf(width, height);
  }

  build();
  return {
    ready: Promise.resolve(),
    setActive(on) {
      const was = active;
      active = on && !disposed;
      canvas.style.display = active ? 'block' : 'none';
      if (was && !active) { play.clear(); draw?.reset(); }
    },
    noteOn(note) { if (active) { fit(); play.on(note); } },
    noteOff(id) { play.off(id); },
    frame(seconds) {
      if (!active || !draw || context?.lost) return;
      fit();
      const elapsed = Number.isFinite(seconds) ? Math.min(.1, Math.max(0, seconds)) : 0, steps = Math.ceil(elapsed * 60 - 1e-6);
      for (let i = 0; i < steps; i++) play.step(elapsed / steps);
      draw.paint(play, elapsed);
    },
    stats: {
      gl: () => context?.counts(), names: () => play.names.map(n => n.midi), pose: () => play.pose, asleep: () => play.cat.sleep
    },
    dispose() {
      active = false;
      disposed = true;
      draw = undefined;
      context?.dispose();
    }
  };
}
