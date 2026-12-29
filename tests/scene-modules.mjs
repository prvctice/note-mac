// Scene entry modules have one source, scene-catalog.js: the scene table (src/core/scenes.ts) imports them from there
// when each scene first shows, and the release build publishes them from there (covering the hand list it replaced).
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {createRequire} from 'node:module';
import {sceneModules} from '../scripts/build-release.mjs';
const require = createRequire(import.meta.url);
const modules = sceneModules();
assert.deepEqual([...modules].sort(), ['scenes/aquarium/app-scene.js', 'scenes/blue-hour/app-scene.js', 'scenes/clouds/sky-scene.js', 'scenes/constellation/app-scene.js', 'scenes/halation/app-scene.js', 'scenes/living-garden/app-scene.js',
  'scenes/murmuration/app-scene.js', 'scenes/night-passage/app-scene.js', 'scenes/phosphor-cat/app-scene.js', 'scenes/shared-pool/scene.js', 'scenes/shimmer/app-scene.js', 'scenes/signal/app-scene.js', 'scenes/static/app-scene.js']);
for (const file of modules) assert.ok(existsSync(file), file + ' exists');

// The table imports exactly the catalog's module (cache key included) for each module scene, the first time it shows.
const sceneTable = require('./lib/scene-table.cjs'), catalog = sceneTable.catalog();
const settings = {ground: 'ink'}, imported = [];
const host = sceneTable({settings, globals: {ink: {create: () => ({setActive() {}, frame() {}})}},
  importScene: path => { imported.push(path); return new Promise(() => {}); }});
host.mount(); host.sync();
assert.deepEqual(imported, [], 'no scene module is imported at boot');
const withModules = [...catalog.list].filter(s => s.module);
for (const scene of withModules) { settings.ground = scene.id; host.sync(); }
assert.deepEqual(imported, [...withModules.map(s => s.module)], 'each module scene imports its catalog module when it opens');
// Each was left before it loaded, so it was cancelled: returning imports it again (the browser's module cache answers).
for (const scene of withModules) { settings.ground = scene.id; host.sync(); }
assert.equal(imported.length, 2 * withModules.length, 'a scene left while loading loads afresh on return');
// A scene that loaded imports once while it stays warm (the active scene and the three most recent on a capable
// machine, src/core/scenes.ts); one that went cold imports again when it shows.
const loaded = [], settings2 = {ground: 'ink'};
const host2 = sceneTable({settings: settings2, globals: {ink: {create: () => ({setActive() {}, frame() {}})}},
  importScene: path => { loaded.push(path); return Promise.resolve({create: h => (h && h.canvas ? {setActive() {}, frame() {}, noteOn() {}} : {setActive() {}, frame() {}, noteOn() {}})}); }});
host2.mount(); host2.sync();
for (const scene of withModules) { settings2.ground = scene.id; host2.sync(); await new Promise(r => setTimeout(r, 0)); }
for (const scene of withModules.slice(-4).reverse()) { settings2.ground = scene.id; host2.sync(); }
assert.equal(loaded.length, withModules.length, 'once, while warm');
settings2.ground = withModules[0].id; host2.sync();
assert.equal(loaded.length, withModules.length + 1, 'a scene that went cold loads again');
// Metered scenes read the live output level on demand and record one exposure per drawing.
for (const id of ['blue-hour', 'static', 'halation']) {
  let level = 0, sample, seed, release;
  const ready = new Promise(resolve => { release = resolve; });
  const instrument = {outputLevel: () => level};
  const metered = sceneTable({settings: {ground: id}, instrument,
    importScene: async () => ({create(host, outputLevel, start) {
      sample = outputLevel; seed = start;
      return {ready, setActive() {}, frame() {}, filmFrame: () => 17};
    }})});
  metered.mount(); metered.sync();
  await new Promise(r => setTimeout(r, 0));
  assert.equal(metered.ready(), false, 'wait for the scene to be ready');
  release(); await metered.loaded(id);
  assert.equal(metered.ready(), true);
  assert.equal(sample(), 0);
  if (id === 'halation') assert.ok(Number.isInteger(seed) && seed >= 0 && seed < 4294967296, 'host picks a 32-bit shuffle seed');
  else assert.equal(seed, undefined);
  level = .24;
  assert.equal(sample(), .24, 'a change in level reaches the loaded scene');
  instrument.visualLevel = () => 1.45;
  assert.equal(sample(), id === 'blue-hour' ? 1.45 : .24, 'only Blue Hour requests the full meter range');
  assert.equal(metered.capture().cadence, 'film');
  assert.equal(metered.capture().frame(), 17);
  metered.dispose(id);
}
console.log('PASS scene modules come from src/core/scene-catalog.js for both the scene table and the release build, imported when each scene opens');
