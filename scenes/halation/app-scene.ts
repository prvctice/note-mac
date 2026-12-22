/* Halation. The scene clock moves the glass and foil while a separate
   clock saves the softer opening for the first sound, even after a wait. */
import type {SceneRegistryLoadHost, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {filmStage} from '../../src/core/film.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {fitSurface} from '../gl/surface.js';
import {HalationResponse} from './response.js';
import {renderer} from './renderer.js';

interface Settings {halationHeat?: number; halationLights?: string}

export function create(host: SceneRegistryLoadHost, outputLevel: () => number = () => 0, seed = 1925): SceneRegistryScene {
  const {canvas} = host;
  const music = new HalationResponse();
  const urls = {
    foil: new URL('./lightmaps/folds.jpg', import.meta.url),
    rays: new URL('./lightmaps/corona.jpg', import.meta.url),
    prism: new URL('./lightmaps/spectrum.jpg', import.meta.url),
    silver: new URL('./lightmaps/mercury.jpg', import.meta.url),
    spray: new URL('./lightmaps/mist.jpg', import.meta.url)
  };
  const lights: Record<string, HTMLImageElement> = {};
  const loaded = Object.entries(urls).map(([key, url]) => {
    const image = new Image();
    lights[key] = image;
    image.src = url.href;
    return image.decode();
  });
  let context: GLContext | null = null;
  let lens: ReturnType<typeof renderer> | undefined;
  let active = false, disposed = false, playing = false;
  let time = 0, elapsed = 0, printed = 0;

  function build() {
    if (disposed || host.signal?.aborted) return;
    context?.dispose();
    lens = undefined;
    context = createGLContext(canvas, {onRestored: host.contexts === 'replace' ? undefined : build});
    if (!context) throw Error('Halation needs WebGL 2.');
    try {
      lens = renderer(context, lights, seed);
    } catch (error) {
      context.dispose();
      throw error;
    }
  }

  return {
    ready: Promise.all(loaded).then(build),
    setActive(on) {
      active = on && !disposed;
      canvas.style.display = active ? 'block' : 'none';
      if (!active) {
        music.clear();
        lens?.reset();
        playing = false;
        elapsed = 0;
      }
    },
    noteOn(note) { if (active) music.on(note); },
    noteOff(midi) { music.off(midi); },
    filmFrame: () => printed,
    frame(seconds) {
      if (!active || !lens || context?.lost) return;
      fitSurface(canvas, {cap: 2, maxMegapixels: 2.4, scale: host.quality.scale});
      const dt = Number.isFinite(seconds) ? Math.min(.1, Math.max(0, seconds)) : 0;
      const settings = host.settings() as Settings | null;
      const mode = settings?.halationLights ?? 'shuffle';
      const heat = settings?.halationHeat ?? 1;
      const level = filmStage()?.active ? 0 : outputLevel();
      music.step(dt, level);
      time += dt;
      playing ||= music.kick > .01 || music.glint > .01 || level > .02;
      lens.draw(time, dt, elapsed, music, mode, heat);
      if (playing) elapsed += dt;
      printed++;
    },
    stats: {
      gl: () => context?.counts(), lights: () => lens?.weights(),
      strike: () => music.strike, glow: () => music.glow, hits: () => music.hit,
      seconds: () => time, elapsed: () => elapsed
    },
    dispose() {
      active = false;
      disposed = true;
      music.clear();
      lens = undefined;
      context?.dispose();
    }
  };
}
