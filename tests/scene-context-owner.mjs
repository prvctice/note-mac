// Every canvas a scene draws on has one owner of its WebGL context (docs/state-machines/web-scenes.md, B5): the scene
// host for every canvas it makes (it reloads the scene on a fresh canvas), Galaxy for the playing surface (it rebuilds
// in place). Nothing a scene draws on is left for the recovery screen, so a lost context never stops a take.
// Pool is the case that was missed: its entry is `gl: false` (it does not count in the warm set), and that flag also
// decided whether the host listened on its canvas, so a lost Pool context (or any GPU reset after Pool was visited:
// Pool is kept, its hidden canvas keeps a live context) went to the recovery screen and halted the frame loop.
// The app's real scene table (src/core/scenes.ts) on the Rust scene host, with a fake DOM. Pure Node.
//   NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs tests/scene-context-owner.mjs
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const sceneTable = require('./lib/scene-table.cjs');
const flush = () => new Promise(r => setImmediate(r));

const element = () => {
  const listeners = new Map();
  return {style: {}, dataset: {}, listeners, parentNode: {replaceChild() {}}, setAttribute(k, v) { this[k] = v; },
    addEventListener(type, fn) { listeners.set(type, fn); }, removeEventListener(type, fn) { if (listeners.get(type) === fn) listeners.delete(type); },
    lose() { const fn = listeners.get('webglcontextlost'); if (fn) fn({preventDefault() {}}); return !!fn; }};
};
const made = [];
const poolScene = host => { const s = {canvas: host.canvas, contexts: host.contexts, frames: 0, disposed: 0, setActive() {}, frame() { s.frames++; }, noteOn() {}, dispose() { s.disposed++; }}; made.push(s); return s; };
const settings = {ground: 'pool'};
const host = sceneTable({settings, element, importScene: path => path.includes('shared-pool') ? Promise.resolve({create: poolScene}) : new Promise(() => {})});
// main.ts's predicate for the recovery screen (src/core/main.ts graphics(), startup.ts recovers()): the host's own
// canvases and Galaxy's surface; the stand-in Galaxy here owns nothing.
const recovers = target => target?.isConnected === false || !!host.ownsContext?.(target);

host.mount(); host.sync(); host.frame(.016); await flush(); host.frame(.016);
const first = host.canvas('pool');
assert.ok(first && made.length === 1, 'Pool loaded on a canvas the host made');
assert.equal(recovers(first), true, 'the scene host owns Pool\'s canvas context (not the recovery screen)');
// The load host says so, so a scene on the shared GL layer (Shimmer, Cumulus) does not also rebuild itself in place.
assert.equal(made[0].contexts, 'replace', 'the scene is told the host replaces its canvas on a lost context');

// Pool's own context lost while it shows: it reloads on a fresh canvas.
assert.equal(first.lose(), true, 'the host listens for Pool\'s lost context');
host.frame(.016); await flush(); host.frame(.016);
assert.notEqual(host.canvas('pool'), first, 'Pool reloads on a fresh canvas');
assert.equal(made.length, 2); assert.equal(made[0].disposed, 1, 'the lost Pool scene is disposed');

// A GPU reset after Pool was visited, while another scene shows: Pool's hidden canvas is still the host's.
settings.ground = 'cloud'; host.sync(); host.frame(.016);
const hidden = host.canvas('pool');
assert.ok(hidden, 'Pool is kept while hidden');
assert.equal(recovers(hidden), true, 'a hidden kept Pool canvas is owned by the host');
hidden.lose();
settings.ground = 'pool'; host.sync(); host.frame(.016); await flush(); host.frame(.016);
assert.notEqual(host.canvas('pool'), hidden, 'returning to Pool after a reset reloads it on a fresh canvas');
assert.equal(made.length, 3);
console.log('PASS every scene canvas, Pool\'s included, has the scene host as the owner of its lost context');
