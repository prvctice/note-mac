/* The instrument: NOTE's boot. src/app.ts imports this module after the audio, scene and record modules it uses (which
   evaluate first, in their old order) and before the interface. Evaluating it builds the instrument, top to bottom in
   the order below, which is load-bearing (docs/architecture.md): every module it creates is a factory with a typed host,
   the note bus's destinations subscribe in the order they hear a note, and listeners register where their sections
   always had them. It exports the instrument's API, the parts the interface wires to, connectInterface() for what the
   interface hands back, and the readings the test facade adds (src/core/test-facade.ts).

   The parts reach one another through callbacks; a callback made before the part it names exists runs only once boot
   has made that part. Those parts are declared first (MADE BELOW) and assigned where they are made. */
// The core state layer, the note path and the inputs that play through it (src/core, src/input).
import {NoteStorage} from './storage.js';
import {settingsBackend} from './settings.js';
import {sceneQualityBackend} from './scene-quality.js';
import {NoteStore} from './store.js';
import {SCALES} from './note-normalizer.js';
import {createNoteNormalizer} from './note-normalizer.js';
import {attachKeyboard, keyboardInputBackend} from '../input/keyboard.js';
import {attachComputerKeys} from '../input/computer-keys.js';
import {keysTarget} from '../input/keys-target.js';
import {attachCanvas, canvasInputBackend} from '../input/canvas-touch.js';
import {midiInputBackend} from '../input/midi.js';
export {platform} from '../platform/index.js';
import {guardZoom} from '../input/zoom-guard.js';
import {videoInput} from '../input/shimmer-camera.js';
// Audio, recording and the keyboard's own UI: created and wired here.
import {windowEmitter} from './host.js';
import {ROOT_NAMES, SCALE_LABELS, keyName, musicBackend} from './music.js';
import {armedTrackLevel, createMixer} from '../audio/mixer.js';
import {trackChannel} from './tracks.js';
import {createClick, clickControllerBackend, validCountIn} from '../audio/click.js';
import {createTakeLog} from '../record/take-log.js';
import {appRelease} from './release.js';
import {createTakeShelf, takeShelfBackend} from '../record/takes.js';
import {createRecorder} from '../record/recorder.js';
import {setupsBackend} from '../record/setup.js';
import {createKeyboardView, ONE_OCTAVE_BELOW, KEY_LEAST} from '../ui/keyboard.js';
import {createReadout, createHint} from '../ui/readout.js';
import {timelineEditBackend} from '../ui/timeline-edit.js';
import {timelineNotesBackend} from '../ui/rust-timeline-notes.js';
import {timelineViewportBackend} from '../ui/rust-timeline-view.js';
import {loopPersistenceBackend} from '../record/rust-loop-persistence.js';
import {createTakesView} from '../ui/takes-shelf.js';
import {createSoundControls} from '../ui/sound-controls.js';
import type {SoundControlsHost} from '../ui/sound-controls.js';
import {createSoundPad} from '../ui/sound-pad.js';
import {createLayers, layersBackend} from '../ui/layer.js';
import {sceneRegistryBackend} from './scene-registry.js';
import {keyActivationBackend} from '../input/key-activation.js';
import {platform} from '../platform/index.js';
import {TRACK_COUNT} from './tracks.js';
// The scenes (the host, which draws, Pool's opening), the main loop and Galaxy, the instrument's own fluid light.
import {createSceneWiring} from './scene-wiring.js';
import {createFrameLoop} from './frame-loop.js';
import {createRestorableGalaxy} from '../../scenes/galaxy/app-scene.js';
// The instrument's settings: its defaults, loading, scene snapshots and switching.
import {createSettingsModel, createSceneSwitch} from './app-settings.js';
// The modules src/app.ts has already evaluated, imported for their APIs.
import {NoteAudioEngine} from '../audio/audio-engine.js';
import {NoteInstruments, instrumentCatalogBackend} from '../audio/audio-instruments.js';
import {rhodesControlBackend} from '../audio/rust-rhodes-control.js';
import {NoteTransport} from '../audio/audio-transport.js';
import {NoteMetronome} from '../audio/metronome.js';
import {NoteAudioSuite} from '../audio/audio-suite.js';
import {NoteLooper} from '../record/note-looper.js';
import {NoteSession} from '../record/note-session.js';
import {NoteLibrary} from '../record/note-library.js';
import {NoteBatch} from '../record/note-library-batch.js';
import {NoteTake} from '../record/note-take.js';
import {NoteExport} from '../record/note-export.js';
import {NoteWelcomeScenes} from '../ui/welcome-scenes.js';
import {NoteExpression, provideExpression} from '../input/note-expression.js';
import {NotePrism} from '../../scenes/prism/prism-scene.js';
import {NoteSkate} from '../../scenes/walk/skate-scene.js';
import type {AppSettings} from './app-settings.js';
import type {HeldNote, PulseNote, NoteBus} from './note-bus.js';
import type {Instrument, InterfaceLinks, Parts, TestReadings} from './instrument.js';
import type {AudioEngine, EngineVoice} from '../audio/audio-engine.js';
import type {InstrumentSelection} from '../audio/instruments.js';
import type {Mixer} from '../audio/mixer.js';
import type {Click} from '../audio/click.js';
import type {TakeLog} from '../record/take-log.js';
import type {TakeShelf} from '../record/takes.js';
import type {Recorder} from '../record/recorder.js';
import type {LooperHost} from '../record/looper-host.js';
import type {Looper} from '../record/note-looper.js';
import type {TakesView} from '../ui/takes-shelf.js';
import type {KeyboardView} from '../ui/keyboard.js';
import type {KeyboardInput} from '../input/keyboard.js';
import type {CanvasInput, PointerClaim} from '../input/canvas-touch.js';
import type {ComputerKeysInput} from '../input/computer-keys.js';
import type {MidiInput, MidiNavigator} from '../input/midi.js';
import type {NoteExpressionState} from '../input/note-expression.js';
import type {RestorableGalaxy} from '../../scenes/galaxy/app-scene.js';
import type {FrameLoop} from './frame-loop.js';
import {sceneSender} from '../desktop/video-out.js';
import {createFilmStage, filmPresentation, filmTimers, installFilmStage, sceneGround} from './film.js';
import {holdSceneQuality, pictureQuality} from './scene-quality.js';

