// The web host (docs/web/WEB-HOST.md): the desktop interface's native side, in the page, for the website.
// It answers the `invoke` seam (src/desktop/client.ts) for the calls the website makes: the three polled lanes
// (desktop_events, desktop_state, desktop_meters) and the desktop_command messages it handles (notes, the instrument, the
// pad and knobs, the Sound square, the volume, the monitor), backed by the desktop engine's web session in an
// AudioWorklet (src/web/engine-processor.js). Everything else gets a fixed "not available" (or a harmless empty
// answer, listed in WEB-HOST.md). Loaded by src/web/host-hook.js on a page opened with ?engine=web, or on the play build
// (scripts/build-release.mjs --play), where it is the default and its data comes bundled (`bundled`: host-data.json).
//
// The song's control side (docs/web/WEB-TIMELINE.md): the transport, the tracks, the tempo and the click run the shared
// looper and click controller in the page (src/web/control.js over the interface core's WebAssembly), as the desktop
// host's control thread does; what they decide to sound (clicks, the song's notes) goes to the engine as one batch per
// call: the clicks through the renderer's own click lane, the notes scheduled by the engine as the desktop host schedules
// them (WebSession::song_on). The player's keys play the armed track; each track plays its own instrument.
//
// The Mixer (docs/web/WEB-MIXER.md): its strips are the song control's (the desktop host's mixer rules), sent to the
// engine as the desktop host sends them; the meters and the display's spectrum are the engine's renderer's. Nothing is
// automatically saved. An explicit song file download includes the mix. Effects racks in opened songs survive the round trip.
//
// Audio starts on a user gesture (browsers keep an AudioContext suspended until one): the engine is built at load, the
// context resumes on a pointer or key press, asked again on every gesture until it runs (or runs again after the
// browser interrupted it: audioUnlockStep), and the instruments bind in its first quanta (notes sent before then wait
// in the processor). Health publishes the phase (`audioUnlock`). MIDI: Web MIDI where the browser has it, opened on the
// first gesture.
import {browserKeys} from '../desktop/controller-map.js';
import {DESKTOP_BRIDGE_VERSION as VERSION, ENGINE_TRACK_COUNT as TRACKS} from '../platform/protocol.generated.js';
import {playbackContext, performanceMonitor} from './performance.js';
import {CONTROL_NAMES} from './engine-session.js';
import {createSongControl} from './control.js';
import {createControlLanes, createStateLane} from './state-lane.js';
import {readHostData} from './host-data.js';
import {readSongFile, writeSongFile} from './song-file.js';
import {createSongFileSession} from './song-file-session.js';
import {compileWasm} from '../core/wasm-module.js';

// The engine's state poll (rust/web-session STATE_*): the strips' meters, the drums' strip's, the display's spectrum.
const STATE_METERS = 6, STATE_DRUMS = STATE_METERS + 2 * (TRACKS + 1), STATE_SPECTRUM = STATE_DRUMS + 2, SPECTRUM_BANDS = 29;
/** 1 while the song's drum kit could not install (rust/web-session STATE_DRUM_KIT_FAILED, B8). */
const STATE_DRUM_KIT_FAILED = STATE_SPECTRUM + 1 + SPECTRUM_BANDS;
/** The song control is pumped when its next timer is due (every answer says when: `next`), not on a fixed beat: the
    looper ticks every 25 ms and schedules the song's notes 100 ms ahead, the metronome its clicks up to 120 ms ahead
    (rust/src/transport.rs TIMING), so a pump at the due moment (a timer's few ms late at most) keeps every note and click
    well ahead of its moment; with nothing running (stopped, the click off) nothing is pumped at all. A timer never waits
    less than this (ms): the renderer's clock moves in 128-frame steps, so one set a hair early just looks again. */
const PUMP_MIN_MS = 2;
const NOT_AVAILABLE = 'Not available on the web.';

const read = async (path, kind = 'json') => { const r = await fetch(new URL(path, document.baseURI)); if (!r.ok) throw Error(path + ': ' + r.status); return kind === 'json' ? r.json() : r.text(); };
/** What the host lists (host-data.js): the play build's bundled copy (src/web/host-data.json, beside this module, at its
    release's version), else read from the repository (the dev page). */
async function hostData(bundled) {
  if (!bundled) return readHostData(read);
  const version = new URL(import.meta.url).search;
  const r = await fetch(new URL('host-data.json' + version, import.meta.url));
  if (!r.ok) throw Error('The instruments could not load (' + r.status + ').');
  return r.json();
}

/** The stock instruments as the native library lists them (src-tauri/src/library.rs; the fake's suiteLibrary). */
function suiteLibrary(data) {
  const families = {'note-overtone': 'resonator', 'note-piano': 'resonator', 'note-electric-piano': 'tine', 'note-organ': 'tonewheel', 'note-clav': 'strings', 'note-phase-77': 'tine', 'note-reed-71': 'tine'};
  return data.suite.map(({id, document: d}) => {
    const words = [];
    for (const w of d.tags || []) { const v = String(w).toLowerCase(); if (words.length < 8 && !words.includes(v)) words.push(v); }
    const axes = f => d[f]?.axes ? [d[f].axes.x ?? .5, d[f].axes.y ?? .5] : null;
    return {entry: {id, name: d.name, description: d.description || '', words, family: families[id] || 'modal', status: 'ready', playing: true,
      errors: [], warnings: [], generation: 1, zones: 0, bytes: 0, loadSeconds: 0, bundled: true, origin: 'import',
      controls: (d.macros || []).map(m => ({name: m.name, label: m.label, default: m.default ?? 0.5, poles: m.poles || null,
        readout: m.readout ? {from: m.readout.from, to: m.readout.to, unit: m.readout.unit || '', exponential: !!m.readout.exponential} : null}))},
      fields: {attitude: axes('attitude'), environment: axes('environment')}};
  });
}
/** The shipped characters, as SoundState lists them. */
function shippedCharacters(data) {
  return data.characters.map(d => ({id: d.id, field: d.field, name: d.name, description: d.description || '', words: d.words || [], axes: [d.axes?.x ?? .5, d.axes?.y ?? .5], builtin: true}))
    .sort((a, b) => a.id.localeCompare(b.id));
}
/** The axis words (chain.rs AXIS_NAMES), sentence case. */
function soundPoles(data) {
  const poles = {};
  for (const [field, axes] of Object.entries(data.poles))
    poles[field] = axes.flatMap(axis => axis.split('↔').map(w => w.trim()).map(w => w[0].toUpperCase() + w.slice(1)));
  return poles;
}

/** The audio unlock (docs/architecture.md, "State and phases"): whether the page's sound can play, following the
    AudioContext's real state. Phases: 'locked' (it never ran: waiting for a gesture), 'unlocking' (a resume was asked;
    `from` is where a refusal goes back to), 'running', 'interrupted' (it ran, then the browser suspended it: a device
    change, another app). Events: 'ask' (a gesture, or a note the page sends: resume unless running), 'settled' (a
    resume answered: the context's state says how, not the promise), 'statechange' (the browser moved the context).
    One function for every transition; it returns the next state and whether to call resume(). */
