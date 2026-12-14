// Scene entry modules have one source, scene-catalog.js: the scene table (src/core/scenes.ts) imports them from there
// when each scene first shows, and the release build publishes them from there (covering the hand list it replaced).
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {createRequire} from 'node:module';
import {sceneModules} from '../scripts/build-release.mjs';
const require = createRequire(import.meta.url);
const modules = sceneModules();
assert.deepEqual([...modules].sort(), ['scenes/aquarium/app-scene.js', 'scenes/clouds/sky-scene.js', 'scenes/constellation/app-scene.js', 'scenes/living-garden/app-scene.js',
  'scenes/murmuration/app-scene.js', 'scenes/night-passage/app-scene.js', 'scenes/shared-pool/scene.js', 'scenes/shimmer/app-scene.js', 'scenes/signal/app-scene.js']);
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
console.log('PASS scene modules come from src/core/scene-catalog.js for both the scene table and the release build, imported when each scene opens');