// ===== MADE BELOW (see the header): declared here, assigned where each is made.
let settings!: AppSettings;
let galaxy!: RestorableGalaxy, frameLoop!: FrameLoop, keyboardView!: KeyboardView;
let engine!: AudioEngine, instruments!: InstrumentSelection, mixer!: Mixer, click!: Click;
let takeLog!: TakeLog, takeShelf!: TakeShelf, takesView!: TakesView, recording!: Recorder;
let noteBus!: NoteBus, activeNotes!: Map<number, HeldNote>, releasing!: EngineVoice[];
let musicalExpression: NoteExpressionState | null = null;
let looperHost: LooperHost | null = null, welcomeScenes: {stop(): void} | null = null;
let keyboardInput: KeyboardInput | undefined, computerKeys: ComputerKeysInput | undefined, canvasInput: CanvasInput | undefined;
let midiKeyboard: MidiInput | undefined;
// What the interface hands back once src/app.ts has made it (connectInterface): the instrument's events reach it here.
let links: InterfaceLinks = {menus: null, player: null, output: null};

const startupParams = new URLSearchParams(location.search);
let firstSceneVisit = false;
try { firstSceneVisit = !NoteWelcomeScenes.hasSavedScene(NoteStorage.readText('settings')); } catch (_) {}
const audioOnly = startupParams.has('audioOnly');
const canvas = document.getElementById('light-canvas') as HTMLCanvasElement;
function looper(): Looper | null { return looperHost ? looperHost.looper : null; }
// The held notes and the audio pulses (180 ms each): what the scenes and Pool see as sounding.
function allNotes(): Map<number, HeldNote | PulseNote> { const pulses = noteBus.pulses; return pulses.size ? new Map<number, HeldNote | PulseNote>([...activeNotes, ...pulses]) : activeNotes; }

// ===== SCENES
// The scene host and the table on it, which scene draws, the ground's page classes and Pool opening the page:
// src/core/scene-wiring.ts (the contract: scene-registry.ts; the table: scenes.ts).
// The one tempo the page shows: the click's (src/audio/click.ts: settings.bpm on the website; on the desktop the
// engine's, or a request it has not answered yet), never the saved cache. The scenes, the transport and the looper read it.
const shownTempo = () => click ? click.tempo() : settings.bpm;
const scenes = createSceneWiring({params: startupParams, settings: () => settings, tempo: shownTempo, held: () => activeNotes, notes: allNotes,
  expression: () => musicalExpression && musicalExpression.value, surface: canvas, galaxy: () => galaxy.scene,
  page: {prism: NotePrism, skate: NoteSkate}, instrument: () => api});
const sceneHost = scenes.host;

// ===== SETTINGS
// Stored as note.settings and, for a rollback, vizi-light-v1 in the previous release's format (storage.ts), loaded by
// settings.ts. src/core/app-settings.ts holds the instrument's defaults (every scene's settings, with their ranges,
// options and migrations, are declared with the scene in scene-catalog.ts), the schema settings.ts loads through, a
// scene's snapshot, and switching scenes.
const settingsModel = createSettingsModel({catalog: NoteScenes, storage: NoteStorage,
  // A strip per track a song may use (platform.mixerTracks: the desktop's four, the website's two), and Master.
  normalizeMixer: values => NoteAudioEngine.mixerShape(platform.mixerTracks).normalize(values),
  applyMinimums: s => NoteInstruments.applyMinimums(s)});
// A save on a visual taken out of the app (Ink, its old name Paper, Nature ...) loads on the default visual with its
// remembered settings gone: the core's scene migration decides that (rust/src/scene_catalog.rs, B9). A world the catalog
// does not know for any other reason opens the default visual too (the loader alone would draw it as Galaxy).
settings = settingsModel.load();
Object.assign(settings, NoteScenes.fixedSettings());
if (!NoteScenes.byId(settings.world)) { settings.world = settingsModel.defaults.world; settings.ground = settingsModel.defaults.ground; }
// The store owns this object from here on: the instrument reads and writes settings.x, saveSettings() commits.
NoteStore.adoptSettings(settings);
// The settings came from vizi-light-v1: the first load after the key's rename, or the previous release wrote them after
// a rollback (storage.ts: the mirror). Keep them under note.settings now (and vizi-light-v1, as every write).
if (NoteStorage.origin('settings') === 'legacy') NoteStore.commitSettings({now: true});
// Each scene's settings are remembered in settings.worlds while another shows.
const sceneSwitch = createSceneSwitch({catalog: NoteScenes, model: settingsModel, settings: () => settings,
  visualWorld: scenes.visualWorld, welcome: () => welcomeScenes,
  save: saveSettings, applyGround: scenes.applyGround, refreshControls: () => { refreshControls(); }, ensureDucks: () => { galaxy.ensureDucks(); }});
// Every change goes through the store: it tells its subscribers and writes note.settings (coalesced, flushed on
// pagehide and when the page is hidden; a failed write reaches the storage error channel). Adopting first keeps the
// store on whatever object `settings` is (a no-op unless it was replaced without adoptSettings).
function saveSettings() { NoteStore.adoptSettings(settings); NoteStore.commitSettings(); if (engine) platform.settingsChanged(engine, settings); }

