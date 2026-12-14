// The picture governor reaches every scene but Living Garden (its own controller): Pool, Aquarium, Galaxy and the Dance
// Floor now have a governor (src/core/scenes.ts `quality: true`) and a setRenderScale that lowers their resolution; at
// scale 1 nothing changes (Galaxy's surface size is computed by the same expression times 1; the three.js scenes keep
// the pixel ratio they were made with). Pure Node: stand-in scenes on the app's real scene table, Galaxy's own
// simulation sizing, and the three.js scenes' sources (they need a real WebGL context to run).
//   node tests/picture-coverage.mjs
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const {createSceneHost} = require('../src/core/scenes.js');
const Registry = require('../src/core/scene-registry.js');
const sceneTable = require('./lib/scene-table.cjs');
const {createSimulation, RENDER_SCALE, DPR_CAP} = await import('../scenes/galaxy/simulation.js');
const {createRestorableGalaxy} = await import('../scenes/galaxy/app-scene.js');

// ===== The table: which entries the host makes a governor for, and that a step reaches each scene.
{
  const settings = {ground: 'cloud'}, made = [], heard = {};
  const scene = id => ({ready: Promise.resolve(), setActive() {}, frame() {}, noteOn() {}, noteOff() {}, dispose() {},
    setRenderScale(s) { (heard[id] ||= []).push(s); }});
  // A governor that steps to 0.8 on its first sample.
  const quality = {bind() {}, create() { const g = {scale: 1, engaged: false, mode: 'auto', sample() { g.scale = .8; }, restart() {}}; made.push(g); return g; }};
  const modules = {pool: {create: () => scene('pool')}, aquarium: {create: () => scene('aquarium')}, garden: {create: () => scene('garden')}};
  const catalog = sceneTable.catalog();
  const host = createSceneHost({registry: Registry, catalog, quality, document: {createElement: () => ({style: {}, dataset: {}, setAttribute() {}, parentNode: null})},
    constrained: false, qualityMode: null, hidden: () => false, ground: () => settings.ground, held: () => new Map(), mount() {},
    settings: () => settings, notes: () => new Map(), expression: () => null, tempo: () => 100, surface: {id: 'light-canvas', style: {}, dataset: {}},
    galaxy: () => scene('cloud'), pool: true, instrument: () => ({}), notice: () => null,
    page: {prism: {create: () => scene('prism')}, skate: {create: () => scene('skate')}},
    importScene: p => { const id = Object.keys(modules).find(k => p.includes(k === 'garden' ? 'living-garden' : k === 'pool' ? 'shared-pool' : k)); return id ? Promise.resolve(modules[id]) : Promise.reject(new Error('not here: ' + p)); }});
  host.mount();
  for (const [ground, id] of [['cloud', 'cloud'], ['pool', 'pool'], ['aquarium', 'aquarium'], ['overflow', 'skate'], ['garden', 'garden']]) {
    settings.ground = ground; host.sync();
    const loaded = () => host.state().find(e => e.id === id)?.loaded;
    for (let i = 0; i < 50 && (!loaded() || host.drawing()?.id !== id); i++) { host.sync(); await new Promise(r => setTimeout(r, 0)); }
    const before = made.length;
    host.frame(1 / 60); host.frame(1 / 60);
    if (id === 'garden') { assert.equal(made.length, before, 'Living Garden keeps its own controller'); assert.equal(heard.garden, undefined); continue; }
    assert.equal(host.drawing()?.id, id, id + ' draws');
    assert.deepEqual(heard[id], [.8], id + ' has a governor and hears its step through setRenderScale');
  }
  host.disposeQuality();
  console.log('PASS Pool, Aquarium, Galaxy and the Dance Floor have a governor whose steps reach setRenderScale; Living Garden keeps its own');
}

// ===== Galaxy: the surface's size is the same expression times the scale (exactly as before at 1).
{
  for (const dpr of [1, 1.5, 2, 3]) for (const [w, h] of [[1440, 868], [2560, 1408], [913, 517]]) {
    const at = scale => {
      const canvas = {width: 0, height: 0};
      const sim = createSimulation({gl: {}, canvas, stats: {allocs: 0}}, {}, {settings: () => ({}), showing: () => true, ducks: () => null,
        viewport: () => ({width: w, height: h, dpr}), ...(scale === null ? {} : {renderScale: () => scale})});
      sim.resize(); return [canvas.width, canvas.height];
    };
    const before = (() => { const d = Math.min(dpr, DPR_CAP) * RENDER_SCALE; return [Math.max(2, Math.round(w * d)), Math.max(2, Math.round(h * d))]; })();
    assert.deepEqual(at(null), before, 'no governor: the size as it was');
    assert.deepEqual(at(1), before, 'scale 1: the same size, to the pixel');
    const half = at(.5);
    assert.ok(half[0] < before[0] && half[0] >= Math.floor(before[0] / 2) - 1, 'scale 0.5: about half as wide');
  }
  // The restorable wrapper keeps the scale across a rebuild and resizes at once.
  const options = [], resizes = [];
  const make = o => { options.push(o); return {scene: {frame() {}, noteOn() {}, noteOff() {}, setActive() {}, dispose() {}}, noteLight: {name: 'galaxy'}, weather: null,
    resize() { resizes.push(o.renderScale()); }, glStats: {}, ensureDucks() {}, duckAt: () => null}; };
  const canvas = {addEventListener(type, fn) { (canvas[type] ||= []).push(fn); }};
  const galaxy = createRestorableGalaxy({canvas, make, fatal() { throw new Error('fatal'); }, settings: () => ({}), showing: () => true, clock: () => ({now: 0, dt: 0}),
    held: () => new Map(), poolView: false, unrecoverable() {}, setTimeout: () => 0, clearTimeout() {}});
  assert.equal(options[0].renderScale(), 1);
  galaxy.scene.setRenderScale(.7); assert.deepEqual(resizes, [.7], 'a step resizes the surface now');
  canvas.webglcontextlost[0]({preventDefault() {}}); canvas.webglcontextrestored[0]();
  assert.equal(options.length, 2); assert.equal(options[1].renderScale(), .7, 'a Galaxy rebuilt on a restored context keeps the scale');
  console.log('PASS Galaxy: the surface size at scale 1 is the old size to the pixel; below it the surface shrinks; a rebuild keeps it');
}