export function audioUnlockStep(state, event, contextState) {
  if (!['locked', 'unlocking', 'running', 'interrupted'].includes(state?.phase)) throw Error('audio unlock: no phase ' + state?.phase);
  const running = contextState === 'running';
  switch (event) {
    case 'ask':
      if (running) return {state: {phase: 'running'}, resume: false};
      // A gesture while a resume hangs (Safari keeps one pending outside a gesture) asks again.
      return {state: state.phase === 'unlocking' ? state : {phase: 'unlocking', from: state.phase === 'running' ? 'interrupted' : state.phase}, resume: true};
    case 'settled':
      if (state.phase !== 'unlocking') return {state, resume: false};
      return {state: running ? {phase: 'running'} : {phase: state.from}, resume: false};
    case 'statechange':
      if (running) return {state: {phase: 'running'}, resume: false};
      return {state: state.phase === 'running' ? {phase: 'interrupted'} : state, resume: false};
    default: throw Error('audio unlock: no event ' + event);
  }
}
const GESTURES = ['pointerdown', 'keydown', 'touchstart'];

/** `loaded`: called once every file the engine needs has arrived. */
export async function createWebHost({query, bundled = false, loaded = null}) {
  // ===== The engine's AudioContext (suspended until a gesture) and the audio unlock, first: a gesture made while the
  // engine still loads already asks for sound.
  const {context, deviceRate} = playbackContext(query);
  const metrics = performanceMonitor(context, deviceRate);
  let unlock = {phase: 'locked'}, midi = null, midiReady = false;
  function audio(event) {
    const out = audioUnlockStep(unlock, event, context.state);
    unlock = out.state;
    if (out.resume) Promise.resolve(context.resume()).then(() => audio('settled'), () => audio('settled'));
  }
  /** A gesture or a note: sound is asked for (again, until it runs); MIDI is asked for once, on the first gesture. */
  const start = () => { if (unlock.phase !== 'running') audio('ask'); };
  const gesture = () => {
    start();
    if (!midi && navigator.requestMIDIAccess && query.get('midi') !== '0') {
      midi = navigator.requestMIDIAccess().catch(() => null);
      if (midiReady) midi.then(listenMidi);
    }
  };
  for (const type of GESTURES) addEventListener(type, gesture, {capture: true});
  if (context.addEventListener) context.addEventListener('statechange', () => audio('statechange'));
  // A boot that fails lets its context and its listeners go (src/web/host-hook.js publishes the failure; the page offers Reload).
  const abandon = error => {
    for (const type of GESTURES) removeEventListener(type, gesture, {capture: true});
    void Promise.resolve(context.close?.()).catch(() => {});
    throw error;
  };
  // The catalog, both WebAssembly modules and the worklet script are independent downloads.
  // The UI and song control share the core compile, with a separate instance for the control.
  const wasmUrl = new URL(query.get('wasm') || 'assets/wasm/note_engine.wasm', document.baseURI);
  const [data, module, core] = await Promise.all([
    hostData(bundled),
    compileWasm(wasmUrl, status => 'The engine could not load (' + status + ').'),
    compileWasm(new URL('../../assets/wasm/note_core.wasm', import.meta.url), status => 'The song control could not load (' + status + ').')
      .then(m => WebAssembly.instantiate(m)).then(instance => instance.exports),
    context.audioWorklet.addModule(new URL('engine-processor.js', import.meta.url)),
  ]).catch(abandon);
  loaded?.();
  const [suite, characters, poles] = [suiteLibrary(data), shippedCharacters(data), soundPoles(data)];
  const S = {
    health: {phase: 'starting', ready: false, done: false, error: null, monitor: true, hardMuted: false},
    configuration: {tracks: TRACKS, mixerStrips: [...Array.from({length: TRACKS}, (_, i) => 'track' + i), 'master'], masterStrip: TRACKS},
    storage: {label: 'Play', error: null, notice: null, loading: false, pending: false, needsDecision: false, canRetry: false},
    music: {initialized: false, revision: 0, instrument: suite[0].entry.id, preferences: {}, piano: {queued: 0, preparing: 0, cached: 0, pending: 0, loaded: 0, error: null}, scene: null, sceneOpened: 0},
    soundFields: {revision: 1, characters, song: null, tracks: Array.from({length: TRACKS}, () => ({})), layouts: Array(TRACKS).fill(0), songLayout: 0, notice: null,
      poles: {attitude: poles.attitude, environment: poles.environment}, instrumentFields: Array.from({length: TRACKS}, () => ({instrument: null, attitude: null, environment: null}))},
    library: {revision: 1, root: '', instruments: suite.map(s => s.entry), characters: [], bytes: 0, instrumentBudget: 0, libraryBudget: 0, notice: null},
  };
  const fieldsOf = id => suite.find(s => s.entry.id === id)?.fields || {attitude: null, environment: null};
  const previewId = id => suite.some(s => s.entry.id === id) ? id : data.migrations?.[id] ?? 'note-piano';
  let sourceTracks = [];
  const voiceKeys = ['attackMs', 'releaseMs', 'brightness', 'reverb'];
  let initialSound = {}, fileSound = null, fileSounds = {}, soundEdits = Object.create(null), volumeEdit, editRevision = 0;
  function effectiveSound(id) {
    const sound = {...initialSound};
    for (const key of [...voiceKeys, 'volume']) {
      const own = key === 'volume' ? undefined : soundEdits[id]?.[key] ?? fileSounds[id]?.[key];
      const value = own ?? fileSound?.[key];
      if (Number.isFinite(value)) sound[key] = value;
    }
    if (volumeEdit !== undefined) sound.volume = volumeEdit;
    return sound;
  }
  function playSound(track, sound) {
    send({type: 'sound', track, attack: Math.max(.002, (sound.attackMs ?? 16) / 1000),
      release: Math.max(.05, (sound.releaseMs ?? 700) / 1000), brightness: (sound.brightness ?? 6200) / 8500});
  }
  // An instrument's own Release, Tone and Reverb: kept here, each change a step in the song control's undo history,
  // which hands back what an undo or redo restores (`voice`, in the engine's units).
  const voiceOf = id => {
    const s = effectiveSound(id);
    return {attack: (s.attackMs ?? 16) / 1000, release: (s.releaseMs ?? 700) / 1000, brightness: (s.brightness ?? 6200) / 8500, reverb: s.reverb ?? 0};
  };
  const same = (a, b) => Number.isFinite(b) && Math.abs(a - b) < 1e-8;
  function editVoice(id, values) {
    const current = effectiveSound(id);
    for (const key of voiceKeys) {
      const value = values[key];
      if (!id || !Number.isFinite(value) || same(value, current[key])) continue;
      const own = soundEdits[id] ??= {};
      if (same(value, fileSounds[id]?.[key] ?? fileSound?.[key] ?? initialSound[key])) delete own[key];
      else own[key] = value;
      if (!Object.keys(own).length) delete soundEdits[id];
      editRevision++;
    }
  }
  function restoreVoice({id, attack, release, brightness, reverb}) {
    editVoice(id, {attackMs: attack * 1000, releaseMs: release * 1000, brightness: brightness * 8500, reverb});
    for (let t = 0; t < TRACKS; t++) if (sourceTracks[t] === id) playSound(t, effectiveSound(id));
    if (sourceTracks[playTrack] === id) showSound(effectiveSound(id));
  }
  function showSound(sound) {
    S.music = {...S.music, revision: S.music.revision + 1, preferences: {...S.music.preferences, ...sound}};
  }
  // What each engine track plays (the engine installs the suite with track 0 on the first instrument), and the armed
  // track, which the player's keys play.
  const engineTracks = Array.from({length: TRACKS}, (_, t) => t === 0 ? suite[0].entry.id : null);
  let playTrack = 0;
  const followInstrument = () => {
    for (let t = 0; t < TRACKS; t++) {
      const id = engineTracks[t], f = fieldsOf(id);
      S.soundFields.instrumentFields[t] = {instrument: id, attitude: id ? f.attitude : null, environment: id ? f.environment : null};
    }
  };
  followInstrument();

  // The health the page reads: the host's, with the audio unlock's phase (`ready` is "the engine is built";
  // `audioUnlock` is whether it can sound: 'locked' is the page's "tap to start") and the audio's pressure
  // (`audioPressure.strain`: the worklet's relief phase, src/web/relief.js: 'strained' while the picture gives way,
  // 'relieving' once voices are shed too; src/core/picture-pressure.ts). `relief` is the engine's last report (set by
  // its state messages below).
  let relief = null;
  const health = () => ({...S.health, audioUnlock: unlock.phase, audioPressure: {strain: metrics.strain()}});

  // ===== The engine: the processor, a tap for levels.
  const seed = Math.floor(Math.random() * 2 ** 32);
  const node = new AudioWorkletNode(context, 'note-engine', {numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [2], processorOptions: {module, seed}});
  const monitor = context.createGain(), tap = context.createAnalyser();
  tap.fftSize = 2048;
  node.connect(tap); node.connect(monitor); monitor.connect(context.destination);
  let instruments = [], kits = [], engineState = null, engineService = null, monitorLatency = 0;
  const engineReady = new Promise((resolve, reject) => {
    node.port.onmessage = ({data}) => {
      if (data.type === 'ready') { metrics.setBlock(data.block); instruments = data.instruments; kits = (data.kits || []).map(k => ({id: k.id, name: k.name, user: false})); monitorLatency = data.latency || 0; S.health = {...S.health, phase: 'ready', ready: true}; resolve(); }
      // Only the player's accepted key edges enter the control, for recording in a pass and Recall outside it.
      // The drum hits that sounded: the pads, the steps and the scene see them (the desktop host's drum_due: a `hit` event
      // and a short light owned by the drums).
      else if (data.type === 'hits') { for (const h of data.hits) drumHit(h); }
      else if (data.type === 'captures') { if (control) for (const c of data.captures) settleCall(() => control.capture(c, clockSeconds())); }
      else if (data.type === 'state') {
        const was = relief, kitFailed = engineState ? engineState[STATE_DRUM_KIT_FAILED] === 1 : false, serviceWas = engineService;
        metrics.update(data);
        engineState = data.state; relief = data.relief || null; monitorLatency = data.latency ?? monitorLatency;
        // The engine's housekeeping (src/web/service-health.js, B10): a failure the processor is retrying, and its
        // recovery, said once each; giving up arrives as an error (below).
        engineService = data.service || null;
        if (engineService?.phase === 'retrying' && serviceWas?.phase !== 'retrying') console.warn('NOTE: the engine\'s housekeeping failed; trying again.');
        if (engineService && engineService.recovered > (serviceWas?.recovered ?? 0)) console.info('NOTE: the engine\'s housekeeping works again.');
        // A drum kit that cannot install (the drums are silent; the engine tries it again every two seconds): said once
        // per failure, as relief is. Not yet on the page itself.
        if (!kitFailed && engineState && engineState[STATE_DRUM_KIT_FAILED] === 1) console.warn('NOTE: the drum kit could not load; the drums are silent until it does.');
        // Overload relief (relief.js): logged when it reaches a new place in its order, so a person (or the checklist)
        // can see that the machine could not keep up and what was shortened.
        if (relief && relief.level > (was?.phase === 'relieving' ? was.level : 0)) console.info('NOTE: the engine cannot keep up; shortening ' +
          ['', "the song's tails on other tracks", "the song's tails on the armed track", "the song's held notes on other tracks", "the player's own tails"][relief.level] + '.');
        // The engine's own beat (about 23 times a second) pumps the song control too when a timer is due: a page in the
        // background has its timers slowed to once a second, its port messages not.
        if (control && song.phase === 'running' && song.due !== null && clockSeconds() >= song.due) pump();
      }
      else if (data.type === 'error') { S.health = {...S.health, phase: 'failed', ready: false, error: data.error}; reject(Error(data.error)); }
    };
  });
  // A processor the browser stopped (a throw out of process(): a Rust panic under panic=abort posts nothing): the engine
  // is gone, and health says so (the page's recovery screen), as for a fault the processor posts itself.
  node.onprocessorerror = () => {
    console.error('NOTE: the engine stopped (the browser ended its processor).');
    S.health = {...S.health, phase: 'failed', ready: false, error: 'The engine stopped (its processor ended).'};
  };
  // How many of each message went to the engine (for the tests).
  const sent = {};
  const send = m => { sent[m.type] = (sent[m.type] || 0) + 1; node.port.postMessage(m); };
  const indexOf = id => instruments.findIndex(i => i.id === id);

  // ===== The events lane: the edges the native bus publishes (voiceOn/lightOn …), for the keys and the scene.
  let sequence = 0, voiceId = 0;
  const queue = [], voices = new Map();
  // The interface waits here between event reads. An edge wakes it in this task's
  // microtasks, after all the edges for the key or drum hit have been queued.
  let eventWait = null, wakeEvents = null;
  function waitForEvents(maxWaitMs) {
    if (queue.length) return Promise.resolve();
    if (!eventWait) {
      eventWait = new Promise(resolve => {
        wakeEvents = () => {
          clearTimeout(timer);
          eventWait = wakeEvents = null;
          resolve();
        };
        const timer = setTimeout(wakeEvents, maxWaitMs);
      });
    }
    return eventWait;
  }
  const receipts = {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null};
  const clockSeconds = () => context.currentTime;
  /** When the player was hearing the music at an input made at `eventMs` (performance.now(); a MIDI message's own
      timestamp), on the renderer's clock: from the context's output timestamp (the context time reaching the speaker
      at a performance time) and the renderer's monitor latency, through the shared rule (rust/src/web_control.rs
      heard_from_output; docs/web/WEB-TIMELINE.md, "When a key was heard"). A browser without getOutputTimestamp, or
      before the context runs (a zero timestamp): the context time now, heard after the output and base latencies. */
  function heard(eventMs = performance.now()) {
    if (!control || context.state !== 'running') return null;
    let stamp = context.getOutputTimestamp ? context.getOutputTimestamp() : null;
    if (!stamp || !(stamp.performanceTime > 0)) {
      const latency = (context.outputLatency || 0) + (context.baseLatency || 0);
      stamp = {contextTime: context.currentTime, performanceTime: performance.now() + latency * 1000};
    }
    return control.heard(context.sampleRate, stamp, eventMs, monitorLatency);
  }
  function edge(type, fields) {
    const t = clockSeconds(), e = {sequence: ++sequence, audioFrame: Math.round(t * context.sampleRate), audioTime: t, controlSeconds: performance.now() / 1000, type, ...fields};
    queue.push(e); receipts.received++; receipts.lastSequence = e.sequence; receipts.lastAudioFrame = e.audioFrame; receipts.lastControlSeconds = e.controlSeconds;
    if (type in receipts) receipts[type]++;
    if (queue.length > 512) { queue.splice(0, queue.length - 512); receipts.dropped++; }
    wakeEvents?.();
  }
  // A drum hit's light (the desktop host's drum lights: their own ids, out after LIGHT_SECONDS).
  const DRUM_LIGHT_MS = 120;
  let drumLights = 0;
  function drumHit({pad, voice, velocity, step}) {
    edge('hit', {pad, voice, velocity, step});
    const light = 0x80000000 + (drumLights = (drumLights + 1) % 0x80000000);
    edge('lightOn', {light, midi: pad, owner: 'drums', velocity, x: 0.5, y: core.note_position_y(pad), positioned: false});
    setTimeout(() => edge('lightOff', {light, midi: pad}), DRUM_LIGHT_MS);
  }
  /** When a live note's or pad hit's input event happened (performance.now()'s clock), from the `age` the interface sends with it
      (ms, held to a second as the desktop session holds it, and never before the page's clock began); undefined (now)
      without one. */
  const playedAt = message => {
    const age = message.age;
    return typeof age === 'number' && age > 0 ? Math.max(0, performance.now() - Math.min(1000, age)) : undefined;
  };
  // The last keys sent to the engine (for the tests).
  const played = [];
  function noteOn(midi, velocity, x, y, eventMs) {
    if (voices.has(midi)) noteOff(midi, eventMs);
    const voice = ++voiceId; voices.set(midi, voice);
    played.push(midi); if (played.length > 32) played.shift();
    send({type: 'on', track: playTrack, key: midi, velocity, heard: heard(eventMs)});
    edge('voiceOn', {midi, owner: 'player', voice, velocity});
    edge('lightOn', {light: voice, midi, owner: 'player', velocity, x: x ?? 0, y: y ?? 0, positioned: x != null && y != null});
    return voice;
  }
  function noteOff(midi, eventMs) {
    const voice = voices.get(midi);
    send({type: 'off', track: playTrack, key: midi, heard: heard(eventMs)});
    if (voice === undefined) return;
    voices.delete(midi);
    edge('voiceOff', {midi, owner: 'player', voice});
    edge('lightOff', {light: voice, midi});
  }
  function releaseAll() {
    send({type: 'releaseAll', track: playTrack, heard: heard()});
    // As the desktop's MIDI policy after a reset: a key-up for a key it forgot ends nothing.
    midiHeld.clear();
    for (const midi of [...voices.keys()]) { const voice = voices.get(midi); voices.delete(midi); edge('voiceOff', {midi, owner: 'player', voice}); edge('lightOff', {light: voice, midi}); }
  }
  // Web MIDI: notes, the sustain pedal, as the desktop host's MIDI policy (rust/src/midi_input.rs): the keyboard response applies once before the note sounds or records; a
  // note sounds where the key's root and "In key" put it (rust/src/pitch.rs note_quantize, with the configuration the
  // interface sends as `midiConfigure`: src/desktop/midi.ts), and its key-up releases the pitch it sounded.
  let midiRoot = 0, midiScale = 0, midiInKey = false, pitchMask;
  // Only the latest voice owns a pitch. A late key-up (including unplug)
  // must not cut off a retrigger on another keyboard or the screen.
  const midiHeld = new Map(), pedals = new Set();
  function liftKey(key, eventMs) {
    const held = midiHeld.get(key);
    if (!held) return;
    midiHeld.delete(key);
    if (voices.get(held.midi) === held.voice) noteOff(held.midi, eventMs);
  }
  function pedal(port, down, eventMs) {
    const wasDown = pedals.size > 0;
    if (down) pedals.add(port); else pedals.delete(port);
    if (wasDown !== (pedals.size > 0)) send({type: 'pedal', track: playTrack, down: !wasDown, heard: heard(eventMs)});
  }
  // The pitch rules are Rust's (rust/src/pitch.rs: note_scale_len / note_scale_pc for the scale's pitch classes on the
  // root, note_quantize for the key), from the interface core this host already runs (its own instance).
  function midiPitch(note) {
    if (pitchMask === undefined) {
      pitchMask = 0;
      const count = core.note_scale_len(midiScale);
      for (let i = 0; i < count; i++) pitchMask |= 1 << core.note_scale_pc(midiScale, i, midiRoot);
    }
    return core.note_quantize(note, midiRoot, pitchMask >>> 0, midiInKey ? 1 : 0);
  }
  function midiMessage(data, eventMs, port = '') {
    const kind = data[0] & 0xf0, a = data[1], b = data[2];
    if (kind === 0x90 || kind === 0x80) metrics.midi(eventMs);
    if (kind === 0x90 && b > 0 && b <= 127) {
      start();
      const midi = midiPitch(a);
      // General MIDI percussion (channel 10) keeps its pad dynamics.
      const velocity = (data[0] & 15) === 9 ? b : browserKeys.play(port, b);
      const voice = noteOn(midi, velocity / 127, undefined, undefined, eventMs);
      midiHeld.set(port + ':' + a, {port, midi, voice});
    }
    else if (kind === 0x80 || (kind === 0x90 && b === 0)) liftKey(port + ':' + a, eventMs);
    else if (kind === 0xb0 && a === 64) pedal(port, b >= 64, eventMs);
    else if (kind === 0xb0 && (a === 120 || a === 123)) releaseAll();
  }
  function listenMidi(access) {
    if (!access) return;
    // A MIDI message's own timestamp (performance.now()'s clock) is when it was played.
    const attach = input => {
      const name = input.name || 'MIDI keyboard';
      if (/^(arturia)?minilab37daw$/i.test(name.replace(/\s/g, ''))) return;
      const id = JSON.stringify([input.id || '', name]);
      if (input.state === 'disconnected') {
        input.onmidimessage = null;
        pedal(id, false);
        for (const [key, held] of midiHeld) if (held.port === id) liftKey(key);
        browserKeys.disconnect(id);
        return;
      }
      browserKeys.connect(id, name);
      input.onmidimessage = ({data, timeStamp}) => midiMessage(data, timeStamp > 0 ? timeStamp : undefined, id);
    };
    access.inputs.forEach(attach);
    access.onstatechange = e => { if (e.port.type === 'input') attach(e.port); };
  }

  // ===== The state lane: full on the first poll, deltas after (client.ts acceptState). The song's lanes as the desktop
  // delivers them (the control shapes them: rust/src/web_control.rs), kept by revision (src/web/state-lane.js): a poll
  // with nothing changed builds and copies nothing of the song.
  // A failed control changes nothing more: the lanes keep their last values (health says why).
  const controlLanes = createControlLanes(since => { try { return call(() => control.lanesSince(since, clockSeconds())); } catch (_) { return {}; } });
  const stateLane = createStateLane({version: VERSION, list: () => {
    const {lanes, versions} = controlLanes.read();
    // (An empty song has no document: its tracks keep the sound they have, as on the desktop.)
    if (lanes.loop?.document) syncFields(lanes.loop.document);
    files.status(fileState(lanes));
    // The Mixer's strips are the engine's preferences (the desktop publishes its mixer there; the page projects them).
    if (S.music.initialized && JSON.stringify(lanes.mixer) !== JSON.stringify(S.music.preferences.mixer))
      S.music = {...S.music, revision: S.music.revision + 1, preferences: {...S.music.preferences, mixer: lanes.mixer}};
    return [['health', health()], ['configuration', S.configuration], ['storage', S.storage], ['music', S.music],
      ['soundFields', S.soundFields], ['library', S.library], ['click', lanes.click, versions.click], ['loop', lanes.loop, versions.loop],
      ['transport', lanes.transport, versions.transport], ['drums', lanes.drums, versions.drums], ['drumKits', kits], ['audioTracks', null]];
  }});
  const dbToLinear = db => Number.isFinite(db) ? 10 ** (db / 20) : 0;
  function meters() {
    const s = engineState, strip = i => s ? {peak: Number.isFinite(s[STATE_METERS + 2 * i]) ? s[STATE_METERS + 2 * i] : null, rms: Number.isFinite(s[STATE_METERS + 2 * i + 1]) ? s[STATE_METERS + 2 * i + 1] : null} : {peak: null, rms: null};
    const finite = v => Number.isFinite(v) ? v : null, at = s ? s[STATE_SPECTRUM] : -1;
    return {version: VERSION, audioTime: clockSeconds(), peak: s ? dbToLinear(s[STATE_METERS + 2 * TRACKS]) : 0, rms: s ? dbToLinear(s[STATE_METERS + 2 * TRACKS + 1]) : 0,
      strips: Array.from({length: TRACKS + 1}, (_, i) => strip(i)), inputs: null,
      drums: s ? {peak: finite(s[STATE_DRUMS]), rms: finite(s[STATE_DRUMS + 1])} : null,
      spectrum: at >= 0 ? {strip: at, bands: Array.from({length: SPECTRUM_BANDS}, (_, i) => finite(s[STATE_SPECTRUM + 1 + i]))} : null};
  }

  // ===== Sound fields: the pad and knobs, the Sound square (square.ts's actions), described as the native side does.
  const character = (id, field) => characters.find(c => c.id === id && c.field === field) || null;
  let lastFieldDocument, savedFields = '';
  function syncFields(doc, force = false) {
    if (!force && doc === lastFieldDocument) return;
    lastFieldDocument = doc;
    const fields = doc?.sound, key = JSON.stringify(fields ?? null);
    if (!force && key === savedFields) return;
    savedFields = key;
    S.soundFields.song = fields?.environment ?? null;
    const previous = S.soundFields.tracks;
    S.soundFields.tracks = Array.from({length: TRACKS}, (_, i) => structuredClone(fields?.tracks?.[i] ?? {}));
    S.soundFields.revision++;
    const ops = [];
    for (let t = 0; t < TRACKS; t++) {
      const current = S.soundFields.tracks[t], id = engineTracks[t];
      // Studio Piano's preview ID used the same controls. Resolve the copy shown
      // in the panel, without rewriting unrelated or unavailable instruments.
      if (current.controls?.instrument === 'note-overtone-ii' && id === 'note-overtone'
          && sourceTracks[t] === current.controls.instrument) current.controls.instrument = id;
      if (current.controls?.instrument === id || previous[t]?.controls || force) {
        const values = current.controls?.instrument === id ? current.controls.values : {};
        for (const macro of suite.find(s => s.entry.id === id)?.entry.controls || []) {
          const n = CONTROL_NAMES.indexOf(macro.name);
          if (n >= 0) ops.push({type: 'control', track: t, n, value: values[macro.name] ?? macro.default});
        }
      }
      const env = current.environment || S.soundFields.song;
      if (current.attitude && env && sourceTracks[t] === id)
        ops.push({type: 'square', track: t, x: current.attitude.axes[0], y: env.axes[0]});
      else if (force || previous[t]?.attitude || previous[t]?.environment)
        ops.push({type: 'squareReset', track: t});
    }
    if (ops.length) send({type: 'batch', ops});
  }
  function describe(track) {
    const own = S.soundFields.tracks[track] || {};
    const fields = ['attitude', 'environment'].map(field => {
      const f = own[field], c = f && (character(f.character, field));
      const home = f?.own ? fieldsOf(f.character)[field] : c ? c.axes : null;
      return {field, character: f ? f.character : null, name: c ? c.name : f?.own ? suite.find(s => s.entry.id === f.character)?.entry.name ?? null : null,
        description: c ? c.description : '', words: c ? c.words : [], axes: f ? f.axes : [.5, .5], home: home || [.5, .5]};
    });
    return {track, revision: S.soundFields.revision, layout: 0, fields, parameters: []};
  }
  function sound(action) {
    const t = action.track;
    if (!Number.isInteger(t) || t < 0 || t >= TRACKS) throw Error('No such track.');
    const target = S.soundFields.tracks[t], instrument = engineTracks[t];
    if (action.kind !== 'describe' && sourceTracks[t] && sourceTracks[t] !== instrument && !data.migrations?.[sourceTracks[t]])
      throw Error('Choose a stock instrument to edit its sound in the browser.');
    switch (action.kind) {
      case 'controls': {
        target.controls = {instrument, values: {...(target.controls?.instrument === instrument ? target.controls.values : {}), ...action.values}};
        for (const [name, value] of Object.entries(action.values)) {
          const n = CONTROL_NAMES.indexOf(name);
          if (n >= 0 && Number.isFinite(value)) send({type: 'control', track: t, n, value});
        }
        break;
      }
      case 'own': {
        const axes = fieldsOf(instrument)[action.field];
        if (!axes) throw Error('This instrument has no ' + action.field + ' of its own.');
        target[action.field] = {character: instrument, axes: [...axes], own: true};
        break;
      }
      case 'choose': {
        const c = action.character && character(action.character, action.field);
        if (action.character && !c) throw Error('No such ' + action.field + '.');
        const had = !!(target.attitude || target.environment);
        if (c) target[action.field] = {character: c.id, axes: [...c.axes]}; else delete target[action.field];
        // The engine's square: given back once both fields are (square.ts sends one per field).
        if (had && !target.attitude && !target.environment) send({type: 'squareReset', track: t});
        break;
      }
      case 'axes': {
        const f = target[action.field];
        if (!f) throw Error('Choose a character for this field first.');
        f.axes = [Math.min(1, Math.max(0, action.x)), Math.min(1, Math.max(0, action.y))];
        // The engine's square moves across (the attitude's x) and up (the environment's x).
        if (target.attitude && target.environment) send({type: 'square', track: t, x: target.attitude.axes[0], y: target.environment.axes[0]});
        break;
      }
      // Nothing is recorded or played over a hand here: a drag let go changes nothing.
      case 'letGo': case 'describe': return describe(t);
      default: throw Error(NOT_AVAILABLE);
    }
    S.soundFields.revision++;
    checked(now => control.setSongSound({environment: S.soundFields.song ?? null, tracks: S.soundFields.tracks}, now, action.gesture));
    return describe(t);
  }

  // ===== Commands (Message): the ones this host handles; the rest are not available.
  // What the page asked for that this host cannot do (a control that should not be there): the tests read it.
  const refused = [];
  const ignored = new Set(['ensure', 'scene', 'organ', 'bend', 'drag',
    // Chords (the desktop engine's chord performer): the page leaves them out here (capabilities: chords false).
    'chords', 'chordPlate']);
  // The same for whole calls: a drum row named under dragged files, a loop load's cancel (no drums, no loop loads here).
  const ignoredCalls = new Set(['desktop_drop_target', 'desktop_cancel_loop_load']);
  function command(message) {
    switch (message.type) {
      case 'initialize': {
        const settings = message.settings && typeof message.settings === 'object' ? message.settings : {};
        if (typeof settings.instrument === 'string' && suite.some(s => s.entry.id === settings.instrument)) selectInstrument(settings.instrument, false);
        // The mixer starts flat and the click starts off. Remember its monitor level, including mute.
        const {bpm: _b, countIn: _c, metronomeOn: _m, metronomeVolume, mixer: _x, ...preferences} = settings;
        if (Number.isInteger(metronomeVolume) && metronomeVolume >= 0 && metronomeVolume <= 100) {
          controlMessage({type: 'clickVolume', percent: metronomeVolume});
        }
        initialSound = Object.fromEntries(['attackMs', 'releaseMs', 'brightness', 'volume', 'reverb'].filter(k => Number.isFinite(preferences[k])).map(k => [k, preferences[k]]));
        S.music = {...S.music, initialized: true, revision: S.music.revision + 1, preferences: {...preferences, instrument: S.music.instrument, mixer: controlLanes.read().lanes.mixer}};
        return null;
      }
      // A live note carries its age (src/desktop/client.ts: ms since its key or pointer event): it is stamped where it
      // was played, as the desktop session stamps it (at most a second back), not when the main thread got to it.
      case 'on': start(); noteOn(message.midi, message.velocity, message.x, message.y, playedAt(message)); return null;
      case 'off': noteOff(message.midi, playedAt(message)); return null;
      // The player's release ends the editor's audition too (the desktop host's release_player).
      case 'release': releaseAll(); controlMessage({type: 'auditionOff'}); return null;
      case 'instrument': selectInstrument(message.id, true); return null;
      // A track's instrument (its header): on the armed track it is the player's choice (its keys let go first).
      case 'trackInstrument': {
        if (!suite.some(s => s.entry.id === message.id)) throw Error('Unknown sound');
        if (message.track === playTrack) releaseAll();
        controlMessage(message);
        return null;
      }
      // The transport and the tracks (the looper), the tempo, the count-in and the click: the shared rules
      // (note_core::song_control) in the song control; refused as the desktop refuses them.
      // A transport command happens when it reached the host, like a key (the desktop session stamps them): one that
      // ends held notes (a new record target, the end of a take, a locate) ends them where the player heard it.
      case 'loop': case 'renameTrack': controlMessage({...message, heard: heard()}); return null;
      case 'tempo': case 'countIn': case 'clickVolume': case 'click': controlMessage(message); return null;
      // The timeline's editing: an edit checked, admitted and run by the song control as the desktop does, answered
      // with its receipt; the note audition on the track's instrument (the engine sounds it).
      case 'edit': return controlMessage(message);
      case 'recall': {
        if (message.action.kind === 'listen') start();
        const instrument = suite.find(s => s.entry.id === S.music.instrument)?.entry.name;
        return controlMessage({type: 'recall', action: message.action, instrument});
      }
      // The drum machine (docs/web/WEB-DRUMS.md): an edit answered with its receipt ({drum, revision}), Fill, a live pad
      // (it sounds at once and records while a pass records, where the player heard it). The shared rules, in the song
      // control; the engine sounds the hits. The sampler (drumSample: your own sounds and kits) is the app's.
      case 'drum': return controlMessage(message);
      case 'drumFill': controlMessage(message); return null;
      // A live pad carries its age as a key does (protocol 42): recorded where it was played, sounding now.
      case 'drumHit': start(); controlMessage({...message, heard: heard(playedAt(message))}); return null;
      case 'auditionOn': case 'auditionOff': controlMessage(message); return null;
      // The Mixer: a strip's control, the strip the display analyses (the shared rules, in the song control; the engine
      // plays and meters it). The meters always run here.
      case 'mixer': case 'spectrum': case 'metering': controlMessage(message); return null;
      // The interface's every-note release (an instrument or key change) resets the MIDI policy too: the voices are
      // let go by its own 'release'; the keys it held are forgotten (their key-ups end nothing), the pedal is kept.
      case 'midiReset': midiHeld.clear(); return null;
      case 'midiConfigure': {
        // The key and "In key" for MIDI notes (the channel has no setting on the web: every channel plays).
        const c = message.configuration || {};
        midiRoot = Number.isInteger(c.root) ? c.root : 0;
        midiScale = Number.isInteger(c.scale) ? c.scale : 0;
        midiInKey = !!c.inKey;
        pitchMask = undefined;
        return null;
      }
      case 'soundFields': return sound(message.action);
      case 'sound': {
        const values = {attackMs: message.attack * 1000, releaseMs: message.release * 1000, brightness: message.brightness * 8500, volume: message.volume, reverb: message.reverb};
        const id = sourceTracks[playTrack], current = effectiveSound(id), before = voiceOf(id);
        // The sound command always contains every knob. Record only what the
        // player moved, keyed by the portable instrument ID (also for a preview).
        editVoice(id, values);
        if (id) controlMessage({type: 'voice', id, before, after: voiceOf(id), gesture: message.gesture});
        if (Number.isFinite(values.volume) && !same(values.volume, current.volume)) {
          volumeEdit = same(values.volume, fileSound?.volume ?? initialSound.volume) ? undefined : values.volume;
          editRevision++;
        }
        if (Number.isFinite(message.volume)) send({type: 'volume', value: message.volume});
        if ([message.attack, message.release, message.brightness].every(Number.isFinite))
          send({type: 'sound', track: playTrack, attack: message.attack, release: message.release, brightness: message.brightness});
        showSound(effectiveSound(id));
        return null;
      }
      case 'monitor': S.health = {...S.health, monitor: !!message.enabled}; monitor.gain.value = message.enabled ? 1 : 0; return null;
      default:
        if (ignored.has(message.type)) return null;
        console.debug('web host: not available:', message.type);
        refused.push(message.type);
        throw Error(NOT_AVAILABLE);
    }
  }
  /** The player's instrument (the Sound panel, a saved choice at initialize): the song control's selection (the armed
      track's own instrument, the other tracks keeping theirs: the desktop's selection rules), then the engine follows. */
  function selectInstrument(id, release) {
    if (indexOf(id) < 0) throw Error('No such instrument.');
    if (release) releaseAll();
    // The instrument the page opens with is no choice of the player's: nothing to undo.
    controlMessage({type: 'instrument', id, restored: !release});
  }
  // ===== The song control: a message or a pump, its ops to the engine as one batch, the engine's tracks after it.
  let control = null;
  /** The song control's phase (docs/architecture.md, "State and phases"), changed only by schedule/arm and failControl:
        {phase: 'running', due, timer}  due: when its next timer is due (renderer seconds; null: none runs); timer: the
                                        page timer set for it (0: none);
        {phase: 'failed', error}        a call on it threw (its instance trapped or was freed): its timer is stopped,
                                        health says failed with the reason (the page's recovery screen), song commands
                                        are refused with it, the lanes keep their last values. Final. */
  let song = {phase: 'running', due: null, timer: 0};
  function arm() {
    clearTimeout(song.timer); song.timer = 0;
    if (song.due !== null) song.timer = setTimeout(() => { song.timer = 0; pump(); }, Math.max(PUMP_MIN_MS, (song.due - clockSeconds()) * 1000));
  }
  /** Pump at the next due moment (the earliest timer the control has after any call). */
  function schedule(next) {
    if (song.phase !== 'running' || (next === song.due && (song.timer || next === null))) return;
    song.due = next; arm();
  }
  function failControl(error) {
    if (song.phase === 'failed') return;
    clearTimeout(song.timer);
    song = {phase: 'failed', error: 'The song control failed: ' + String(error?.message ?? error)};
    console.error('web host: the song control failed:', error);
    S.health = {...S.health, phase: 'failed', error: song.error};
  }
  /** One call on the control: its answer, or (a throw) the control fails and the call is refused with the reason. */
  function call(f) {
    if (song.phase === 'failed') throw Error(song.error);
    try { return f(); } catch (error) { failControl(error); throw Error(song.error); }
  }
  // What a pump or a capture refused (a looper tick, a key the pass would not take): logged once per distinct reason.
  const refusals = new Set();
  function settle(out, now) {
    const ops = out.ops.filter(op => op.type !== 'voice' && op.type !== 'songSound');
    if (ops.length) send({type: 'batch', call: Math.floor(now * context.sampleRate), ops});
    schedule(out.next ?? null);
    follow(out);
    for (const op of out.ops) {
      if (op.type === 'voice') restoreVoice(op);
      else if (op.type === 'songSound') { savedFields = ''; syncFields({sound: op.sound}); }
    }
  }
  function controlMessage(message) {
    return checked(now => control.message(message, now));
  }
  function checked(action) {
    const now = clockSeconds(), out = call(() => action(now));
    settle(out, now);
    if (out.error) throw Error(out.error);
    return out.result;
  }
  function pump() {
    settleCall(now => control.pump(now));
    // Nothing came due yet (the renderer's clock had not reached it, or it is suspended): look again then.
    if (song.phase === 'running' && song.due !== null && !song.timer) arm();
  }
  /** A control call at the clock now, its ops to the engine (the page's timers and the engine's messages call these):
      a refusal is logged once, a throw fails the control. */
  function settleCall(f) {
    const now = clockSeconds();
    let out;
    try { out = call(() => f(now)); } catch (_) { return; }
    settle(out, now);
    if (out.error && !refusals.has(out.error)) { refusals.add(out.error); console.warn('web host: the song control refused:', out.error); }
  }
  /** The engine follows the song: the player's keys play the armed track (the keys held on the track before let go),
      the armed track plays the player's instrument and every other its own (else the player's), as the desktop routes
      them. The track keeps its Sound square's fields: the engine rebuilds them for its instrument (WebSession::select,
      as the desktop host does). */
  function follow(out) {
    let changed = false, armed = false;
    const previousSource = sourceTracks[playTrack];
    if (out.armed !== playTrack && out.armed >= 0 && out.armed < TRACKS) {
      // Sustain is per track in the renderer. Move the physical pedal with the player.
      if (pedals.size) send({type: 'pedal', track: playTrack, down: false, heard: heard()});
      releaseAll(); playTrack = out.armed; send({type: 'arm', track: playTrack});
      if (pedals.size) send({type: 'pedal', track: playTrack, down: true, heard: heard()});
      changed = armed = true;
    }
    for (let t = 0; t < TRACKS; t++) {
      const requested = t === playTrack ? out.selection : (out.instruments[t] ?? out.selection);
      const sourceChanged = sourceTracks[t] !== requested;
      sourceTracks[t] = requested;
      const want = previewId(requested), index = indexOf(want);
      // On the newly armed track the instrument is the player's choice even when the track already played it.
      if (index >= 0 && (engineTracks[t] !== want || (armed && t === playTrack))) { send({type: 'select', track: t, index}); engineTracks[t] = want; changed = true; }
      if (sourceChanged && t !== playTrack && (fileSound || fileSounds[requested] || soundEdits[requested]) && (requested === want || data.migrations?.[requested]))
        playSound(t, effectiveSound(requested));
    }
    // Two portable IDs can preview through the same engine instrument.
    // The armed source supplies the knobs the player sees and hears.
    if (armed || sourceTracks[playTrack] !== previousSource) {
      const source = sourceTracks[playTrack];
      if (S.music.initialized) showSound(effectiveSound(source));
      if (fileSound || fileSounds[source] || soundEdits[source]) playSound(playTrack, effectiveSound(source));
    }
    const id = engineTracks[playTrack];
    if (id && S.music.instrument !== id) {
      S.music = {...S.music, instrument: id, revision: S.music.revision + 1, preferences: {...S.music.preferences, instrument: id}};
      changed = true;
    }
    if (changed) { S.soundFields.revision++; followInstrument(); }
  }

  // Only compare song content when its document, mix or tempo changes. The
  // transport can report a new position every frame without touching this key.
  let keyParts = [], fileKey = '', hasWork = false;
  function fileState(lanes = controlLanes.read().lanes) {
    const doc = lanes.loop?.document, transport = lanes.transport;
    const parts = [doc, lanes.mixer, transport?.tempo, editRevision];
    if (parts.some((v, i) => v !== keyParts[i]) || !keyParts.length) {
      keyParts = parts;
      fileKey = JSON.stringify([doc, lanes.mixer, transport?.tempo, volumeEdit ?? null, soundEdits]);
      hasWork = !!doc?.layers?.length || !!doc?.drums?.patterns?.some(p => p.lanes?.some(l => l.steps?.length));
    }
    const phase = transport?.state?.phase;
    return {key: fileKey, hasWork, recordedPass: !!transport?.pass?.length, inPass: ['waiting', 'countIn', 'recording', 'overdubbing'].includes(phase)};
  }
  function openFileDocument(doc) {
    checked(now => control.openSong(doc, now));
    releaseAll();
    const normalized = controlLanes.read().lanes.loop?.document;
    syncFields(normalized, true);
    fileSound = doc.mix?.sound ?? {};
    fileSounds = doc.mix?.sounds ?? {};
    soundEdits = Object.create(null);
    volumeEdit = undefined;
    editRevision++;
    const settings = effectiveSound(sourceTracks[playTrack]);
    showSound(settings);
    if (Number.isFinite(settings.volume)) send({type: 'volume', value: settings.volume});
    // The engine stores envelopes per instrument. Apply the armed track last
    // in case two distinct source IDs share one preview instrument.
    for (let t = 0; t < TRACKS; t++) {
      if (t !== playTrack && (sourceTracks[t] === engineTracks[t] || data.migrations?.[sourceTracks[t]]))
        playSound(t, effectiveSound(sourceTracks[t]));
    }
    playSound(playTrack, settings);
    const notice = [];
    if (normalized?.instruments?.some(id => id && id !== previewId(id) && !data.migrations?.[id]))
      notice.push('Custom instruments use a piano preview.');
    if (normalized?.drums?.samples?.length || (normalized?.drums?.kit && !kits.some(k => k.id === normalized.drums.kit)))
      notice.push('Custom drum sounds use stock pads for preview.');
    if (normalized?.layers?.some(l => l.audio))
      notice.push('Recorded audio plays on desktop.');
    const racks = normalized?.racks;
    if (racks && [racks.master, racks.drums, ...(racks.tracks || [])].some(r => r?.units?.length))
      notice.push('Effects racks play on desktop.');
    return notice.length ? notice.join(' ') + ' Your file keeps the originals.' : null;
  }
  const files = createSongFileSession({
    read: readSongFile, write: writeSongFile, current: fileState, open: openFileDocument,
    snapshot() {
      const doc = checked(now => control.saveSong(now));
      doc.mix ??= {};
      doc.mix.sound ??= {...initialSound};
      if (volumeEdit !== undefined) doc.mix.sound.volume = volumeEdit;
      for (const [id, values] of Object.entries(soundEdits)) {
        doc.mix.sounds ??= {};
        doc.mix.sounds[id] = {...doc.mix.sounds[id], ...values};
      }
      return doc;
    },
    changed: detail => dispatchEvent(new CustomEvent('note-song-file-status', {detail})),
  });

  control = createSongControl(core, {now: clockSeconds(), selection: S.music.instrument});
  pump();
  await engineReady.catch(abandon);
  // Permission can arrive during the download. Attach once the song and audio engine can receive input.
  midiReady = true;
  if (midi) midi.then(listenMidi);
  // The kits the engine plays: the song control admits a kit change by them.
  controlMessage({type: 'drumKits', ids: kits.map(k => k.id)});
  if (query.get('mute') === '1') { S.health = {...S.health, monitor: false}; monitor.gain.value = 0; }
  const levels = new Float32Array(tap.fftSize), bins = new Float32Array(tap.frequencyBinCount);
  const host = {
    performanceReport: metrics.report,
    waitForEvents,
    async invoke(name, args) {
      switch (name) {
        case 'desktop_events': {
          const events = queue.splice(0);
          return {version: VERSION, closeRequest: null, health: health(), clock: {time: clockSeconds(), heard: heard(), sampleRate: context.sampleRate, held: voices.size, leases: 0}, events, receipts: structuredClone(receipts)};
        }
        case 'desktop_state': return stateLane.delta(args?.afterRevision ?? 0);
        case 'desktop_meters': return meters();
        case 'desktop_command':
          if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
          return command(args.message);
        case 'desktop_release': releaseAll(); controlMessage({type: 'auditionOff'}); return null;
        case 'desktop_save': return null;
        case 'desktop_restart': setTimeout(() => location.reload(), 0); return null;
        case 'desktop_alert': return args?.request?.confirm ? false : null;
        case 'desktop_songs': return {current: null, songs: []};
        case 'web_open_song_file': return files.open(args?.bytes);
        case 'web_save_song_file': return files.save(args?.name);
        case 'web_song_file_saved': return files.saved(args?.token);
        case 'web_song_file_status': return files.status();
        // Export MIDI… (docs/web/WEB-EXPORT.md): the song control makes the file by the desktop's rules; the page
        // downloads it. Names: the stock instruments' and the engine's kits'.
        case 'web_export_midi': {
          const now = clockSeconds(), out = call(() => control.exportMidi({name: String(args?.name ?? ''), instruments: Object.fromEntries(suite.map(s => [s.entry.id, s.entry.name])),
            kits: Object.fromEntries(kits.map(k => [k.id, k.name]))}, now));
          settle(out, now);
          if (out.error) throw Error(out.error);
          return out.result;
        }
        case 'plugin:window|is_fullscreen': return false;
        default:
          if (ignoredCalls.has(name)) return null;
          console.debug('web host: not available:', name); refused.push(name); throw Error(NOT_AVAILABLE);
      }
    },
    /** The engine's output now (the tap before the monitor): peak and rms, linear. For tests and a level display. */
    levels() {
      tap.getFloatTimeDomainData(levels);
      let peak = 0, sum = 0;
      for (const v of levels) { peak = Math.max(peak, Math.abs(v)); sum += v * v; }
      // The spectral centroid (Hz) of the same moment: how bright it is.
      tap.getFloatFrequencyData(bins);
      let weighted = 0, total = 0;
      for (let i = 1; i < bins.length; i++) { const p = 10 ** (bins[i] / 10); weighted += p * i; total += p; }
      const centroid = total > 0 ? weighted / total * context.sampleRate / tap.fftSize : 0;
      return {peak, rms: Math.sqrt(sum / levels.length), centroid, state: engineState && engineState.slice(0, STATE_METERS), contextState: context.state, relief};
    },
    context,
    start,
    /** The calls answered "not available" so far (desktop_command message types and command names). */
    refused,
    /** How many messages of each type went to the engine. */
    sent,
    /** The last keys sent to the engine. */
    played,
    /** A MIDI message as a Web MIDI input delivers it (the tests' keyboard). */
    midiMessage,
    /** The song control (its lanes, for the tests). */
    get control() { return control; },
    /** The armed track the keys play, and each engine track's instrument. */
    get tracks() { return {play: playTrack, instruments: [...engineTracks]}; },
  };
  return host;
}
