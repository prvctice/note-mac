// Poses are sampled before rasterisation, so timing and projection can be tested
// on a machine without a GPU. Also exercise the real WebGL resource ledger.
import assert from 'node:assert/strict';
import {flight, STRIDE, COUNT, NEAR} from '../scenes/murmuration/flight.js';
import {COATS, inks, moodIndex} from '../scenes/murmuration/inks.js';
import {PAIRS} from '../scenes/clouds/ink-deals.js';
import {inkRGB} from '../scenes/clouds/looks-ink.js';
import {swallow} from '../scenes/murmuration/swallow.js';
import * as scene from '../scenes/murmuration/app-scene.js';
import sceneTable from './lib/scene-table.cjs';
import {createFilmStage, installFilmStage} from '../src/core/film.js';
import {filmJob} from '../src/desktop/film.js';

const a = flight(), b = flight(), c = flight();
const advance = (f, frames, bpm=84) => {
  for (let i=0; i<frames; i++) f.advance(1/60, bpm, 16/9);
};
assert.ok(NEAR < COUNT);
advance(a, 1); advance(b, 1);
const first = a.live.slice();
advance(a, 1);
assert.deepEqual(first, a.live, 'the opening drawing holds');
advance(a, 58); advance(b, 59);
assert.deepEqual(a.live, b.live, 'the same score gives the same flight');
assert.equal(a.played, 0, 'the first colours hold in silence');
assert.ok(a.current > 0 && a.live.some(v => v !== 0), 'sky and flock move in silence');
b.noteOn({midi:76, vel:.9});
assert.deepEqual(a.live, b.live, 'a note does not add a bird');
advance(a, 12); advance(b, 12);
assert.notDeepEqual(a.live, b.live, 'a held note bends the flight');
b.noteOff(76); advance(b, 180);
assert.ok(b.energy > 0 && b.energy < .3, 'the current eases away after release');

function strike(vel, midi=62, continuous=false) {
  const f = flight();
  f.noteOn({midi,vel,continuous}); advance(f, 1);
  return f;
}
const soft=strike(.3), hard=strike(.94), pulse=strike(.94,62,true);
assert.ok(soft.slash>0 && soft.slash<hard.slash, 'velocity weights the smear');
assert.equal(pulse.slash, 0, 'continuous input does not repeatedly cut the frame');
const onset=hard.slash;
advance(hard,2); assert.ok(hard.slash>onset, 'the second drawing pulls furthest');
advance(hard,15); assert.equal(hard.slash,0);
assert.ok(strike(.7,50).x < strike(.7,74).x, 'high notes pull to the right');
assert.ok(strike(.7,50).y > strike(.7,74).y, 'bass pulls down');
const hand=flight();
hand.noteOn({midi:60,vel:.7,x:.24,y:.62,positioned:true});
advance(hand,30);
assert.ok(hand.x<.26 && hand.y>.6);
hand.move(60,.7,.54); advance(hand,30);
assert.ok(hand.x>.66, 'the held current follows a drag');
hand.clear(); assert.equal(hand.pressure+hand.attack+hand.slash,0);
advance(hand,1); assert.equal(hand.slash,0);
const slow=strike(.7), fast=strike(.7);
advance(slow,90,60); advance(fast,90,180);
assert.ok(fast.played>slow.played*2.9, 'tempo drives colour');
assert.deepEqual(slow.live,fast.live,'tempo does not change wing speed');
for (const [sky,light] of COATS) assert.ok(PAIRS[sky].includes(light), sky + ' pairs with ' + light);
const sets = inks(.5);
assert.deepEqual(sets(0).from.slice(0,3),new Float32Array(inkRGB('royal')));
assert.equal(new Set(COATS.map((_, i) => sets(i*8).from)).size,COATS.length);
assert.deepEqual(sets(16),inks(.5)(16), 'a recording can reproduce the same deal');
assert.notDeepEqual(sets(8), inks(.1)(8), 'a fresh seed changes the sequence');
for (let i = 0; i<COATS.length; i++) {
  assert.equal(sets(i*8+5).mix,0);
  assert.ok(sets(i*8+7).mix>.5);
  assert.equal(sets(i*8+7).to,sets(i*8+8).from);
}
assert.equal(moodIndex({}),0);
assert.equal(moodIndex({murmurationMood:'unknown'}),0);
for(const [index, mood] of ['one-wind','brass','paper-moon','after-hours','flow'].entries()) {
  assert.equal(moodIndex({murmurationMood:mood}),index);
  for(let page=0; page<15; page++) {
    const here=sets(8*page,index), next=sets(8*page+8,index);
    assert.equal(here.to,next.from,'adjacent phrases share a palette');
    assert.equal(here.incoming,next.mode,'a transition lands in the next mood');
  }
}
assert.deepEqual(sets(0,4).from,sets(0).from,'Flow opens with One Wind');
assert.deepEqual(new Set(Array.from({length:15},(_,i)=>sets(i*8,4).mode)),new Set([0,1,2,3]));
c.noteOn({midi:62,vel:.7});
const start = c.current;
c.noteOn({midi:52,vel:.96}); c.noteOn({midi:68,vel:.9});
assert.ok(c.attack > .9);
for (let i = 0; i < 34; i++) c.advance(1/48, 180, 1.78);
assert.ok(c.current - start > .48, 'playing quickens the current');
assert.ok(c.attack < .4, 'the accent decays while a chord is still held');
for (let i=0; i<22 && c.played<6.1; i++) c.advance(.1,180,1.78);
assert.ok(c.played>5.75 && c.played<8);
c.noteOff(52); c.noteOff(68); c.noteOff(62);
for (let i = 0; i<12; i++) c.advance(.1,180,1.78);
assert.ok(c.played>=8, 'a coat that has started finishes after release');
const storage = b.live;
for (let i = 0; i < 720; i++) {
  if (i % 3 === 0) b.noteOn({midi:i%128, vel:.81, continuous:true});
  b.advance(.1, 220, i%2 ? .5 : 2.4);
}
assert.equal(b.live, storage);
assert.equal(storage.length, COUNT*STRIDE);
assert.ok(b.live.every(Number.isFinite));
for (const {vertices, indices} of [swallow(),swallow(true)]) {
  assert.ok(vertices.every(Number.isFinite));
  assert.ok(indices.every(index => index < vertices.length / 7));
}

