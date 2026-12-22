// Aquarium can stay warm across a switch, then be retired with an image or fish still loading.
// Run after npm run build:ts. Real Three renderer in muted headless Chrome.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from './lib/browser.mjs';

async function exercise() {
  const {create} = await import('/scenes/aquarium/app-scene.js');
  const {createRustWaterBackend} = await import('/scenes/systems/rust-water.js');
  const {installRustWater} = await import('/scenes/systems/water.js');
  const {instance} = await WebAssembly.instantiateStreaming(fetch('/assets/wasm/note_core.wasm'));
  installRustWater(createRustWaterBackend(instance.exports));
  const T = await import('/scenes/shared-pool/vendor/three.module.js');
  const canvas = document.createElement('canvas');
  canvas.style.cssText = 'width:480px;height:270px';
  document.body.replaceChildren(canvas);
  const listeners = new Set();
  const add = canvas.addEventListener.bind(canvas), remove = canvas.removeEventListener.bind(canvas);
  canvas.addEventListener = (type, fn, ...args) => {
    if (type.startsWith('webglcontext')) listeners.add(fn);
    add(type, fn, ...args);
  };
  canvas.removeEventListener = (type, fn, ...args) => {
    if (type.startsWith('webglcontext')) listeners.delete(fn);
    remove(type, fn, ...args);
  };
  const scene = create(canvas, () => ({}));
  const gl = canvas.getContext('webgl2');
  try {
    const start = performance.now();
    while (!canvas.dataset.ready && !canvas.dataset.error && performance.now() - start < 15000)
      await new Promise(resolve => setTimeout(resolve, 20));
    if (canvas.dataset.ready !== 'true') throw Error(canvas.dataset.error || 'Aquarium did not load');
    const draw = () => {
      scene.setActive(true);
      scene.frame(1 / 24);
      const pixels = new Uint8Array(canvas.width * canvas.height * 4);
      gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      if (gl.isContextLost() || gl.getError() || !pixels.some((v, i) => i % 4 !== 3 && v > 12))
        throw Error('No usable Aquarium frame');
    };
    draw();
    const initial = listeners.size;
    scene.setActive(false);
    const hidden = listeners.size;
    draw();
    const del = gl.deleteTexture.bind(gl);
    let textures = 0;
    gl.deleteTexture = texture => { textures++; del(texture); };
    scene.dispose();
    const first = textures;
    scene.dispose();
    const retired = listeners.size;
    gl.deleteTexture = del;

    // Delay the image callbacks and the last step of the anatomy fetch past retirement.
    const models = await fetch('/scenes/aquarium/assets/anatomy.json').then(r => r.json());
    const callbacks = [], realFetch = window.fetch, realLoad = T.TextureLoader.prototype.load;
    let finish, signal;
    window.fetch = async (url, options) => {
      signal = options.signal;
      return {ok: true, json: () => new Promise(resolve => { finish = () => resolve(models); })};
    };
    T.TextureLoader.prototype.load = function (url, done) {
      const texture = new T.Texture();
      callbacks.push(() => { done?.(texture); this.manager.onLoad?.(); });
      return texture;
    };
    delete canvas.dataset.ready;
    delete canvas.dataset.loaded;
    try {
      const pending = create(canvas, () => ({}));
      await Promise.resolve();
      pending.dispose();
      finish();
      for (const callback of callbacks) callback();
      await new Promise(resolve => setTimeout(resolve, 0));
      return {initial, hidden, retired, first, textures, aborted: signal.aborted, after: listeners.size,
        late: !!(canvas.dataset.loaded || canvas.dataset.ready || canvas.dataset.error)};
    } finally {
      window.fetch = realFetch;
      T.TextureLoader.prototype.load = realLoad;
    }
  } finally {
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  }
}

const {page, close} = await launch({root: resolve(fileURLToPath(new URL('../', import.meta.url)))});
try {
  await page.goto(page.url('tests/aquarium-lifetime.mjs?mute=1'));
  const result = await page.eval('(' + exercise + ')()');
  assert.ok(result.initial >= 2, 'renderer installed its context handlers');
  assert.equal(result.hidden, result.initial, 'hiding preserves the renderer');
  assert.equal(result.retired, 0, 'retirement removes the renderer context handlers');
  assert.ok(result.first >= 10, 'retirement deletes Aquarium textures before the host loses the context');
  assert.equal(result.textures, result.first, 'a second retirement does nothing');
  assert.equal(result.after, 0, 'retirement during loading also releases the renderer');
  assert.ok(result.aborted && !result.late, 'pending loads cannot reattach to a retired renderer');
  console.log('PASS Aquarium warm return and retirement', result);
} finally { await close(); }