// ===== THE KEYS AND THE READOUTS
// The pitch rules (range, transposition, In key, positions, velocities) are the note normalizer's (note-normalizer.ts);
// this page gives it the settings and the on-screen keys, whose DOM, lights and octave shift are src/ui/keyboard.ts (its
// keyBounds is where a pitch's key is). The names (roots, scales, the key, chords) are src/core/music.ts. The readout of
// what is sounding (the Display's, the fingertip tag's) and the hint are src/ui/readout.ts; all three answer notes as
// note bus destinations ('keys', 'readout', 'hint', NOTES below).
// A key's x is where it sits across the keys, which span the window under the rail (the split view leaves them whole):
// every scene spreads that across its own opening, so the lowest key lights the scene's left edge wherever the scene is.
const normalizer = createNoteNormalizer({
  settings: () => settings,
  keyBounds: pitch => keyboardView.keyBounds(pitch),
  viewportWidth: () => window.innerWidth,
  compact: () => document.body.classList.contains('instrument-ui')
});
const emit = windowEmitter(window);
// One seam for the instrument's readouts: the Display listens to note-readout. Its detail is any of {note, bpm, key,
// sound}; the store's session.readout has them all for a late listener.
const readout = createReadout({document, held: () => activeNotes, pointers: () => canvasInput ? canvasInput.pointers : 0, emit, store: NoteStore});
const hint = createHint(document, () => { NoteStore.setSession({played: true}); });
// How many octaves the keys show is decided by the keys' own room (the window less the chord plate and the ‹ ›), not by
// the window: two while each of the fifteen white keys gets KEY_LEAST, else one octave of wide keys.
// Phones keep their rule (one octave under ONE_OCTAVE_BELOW, thumb-sized). The Rust layout reads a
// viewport's width against ONE_OCTAVE_BELOW, so it is handed a width on the side of that line the room chose.
const keysEl = document.getElementById('keys');
const coarse = window.matchMedia?.('(pointer: coarse)');
const twoOctaves = (): boolean => {
  if (coarse?.matches && window.innerWidth < ONE_OCTAVE_BELOW) return false;
  const room = keysEl?.getBoundingClientRect().width || 0;
  return !room || room / 15 >= KEY_LEAST;
};
let keysTwo = true; // what the keys were last built for
keyboardView = createKeyboardView({
  document, normalizer,
  settings: () => settings,
  viewportWidth: () => (keysTwo = twoOctaves()) ? Math.max(window.innerWidth, ONE_OCTAVE_BELOW) : Math.min(window.innerWidth, ONE_OCTAVE_BELOW - 1),
  held: () => activeNotes,
  keyChanged: () => { readout.key(keyName(settings)); },
  releaseAll: () => { releaseAllNotes(true); },
  save: saveSettings,
  prepare: () => { engine.prepare(normalizer.pitchLow(), normalizer.pitchHigh()); }
});

// ===== WEBGL SETUP
// Galaxy (scenes/galaxy/app-scene.ts) on the playing surface, made now: its WebGL 2 context, every program and the
// fields; no WebGL 2 or float targets is the recovery screen. It is the scene host's 'cloud' entry and the note bus's
// 'galaxy' destination (NOTES below), and draws the Pool ground when Pool is not a scene (?sharedPool=0).
// A lost context is Galaxy's to recover: it waits for the browser to restore it and builds itself again there; only if
// the context does not come back is it the recovery screen. The scene host recovers its own scenes' canvases (a fresh
// canvas and a reload), so the recovery screen leaves those alone too (src/core/startup.ts).
function fatal(msg: string): never {
  window.NoteRecovery.show(msg);
  throw new Error(msg);
}
galaxy = createRestorableGalaxy({canvas, fatal, settings: () => settings,
  unrecoverable: () => { window.NoteRecovery.show('Graphics were interrupted. Download your takes, then reload. Closing other graphics-heavy tabs may help.'); },
  // An inactive Galaxy surface can take longer to restore on a busy GPU.
  // Do not pause a playing song while another scene is actually drawing.
  // Recording, export, startup and a visible fallback keep their deadline.
  deferTimeout: () => {
    if (looper()?.state !== 'playing' || recording.state !== 'idle' || film.active || scenes.pending()) return false;
    const drawing = sceneHost.drawing();
    return !!drawing && drawing.id !== 'cloud' && drawing === sceneHost.active() && sceneHost.ready();
  },
  showing: () => !(scenes.poolActive() || scenes.sceneActive()),
  clock: () => ({now: frameLoop.now, dt: frameLoop.dt}), held: () => activeNotes,
  poolView: !scenes.poolRequested,
  // Its held notes breathe on the film's clock while a video is made (src/core/film.ts), else on the page's.
  timers: filmTimers,
  onDucks: state => { if (state === 'failed') { settings.ducks = false; saveSettings(); } refreshControls(); }});
window.NoteRecovery.graphics = target => galaxy.recovers(target) || !!sceneHost.ownsContext?.(target);

// ===== POOL
// Pool opening the page: the loading cover waits for its first presented frame and notes wait for it (scene-wiring.ts).
const requestedScene = window.NoteScenes && window.NoteScenes.resolve(startupParams.get('scene'));
scenes.startOpening(requestedScene);

// ===== AUDIO
// The live audio (src/audio/live-audio.ts): the context and graph (audio-engine.js), the transport the loop and the
// metronome schedule on, mute, the taps a take records, the output level, every voice. ?mute=1 is hard silence there:
// the mix is never connected to the speakers. The instrument selection and each loop track's instrument are
// src/audio/instruments.ts; setups (capture, open, roll back) are src/record/setup.ts.
const hardMute = /[?&]mute=1/.test(window.location.search);
NoteStore.setSession({muted: hardMute, inputReady: !scenes.pending(), loading: scenes.pending()});
// The recovery screen takes the instrument out of play (startup.js says so with note-recovery).
window.addEventListener('note-recovery', event => { if (!(event as CustomEvent<{waiting?: boolean}>).detail?.waiting) NoteStore.setSession({inputReady: false}); });
// Explicit input for the retired Web Audio sampler, for example ?engine=legacy&samples=/test-bank/.
const sampleDirectory = startupParams.get('engine') === 'legacy' && startupParams.get('samples');
const sampleBase = sampleDirectory ? new URL(sampleDirectory, location.href) : undefined;
if (sampleBase && !sampleBase.pathname.endsWith('/')) sampleBase.pathname += '/';
const audio = platform.audio({
  sampleBase,
  Engine: NoteAudioEngine, Transport: NoteTransport, hardMute, tracks: platform.mixerTracks,
  settings: () => settings, tempo: shownTempo,
  instrumentsInUse: () => instruments.instrumentsInUse(),
  instrumentFor: owner => instruments.instrumentFor(owner),
  looper,
  range: () => ({low: normalizer.pitchLow(), high: normalizer.pitchHigh()}),
  bus: () => noteBus,
  document, store: NoteStore,
  contextCreated: ctx => { recording.contextCreated(ctx); },
  interrupted: () => { recording.stop('Audio was interrupted. Download and check your take.'); looper()?.stop('Loop paused because audio was interrupted.'); },
  started: () => { click.started(); },
  refreshControls: () => { refreshControls(); }
});
engine = audio.engine;
const transport = audio.transport;
function ensureAudio() { audio.ensure(); }
instruments = platform.instruments({
  Instruments: NoteInstruments, Transport: NoteTransport, tracks: TRACK_COUNT, engine, defaults: settingsModel.defaults,
  settings: () => settings,
  looper,
  releasePlayer: () => { releaseAllNotes(true); },
  sound: name => { readout.sound(name); },
  save: saveSettings, refreshControls: () => { refreshControls(); }, publishMixer: () => { mixer?.publish(); },
  ensureAudio, status: text => { audio.status(text); },
  range: () => ({low: normalizer.pitchLow(), high: normalizer.pitchHigh()})
});
musicalExpression = NoteExpression.create();
// The scenes read it as they draw (note-expression.ts's currentExpression).
provideExpression(() => musicalExpression && musicalExpression.value);
const setups = platform.setups({
  settings: () => settings,
  adopt: saved => { settings = NoteStore.adoptSettings(settingsModel.load(saved)); return settings; },
  muted: () => audio.muted, hardMuted: () => engine.hardMuted, setMuted: m => { audio.setMuted(m); },
  recording: () => recording.active,
  looper,
  releaseAll: () => { releaseAllNotes(); },
  click: {stop: () => { click.stop(); }, start: () => { click.start(); }, sync: () => { click.sync(); }, showTempo: () => { click.showTempo(); }},
  instruments,
  save: saveSettings, applyGround: scenes.applyGround, buildKeyboard: () => { keyboardView.build(); }, applyKeyboardMin,
  applySound: () => { engine.applySoundSettings(settings); }, publishMixer: () => { mixer.publish(); }, refreshControls: () => { refreshControls(); }
});

