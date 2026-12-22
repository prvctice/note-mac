// WebGL working storage and re-entry. Real renderers, muted headless Chrome. Shimmer draws a generated picture through
// its live source, so no footage is needed.
// node tests/picture-warm-scenes.mjs [--trace] after npm run build:ts
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {launch} from './lib/browser.mjs';

const root = fileURLToPath(new URL('../', import.meta.url)).replace(/\/$/, '');
// Allow for Shimmer's fixed sample readback and Static's particle simulation.
const hiddenLimit = {shimmer: 256 * 1024, halation: 1024, static: 5 * 1024 * 1024, 'night-passage': 1024};

// Runs in the browser. Count the actual empty render target allocations requested by the scene.
// This excludes the canvas, source media, mipmaps, and driver overhead. GPU residency is driver-dependent.
async function exercise(id) {
  const {create} = await import('/scenes/' + id + '/app-scene.js');
  const canvas = document.createElement('canvas');
  document.body.replaceChildren(canvas);
  const textures = new Map();
  let writes = 0, gl;
  const context = canvas.getContext.bind(canvas);
  canvas.getContext = (...args) => {
    const g = context(...args);
    if (g && !gl && args[0] === 'webgl2') {
      gl = g;
      const image = g.texImage2D.bind(g), remove = g.deleteTexture.bind(g);
      g.texImage2D = (...a) => {
        if (a[0] === g.TEXTURE_2D && a[1] === 0 && a.length === 9 && a[8] === null) {
          const bytes = a[2] === g.RGBA32F ? 16 : a[2] === g.RGBA16F ? 8 : 4;
          textures.set(g.getParameter(g.TEXTURE_BINDING_2D), bytes * a[3] * a[4]);
          writes++;
        }
        return image(...a);
      };
      g.deleteTexture = t => { textures.delete(t); remove(t); };
    }
    return g;
  };
  const bytes = () => [...textures.values()].reduce((a, b) => a + b, 0);
  const settings = () => ({});
  const host = {canvas, settings, quality: {scale: 1}, signal: new AbortController().signal};
  const passage = id === 'night-passage';
  // A camera stand-in fed by a generated canvas, repainted for every frame.
  const picture = document.createElement('canvas');
  picture.width = 96; picture.height = 54;
  const paint = picture.getContext('2d');
  const feed = {video: picture, frames: 0};
  const camera = {feed, mirror: false, frameScale: 1, setActive() {}, stop() {}, sourceId: 'fixture'};
  const repaint = () => {
    feed.frames++;
    paint.fillStyle = '#203050';
    paint.fillRect(0, 0, 96, 54);
    paint.fillStyle = 'hsl(' + feed.frames * 37 + ' 85% 60%)';
    paint.fillRect(feed.frames % 48, 8, 40, 32);
  };
  const scene = passage ? create(canvas, settings) : id === 'shimmer'
    ? create(host, {camera, syncAnalysis: true}) : create(host);
  const cycles = [], frames = [];
  try {
    await scene.ready;
    for (const width of [1280, 1280, 512]) {
      const height = width * 9 / 16;
      canvas.style.width = width + 'px';
      canvas.style.height = height + 'px';
      scene.setActive(true);
      let allocations, previous;
      for (let i = 0; i < 4; i++) {
        if (i === 1) {
          if (passage) scene.noteOn(59, .82);
          else scene.noteOn({midi: 59, vel: .82});
        }
        if (i === 3) scene.noteOff(59);
        // Stay inside each 24fps exposure, including after a fractional time step.
        const dt = 1 / 24 + 1e-7;
        if (id === 'shimmer') repaint();
        scene.frame(dt);
        // Three allocates the two history targets on their first separate uses.
        if (i <= 1) allocations = writes;
        if (writes !== allocations) throw Error(id + ' reallocated a target during steady playback');
        if (canvas.width !== width || canvas.height !== height) throw Error(id + ' changed the drawing surface');
        const pixels = new Uint8Array(width * height * 4);
        gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
        if (gl.getError() || gl.isContextLost()) throw Error(id + ' WebGL failure');
        const hash = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', pixels)),
          byte => byte.toString(16).padStart(2, '0')).join('');
        if (previous === hash) throw Error(id + ' stopped drawing');
        previous = hash;
        frames.push(hash);
      }
      const active = bytes();
      scene.setActive(false);
      if (gl.getError() || gl.isContextLost()) throw Error(id + ' failed when hidden');
      const hidden = bytes(), count = writes;
      scene.setActive(false);
      if (writes !== count || bytes() !== hidden) throw Error(id + ' reallocated while already hidden');
      cycles.push({width, active, hidden});
    }
    return {id, cycles, frames};
  } finally {
    scene.dispose();
    gl?.getExtension('WEBGL_lose_context')?.loseContext();
  }
}

const {page, close} = await launch({root});
try {
  // A same-origin text page, without the app's live frame loop or audio.
  await page.goto(page.url('tests/picture-warm-scenes.mjs?mute=1'));
  const results = [];
  for (const id of Object.keys(hiddenLimit)) {
    const result = await page.eval(`(${exercise})(${JSON.stringify(id)})`);
    results.push(result);
    if (process.argv.includes('--trace')) console.log(JSON.stringify(result));
    else console.log(id, result.cycles);
  }
  for (const {id, cycles} of results) {
    assert.equal(cycles[0].active, cycles[1].active, id + ' restored the same targets');
    for (const {width, active, hidden} of cycles) {
      const pixels = width * width * 9 / 16;
      assert.ok(active >= pixels * 4, id + ' allocated render targets');
      assert.ok(hidden <= hiddenLimit[id], id + ' held ' + hidden + ' bytes while hidden');
      assert.ok(active - hidden >= pixels * 4, id + ' released at least one full-sized color target');
      if (id === 'shimmer') {
        // Four RGBA32F and three RGBA16F at full size, plus the small gust, bloom and sample targets.
        assert.ok(active <= pixels * 90 + 150 * 1024, 'Shimmer exceeded its working set at ' + width);
      }
    }
  }
} finally { await close(); }