// Track draw calls, texture allocation and the most recent live instance upload.
function element() {
  const listeners = new Map(), resource = () => ({});
  const canvas = {width: 1, height: 1, clientWidth: 960, clientHeight: 540, style: {}, dataset: {},
    setAttribute(k, v) { this[k] = v; },
    addEventListener(k, v) { listeners.set(k,v); }, removeEventListener(k) { listeners.delete(k); },
    getContext: (kind, options) => kind === 'webgl2' ? (canvas.kept = !!options.preserveDrawingBuffer, gl) : null,
    frames: 0, allocations: 0, uploads: 0, listeners};
  const gl = {
    ACTIVE_UNIFORMS: 1, LINK_STATUS: 2, FRAMEBUFFER_COMPLETE: 3,
    createShader: resource, createProgram: resource, createBuffer: resource, createTexture: resource,
    createVertexArray: resource, createFramebuffer: resource,
    getProgramParameter: (_, k) => k === 1 ? 0 : true, getShaderParameter: () => true,
    checkFramebufferStatus: () => 3, isContextLost: () => false,
    texImage2D() { canvas.allocations++; }, drawArrays() { canvas.frames++; },
    bufferSubData(_, offset, values) {
      canvas.uploads++; canvas.live = values.slice();
    },
  };
  for (const name of [
    'shaderSource','compileShader','attachShader','detachShader','linkProgram','useProgram',
    'bindBuffer','bufferData','bindVertexArray','enableVertexAttribArray','vertexAttribPointer','vertexAttribDivisor',
    'bindTexture','texParameteri','activeTexture','bindFramebuffer','framebufferTexture2D','viewport','generateMipmap',
    'clear','clearColor','enable','disable','drawBuffers','drawElementsInstanced',
    'deleteShader','deleteProgram','deleteBuffer','deleteTexture','deleteVertexArray','deleteFramebuffer',
  ]) gl[name] = () => {};
  return canvas;
}
const canvas = element(), quality = {scale: 1};
const view = scene.create({canvas, quality, tempo: () => 100, settings: () => ({})});
view.setActive(true); view.frame(.05);
assert.equal(canvas.uploads, 1);
assert.equal(canvas.kept, true, 'the picture is kept between drawings, so Video Out never copies an empty canvas');
assert.equal(canvas.frames, 2, 'one wet pass and one print per drawing');
const n = canvas.allocations;
view.frame(.05);
assert.equal(canvas.allocations, n, 'no buffer resizing in steady flight');
quality.scale = .5; view.frame(.05);
assert.equal(canvas.width, 480);
assert.ok(canvas.allocations > n);
const activeObjects = view.stats.gl();
view.setActive(false); view.frame(.05);
assert.equal(canvas.frames, 6, 'no drawing while hidden');
assert.equal(view.stats.gl().textures, activeObjects.textures - 3, 'only the ink needs to persist');
assert.equal(view.stats.gl().framebuffers, activeObjects.framebuffers - 1, 'drop the depth and colour attachment owner');
for (let i = 0; i < 5; i++) {
  view.setActive(true); view.frame(.05);
  assert.deepEqual(view.stats.gl(), activeObjects, 'repeated scene switches do not grow the ledger');
  view.setActive(false);
}
const draws = canvas.frames;
view.setActive(true);
canvas.listeners.get('webglcontextlost')({preventDefault() {}});
view.frame(.05);
assert.equal(canvas.frames, draws);
canvas.listeners.get('webglcontextrestored')(); view.frame(.05);
assert.equal(canvas.frames, draws + 2);
view.dispose();
assert.ok(Object.values(view.stats.gl()).every(n => n === 0), 'the GL ledger is empty on disposal');

