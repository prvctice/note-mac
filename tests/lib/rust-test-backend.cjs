// Explicit test composition for running existing contracts against compiled Rust.
// `NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs <test>` installs
// the transport before any app module captures it. No production exports are patched.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {freshWasm} = require('./wasm-fresh.cjs');

let loaded;
function loadRustTestBackend() {
  if (loaded) return loaded;
  const root = path.resolve(__dirname, '..', '..');
  const binary = path.join(root, 'assets/wasm/note_core.wasm');
  if (!fs.existsSync(binary)) throw Error('Rust test backend is not built. Run npm run build:rust.');
  freshWasm(root, ['note_core.wasm']);
  const module = new WebAssembly.Module(fs.readFileSync(binary));
  assert.deepEqual(WebAssembly.Module.imports(module), [], 'portable Rust core needs no host imports');
  const {exports} = new WebAssembly.Instance(module);
  const used = {rhodesControl: 0, instrumentCatalog: 0, normalizer: 0, bus: 0, queue: 0, transport: 0, metronome: 0, clickController: 0, loopFormat: 0, session: 0, setups: 0, looper: 0, take: 0, expression: 0, takeLog: 0, takeShelf: 0, recorder: 0, instruments: 0, mixer: 0, mixerShape: 0, settings: 0, store: 0, settingsModel: 0, sceneSwitch: 0, midiInput: 0, sceneCatalog: 0, constellationVoices: 0, orbLight: 0, water: 0, sceneQuality: 0, canvasInput: 0, keyboardInput: 0, keyActivation: 0, layers: 0, sceneRegistry: 0, keyboardView: 0, music: 0, readout: 0, hint: 0, timelineEdit: 0, timelineNotes:0, timelineViewport: 0, loopPersistence: 0, computerKeys: 0};
  const catalogModule = require(path.join(root, 'src/audio/audio-instruments.js'));
  const {createRustInstrumentCatalogBackend} = require(path.join(root, 'src/audio/rust-instrument-catalog.js'));
  const instrumentCatalog = createRustInstrumentCatalogBackend({...exports,
    note_catalog_number(...args) { used.instrumentCatalog++; return exports.note_catalog_number(...args); },
    note_catalog_sound_next(...args) { used.instrumentCatalog++; return exports.note_catalog_sound_next(...args); }});
  catalogModule.installRustInstrumentCatalog(instrumentCatalog);
  const rhodesControlModule = require(path.join(root,'src/audio/rust-rhodes-control.js'));
  const rhodesControl = rhodesControlModule.createRustRhodesControlBackend(exports);
  rhodesControlModule.installRustRhodesControl({...rhodesControl,voice(...args){used.rhodesControl++;return rhodesControl.voice(...args);}});
  const musicModule = require(path.join(root, 'src/core/music.js'));
  const {createRustMusicBackend} = require(path.join(root, 'src/core/rust-music.js'));
  const music = createRustMusicBackend(exports);
  musicModule.installRustMusic({...music, ...Object.fromEntries(
    ['noteName', 'keyName', 'chordName', 'soundingName'].map(name => [name,
      (...args) => { used.music++; return music[name](...args); }]))});
  const readoutModule = require(path.join(root, 'src/ui/readout.js'));
  const {createRustReadoutBackend} = require(path.join(root, 'src/ui/rust-readout.js'));
  const readout = createRustReadoutBackend(exports);
  readoutModule.installRustReadout({
    createReadout: (...args) => { used.readout++; return readout.createReadout(...args); },
    createHint: (...args) => { used.hint++; return readout.createHint(...args); },
  });
  const timelineNotesModule = require(path.join(root,'src/ui/rust-timeline-notes.js'));
  const timelineNotes = timelineNotesModule.createRustTimelineNotesBackend(exports);
  timelineNotesModule.installRustTimelineNotes({...timelineNotes,create(){used.timelineNotes++;return timelineNotes.create();}});
  const timelineViewportModule = require(path.join(root, 'src/ui/rust-timeline-view.js'));
  const timelineViewport = timelineViewportModule.createRustTimelineViewportBackend(exports);
  timelineViewportModule.installRustTimelineViewport({...timelineViewport, create(...args) { used.timelineViewport++; return timelineViewport.create(...args); }});
  const loopPersistenceModule = require(path.join(root, 'src/record/rust-loop-persistence.js'));
  const loopPersistence = loopPersistenceModule.createRustLoopPersistenceBackend(exports), persistenceModels = new Set();
  loopPersistenceModule.installRustLoopPersistence({...loopPersistence, create() {
    used.loopPersistence++; const model = loopPersistence.create(); persistenceModels.add(model); return model;
  }});
  const timelineEditModule = require(path.join(root, 'src/ui/timeline-edit.js'));
  const {createRustTimelineEditBackend} = require(path.join(root, 'src/ui/rust-timeline-edit.js'));
  const timelineEdit = createRustTimelineEditBackend(exports);
  timelineEditModule.installRustTimelineEdit({...timelineEdit,
    edit: Object.fromEntries(Object.entries(timelineEdit.edit).map(([name, fn]) => [name,
      (...args) => { used.timelineEdit++; return fn(...args); }])),
    lane: (...args) => { used.timelineEdit++; return timelineEdit.lane(...args); },
    clamp: (...args) => { used.timelineEdit++; return timelineEdit.clamp(...args); },
  });
  const computerKeysModule = require(path.join(root, 'src/input/computer-keys.js'));
  const {createRustComputerKeysBackend} = require(path.join(root, 'src/input/rust-computer-keys.js'));
  const computerKeys = createRustComputerKeysBackend(exports);
  computerKeysModule.installRustComputerKeys({...computerKeys, attach(...args) { used.computerKeys++; return computerKeys.attach(...args); }});
  const canvasInputModule = require(path.join(root, 'src/input/canvas-touch.js'));
  const {createRustCanvasInputBackend} = require(path.join(root, 'src/input/rust-canvas-touch.js'));
  const canvasInput = createRustCanvasInputBackend(exports);
  canvasInputModule.installRustCanvasInput({...canvasInput, attach(...args) { used.canvasInput++; return canvasInput.attach(...args); }});
  const keyboardInputModule = require(path.join(root, 'src/input/keyboard.js'));
  const {createRustKeyboardInputBackend} = require(path.join(root, 'src/input/rust-keyboard-input.js'));
  const keyboardInput = createRustKeyboardInputBackend(exports);
  keyboardInputModule.installRustKeyboardInput({...keyboardInput, attach(...args) { used.keyboardInput++; return keyboardInput.attach(...args); }});
  const keyActivationModule = require(path.join(root, 'src/input/key-activation.js'));
  const {createRustKeyActivationBackend} = require(path.join(root, 'src/input/rust-key-activation.js'));
  const keyActivation = createRustKeyActivationBackend(exports);
  keyActivationModule.installRustKeyActivation({...keyActivation, create(...args) { used.keyActivation++; return keyActivation.create(...args); }});
  const layersModule = require(path.join(root, 'src/ui/layer.js'));
  const {createRustLayersBackend} = require(path.join(root, 'src/ui/rust-layers.js'));
  const layers = createRustLayersBackend(exports);
  layersModule.installRustLayers({...layers, create(...args) { used.layers++; return layers.create(...args); }});
  const sceneRegistryModule = require(path.join(root, 'src/core/scene-registry.js'));
  const {createRustSceneRegistryBackend} = require(path.join(root, 'src/core/rust-scene-registry.js'));
  const sceneRegistry = createRustSceneRegistryBackend(exports), sceneRegistries = [];
  sceneRegistryModule.installRustSceneRegistry({...sceneRegistry, create(...args) {
    used.sceneRegistry++; const host = sceneRegistry.create(...args); sceneRegistries.push(host); return host;
  }});
  const normalizerModule = require(path.join(root, 'src/core/note-normalizer.js'));
  const busModule = require(path.join(root, 'src/core/note-bus.js'));
  const {createRustNoteNormalizer, readRustNoteCore} = require(path.join(root, 'src/core/rust-normalizer.js'));
  const {createRustNoteBus, readRustNoteBus} = require(path.join(root, 'src/core/rust-note-bus.js'));
  const {createRustTransportBackend} = require(path.join(root, 'src/audio/rust-transport.js'));
  const transportModule = require(path.join(root, 'src/audio/audio-transport.js'));
  const metronomeModule = require(path.join(root, 'src/audio/metronome.js'));
  const clickModule = require(path.join(root, 'src/audio/click.js'));
  const {createRustClickControllerBackend} = require(path.join(root, 'src/audio/rust-click-controller.js'));
  const clickController = createRustClickControllerBackend(exports);
  const {createRustMetronomeBackend} = require(path.join(root, 'src/audio/rust-metronome.js'));
  const loopFormatModule = require(path.join(root, 'src/record/loop-format.js'));
  const {createRustLoopFormatBackend} = require(path.join(root, 'src/record/rust-loop-format.js'));
  const setupModule = require(path.join(root, 'src/record/setup.js'));
  const {createRustSetupBackend} = require(path.join(root, 'src/record/rust-setup.js'));
  const setups = createRustSetupBackend(exports);
  const sessionModule = require(path.join(root, 'src/record/note-session.js'));
  const {createRustSessionBackend} = require(path.join(root, 'src/record/rust-session.js'));
  const looperModule = require(path.join(root, 'src/record/note-looper.js'));
  const {createRustLooperBackend} = require(path.join(root, 'src/record/rust-looper.js'));
  const takeModule = require(path.join(root, 'src/record/note-take.js'));
  const {createRustTakeBackend} = require(path.join(root, 'src/record/rust-take.js'));
  const expressionModule = require(path.join(root, 'src/input/note-expression.js'));
  const {createRustExpressionBackend} = require(path.join(root, 'src/input/rust-expression.js'));
  const takeLogModule = require(path.join(root, 'src/record/take-log.js'));
  const {createRustTakeLogBackend} = require(path.join(root, 'src/record/rust-take-log.js'));
  const takesModule = require(path.join(root, 'src/record/takes.js'));
  const {createRustTakeShelfBackend} = require(path.join(root, 'src/record/rust-take-shelf.js'));
  const takeShelf = createRustTakeShelfBackend(exports), takeShelves = [];
  takesModule.installRustTakeShelf({...takeShelf, create(...args) {
    used.takeShelf++; const shelf = takeShelf.create(...args); takeShelves.push(shelf); return shelf;
  }});
  const recorderModule = require(path.join(root, 'src/record/recorder.js'));
  const {createRustRecorderBackend} = require(path.join(root, 'src/record/rust-recorder.js'));
  const recorder = createRustRecorderBackend(exports), recorders = [];
  recorderModule.installRustRecorder({...recorder, create(...args) {
    used.recorder++; const instance = recorder.create(...args); recorders.push(instance); return instance;
  }});
  const instrumentsModule = require(path.join(root, 'src/audio/instruments.js'));
  const {createRustInstrumentsBackend} = require(path.join(root, 'src/audio/rust-instruments.js'));
  const mixerShapeModule = require(path.join(root, 'src/audio/mixer-shape.js'));
  const mixerModule = require(path.join(root, 'src/audio/mixer.js'));
  const {createRustMixerBackend} = require(path.join(root, 'src/audio/rust-mixer.js'));
  const settingsModule = require(path.join(root, 'src/core/settings.js'));
  const {createRustSettingsBackend} = require(path.join(root, 'src/core/rust-settings.js'));
  const storeBackendModule = require(path.join(root, 'src/core/store-backend.js'));
  const {createRustStoreBackend} = require(path.join(root, 'src/core/rust-store.js'));
  const appSettingsModule = require(path.join(root, 'src/core/app-settings.js'));
  const {createRustAppSettingsBackend} = require(path.join(root, 'src/core/rust-app-settings.js'));
  const midiInputModule = require(path.join(root, 'src/input/midi.js'));
  const {createRustMidiBackend} = require(path.join(root, 'src/input/rust-midi.js'));
  const midiInput = createRustMidiBackend(exports);
  const {createRustSceneCatalogBackend, installRustSceneCatalog} = require(path.join(root, 'src/core/rust-scene-catalog.js'));
  const constellationVoicesModule = require(path.join(root, 'scenes/constellation/rust-voices.js'));
  const orbLightModule = require(path.join(root, 'scenes/constellation/orb-light.js'));
  const {createRustOrbLightBackend} = require(path.join(root, 'scenes/constellation/rust-orb-light.js'));
  const orbLight = createRustOrbLightBackend(exports);
  const sceneQualityModule = require(path.join(root, 'src/core/scene-quality.js'));
  const {createRustSceneQualityBackend} = require(path.join(root, 'src/core/rust-scene-quality.js'));
  const sceneQuality = createRustSceneQualityBackend(exports);
  sceneQualityModule.installRustSceneQuality({...sceneQuality,
    controller(...args) { used.sceneQuality++; return sceneQuality.controller(...args); },
    create(...args) { used.sceneQuality++; return sceneQuality.create(...args); }});
  const waterModule = require(path.join(root, 'scenes/systems/water.js'));
  const {createRustWaterBackend} = require(path.join(root, 'scenes/systems/rust-water.js'));
  const water = createRustWaterBackend(exports);
  waterModule.installRustWater({...water, ...Object.fromEntries(
    ['createCurrents', 'createWaves', 'sampleGrid', 'spring', 'driftTurn'].map(name => [name,
      (...args) => { used.water++; return water[name](...args); }]))});
  const keyboardViewModule = require(path.join(root, 'src/ui/keyboard.js'));
  const {createRustKeyboardViewBackend} = require(path.join(root, 'src/ui/rust-keyboard.js'));
  const pitch = readRustNoteCore(exports), bus = readRustNoteBus(exports), transport = createRustTransportBackend(exports);
  const metronome = createRustMetronomeBackend(exports);
  const loopFormat = createRustLoopFormatBackend(exports);
  const session = createRustSessionBackend(exports);
  const looper = createRustLooperBackend(exports), take = createRustTakeBackend(exports);
  const expression = createRustExpressionBackend(exports);
  const takeLog = createRustTakeLogBackend(exports);
  const instruments = createRustInstrumentsBackend(exports);
  const mixer = createRustMixerBackend(exports);
  const settings = createRustSettingsBackend(exports);
  const store = createRustStoreBackend(exports);
  const appSettings = createRustAppSettingsBackend(exports);
  const sceneCatalog = createRustSceneCatalogBackend(exports);
  const constellationVoices = constellationVoicesModule.createRustConstellationVoicesBackend(exports);
  const keyboardView = createRustKeyboardViewBackend(exports);
  const installedCatalogs = new WeakSet();
  function installSceneCatalog(catalog) {
    if (!installedCatalogs.has(catalog)) {
      installRustSceneCatalog(catalog, source => {
        const policy = sceneCatalog(source);
        return {backend: 'rust', ...Object.fromEntries(
          ['clampSetting', 'forSceneLooks', 'migrateSettings', 'lookFor', 'subjectFor'].map(name => [name,
            (...args) => { used.sceneCatalog++; return policy[name](...args); }]))};
      });
      installedCatalogs.add(catalog);
    }
    return catalog;
  }
  const track = (kind, make) => options => {
    const instance = make(options);
    if (kind !== 'normalizer') assert.equal(instance.backend, 'rust', kind + ' must be the actual Rust adapter');
    used[kind]++;
    return instance;
  };
  normalizerModule.installRustNormalizer(track('normalizer', host => createRustNoteNormalizer(host, pitch)));
  busModule.installRustNoteBus(track('bus', options => createRustNoteBus(options, bus)));
  transportModule.installRustTransport({
    timing: transport.timing, tempo: transport.tempo, clampTempo: transport.clampTempo,
    queue: track('queue', options => transport.queue(options)),
    create: track('transport', options => transport.create(options)),
  });
  metronomeModule.installRustMetronome({create: track('metronome', options => metronome.create(options))});
  clickModule.installRustClickController({backend: 'rust', validCountIn: bars => clickController.validCountIn(bars), nextCountIn: bars => clickController.nextCountIn(bars), create: track('clickController', host => clickController.create(host))});
  loopFormatModule.installRustLoopFormat({backend: 'rust',
    sanitize(...args) { used.loopFormat++; return loopFormat.sanitize(...args); },
    tidy(...args) { used.loopFormat++; return loopFormat.tidy(...args); },
  });
  sessionModule.installRustSession({backend: 'rust', ...Object.fromEntries(
    ['keySignature', 'tracks', 'takeTracks', 'midi', 'midiFile', 'manifest', 'readme', 'pack'].map(name => [name,
      (...args) => { used.session++; return session[name](...args); }]))});
  setupModule.installRustSetups({backend: 'rust', create: track('setups', setups.create)});
  looperModule.installRustLooper(track('looper', looper));
  expressionModule.installRustExpression(track('expression', expression));
  takeLogModule.installRustTakeLog(track('takeLog', takeLog.create));
  instrumentsModule.installRustInstruments(track('instruments', instruments));
  mixerShapeModule.installRustMixerShape(options => { used.mixerShape++; return mixer.shape(options); });
  mixerModule.installRustMixer(track('mixer', mixer.create));
  settingsModule.installRustSettings({...settings, ...Object.fromEntries(
    ['parseSettings', 'splitVersion', 'loadSettings', 'encodeSettings', 'encodeLegacySettings', 'legacyPrintOf'].map(name => [name,
      (...args) => { used.settings++; return settings[name](...args); }]))});
  storeBackendModule.installRustStore({initialSession: store.initialSession, create: track('store', store.create)});
  appSettingsModule.installRustAppSettings({instrumentDefaults: appSettings.instrumentDefaults,
    createModel: track('settingsModel', appSettings.createModel), createSwitch: track('sceneSwitch', appSettings.createSwitch)});
  midiInputModule.installRustMidiInput({backend: 'rust', createMidiInput: track('midiInput', midiInput.createMidiInput),
    parseMIDI(...args) { used.midiInput++; return midiInput.parseMIDI(...args); },
    bendSemitones(...args) { used.midiInput++; return midiInput.bendSemitones(...args); }});
  constellationVoicesModule.installRustConstellationVoices(track('constellationVoices', constellationVoices));
  orbLightModule.installRustOrbLight({...orbLight, create: track('orbLight', orbLight.create)});
  keyboardViewModule.installRustKeyboardView(track('keyboardView', keyboardView));
  takeModule.installRustTake({backend: 'rust', ...Object.fromEntries(
    ['stamp', 'toRecord', 'fromRecord', 'stale', 'rate', 'frames', 'fileName', 'title'].map(name => [name,
      (...args) => { used.take++; return take[name](...args); }]))});
  loaded = {rhodesControlModule,rhodesControl,
    instrumentCatalogModule: {...catalogModule}, installSceneCatalog, sceneQualityModule: {...sceneQualityModule}, canvasInputModule: {...canvasInputModule}, keyboardInputModule: {...keyboardInputModule}, keyActivationModule: {...keyActivationModule}, layersModule: {...layersModule}, sceneRegistryModule: {...sceneRegistryModule},
    loopPersistenceModule: {...loopPersistenceModule}, timelineNotesModule:{...timelineNotesModule}, timelineViewportModule: {...timelineViewportModule}, timelineEditModule: {...timelineEditModule}, computerKeysModule: {...computerKeysModule},
    musicModule: {...musicModule}, readoutModule: {...readoutModule},
    setupModule: {...setupModule}, takesModule: {...takesModule}, recorderModule: {...recorderModule},
    keyboardViewModule: {...keyboardViewModule},
    normalizer: {...normalizerModule, createNoteNormalizer: track('normalizer', host => createRustNoteNormalizer(host, pitch))},
    bus: {...busModule, createNoteBus: track('bus', options => createRustNoteBus(options, bus))},
    // A configurable export bag, like the VM linker's own modules: several files export `create`/`queue` and run()
    // merges those names. The actual namespace/object/functions stay the installed Node instances.
    transportModule: {...transportModule}, metronomeModule: {...metronomeModule}, loopFormatModule: {...loopFormatModule}, sessionModule: {...sessionModule}, looperModule: {...looperModule}, takeModule: {...takeModule}, takeLogModule: {...takeLogModule}, instrumentsModule: {...instrumentsModule}, mixerShapeModule: {...mixerShapeModule}, mixerModule: {...mixerModule}, settingsModule: {...settingsModule}, storeBackendModule: {...storeBackendModule}, appSettingsModule: {...appSettingsModule}, used,
  };
  process.on('exit', code => {
    for (const model of persistenceModels) model.dispose();
    try { assert.equal(exports.note_loop_persistence_live(), 0, 'fixture loop-persistence models released'); }
    catch (error) { console.error(error); process.exitCode = 1; }
    for (const recorder of recorders) {
      try { recorder.dispose(); } catch (error) { console.error('FAIL Rust recorder fixture cleanup:', error); process.exitCode = 1; }
    }
    try { for (let kind = 0; kind < 2; kind++) assert.equal(exports.note_recorder_live(kind), 0, 'fixture recorder owners/requests released'); }
    catch (error) { console.error(error); process.exitCode = 1; }
    for (const shelf of takeShelves) {
      try { shelf.dispose(); } catch (error) { console.error('FAIL Rust take-shelf fixture cleanup:', error); process.exitCode = 1; }
    }
    try { for (let kind = 0; kind < 3; kind++) assert.equal(exports.note_take_shelf_live(kind), 0, 'fixture shelves/requests/statistics released'); }
    catch (error) { console.error(error); process.exitCode = 1; }
    // These original fixtures own their registries for the process lifetime.
    // Explicit async/late-load lifetime checks live in rust-scene-registry.mjs.
    for (const host of sceneRegistries) {
      try { host.shutdown(); } catch (error) { console.error('FAIL Rust scene fixture cleanup:', error); process.exitCode = 1; }
    }
    try {
      assert.equal(exports.note_scene_registry_live_states(), 0, 'fixture registries released');
      assert.equal(exports.note_scene_registry_live_requests(), 0, 'fixture registry operations released');
    } catch (error) { console.error(error); process.exitCode = 1; }
    if (code !== 0) return;
    const expected = (process.env.NOTE_TEST_CORE_EXPECT || '').split(',').filter(Boolean);
    for (const name of expected) if (!(used[name] > 0)) {
      console.error('FAIL Rust contract fixture never created the requested backend: ' + name);
      process.exitCode = 1;
    }
    console.log('Rust fixture backends: ' + JSON.stringify(used));
  });
  return loaded;
}

module.exports = {loadRustTestBackend};
if (process.env.NOTE_TEST_CORE === 'rust') loadRustTestBackend();
