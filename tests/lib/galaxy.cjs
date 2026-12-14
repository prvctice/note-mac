// Galaxy's modules (scenes/galaxy/*.ts; their emitted .js, which scripts/test.mjs builds first). Returns app-scene's
// exports, with the others on it:
//   const {createGalaxy, modules: {weather, looks}} = require('./lib/galaxy.cjs');
const modules = {};
for (const name of ['shaders', 'gl', 'looks', 'weather', 'types', 'programs', 'simulation', 'particles', 'render'])
  modules[name] = require('../../scenes/galaxy/' + name + '.js');
module.exports = Object.assign({modules}, require('../../scenes/galaxy/app-scene.js'));
