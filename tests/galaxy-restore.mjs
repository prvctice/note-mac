// Galaxy survives a lost WebGL context (scenes/galaxy/app-scene.ts createRestorableGalaxy): it draws nothing while the
// context is lost, rebuilds itself when the browser restores it, keeps the same scene and note light for the scene
// host and the note bus, and only falls back to the recovery screen when the context does not come back in time or
// cannot be rebuilt on. Also: the scene host owns (and so recovers) exactly its current scene canvases, and a take is
// not stopped by a context loss the app recovers by itself.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRestorableGalaxy} from '../scenes/galaxy/app-scene.js';

function canvas() {
  const listeners = new Map();
  return {listeners, addEventListener(type, fn) { listeners.set(type, fn); },
    fire(type) { let prevented = false; listeners.get(type)?.({preventDefault() { prevented = true; }}); return prevented; }};
}
function rig({failRebuild = false, deferTimeout} = {}) {
  const c = canvas(), built = [], timers = new Map();let next = 0, unrecoverable = 0;
  const make = o => {
    if (built.length && failRebuild) throw new Error('no WebGL 2 on the restored context');
    const g = {o, frames: 0, resized: 0, lit: [], scene: {frame() { g.frames++; }, noteOn() {}, noteOff() {}, setActive() {}, dispose() {}},
      noteLight: {name: 'galaxy', lightOn(n) { g.lit.push(n); }, lightOff() {}, drag() {}, pulseOn() {}},
      weather: {id: built.length}, resize() { g.resized++; }, glStats: {draws: built.length}, ensureDucks() {}, duckAt: () => 'duck'};
    built.push(g); return g;
  };
  const galaxy = createRestorableGalaxy({canvas: c, make, deferTimeout, fatal() { throw new Error('fatal'); }, settings: () => ({}), showing: () => true,
    clock: () => ({now: 0, dt: 0}), held: () => new Map(), poolView: false, unrecoverable: () => { unrecoverable++; },
    setTimeout: (fn, ms) => { timers.set(++next, {fn, ms}); return next; }, clearTimeout: id => { timers.delete(id); }});
  return {c, built, timers, galaxy, unrecoverable: () => unrecoverable, elapse() { for (const [id, t] of [...timers]) { timers.delete(id); t.fn(); } }};
}

{
  const r = rig(), {galaxy, built, c} = r, scene = galaxy.scene, light = galaxy.noteLight;
  assert.equal(built.length, 1); assert.equal(light.name, 'galaxy');
  assert.deepEqual(Object.keys(light).sort(), ['drag', 'lightOff', 'lightOn', 'name', 'pulseOn']);
  scene.frame(.016); galaxy.resize(); assert.equal(built[0].frames, 1); assert.equal(built[0].resized, 1);
  assert.equal(built[0].o.showing(), true);
  assert.equal(galaxy.recovers(c), true); assert.equal(galaxy.recovers({}), false);
  // Lost: preventDefault (so the browser can restore it), nothing drawn, its held-note timers stop splatting.
  assert.ok(c.fire('webglcontextlost')); assert.equal(galaxy.lost, true);
  scene.frame(.016); galaxy.resize(); assert.equal(built[0].frames, 1); assert.equal(built[0].resized, 1);
  assert.equal(built[0].o.showing(), false); assert.equal(galaxy.duckAt(.5, .5), null);
  assert.equal(r.timers.size, 1); assert.equal([...r.timers.values()][0].ms, 5000);
  // Restored: built again on it; the same scene and note light now reach the new Galaxy; the old one stays quiet.
  c.fire('webglcontextrestored'); assert.equal(built.length, 2); assert.equal(galaxy.lost, false); assert.equal(r.timers.size, 0);
  assert.equal(galaxy.scene, scene); assert.equal(galaxy.noteLight, light);
  scene.frame(.016); light.lightOn('n1'); assert.equal(built[1].frames, 1); assert.deepEqual(built[1].lit, ['n1']); assert.equal(built[0].frames, 1);
  assert.equal(built[0].o.showing(), false, 'a superseded Galaxy never splats again'); assert.equal(built[1].o.showing(), true);
  assert.equal(galaxy.weather.id, 1); assert.equal(galaxy.glStats.draws, 1); assert.equal(galaxy.duckAt(.5, .5), 'duck');
  assert.equal(r.unrecoverable(), 0);
  // A stray restored event while the context is fine changes nothing.
  c.fire('webglcontextrestored'); assert.equal(built.length, 2);
}
{
  // A late restore on a hidden surface must not stop another healthy scene.
  const r = rig({deferTimeout: () => true});
  r.c.fire('webglcontextlost'); r.elapse();
  assert.equal(r.timers.size, 0, 'no background polling');
  assert.equal(r.unrecoverable(), 0); assert.ok(r.galaxy.recovers(r.c));
  r.c.fire('webglcontextrestored'); r.galaxy.scene.frame(.01);
  assert.equal(r.built.length, 2); assert.equal(r.built[1].frames, 1);
  assert.equal(r.unrecoverable(), 0);
}
{
  let hidden = true;
  const r = rig({deferTimeout: () => hidden});
  r.c.fire('webglcontextlost'); r.elapse(); hidden = false;
  r.galaxy.scene.frame(.01); r.galaxy.scene.frame(.01);
  assert.equal(r.timers.size, 1, 'only one new deadline for visible demand');
  r.elapse(); r.galaxy.scene.frame(.01);
  assert.equal(r.unrecoverable(), 1); assert.equal(r.timers.size, 0);
}
{
  // A failed rebuild still reports a real failure when hidden.
  const r = rig({failRebuild: true, deferTimeout: () => true});
  r.c.fire('webglcontextlost'); r.elapse(); r.c.fire('webglcontextrestored');
  assert.equal(r.unrecoverable(), 1);
}
{
  // Not restored in time: the recovery screen, once; a late restore no longer rebuilds.
  const r = rig(); r.c.fire('webglcontextlost'); r.c.fire('webglcontextlost'); assert.equal(r.timers.size, 1, 'one give-up timer');
  r.elapse(); assert.equal(r.unrecoverable(), 1); assert.equal(r.galaxy.recovers(r.c), false, 'given up: no longer self-recovering');
  r.c.fire('webglcontextrestored'); assert.equal(r.built.length, 1);
}
{
  // Restored but Galaxy cannot be built on it: the recovery screen.
  const r = rig({failRebuild: true}); r.c.fire('webglcontextlost'); r.c.fire('webglcontextrestored');
  assert.equal(r.unrecoverable(), 1); assert.equal(r.timers.size, 0); assert.equal(r.galaxy.lost, true);
  r.galaxy.scene.frame(.016); assert.equal(r.built[0].frames, 0);
}
console.log('PASS Galaxy rebuilds itself on a restored WebGL context, keeps its scene and note light, and gives up to recovery only when it must');