// ===== THE INSTRUMENT'S API (src/core/instrument.ts): what the interface and the scenes use.
const api: Instrument = {
  get expression() { return musicalExpression && musicalExpression.value; },
  get sceneWorld() { return scenes.visualWorld(); },
  // A scene's settings as a draft, and a draft applied (src/core/app-settings.ts: each kept to its range or options).
  getSceneSettings: world => sceneSwitch.getSceneSettings(world),
  applySceneSettings: (world, draft) => { sceneSwitch.applySceneSettings(world, draft); },
  captureSetup: () => setups.capture(),
  // All or nothing: a setup whose instrument cannot load leaves the current setup exactly as it was.
  restoreSetup: setup => setups.restore(setup),
  get recordingActive() { return recording.active; },
  // The tempo's one owner (click.tempo: the settings on the website, the engine on the desktop).
  get tempo() { return click.tempo(); },
  setMuted: m => { audio.setMuted(m); },
  outputLevel: () => audio.outputLevel(),
  visualLevel: () => audio.visualLevel?.() ?? audio.outputLevel(),
  // Bars of count-in (0, 1 or 2; saved) before a take that starts from a stop; anything else is ignored.
  // Its one owner is the click's (the settings on the website, the engine on the desktop).
  get metronomeVolume() { return click.volume.value(); },
  set metronomeVolume(percent) {
    if (Number.isInteger(percent) && percent >= 0 && percent <= 100 && percent !== click.volume.value()) click.volume.set(percent);
  },
  onMetronomeVolume: fn => click.volume.onChange?.(fn) ?? (() => {}),
  get countIn() { return click.countIn.value(); },
  set countIn(bars) { const v = Number(bars); if (!validCountIn(v) || v === click.countIn.value()) return; click.countIn.set(v); },
  onCountIn: fn => click.countIn.onChange?.(fn) ?? (() => {}),
  // The beat the click stands on right now while it sounds (enabled and a transport running: the tracks' beat, below 0
  // in a count-in); null while it is silent. The Display's metronome swings on it.
  get clickBeat() { return click.beat(); },
  // What the Display shows from here (each change also goes out as a note-readout event).
  get readout() { return {note: readout.note, bpm: Math.round(click.tempo()), key: keyName(settings), sound: NoteInstruments.resolve(settings.instrument).name}; },
  // One tap of the click (the rail's metronome and Play → Key & tempo's Click): see src/audio/click.ts.
  toggleMetronome: () => { click.tap(); },
  get sharedPoolSettings() { return {active: scenes.poolActive(), ducks: settings.ducks as boolean, weather: settings.weather, intensity: settings.weatherIntensity, exposure: settings.exposure, roomLight: settings.roomLight as number, pet: settings.pet as string}; },
  tapTempo: () => { click.tapTempo(); },
  setTempo: bpm => { click.setTempo(bpm); },
  stopRecording: notice => { recording.stop(notice); },
  // A take: film + sound where the browser can film the scene, else sound only (mode forces one).
  startRecording: mode => recording.start(mode || (recording.filmSupported() ? 'video' : 'audio')),
  get muted() { return audio.muted; },
  get midiOnly() { return !!audio.midiOnly; },
  get ctx() { return audio.ctx; },
  get masterGain() { return engine.taps && engine.taps.monitor; },
  get output() { return engine.output; },
  ensureAudio,
  get externalBus() { return audio.externalBus; },
  get recordingInput() { return audio.recordingInput; },
  disconnectMIDI: () => { midiKeyboard!.disconnect(); },
  panicMIDI: () => { midiKeyboard!.panic(); },
  get inputReady() { return !scenes.pending() && !window.NoteRecovery?.active; },
  // Audio-file energy (sound-playground.ts) shares scene gestures, without synth voices or MIDI notes.
  audioPulse: (band, energy, x, y) => { noteBus.pulse({source: 'external', band, energy, x, y}); },
  clearAudioPulses: () => { noteBus.clearPulses(); },
  // Which instrument each track plays, for the tracks band. selectInstrument is the one writer: setting the armed
  // track's instrument selects it live; another track's only changes what that track plays.
  trackInstrument: t => instruments.trackInstrument(t),
  setTrackInstrument: (t, id) => instruments.setTrackInstrument(t, id),
  // The channel mixer (a strip per track, Master): see MIXER below.
  get mixer() { return mixer; },
  // meter: beats per bar for the first take's length (4).
  // click: the tracks hand every whole beat they run through to the click (sounded while it is enabled);
  // countIn: settings.countIn bars of clicks before any take that starts from a stop (sounded with the click off too).
  get loopTiming() { return click.loopTiming(); },
  preparePlaying: () => audio.preparePlaying(),
  // The note bus's facade (source 'facade', a player source): Pool's own note pads, and the test hooks (used with
  // ?mute=1 by automated verification).
  noteOn: (m, v) => { ensureAudio(); noteBus.on({source: 'facade', midi: m, velocity: v}); },
  noteOff: m => { noteBus.off({source: 'facade', midi: m}); },
  // The note editor's audition: the track's own voice (its loop owner), never the player's, so no take captures it.
  auditionOn: (t, m, v) => { ensureAudio(); audio.auditionOn(t, m, v); },
  auditionOff: (t, m) => { audio.auditionOff(t, m); },
  get activeNotes() { return allNotes(); },
};
// What only the test harnesses read (the test facade adds them to the API; nothing in the app reads them).
export const testReadings: TestReadings = {
  /** What the scenes and the transport read as the tempo. */
  get tempoReaders() { return {scenes: shownTempo(), transport: transport.tempo()}; },
  get coreBackends(): TestReadings['coreBackends'] { return {rhodesControl:rhodesControlBackend(), instrumentCatalog: instrumentCatalogBackend(), noteBus: noteBus.backend || 'typescript', transport: transport.backend || 'typescript', metronome: click.metronome.backend || 'typescript', clickController: clickControllerBackend(), looper: looperHost?.looper.backend || 'typescript', expression: musicalExpression?.backend || 'typescript', takeLog: takeLog?.backend || 'typescript', instruments: instruments?.backend || 'typescript', mixer: mixer?.backend || 'typescript', settings: settingsBackend(), setups: setupsBackend(), sceneQuality: sceneQualityBackend(), canvasInput: canvasInputBackend(), keyboardInput: keyboardInputBackend(), layers: layersBackend(), sceneRegistry: sceneRegistryBackend(), keyActivation: keyActivationBackend(), takeShelf: takeShelfBackend(), recorder: recording.backend || 'typescript', store: NoteStore.backend || 'typescript', settingsModel: settingsModel.backend || 'typescript', sceneSwitch: sceneSwitch.backend || 'typescript', midiInput: midiInputBackend(), sceneCatalog: NoteScenes.backend || 'typescript', keyboardView: keyboardView.backend || 'typescript', music: musicBackend(), readout: readout.backend || 'typescript', hint: hint.backend || 'typescript', timelineEdit: timelineEditBackend(), timelineNotes:timelineNotesBackend(), timelineViewport: timelineViewportBackend(), loopPersistence: loopPersistenceBackend(), computerKeys: computerKeys?.backend || 'typescript'}; },
  loadSignalMedia: async file => { const loaded = sceneHost.loaded('signal'); if (!loaded) throw new Error('Open Signal first.'); const scene = await loaded; return (scene.actions as Record<string, (file: unknown) => unknown>).loadFile(file); },
  resetSignalMedia: () => { sceneHost.action('signal', 'resetSource'); },
  advanceSignalMedia: direction => sceneHost.action('signal', 'advanceSource', direction) || false,
  // 'idle', 'starting', 'recording' or 'stopping' (the take's own state; tests wait on it).
  get recordingState() { return recording.state; },
  get metronomeOn() { return !!settings.metronomeOn; },
  // 'off' | 'armed' (enabled, nothing running: lit and still) | 'sounding' (heard: on a transport's grid or free).
  get metronomeState() { return click.state(); },
  releaseAllNotes,
  get audioEngine() { return engine; },
  get preMaster() { return audio.preMaster; },
  // The looper's host: each track plays as its own owner ('loop:0', 'loop:1', …), with its own instrument.
  loopNoteOn: (m, v, at, track) => { audio.loopNoteOn(m, v, at, track); },
  loopNoteOff: (m, at, track) => { audio.loopNoteOff(m, at, track); },
  followArmedTrack: () => { instruments.followArmedTrack(); },
  get releasing() { return releasing; },
  sceneStats: id => sceneHost.stats(id),
  get skateStats() { return sceneHost.stats('skate'); },
  get prismStats() { return sceneHost.stats('prism'); },
  get sceneStatus() { return sceneHost.state(); },
  get renderScale() { return sceneHost.quality.scale; },
  get pictureQuality() { return pictureQuality(); },
  get audioSuite() { return engine.suite; },
  get lastTakeStats() {
    const stats = takeShelf.lastStats();
    return stats ? Object.assign({}, stats, {held: activeNotes.size, releasing: releasing.length}) : null;
  },
  get glStats() { return galaxy.glStats; },
};
// The recovery screen (startup.js, a classic script) releases every note and stops a take when it interrupts.
window.NoteRecovery.instrument = {releaseAllNotes: () => { releaseAllNotes(); }, stopRecording: notice => { recording.stop(notice); }};

