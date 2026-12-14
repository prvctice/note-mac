// The audio and record modules (src/audio/*.ts, src/record/*.ts: strict TypeScript ES modules, each emitted as the .js
// beside it, which scripts/test.mjs builds first) for node tests. They import each other, as on the page (src/app.ts
// is the page's entry). Two ways:
//
//   const {load, run} = require('./lib/audio-record.cjs');
//   const {NoteAudioEngine, NoteTransport} = load();   // each one require()d into Node: one instance per process
//   run(['src/audio/audio-transport.js', 'src/audio/metronome.js'], context);   // into a node:vm context
//
// load() returns each module's API object by its name (note-library.js, which needs the page's window and IndexedDB,
// only through run()). run() is tests/lib/modules.cjs: the files and what they import, linked in the context, which
// gives them its own globals (a fake indexedDB, a worklet scope, fake timers) and a fresh copy per context.
const path = require('node:path'), {run: linkModules} = require('./modules.cjs');
const rust = require('./rust-test-backend.cjs').loadRustTestBackend();
const loopHosts = new WeakMap();

// The VM linker already supports explicit module instances. The selected Rust transport therefore stays the same
// instance for direct require(), load(), and every dependency of run().
function run(files, context, options = {}) {
  const use = {...options.use, 'src/audio/rust-rhodes-control.js': rust.rhodesControlModule, 'src/audio/audio-instruments.js': rust.instrumentCatalogModule, 'src/core/music.js': rust.musicModule, 'src/ui/readout.js': rust.readoutModule,
      'src/record/rust-loop-persistence.js': rust.loopPersistenceModule,
      'src/ui/rust-timeline-view.js': rust.timelineViewportModule, 'src/ui/rust-timeline-notes.js':rust.timelineNotesModule, 'src/ui/timeline-edit.js': rust.timelineEditModule, 'src/audio/audio-transport.js': rust.transportModule,
      'src/audio/metronome.js': rust.metronomeModule,
      'src/record/setup.js': rust.setupModule, 'src/record/recorder.js': rust.recorderModule, 'src/core/scene-quality.js': rust.sceneQualityModule, 'src/input/canvas-touch.js': rust.canvasInputModule, 'src/input/keyboard.js': rust.keyboardInputModule, 'src/input/key-activation.js': rust.keyActivationModule, 'src/ui/layer.js': rust.layersModule, 'src/core/scene-registry.js': rust.sceneRegistryModule,
      'src/record/loop-format.js': rust.loopFormatModule, 'src/record/note-session.js': rust.sessionModule,
      'src/record/note-take.js': rust.takeModule, 'src/record/take-log.js': rust.takeLogModule, 'src/record/takes.js': rust.takesModule,
      'src/audio/instruments.js': rust.instrumentsModule, 'src/audio/mixer-shape.js': rust.mixerShapeModule,
      'src/core/settings.js': rust.settingsModule,
      'src/core/store-backend.js': rust.storeBackendModule,
      'src/core/app-settings.js': rust.appSettingsModule,
      'src/audio/mixer.js': rust.mixerModule};
  // Musical state is Rust, while autosave retains this VM's storage/error channel.
  // Link it lazily so an audio-only fixture does not acquire a storage host.
  let looper = loopHosts.get(context);
  if (!looper) {
    const persist = (...args) => linkModules('src/record/loop-autosave.js', context, {use}).persist(...args);
    looper = {...rust.looperModule, persist, NoteLooper: {...rust.looperModule.NoteLooper, persist}};
    loopHosts.set(context, looper);
  }
  use['src/record/note-looper.js'] = looper;
  return linkModules(files, context, {...options, use});
}

const ROOT = path.resolve(__dirname, '..', '..');
// Each module, with the API object it exports under its old global's name.
const MODULES = [
  ['src/audio/audio-instruments.js', 'NoteInstruments'],
  ['src/audio/audio-suite.js', 'NoteAudioSuite'],
  ['src/audio/rhodes-voice.js', 'NoteRhodesVoice'],
  ['src/audio/audio-transport.js', 'NoteTransport'],
  ['src/audio/audio-engine.js', 'NoteAudioEngine'],
  ['src/audio/metronome.js', 'NoteMetronome'],
  ['src/record/note-looper.js', 'NoteLooper'],
  ['src/record/note-take.js', 'NoteTake'],
  ['src/record/note-wav.js', 'NoteWav'],
  ['src/record/note-library.js', 'NoteLibrary'],
  ['src/record/note-zip.js', 'NoteZip'],
  ['src/record/note-session.js', 'NoteSession'],
  ['src/record/note-share.js', 'NoteShare'],
  ['src/record/note-export.js', 'NoteExport'],
  ['src/record/note-library-batch.js', 'NoteBatch'],
];

let loaded = null;
function load() {
  if (!loaded) {
    loaded = {};
    for (const [file, name] of MODULES) if (name !== 'NoteLibrary') loaded[name] = require(path.join(ROOT, file))[name];
  }
  return loaded;
}

module.exports = {load, run, MODULES};