// The scene host owns its current scene canvases' contexts (it reloads them on a fresh canvas), not adopted surfaces,
// retired canvases or strangers; the recorder keeps a take through a loss the app recovers by itself.
{
  const {createRustSceneRegistryBackend} = await import('../src/core/rust-scene-registry.js');
  const core = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url)))).exports;
  const element = () => { const listeners = new Map(); return {style: {}, dataset: {}, listeners, parentNode: {replaceChild() {}}, setAttribute() {},
    addEventListener(type, fn) { listeners.set(type, fn); }, removeEventListener(type) { listeners.delete(type); }}; };
  let ground = 'a'; const surface = element();
  const host = createRustSceneRegistryBackend(core).create({document: {createElement: element}, ground: () => ground, held: () => new Map(), mount() {},
    log() {}, warn() {}});
  host.define({id: 'a', label: 'A', load: () => ({setActive() {}, frame() {}, noteOn() {}})});
  host.define({id: 'paper', label: 'Paper', gl: false, load: () => ({setActive() {}, frame() {}, noteOn() {}})});
  host.define({id: 'cloud', label: 'Galaxy', element: () => surface, keep: true, load: () => ({setActive() {}, frame() {}, noteOn() {}})});
  host.mount(); host.sync(); host.frame(.016);
  const first = host.canvas('a');
  assert.equal(host.ownsContext(first), true, 'a current scene canvas');
  // B5: every canvas the host makes is its own, whatever the warm-set flag (gl: false, as Pool's entry).
  assert.equal(host.ownsContext(host.canvas('paper')), true, 'a canvas the host made for a gl: false entry');
  assert.equal(host.ownsContext(surface), false, 'an adopted surface recovers itself (Galaxy)');
  assert.equal(host.ownsContext({}), false); assert.equal(host.ownsContext(null), false);
  first.listeners.get('webglcontextlost')(); host.frame(.016);
  assert.notEqual(host.canvas('a'), first, 'the lost scene reloads on a fresh canvas');
  assert.equal(host.ownsContext(first), false, 'a retired canvas is no longer the host\'s');
  assert.equal(host.ownsContext(host.canvas('a')), true);
  const current = host.canvas('a'); host.shutdown(); assert.equal(host.ownsContext(current), false, 'nothing is owned after shutdown');
  console.log('PASS the scene host owns exactly its current scene canvases\' contexts');
}