// ===== MIXER
// A strip per track (platform.mixerTracks: Track 1 … Track 4 on the desktop, Track 1 and Track 2 on the website) and
// Master: src/audio/mixer.ts. settings.mixer is the one source
// (saved with the settings, so setups carry it); every change is announced as a 'note-mixer' event {channel, values}.
mixer = createMixer({shape: engine.mixer, engine, settings: () => settings, save: saveSettings, emit});

// ===== METRONOME
// The click (off, armed, sounding) and the tempo: src/audio/click.ts. The tracks hand it every beat they run through
// (loopTiming.click); a take takes the first take's bar 1 from those beats (the take log).
click = platform.click({
  Metronome: NoteMetronome, Transport: NoteTransport, transport,
  ctx: () => audio.ctx, clickBus: () => engine.taps?.click,
  looper,
  settings: () => settings, save: saveSettings, ensureAudio, document, store: NoteStore,
  showBpm: bpm => { readout.publish({bpm}); },
  loopBeat: (when, beat) => { takeLog.loopBeat(when, beat); }
});

// ===== RECORDING
// A take, Film + sound or Sound only: src/record/recorder.ts (MediaRecorder over the scene's canvas and the parallel PCM
// tap, recording integrity). Its MIDI log and session: take-log.ts (the bus's 'take-log' destination). The shelf of
// takes and the Library's batch API: takes.ts; its rows: src/ui/takes-shelf.ts. The instrument's record is the
// Display's ● (transport-ui.ts, through the record menu: design-system.ts). The main loop hands each rendered frame to
// the recorder.
takeLog = createTakeLog({
  Transport: NoteTransport, transport, Session: NoteSession, instruments: NoteInstruments.list,
  ctx: () => audio.ctx, settings: () => settings,
  instrumentFor: owner => instruments.instrumentFor(owner),
  looper,
  scene: () => {
    const world = scenes.visualWorld(), scene = window.NoteScenes && NoteScenes.byId(world), lookId = scene && NoteScenes.lookFor ? NoteScenes.lookFor(world, api.getSceneSettings(world)) : null;
    const look = scene && lookId ? scene.looks.find(l => l.id === lookId) : null;
    return {id: world, name: NoteLibrary.sceneName(world), look: look ? look.name : null};
  },
  release: () => appRelease(),
  OfflineContext: window.OfflineAudioContext, outputGuard: ctx => NoteAudioSuite.outputGuard(ctx)
});
takeShelf = createTakeShelf({
  library: () => NoteLibrary, Batch: NoteBatch, window, navigator,
  recording: () => recording.active,
  render: () => { takesView.render(); },
  stopPlayback: ids => { takesView.stopPlayback(ids); },
  download: (blob, name) => { takesView.download(blob, name); },
  status: text => { recording.status(text); },
  release: () => appRelease(), emit
});
takesView = createTakesView({
  document, window, output: () => links.output ?? undefined, menus: () => links.menus ?? undefined,
  shelf: () => takeShelf, Take: NoteTake, Export: NoteExport,
  library: () => NoteLibrary, navigator, release: () => appRelease(),
  status: text => { recording.status(text); }, emit, URL, Audio,
  // The take player is a layer (release-ui.ts).
  playerChanged: () => { links.player?.changed(); }
});
recording = createRecorder({
  window, document, audio, scenes: sceneHost,
  lightCanvas: canvas, world: scenes.visualWorld,
  interrupted: () => !!window.NoteRecovery?.active,
  held: () => activeNotes, log: takeLog, shelf: takeShelf,
  showTakes: () => { takesView.show(); },
  takeId: () => NoteLibrary.id(),
  stamp: () => NoteTake.stamp(),
  store: NoteStore, emit, worklet: 'src/audio/pcm-recorder.js?v=2'
});

