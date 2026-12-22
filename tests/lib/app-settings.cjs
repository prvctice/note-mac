// The instrument's settings as main.ts builds them (src/core/app-settings.ts, emitted beside it; scripts/test.mjs builds
// first), for tests that run code against main.js's settings in node:vm. On `context` (a vm context) it puts what that slice
// defined, with the same names, so test code run in the context keeps working:
//
//   DEFAULTS, VISUAL_KEYS          the model's defaults and scene keys (the catalog's, under the instrument's)
//   settings                       the live settings, loaded and adopted as main.ts boots them (assignable)
//   loadSettings(snapshot?)        note.settings as stored (or a setup's snapshot) through settings.ts
//   saveSettings()                 adopt + commit, as main.ts's
//   visualSnapshot(source), switchWorld(world, automatic?)
//
//   const rig = require('./lib/app-settings.cjs')(context);   // after the context has its stubs (below)
//   rig.facade.getSceneSettings('prism'), rig.facade.applySceneSettings('prism', draft), rig.facade.sceneWorld
//
// The scene catalog runs in the context (tests/lib/catalog.cjs) unless it has one; the core state layer is
// tests/lib/core.cjs over the context's localStorage unless the context has NoteStorage. The page functions the scene
// switch calls are read from the context on each call, defaulting to no-ops: visualWorld() (required for switching),
// applyGround(), refreshControls(), ensureDucks(). options: {instruments (default audio-instruments.js),
// normalizeMixer (default: none, as in a page without an audio engine; called only for a saved mixer), boot: false
// (define the functions only, as before the first load)}.
const core = require('./core.cjs');
const catalog = require('./catalog.cjs');
const app = require('../../src/core/app-settings.js');

function appSettings(context, {instruments, normalizeMixer, boot = true} = {}) {
  const NoteScenes = context.NoteScenes || catalog(context);
  if (!context.NoteStorage) core(context);
  const Instruments = instruments || context.NoteInstruments || require('../../src/audio/audio-instruments.js');
  const model = app.createSettingsModel({catalog: NoteScenes, storage: context.NoteStorage,
    normalizeMixer: normalizeMixer || (() => { throw new ReferenceError('NoteAudioEngine is not defined'); }),
    applyMinimums: s => Instruments.applyMinimums(s)});
  const call = name => (...args) => typeof context[name] === 'function' ? context[name](...args) : undefined;
  const sceneSwitch = app.createSceneSwitch({catalog: NoteScenes, model, settings: () => context.settings,
    visualWorld: call('visualWorld'), welcome: () => null,
    save: () => context.saveSettings(), applyGround: call('applyGround'), refreshControls: call('refreshControls'), ensureDucks: call('ensureDucks')});
  Object.assign(context, {
    DEFAULTS: model.defaults, VISUAL_KEYS: model.visualKeys,
    loadSettings: snapshot => model.load(snapshot),
    saveSettings: () => { context.NoteStore.adoptSettings(context.settings); context.NoteStore.commitSettings(); },
    visualSnapshot: source => model.snapshot(source),
    switchWorld: (world, automatic) => sceneSwitch.switchWorld(world, automatic)
  });
  // main.ts's boot: load, the fixed scene settings, adopted by the store; a first load from the legacy key is rewritten.
  if (boot) {
    context.settings = context.loadSettings();
    Object.assign(context.settings, NoteScenes.fixedSettings());
    context.NoteStore.adoptSettings(context.settings);
    if (context.NoteStorage.origin('settings') === 'legacy') context.NoteStore.commitSettings({now: true});
  }
  const facade = {
    get sceneWorld() { return context.visualWorld(); },
    getSceneSettings: world => sceneSwitch.getSceneSettings(world),
    applySceneSettings: (world, draft) => sceneSwitch.applySceneSettings(world, draft)
  };
  return {model, sceneSwitch, facade, NoteScenes};
}
module.exports = appSettings;
