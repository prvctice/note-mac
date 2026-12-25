// Compare the actual WebGL images before and after hiding/reopening the scenes.
// node tests/picture-scratch.mjs [--trace] [--rgba8] after npm run build:ts
// Set NOTE_PICTURE_BASELINE to another emitted source tree to compare every RGBA hash on the same machine.
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {launch} from './lib/browser.mjs';

async function exercise(id, rgba8) {
  const canvas = document.createElement('canvas');
  document.body.replaceChildren(canvas);
  const prism = id === 'prism', signal = id === 'signal';
  const gl = canvas.getContext(prism ? 'webgl' : 'webgl2', {
    alpha:false, antialias:false, preserveDrawingBuffer: prism || signal,
    ...(prism || signal ? {} : {depth:false, stencil:false, premultipliedAlpha:false})
  });
  if (!gl) throw Error('Missing WebGL for ' + id);
  if (rgba8) {
    // Exercise the actual fallback shader path without changing the host.
    const extension = gl.getExtension.bind(gl);
    gl.getExtension = name => name.includes('float') ? null : extension(name);
  }
  // Empty level-zero texture storage requested by the renderer. Excludes source
  // uploads, the canvas, physical GPU residency and driver overhead.
  const textures = new Map();
  const image = gl.texImage2D.bind(gl), remove = gl.deleteTexture.bind(gl), draw = gl.drawArrays.bind(gl);
  let writes = 0, draws = 0;
  gl.texImage2D = (...a) => {
    if (a.length === 9 && a[1] === 0 && a[8] === null) {
      // Count a depth24 pixel as the four-byte allocation input.
      const bpp = a[7] === gl.UNSIGNED_BYTE || a[7] === gl.UNSIGNED_INT ? 4 : 8;
      textures.set(gl.getParameter(gl.TEXTURE_BINDING_2D), a[3] * a[4] * bpp);
      writes++;
    }
    return image(...a);
  };
  gl.deleteTexture = tex => { textures.delete(tex); remove(tex); };
  gl.drawArrays = (...a) => { draws++; return draw(...a); };
  let instanceBytes = 0;
  const upload = gl.bufferSubData.bind(gl);
  gl.bufferSubData = (...a) => {
    instanceBytes += (a[4] || a[2].length) * a[2].BYTES_PER_ELEMENT;
    return upload(...a);
  };
  const bytes = () => [...textures.values()].reduce((n, v) => n + v, 0);
  const notes = new Map();
  let setupCalls = 0;
  if (prism) for (const name of ['uniform1f','uniform2f','uniform3fv','uniform4fv','bindBuffer','enableVertexAttribArray','vertexAttribPointer']) {
    const call = gl[name].bind(gl);
    gl[name] = (...args) => { setupCalls++; return call(...args); };
  }
  const controls = {prismMaterial:'metal', prismObject:'star', prismLighting:'daylight', signalSource:'portfolio'};
  const settings = () => controls;
  // A controller stand-in fed by a generated canvas. No user hardware or files.
  const feed = {feed:null, mirror:false, frameScale:1, setActive() {}, stop() {}, filmFeed: () => null, sourceId:'fixture'};
  let scene;
  const frames = [], cycles = [];
  async function sample(dt) {
    const before = draws;
    scene.frame(dt);
    if (draws === before) throw Error(id + ' did not draw');
    const pixels = new Uint8Array(canvas.width * canvas.height * 4);
    gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    if (gl.getError() || gl.isContextLost()) throw Error(id + ' WebGL failure');
    const hash = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', pixels)),
      b => b.toString(16).padStart(2, '0')).join('');
    if (frames.at(-1) === hash) throw Error(id + ' did not move');
    frames.push(hash);
  }
  try {
    if (prism) {
      const {NotePrism} = await import('/scenes/prism/prism-scene.js');
      scene = NotePrism.create(canvas, () => notes, settings);
    } else if (signal) {
      const {create} = await import('/scenes/signal/app-scene.js');
      scene = create(canvas, settings, {storage:null, random:() => .37, camera:feed});
      await scene.ready;
      const still = await (await fetch('/scenes/signal/assets/collection/c01-1.jpg')).blob();
      await scene.loadFile(new File([still], 'test.jpg', {type:'image/jpeg'}));
    } else if (id === 'halation') {
      const {create} = await import('/scenes/halation/app-scene.js');
      scene = create({canvas, settings, quality:{scale:1}, signal:new AbortController().signal});
      await scene.ready;
    } else if (id === 'murmuration') {
      const {create} = await import('/scenes/murmuration/app-scene.js');
      scene = create({canvas, quality:{scale:1}, tempo:() => 100, settings});
    } else {
      // Use the actual film stepping path. Reels are muted, paused and sought
      // explicitly so each run uses the same three source images.
      const {installFilmStage} = await import('/src/core/film.js');
      installFilmStage({active:true});
      const {create} = await import('/scenes/blue-hour/app-scene.js');
      scene = create({canvas, quality:{scale:1}, signal:new AbortController().signal});
      await scene.ready;
    }
    for (const width of [1280, 1280, 512]) {
      const height = width * 9 / 16;
      canvas.style.width = width + 'px';
      canvas.style.height = height + 'px';
      scene.setActive(true);
      let steady;
      const start = draws;
      for (let i = 0; i < 4; i++) {
        if (prism && i === 2) {
          controls.prismMaterial = width === 512 ? 'glass' : 'gold';
          controls.prismObject = frames.length < 4 ? 'heart' : 'sphere';
          controls.prismLighting = width === 512 ? 'warm' : 'cool';
        }
        if (i === 1) {
          if (prism) notes.set(60, {vel:.9});
          else if (signal) scene.noteOn(60, .9);
          else scene.noteOn({midi:60, vel:.9});
        }
        if (i === 3) {
          if (prism) notes.clear();
          else scene.noteOff(60);
        }
        if (scene.prepareFilmFrame && !signal) await scene.prepareFilmFrame(frames.length / 24);   // Signal's is for a film; here it plays live
        await sample(1 / 24);
        if (i === 0) steady = writes;
        if (writes !== steady) throw Error(id + ' reallocated while playing');
        if (canvas.width !== width || canvas.height !== height) throw Error(id + ' wrong surface size');
      }
      const active = bytes();
      const passes = draws - start;
      scene.setActive(false);
      const hidden = bytes(), count = writes, stopped = draws;
      scene.setActive(false);
      scene.frame(1 / 24);
      if (writes !== count || bytes() !== hidden || draws !== stopped || gl.getError())
        throw Error(id + ' did work or encountered a GL error while hidden');
      cycles.push({width, active, hidden, passes});
    }
    const motion = [], playback = [];
    if (signal) {
      // Exercise duplicate and changing frames, notes, mirror, scale, and
      // returning to the paused local image. Every frame still animates.
      const video = document.createElement('canvas');
      video.width = 96; video.height = 64;
      const ctx = video.getContext('2d');
      scene.setActive(true);
      for (let i = 0; i < 30; i++) {
        if (i === 12) feed.feed = {video, frames:0};
        if (i === 12 || i === 15 || i === 21) {
          ctx.fillStyle = i === 12 ? '#c04070' : i === 15 ? '#4070c0' : '#20e040';
          ctx.fillRect(i, 2, 56, 45);
          feed.feed.frames++;
        }
        if (i === 17) feed.frameScale = .75;
        if (i === 19) feed.mirror = true;
        if (i === 24) feed.feed = null;
        if (i % 4 === 1) scene.noteOn(63,.75);
        if (i % 4 === 3) scene.noteOff(63);
        const before = draws;
        await sample(1 / 60);
        motion.push(draws - before);
      }
      // One second at 60 Hz. Present 24 distinct images at evenly spaced
      // film times and strike a key on every eighth refresh.
      feed.feed = {video, frames:-1};
      for (let i = 0; i < 60; i++) {
        const frame = Math.floor(i * 24 / 60);
        if (frame !== feed.feed.frames) {
          feed.feed.frames = frame;
          ctx.fillStyle = 'hsl(' + frame * 15 + ' 85% 60%)';
          ctx.fillRect(2 * frame, 8, 32, 30);
        }
        if (i % 8 === 1) scene.noteOn(64, .82);
        if (i % 8 === 4) scene.noteOff(64);
        const before = draws;
        await sample(1 / 60);
        playback.push(draws - before);
      }
      scene.setActive(false);
    }
    return {cycles, frames, motion, playback, instanceBytes, setupCalls};
  } finally {
    scene?.dispose?.();
    (await import('/src/core/film.js')).filmStage()?.active && (await import('/src/core/film.js')).installFilmStage({active:false});   // Blue Hour's film
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  }
}