// ===== NOTES -> LIGHT
// Every note takes one path, the note bus (note-bus.ts): the inputs (src/input/*.ts), the transport's playback and the
// instrument's noteOn/noteOff play through it, its one normalizer (note-normalizer.ts) makes each gesture the note it
// plays, and the destinations below answer it. The bus keeps the held notes (activeNotes: pitch -> {voices: owner ->
// Voice, x, y, vel, …}) and the per-owner voice rules: every source (the player, each loop track) sounds its own voice,
// in its own instrument (owner: 'player' or 'loop:<t>'; it decides the instrument and the mixer channel), so one pitch from Track 1, Track 2 and the keys layers instead of cutting off.
// The light is per pitch (scenes, the readout and the keys see pitches). Destinations hear a note in the order they
// subscribe here, and see its light go out in the reverse order.
noteBus = platform.bus({
  normalizer,
  voice: note => audio.voice(note.midi, note.velocity, note.owner),
  ready: () => !(scenes.pending() || window.NoteRecovery?.active),
  pulseReady: () => !(scenes.pending() || audioOnly)
});
activeNotes = noteBus.held;
// Voices in their release tail (the engine's FIFO, capped at 32).
releasing = engine.releasing;

// The welcome scenes give way to the first note asked for.
noteBus.subscribe({name: 'welcome', request: () => { if (welcomeScenes) welcomeScenes.stop(); }});
// The one seam for the player's own notes (keys, computer keys, MIDI, the scene, key activation, the facade): the looper
// captures them (the Tracks band draws only what the looper records).
noteBus.subscribe({name: 'looper',
  press: note => { if (note.player) looper()?.capture(true, note.midi, note.velocity); },
  release: note => { if (note.player) looper()?.capture(false, note.midi, 0); }});
// The take's MIDI log (RECORDING above): every voice that starts and stops, the player's bends, pedal and lifts.
noteBus.subscribe(takeLog.destination);
// Galaxy's water (scenes/galaxy): the strike, the held note breathing light into it while Galaxy shows, a swirl where the
// light lifts; a canvas drag is a current; an audio pulse splashes. Before 'scenes', whichever scene shows: the order of
// the random draws is part of every scene's picture.
noteBus.subscribe(galaxy.noteLight);
// The on-screen key showing the pitch lights one cool white from beneath; harder notes glow brighter.
noteBus.subscribe(keyboardView.destination);
// The scenes' shared musical envelopes (note-expression.ts).
noteBus.subscribe({name: 'expression',
  lightOn: (note, e) => { if (musicalExpression) musicalExpression.press(e.midi, e.velocity); },
  lightOff: (note, midi) => { if (musicalExpression) musicalExpression.release(midi); },
  pulseOn: (pulse, e) => { if (musicalExpression) musicalExpression.press(e.id, e.velocity); },
  pulseOff: id => { if (musicalExpression) musicalExpression.release(id); }});
// The scene host: the active scene plays the note (Pool too: it lights its water once loaded); every loaded one hears
// it end (scene-wiring.ts).
noteBus.subscribe(scenes.destination);
// The readout (what's sounding) after everything else has the note; the hint goes for good on the first one.
noteBus.subscribe(readout.destination);
noteBus.subscribe(hint.destination);
// A MIDI keyboard's other controllers and program changes, for whatever listens (none of them play notes).
noteBus.subscribe({name: 'midi-controls', control: e => { emit('note-midi-control', {type: e.type, number: e.number, value: e.value, channel: e.channel}); }});

// Every note off, every input reset. preservePlaying === true keeps the loop playing (an event, from the blur
// listener, does not).
function releaseAllNotes(preservePlaying?: unknown) {
  if (preservePlaying !== true) looper()?.stop();
  noteBus.releaseAll(preservePlaying === true);
  keyboardInput?.reset();
  canvasInput?.reset();
  computerKeys?.reset();
  midiKeyboard?.reset();
  readout.update(false);
}

// ===== MIDI
// A MIDI keyboard (src/input/midi.ts): devices and hot-plug, the remembered keyboard, the pedal, the wheel, panic.
midiKeyboard = platform.midi({
  settings: () => settings,
  bus: noteBus, document, navigator: navigator as MidiNavigator, storage: NoteStorage, ensureAudio,
  session: midi => { NoteStore.setSession({midi}); }
});