// ===== The three.js scenes (need a real WebGL context to run): their sources keep the full-quality ratio and add the step.
{
  const src = p => readFileSync(new URL('../' + p, import.meta.url), 'utf8');
  const pool = src('scenes/shared-pool/scene.ts');
  assert.match(pool, /const baseRatio=Math\.min\(devicePixelRatio,1\.5\);\nrenderer\.setPixelRatio\(baseRatio\);/, 'Pool is made at its old ratio');
  assert.match(pool, /function setRenderScale\(scale: number\)\{const ratio=baseRatio\*Math\.min\(1,Math\.max\(\.25,Number\(scale\)\|\|1\)\);if\(surfaceDisposed\|\|renderer\.getPixelRatio\(\)===ratio\)return;/, 'Pool: scale 1 is the old ratio and changes nothing');
  assert.match(pool, /return \{ready,frame,setActive,setRenderScale,/);
  const aquarium = src('scenes/aquarium/app-scene.ts');
  assert.match(aquarium, /renderer\.setPixelRatio\(Math\.min\(devicePixelRatio,1\.5,Math\.sqrt\(1600000\/\(w\*h\)\)\)\*renderScale\)/, 'Aquarium: its old ratio times the scale (x*1 === x)');
  assert.match(aquarium, /let renderScale=1;/);
  assert.match(aquarium, /setRenderScale\(scale:number\)\{const next=[^}]*if\(next===renderScale\)return;/);
  const skate = src('scenes/walk/skate-scene.ts');
  assert.match(skate, /const applyScale=\(\)=>\{if\(renderer&&renderScale!==1\)/, 'Dance Floor: at 1 the stage keeps its own ratio, untouched');
  assert.match(skate, /engine\.activate\?\.\(\);applyScale\(\);/);
  console.log('PASS Pool, Aquarium and the Dance Floor: full-quality ratio unchanged, a setRenderScale for the governor (source checks)');
}

// ===== Pool's canvas is not multisampled: only its post quad reaches the canvas (every other pass has its own target).
{
  const pool = readFileSync(new URL('../scenes/shared-pool/scene.ts', import.meta.url), 'utf8');
  assert.match(pool, /new T\.WebGLRenderer\(\{canvas,antialias:false\}\)/);
  // Every draw to the canvas (render target null) is the post quad; nothing else in Pool's modules draws without a target.
  const toCanvas = [...pool.matchAll(/setRenderTarget\(null\);([^;]*;)/g)].map(m => m[1]);
  assert.deepEqual(toCanvas, ['renderer.render(postScene,postCamera);', 'endGpuTiming();'], 'the canvas gets the post quad, then nothing');
  assert.equal([...pool.matchAll(/renderer\.render\(/g)].length, 6, 'the six renders of a frame (reflection, refraction, final, highlight, post, history)');
  assert.match(pool, /const postScene=new T\.Scene\(\),postCamera=new T\.OrthographicCamera\(-1,1,1,-1,0,1\);/);
  assert.match(pool, /postScene\.add\(new T\.Mesh\(new T\.PlaneGeometry\(2,2\),new T\.ShaderMaterial\(\{uniforms:postUniforms,depthTest:false,depthWrite:false,vertexShader:'varying vec2 vUv;void main\(\)\{vUv=uv;gl_Position=vec4\(position\.xy,0\.,1\.\);\}'/, 'the post quad covers the whole canvas');
  // three's own multisampled targets do not follow the canvas's antialias (transmission: always 4; XR only reads it).
  const three = readFileSync(new URL('../scenes/shared-pool/vendor/three.module.js', import.meta.url), 'utf8');
  assert.equal([...three.matchAll(/attributes\.antialias/g)].length, 2, 'antialias is read only by the context and XR');
  console.log('PASS Pool: no canvas multisampling; only the full-screen post quad reaches the canvas');
}