function second(hz) {
  const screen=element();
  const film=scene.create({canvas:screen,quality:{scale:1},tempo:()=>84,settings:()=>({})});
  film.setActive(true);
  film.noteOn({midi:65,vel:.77});
  for(let i=0;i<hz;i++) film.frame(1/hz);
  assert.equal(screen.uploads,24, '24 drawings at '+hz+' Hz');
  film.dispose();
  return screen.live;
}
const standard=second(60);
for(const hz of [30,90,120,144]) assert.deepEqual(second(hz),standard);
const settings = {ground: 'murmuration'}, held = new Map([[70, {vel: .8}]]);
const host = sceneTable({settings, held, element, importScene: async () => scene});
host.mount(); host.sync();
await host.loaded('murmuration');
assert.equal(host.active().id, 'murmuration');
assert.ok(host.frame(.05));
const actual = host.canvas('murmuration');
assert.equal(host.capture().canvas, actual);
assert.equal(host.capture().cadence,'film');
assert.equal(host.capture().frame(),1);
const reference = element();
const direct = scene.create({canvas: reference, quality: {scale: 1}, tempo: () => 100, settings: () => ({})});
direct.setActive(true); direct.noteOn({midi:70, vel:.8}); direct.frame(.05);
assert.deepEqual(actual.live, reference.live, 'a note held on entry plays through the registry');
settings.ground = 'cloud'; host.sync();
assert.equal(actual.style.display, 'none');
host.dispose('murmuration'); direct.dispose();
console.log('PASS Murmuration flight, ink deals, velocity, chords, note release, five moods, 24 fps exposure, geometry, sizing, recovery, held notes, capture and disposal');

// Simulate a discarded WebGL buffer after every encode. The real scene paints 24 times a second,
// but the desktop film must deliver every requested timestamp from the persistent 2D output.
globalThis.window = globalThis;
globalThis.requestAnimationFrame = fn => fn();
globalThis.getComputedStyle = () => ({clipPath: 'none', backgroundColor: '#000'});
globalThis.document = {body: {append() {}}, createElement() {
  return {style: {}, setAttribute() {}, remove() {}, getContext() {
    const canvas = this;
    return {fillRect() { canvas.pixel = this.fillStyle; }, drawImage(source) { canvas.pixel = source.pixel; }};
  }};
}};
globalThis.VideoFrame = class {
  constructor(canvas, timing) { this.pixel = canvas.pixel; this.timestamp = timing.timestamp; }
  close() {}
};
async function exportSecond(fps, {flash = false, display = false} = {}) {
  const source = element(), encoded = [], expected = [];
  source.style.setProperty = () => {};
  source.getAttribute = () => null;
  source.removeAttribute = () => {};
  source.getBoundingClientRect = () => ({left: 0, top: 0, width: 960, height: 540});
  const view = scene.create({canvas: source, quality: {scale: 1}, tempo: () => 84, settings: () => ({})});
  view.setActive(true);
  const entry = {id: 'murmuration', keep: true};
  const capture = {canvas: source, cadence: display ? 'display' : 'film', frame: () => view.filmFrame()};
  const loop = {hold() {}, release() {}, frame() {
    const before = source.uploads;
    view.frame(1 / fps);
    if (display) source.pixel = expected.length;
    else if (source.uploads !== before) source.pixel = view.filmFrame();
    expected.push(display ? expected.length : view.filmFrame());
  }};
  const stage = createFilmStage({
    frameLoop: () => loop, sceneHost: {drawing: () => entry, active: () => entry, capture: () => capture},
    settings: () => ({ground: entry.id}), canvasOf: id => id === entry.id ? source : null,
    presentation: () => ({begin() {}, feed() {}, end() {}}), holdQuality() {}, background: () => '#000',
  });
  installFilmStage(stage);
  globalThis.__noteFilmFlash = flash;
  globalThis.__TAURI__ = {core: {invoke: async () => {}}};
  globalThis.VideoEncoder = class extends EventTarget {
    static async isConfigSupported() { return {supported: true}; }
    constructor({output}) { super(); this.output = output; }
    configure() {}
    encode(frame) {
      encoded.push(frame);
      source.pixel = 'discarded';
      this.output({timestamp: frame.timestamp, byteLength: 1, copyTo() {}}, {decoderConfig: {description: Uint8Array.of(1)}});
    }
    async flush() {}
    close() {}
  };
  const events = [{type: 'lightOn', audioTime: 3 / fps}];
  setImmediate(() => stage.afterFrame());
  await filmJob({width: 1280, height: 720, fps, frames: fps, token: 1, bitRate: 8e6, events});
  assert.equal(source.uploads, 24);
  assert.equal(encoded.length, fps);
  assert.deepEqual(encoded.map(f => f.timestamp), expected.map((_, i) => Math.round(i * 1e6 / fps)));
  if (flash) assert.equal(expected[3], expected[2], 'the sync note lands on a held drawing');
  assert.deepEqual(encoded.map(f => f.pixel), flash ? expected.map((_, i) => i === 3 ? '#fff' : '#000') : expected);
  view.dispose();
}
await exportSecond(30);
await exportSecond(60);
await exportSecond(30, {display: true});
await exportSecond(30, {flash: true});
console.log('PASS film exports reuse held drawings at 30 and 60 fps, timestamp every frame, and preserve display cadence and note flashes');