// ===== CONTROLS
// One panel system (src/ui/layer.ts): every surface that opens over the instrument is a layer there; Esc, exclusivity, a
// press outside and session.panel are its. The interface reaches it as the instrument's parts.
const layers = createLayers({document, store: NoteStore});
// The Sound panel's controls (src/ui/sound-controls.ts): instrument and character, Sound on / Muted, Key & tempo.
// refreshControls() renders them after any change (and keeps the Dance Floor's walk mode with the ground).
// Library instruments (desktop) join the panel's instrument list; a change in the library renders it again.
// The square under the instrument (desktop) moves the armed track's sound; its changes redraw only the square.
const soundLibrary = platform.instrumentLibrary(), soundSquare = platform.soundSquare(), soundPad = platform.soundPad();
const soundChannel = () => trackChannel(Math.max(0, looper()?.armed ?? 0));
const soundControlsHost: SoundControlsHost = {
  ...armedTrackLevel(mixer, () => looper()?.armed ?? 0),
  document, settings: () => settings, save: saveSettings, refresh: () => { refreshControls(); },
  instruments: NoteInstruments, selectInstrument: id => { instruments.select(id); }, library: soundLibrary, square: soundSquare, pad: soundPad,
  muted: () => audio.muted, setMuted: v => { if (!v) ensureAudio(); audio.setMuted(v); },
  engine,
  scales: Object.keys(SCALES), scaleLabels: SCALE_LABELS, rootNames: ROOT_NAMES,
  setScale: v => { settings.scale = v; keyboardView.rebuildScale(); saveSettings(); refreshControls(); },
  setScaleMode: v => { settings.scaleMode = v; releaseAllNotes(true); keyboardView.rebuildScale(); saveSettings(); refreshControls(); },
  setRoot: root => { settings.root = root; keyboardView.build(); saveSettings(); refreshControls(); },
  click, clampTempo: NoteTransport.clampTempo
};
const soundControls = createSoundControls(soundControlsHost);
/** The Sound and Play panels' host and controller: the state and actions a popped-out Sound or Play window is served
    (src/ui/panels/controls-bridge.ts serveControls, from src/app.ts). */
export const soundPanels = {host: soundControlsHost, controls: soundControls};
soundLibrary?.onChange(() => { refreshControls(); });
// The pad (desktop): the chosen instrument's own two-way surface (src/ui/sound-pad.ts).
if (soundPad) createSoundPad(document.getElementById('sound-pad')!, soundPad, soundChannel);
// A recording dropped on the window (desktop) became an instrument: it is selected for the track you play, and plays
// as it was made.
platform.instrumentCapture()?.onMade(id => { void instruments.select(id); });
function refreshControls() {
  settings.walkMode = settings.ground === 'overflow' ? 'overflow' : 'nature';
  soundControls.render();
}

// ===== STATS
let statsEl: HTMLElement | null = null, frameAvg = 16.7;
function updateStats(dtMs: number) {
  frameAvg = frameAvg * 0.95 + dtMs * 0.05;
  if (settings.showStats && statsEl) {
    // The picture governor (scene-quality.ts): its scale and why it last moved, when it is not drawing at full.
    const q = pictureQuality();
    statsEl.textContent = Math.round(1000 / frameAvg) + ' fps · ' + frameAvg.toFixed(1) + ' ms' +
      (q.level === 'full' ? '' : ' · picture ' + q.scale.toFixed(2) + ' ' + q.level + ' (' + q.reason + ')') + (q.audio === 'strained' ? ' · audio strained' : '');
  }
}

// ===== MAIN LOOP
// src/core/frame-loop.ts: the active scene draws through the scene host (Galaxy and Pool included), then the take's
// film copies the frame.
// A video export's film (src/core/film.ts) holds the live loop and runs its frames itself, one per film frame.
const film = createFilmStage({frameLoop: () => frameLoop, sceneHost, settings: () => settings,
  canvasOf: id => id === 'cloud' ? canvas : sceneHost.canvas(id), presentation: filmPresentation,
  holdQuality: holdSceneQuality,
  note: id => videoInput(id)?.unrepeatable ? 'Uses clips, not live video' : null,
  settle: () => { for (const id of ['signal', 'shimmer']) videoInput(id)!.setActive(sceneHost.drawing()?.id === id); },
  background: sceneGround});
installFilmStage(film);
// Capture in the render task while the WebGL drawing buffer is valid. Never send the offline export.
const project = sceneSender(() => {
  const id = sceneHost.drawing()?.id;
  return !id ? null : id === 'cloud' ? canvas : sceneHost.canvas(id);
});
frameLoop = createFrameLoop({
  // While a film is made no live frame is asked for (the film's frames are run by the film; the loop starts again after).
  requestFrame: callback => { if (!film.active) requestAnimationFrame(callback); },
  // Embedded scene studies reuse the instrument without running this renderer; the recovery screen stops it. A live frame
  // asked for before a film began is dropped.
  halted: () => audioOnly || !!(window.NoteRecovery && window.NoteRecovery.active) || (film.active && !film.driving),
  before: () => { recording.checkScene(); scenes.poolOpening(); },
  resize: () => { galaxy.resize(); },
  expression: dt => { if (musicalExpression) musicalExpression.step(dt); },
  // While Pool opens the page under the cover, only Pool draws (Galaxy, its fallback, waits: nothing drew there before).
  scene: seconds => { if (!scenes.pending() || sceneHost.drawing() === sceneHost.active()) sceneHost.frame(seconds); },
  stats: updateStats,
  // The take's film copies the frame only while it films (without a surface captureFrame copies nothing): the active
  // canvas, a scene-host query, is asked for only then.
  after: () => { if (recording.filming) recording.captureFrame(recording.activeCanvas()); if (!film.active) project?.(); film.afterFrame(); }
});

// ===== BOOT
keyboardView.build(); // gives the normalizer the keys' range, then rebuilds the scale from it
// The inputs play through the note bus only; before a touch on the scene plays, the scene may claim it and Galaxy's
// simple Pool view lends a duck.
keyboardInput = attachKeyboard(document.getElementById('keyboard') as HTMLElement, noteBus, {ensureAudio});
// Esc with nothing open: nothing of its own to close (the side panels and the band take their own Esc).
computerKeys = attachComputerKeys(window, noteBus, {ensureAudio, escape: () => {}, octave: delta => { keyboardView.shiftOctave(delta); },
  // The "Keys play" switch (keys-target.ts): while it says Drums, the piano starts nothing.
  plays: () => keysTarget().target !== 'drums'});