const root = fileURLToPath(new URL('../', import.meta.url));
async function measure(dir) {
  const {page, close} = await launch({root:resolve(dir)});
  const results = {};
  try {
    // Static, same-origin document. No app boot, audio engine or live devices.
    await page.goto(page.url('manifest.webmanifest?mute=1'));
    const rgba8 = process.argv.includes('--rgba8');
    const ids = ['prism','blue-hour','halation'];
    if (!rgba8) ids.push('signal','murmuration');
    for (const id of ids) {
      results[id] = await page.eval('(' + exercise + ')(' + JSON.stringify(id) + ',' + rgba8 + ')');
      console.log(id, results[id].cycles, results[id].frames.length, 'frame(s)');
      if (process.argv.includes('--trace')) console.log(JSON.stringify(results[id]));
    }
    return results;
  } finally { await close(); }
}
const before = process.env.NOTE_PICTURE_BASELINE ? await measure(process.env.NOTE_PICTURE_BASELINE) : null;
const after = await measure(root);
for (const [id, {cycles, frames, motion}] of Object.entries(after)) {
  assert.equal(cycles[0].active, cycles[1].active, id + ' did not restore its storage');
  for (const cycle of cycles) {
    assert.ok(cycle.active >= 1024 * 1024, id + ' did not allocate the expected working images');
    if (id === 'murmuration') {
      // Both 60%-scale paper targets retain the ink between exposures.
      assert.equal(cycle.hidden, 8 * Math.ceil(cycle.width * .6) * Math.ceil(cycle.width * 9 / 16 * .6));
    } else assert.ok(cycle.hidden <= 256, id + ' kept full-size scratch images');
  }
  if (id === 'signal') {
    const playback = after[id].playback;
    assert.equal(playback.filter(n => n === 34 || n === 31 || n === 3).length, 24, 'one projection per distinct source frame');
    assert.ok(playback.every(n => n >= 2), 'continuous motion at the display rate');
    assert.deepEqual(motion.slice(1,12), Array(11).fill(2), 'only feedback and display advance on the same image');
    assert.ok(motion[12] > 30 && motion[15] >= 3 && motion[17] >= 3 && motion[19] > 30 &&
      motion[21] >= 3 && motion[24] > 30, 'new frames and projection changes are observed');
  }
  if (before) {
    assert.deepEqual(frames, before[id].frames, id + ' pixel comparison');
    if (id === 'blue-hour' || id === 'halation') {
      const delta = before[id].cycles[0].active - cycles[0].active;
      assert.ok([8,12].includes(delta / (756 * 480)), 'two tape targets saved');
      assert.ok(cycles.every((c,i) => before[id].cycles[i].active - c.active === delta));
    } else assert.deepEqual(cycles.map(c => c.active), before[id].cycles.map(c => c.active), id + ' active image sizes');
    if (id === 'prism') assert.ok(after[id].setupCalls < before[id].setupCalls);
    if (id === 'murmuration') assert.ok(after[id].instanceBytes < before[id].instanceBytes);
    if (id === 'signal') for (const sequence of ['motion', 'playback']) {
      const count = result => result[id][sequence].reduce((a,b) => a + b, 0);
      assert.ok(count(after) < count(before));
      console.log('PASS', id, sequence, 'draw calls', count(before), 'to', count(after));
    }
    console.log('PASS', id, frames.length, 'matching RGBA hashes');
  }
}
