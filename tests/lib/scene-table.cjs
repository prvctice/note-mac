// The app's real scene table (src/core/scenes.ts: registry options, entries and legacy adapters; its emitted .js,
// which scripts/test.mjs builds first) on the real scene host, against a fake DOM, so tests exercise the app's own
// adapters rather than copies.
//   globals: stand-ins for the classic-script scenes, e.g. {prism: {create(){...}}} (src/core/scenes.ts PageScenes).
//   importScene(path): loads a catalog module path (default: rejects, as a vm cannot run the scenes' modules, so
//     module scenes fail to load here and tests check their entries without loading them).
//   pool: Pool is a scene of its own (default true); galaxy: the Galaxy scene its entry returns (default a stub).
//   notice: what the load-failure hook reports to (default none); log(message, error): the host's log (default silent).
//   element(): a new scene canvas (default a bare stand-in); surface: the playing surface (default a bare stand-in).
//   instrument: what Pool's create(host, instrument) is handed (default a stand-in with its settings off).
// Returns the scene host; host.surface is the fake playing surface, host.mounted the canvases it inserted.
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const {createSceneHost} = require('../../src/core/scenes.js');
const Registry = require('../../src/core/scene-registry.js');

function catalogScenes() {
  const c = vm.createContext({});
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../../src/core/scene-catalog.js'), 'utf8'), c);
  return c.NoteScenes;
}
module.exports = function sceneTable({settings = {ground: 'cloud'}, held = new Map(), globals = {}, pool = true, notice = null, log = () => {},
  importScene = p => Promise.reject(new Error('module scenes do not load in node: ' + p)),
  galaxy = {setActive() {}, frame() {}, noteOn() {}, noteOff() {}, dispose() {}},
  element = () => ({style: {}, dataset: {}, setAttribute(k, v) { this[k] = v; }, parentNode: null}),
  surface = {id: 'light-canvas', style: {}, dataset: {}},
  instrument = {sharedPoolSettings: {active: false}, activeNotes: new Map(), noteOn() {}, noteOff() {}, setMuted() {}, expression: null}} = {}) {
  const mounted = [];
  const host = createSceneHost({registry: Registry, catalog: catalogScenes(), quality: null, document: {createElement: element},
    constrained: false, qualityMode: null, hidden: () => false, ground: () => settings.ground, held: () => held, mount: c => mounted.push(c),
    settings: () => settings, notes: () => held, expression: () => null, tempo: () => 100, surface, galaxy: () => galaxy, pool,
    page: globals, instrument: () => instrument, notice: () => notice, importScene, log, warn: () => {}});
  host.surface = surface; host.mounted = mounted;
  return host;
};
module.exports.catalog = catalogScenes;