canvasInput = attachCanvas(canvas, noteBus, {
  ensureAudio,
  // The surface is the scene's opening (instrument-frame.css): a touch is a fraction of it, wherever the split view puts it.
  viewport: () => ({width: canvas.clientWidth || window.innerWidth, height: canvas.clientHeight || window.innerHeight}),
  claim: (x, y, e) => sceneHost.pointer(x, y, e) as PointerClaim | null,
  duck: (x, y) => galaxy.duckAt(x, y),
  tag: readout.moveTag,
  released: () => { readout.update(false); }
});
// Hide keys: the keys leave the tab order too.
function applyKeyboardMin() {
  document.body.classList.toggle('kb-min', !!settings.keyboardMin);
  (document.getElementById('console') as HTMLElement).inert = !!settings.keyboardMin;
}

sceneHost.mount();
(document.getElementById('sound-toggle') as HTMLElement).addEventListener('click', () => {
  if (platform.shouldEnableSound(audio)) {
    ensureAudio();
    audio.setMuted(false);
  } else audio.setMuted(true);
});
// The keys' octave, and Hide / Show keys (the rail's keys icon).
(document.getElementById('oct-down') as HTMLElement).addEventListener('click', () => { keyboardView.shiftOctave(-1); });
(document.getElementById('oct-up') as HTMLElement).addEventListener('click', () => { keyboardView.shiftOctave(1); });
(document.getElementById('kb-collapse') as HTMLElement).addEventListener('click', () => {
  releaseAllNotes(true);
  settings.keyboardMin = true;
  saveSettings();
  applyKeyboardMin();
});
(document.getElementById('kb-restore') as HTMLElement).addEventListener('click', () => {
  settings.keyboardMin = false;
  saveSettings();
  applyKeyboardMin();
});
takesView.render();
click.sync();
click.showTempo();
click.sync();
refreshControls();
// The looper (src/record/looper-host.ts): TRACK_COUNT tracks, saved locally after each change and restored paused. The
// Tracks band (transport-ui.ts) renders it, through the instrument's parts.
const home = looperHost = platform.looperHost({
  NoteLooper, tracks: TRACK_COUNT, timing: click.loopTiming(), loopOn: () => NoteStorage.read('tracksLoop') !== '0',
  rememberLoop: (on: boolean) => { NoteStorage.write('tracksLoop', on ? '1' : '0'); },
  clock: () => audio.ctx?.currentTime || 0, tempo: shownTempo,
  noteOn: (m: number, v: number, at: number, track: number) => { audio.loopNoteOn(m, v, at, track); }, noteOff: (m: number, at: number, track: number) => { audio.loopNoteOff(m, at, track); },
  followArmedTrack: () => { instruments.followArmedTrack(); },
  library: NoteLibrary, report: input => NoteStorage.report(input as Parameters<typeof NoteStorage.report>[0]), store: NoteStore
});
let levelChannel = '';
home.subscribe(() => {
  const next = soundChannel();
  if (next !== levelChannel) { levelChannel = next; soundControls.render(); }
});
window.addEventListener('note-mixer', event => {
  if ((event as CustomEvent).detail?.channel === soundChannel()) soundControls.renderLevel();
});
platform.initialize(settings);
window.addEventListener('pagehide', () => { home.flush(); });
document.addEventListener('visibilitychange', () => { if (document.hidden) home.flush(); });
if (requestedScene) {
  sceneSwitch.switchWorld(requestedScene.id);
  if (requestedScene.id === 'aquarium' && (['original', 'opal'] as (string | null)[]).includes(startupParams.get('look'))) settings.aquariumLook = startupParams.get('look');
  if (requestedScene.id === 'signal' && startupParams.get('mix') === '1') settings.signalSource = 'portfolio';
}
scenes.applyGround();
welcomeScenes = NoteWelcomeScenes.start({
  enabled: firstSceneVisit && !startupParams.has('scene') && !startupParams.has('audioOnly') && startupParams.get('sharedPool') !== '0',
  document, reducedMotion: window.matchMedia('(prefers-reduced-motion: reduce)').matches,
  // The tour moves on once the scene shown is ready, or could not load (its notice says so).
  ready: () => !scenes.pending() && sceneHost.settled(),
  show: world => { sceneSwitch.switchWorld(world, true); }, remember: saveSettings
});
applyKeyboardMin();
statsEl = document.getElementById('stats') as HTMLElement;
statsEl.style.display = settings.showStats ? 'block' : 'none';
window.addEventListener('resize', () => { galaxy.resize(); keyboardView.build(); });
// The keys' room changes without the window too (the chord plate mounting, folding or taking its slim form): when that
// crosses the octave line, the keys are built again.
if (keysEl && typeof ResizeObserver === 'function') new ResizeObserver(() => { if (twoOctaves() !== keysTwo) keyboardView.build(); }).observe(keysEl);
// Losing focus must not strand a held note: its sustain interval would keep pumping light and motes into the water
// forever, and the key stays dead because the keyup that would have cleared it never arrives.
// The desktop app lets go only what this window holds: the MIDI keyboard and pedal keep sounding while focus moves
// among NOTE's own windows.
function windowLeft() {
  if (!noteBus.releaseOwn) { releaseAllNotes(platform.preservePlaybackOnBlur); return; }
  noteBus.releaseOwn();
  keyboardInput?.reset();
  canvasInput?.reset();
  computerKeys?.reset();
  readout.update(false);
}
window.addEventListener('blur', windowLeft);
document.addEventListener('visibilitychange', () => { if (document.hidden) windowLeft(); });
midiKeyboard.attach();
guardZoom(document);
frameLoop.start();

// ===== WHAT THE INTERFACE WIRES TO (src/app.ts makes it next)
export const instrument: Instrument = api;
export const parts: Parts = {bus: noteBus, layers, soundControls, takes: takeShelf.api,
  takesView, looper: home.looper, looperHost: home};
/** The interface, once made, hands back the surfaces the instrument's own events reach (Esc, the take view). */
export function connectInterface(made: InterfaceLinks): void { links = made; }
