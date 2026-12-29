// A fake desktop host: boots the real desktop UI (index.html with the desktop entry) in headless Chrome, with no
// packaged app, no window and no sound. Test infrastructure only; it changes no product file.
//
// What it stands in for: Tauri's `window.__TAURI__.core.invoke` and the native session behind it, for every command the
// desktop page uses (src/desktop/client.ts, src/core/startup.ts): desktop_events, desktop_state, desktop_meters (the three
// polled lanes, in the generated protocol's shapes: src/platform/protocol.generated.ts), desktop_command (every Message),
// desktop_save, desktop_release, desktop_panic, desktop_close_ready, desktop_cancel_loop_load, desktop_diagnostic,
// desktop_restart, desktop_songs (the Library's songs, in memory, as src-tauri/src/songs.rs answers), desktop_export (a song export's phases, fraction and receipt, nothing rendered), desktop_export_cancel (its Stop), desktop_song_file_save and desktop_song_file_open (song files on a pretend disk; files from Finder waiting: songFiles), desktop_instrument_file_export, desktop_instrument_file_import and desktop_instrument_delete (instrument files and the Trash: instrumentFiles), desktop_export_dismiss (its Done), desktop_panel (the floating panel windows, and the Export window, a dialog: `dialogs`; its own page is a second page on a peer fake, openExportWindow), desktop_settings (Settings' native questions: outputs, folders, the MCP server, the version; a reveal is only recorded), the skills (skills_list, skill_read, skill_copy, skill_remove, skill_reveal, skill_choose, skills_folder: NOTE's own parsed from rust/skills, Yours in memory: `skills`) and desktop_make (Sound's Add…: the chooser's opening is counted). `window.__TAURI_INTERNALS__` is defined too, as Tauri defines it (the page then skips its service
// worker, as the app does).
//
// The music: the shared Rust Looper from the website's WASM (assets/wasm/note_core.wasm through
// src/record/rust-looper.js, the same rust/src/looper.rs the native host runs) sits behind `loop`, `edit`, `on`/`off`,
// `captureLoop` and `loadLoop`. Its document, notes, regions, takes, pass, position and undo state are published as the
// native host publishes them (rust/native-audio/src/control/loop_host.rs, src-tauri/src/delivery.rs): one state lane with
// revisions and deltas, one events lane (voiceOn/lightOn… for the scene), one meters lane.
// Audio parts are the looper's own: it is made with `audio` (as the native host's is), so an audio track records real
// audio layers (its takes named take-<n>), and they move, loop, split, copy and undo in the engine. Fabricated, not run:
// the take files (a take's seconds grow while it records; its peaks are generated), the input device, latency, and a
// moving input level while the input is open; sound fields (the shipped characters, rust/instrument/characters) and the instrument library (the stock suite,
// rust/instrument/suite, with its player controls); output, storage and MIDI states.
//
//   import {launch} from './browser.mjs';
//   import {installFakeDesktop} from './fake-desktop.mjs';
//   const {page, close} = await launch({root});
//   const fake = await installFakeDesktop(page);            // before the first navigation
//   await fake.boot();                                       // index.html?desktop=1&strip=1&test&mute=1&scene=cloud&welcome=0
//   await fake.set({audioTracks: {input: {armed: true}}});   // inject state (deep merge; arrays replace)
//   await fake.set({holds: [null, -3]});                       // the meters lane's peak holds per track (absent: generated)
//   await fake.set({signal: {peak: -6, shape: 'low'}});        // every strip sounds (meters and the live spectrum: 'low',
//                                                               // 'high' or 'flat'); null: only while voices play, flat
//   await fake.set({audioTracks: {recovered: [{id: 'take-4', seconds: 42, recordedMs: null, track: 1}]}}); // a recovered take
//   await fake.send({type: 'trackKind', track: 1, kind: 'audio'}); // as if the page had sent it
//   await fake.messages('loop');                             // the desktop_command messages the UI sent, by type
//
// Two targets (loop "targets": `track` the MIDI track, `value` the audio track recording alongside it): the looper's own
// recordTargets, so its publication says `withAudio`, and one pass makes a MIDI part and an audio part (one undo).
//
// In the page the same handle is `window.__fakeDesktop` (set, send, messages, commands, clearCommands, looper, state).
import {readFileSync, readdirSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(join(ROOT, path), 'utf8');

/** The stock suite as the native library lists it (src-tauri/src/library.rs), in its one order (suite.rs SUITE). */
export function suiteLibrary() {
  const order = [...read('rust/instrument/src/suite.rs').matchAll(/\(\s*"(note-[a-z0-9-]+)",\s*include_str!/g)].map(m => m[1]);
  const family = {'note-overtone': 'resonator', 'note-piano': 'resonator', 'note-phase-77': 'tine', 'note-electric-piano': 'tine', 'note-organ': 'tonewheel', 'note-clav': 'strings', 'note-bells': 'modal', 'note-waves': 'modal', 'note-bass': 'modal', 'note-synth': 'modal', 'note-strings': 'modal', 'note-star-saw': 'modal',
    'note-reed-71': 'tine', 'note-pocket-bass': 'modal', 'note-parlor-poly': 'modal'};
  return order.map(id => {
    const d = JSON.parse(read(`rust/instrument/suite/${id}.json`));
    const words = [];
    for (const w of d.tags || []) { const v = String(w).toLowerCase(); if (words.length < 8 && !words.includes(v)) words.push(v); }
    return {id, name: d.name, description: d.description || '', words, family: family[id] || 'sampled', status: 'ready', playing: true,
      errors: [], warnings: [], generation: 1, zones: 0, bytes: 0, loadSeconds: 0.2, bundled: true, origin: 'import',
      controls: (d.macros || []).map(m => ({name: m.name, label: m.label, default: m.default ?? 0.5, poles: m.poles || null,
        readout: m.readout ? {from: m.readout.from, to: m.readout.to, unit: m.readout.unit || '', exponential: !!m.readout.exponential} : null}))};
  });
}
/** The shipped sound characters (rust/instrument/characters), as SoundState lists them (src-tauri/src/sound.rs). */
export function shippedCharacters() {
  return readdirSync(join(ROOT, 'rust/instrument/characters')).filter(f => f.endsWith('.json') && !f.startsWith('._')).sort().map(f => {
    const d = JSON.parse(read('rust/instrument/characters/' + f));
    return {id: d.id, field: d.field, name: d.name, description: d.description || '', words: d.words || [], axes: [d.axes?.x ?? .5, d.axes?.y ?? .5], builtin: true};
  });
}
/** The suite's migrations from the old built-in ids (suite.rs MIGRATIONS): rhodes → note-electric-piano, … */
export function suiteMigrations() {
  return Object.fromEntries([...read('rust/instrument/src/suite.rs').matchAll(/from:\s*"([^"]+)",\s*to:\s*"([^"]+)"/g)].map(m => [m[1], m[2]]));
}
/** The axis words (rust/instrument/src/chain.rs AXIS_NAMES), sentence case: x low, x high, y low, y high. */
export function soundPoles() {
  const src = read('rust/instrument/src/chain.rs'), poles = {};
  for (const [, field, x, y] of src.matchAll(/\(Field::(\w+),\s*\["([^"]+)",\s*"([^"]+)"\]\)/g)) {
    const words = [x, y].flatMap(axis => axis.split('↔').map(w => w.trim()).map(w => w[0].toUpperCase() + w.slice(1)));
    poles[field.toLowerCase()] = words;
  }
  return poles;
}

/** The drum kits as the native host lists them (rust/native-audio/src/control/drum_host.rs kits(): the stock kits,
    rust/instrument/src/kits.rs KITS, in its order, each named by its JSON). */
export function drumKits() {
  let ids;
  try { ids = [...read('rust/instrument/src/kits.rs').matchAll(/"(note-kit-[a-z-]+)",\s*include_str!/g)].map(m => m[1]); } catch { ids = null; }
  if (!ids?.length) return [{id: 'note-kit-basement', name: 'Basement'}, {id: 'note-kit-boom', name: 'Boom'}, {id: 'note-kit-tight', name: 'Tight'}, {id: 'note-kit-dust', name: 'Dust'}]
    .map(k => ({...k, user: false}));
  return ids.map(id => ({id, name: JSON.parse(read(`rust/instrument/kits/${id}.json`)).name, user: false}));
}

/** A SKILL.md as src-tauri/src/skills.rs reads it (note_core::skills): the summary and its parts (intro, steps,
    notes), plain text. Enough of the format for the fake: front matter `name`, `description`, `metadata.{title, summary,
    say, icon}`; the first numbered list is the steps; headings, bullets and paragraphs after it are the notes. */
export function parseSkill(text, {builtIn = false, path = null} = {}) {
  const [, front = '', body = ''] = /^---\n([\s\S]*?)\n---\n?([\s\S]*)$/.exec(text) || [];
  const field = k => (new RegExp('^\\s*' + k + ':\\s*(.*)$', 'm').exec(front)?.[1] ?? '').trim() || null;
  const name = field('name'), description = field('description') || '';
  const plain = t => t.replace(/`([^`]*)`/g, '$1').replace(/\*\*([^*]*)\*\*/g, '$1').replace(/\s+/g, ' ').trim();
  const lines = body.split('\n'), intro = [], steps = [], notes = [];
  let phase = 'intro', para = [];
  const flush = () => { if (para.length) { const t = plain(para.join(' ')); if (phase === 'intro') intro.push(t); else notes.push({kind: 'paragraph', text: t}); } para = []; };
  for (const l of lines) {
    const step = /^\s*\d+\.\s+(.*)$/.exec(l), bullet = /^\s*[-*]\s+(.*)$/.exec(l), heading = /^#+\s+(.*)$/.exec(l);
    if (step && phase !== 'notes') { flush(); phase = 'steps'; steps.push(plain(step[1])); continue; }
    if (phase === 'steps' && l.trim()) phase = 'notes';
    if (heading) { flush(); if (phase === 'intro') phase = 'notes'; notes.push({kind: 'heading', text: plain(heading[1])}); continue; }
    if (bullet && phase !== 'intro') { flush(); notes.push({kind: 'bullet', text: plain(bullet[1])}); continue; }
    if (!l.trim()) { flush(); continue; }
    para.push(l);
  }
  flush();
  const title = field('title') || (name ? name.replace(/-/g, ' ').replace(/^./, c => c.toUpperCase()) : '');
  const summary = field('summary') || description.split(/(?<=\.)\s/)[0];
  const icon = ['drums', 'keys', 'record', 'master', 'arrange', 'tape', 'mic', 'spark'].includes(field('icon')) ? field('icon') : 'spark';
  return {name, title, summary, description, say: field('say'), icon, builtIn, lastRun: null, intro: intro.join(' '), steps, notes, path};
}
/** NOTE's own skills (rust/skills), in their fixed order (note_core::skills BUILT_IN). */
export function builtInSkills() {
  const order = ['drums-from-a-song', 'make-an-instrument', 'instrument-from-a-record', 'master-my-song', 'edit-my-arrangement'];
  return order.map(n => parseSkill(read(`rust/skills/${n}/SKILL.md`), {builtIn: true}));
}

/** The fake's configuration: everything the page-side runtime needs, computed in Node. */
export function fakeDesktopConfig(options = {}) {
  const {version} = /DESKTOP_BRIDGE_VERSION = (?<version>\d+)/.exec(read('src/platform/protocol.generated.ts')).groups;
  const tracks = +/ENGINE_TRACK_COUNT = (\d+)/.exec(read('src/platform/protocol.generated.ts'))[1];
  const stopped = JSON.parse(/EXPORT_STOPPED = (".*?") as const/.exec(read('src/platform/protocol.generated.ts'))[1]);
  return {version: +version, stopped, tracks, drumKits: drumKits(), library: suiteLibrary(), characters: shippedCharacters(), migrations: suiteMigrations(), poles: soundPoles(),
    racks: JSON.parse(read('tests/fixtures/rack-catalog.json')), skills: builtInSkills(), ...options};
}

// ===== The page side. Serialized with toString() and run before any page script (Page.addScriptToEvaluateOnNewDocument).
function runtime(config) {
  'use strict';
  const VERSION = config.version, TRACKS = config.tracks, STOPPED = config.stopped;
  const now = () => performance.now() / 1000;
  const clone = value => value === undefined ? undefined : JSON.parse(JSON.stringify(value));
  const isObject = v => v && typeof v === 'object' && !Array.isArray(v);
  function merge(target, patch) {
    for (const [k, v] of Object.entries(patch || {})) {
      if (isObject(v) && isObject(target[k])) merge(target[k], v);
      else target[k] = clone(v);
    }
    return target;
  }
  const commands = [];
  const newTrackInstrument = 'note-overtone';
  const migrate = id => (id && config.migrations[id]) || id || newTrackInstrument;

  // ===== Fabricated native state (the shapes of protocol.generated.ts)
  // Every keyboard plays but the ones turned off (rust/native-window/src/midi.rs); handles are one per connection.
  let midiHandle = 0;
  function midiPorts() {
    const open = S.midi.inputs, off = new Set(S.midi.off.flatMap(d => [d.id, d.name]).filter(Boolean));
    S.midi.inputs = S.midi.devices.filter(d => !off.has(d.id) && !off.has(d.name))
      .map(d => open.find(i => i.id === d.id) || {...d, handle: ++midiHandle, channel: null, arrived: false});
    S.midi.current = S.midi.inputs.some(i => i.handle === S.midi.current) ? S.midi.current : 0;
    S.midi.status = S.midi.inputs.length ? 'Connected · ' + S.midi.inputs.map(i => i.name).join(', ') : 'No keyboard connected. Plug one in to continue.';
  }
  const S = {
    // The drum sampler (rust/native-audio/src/control/drum_samples.rs): user kits saved this session, the latest
    // import refusal or note, and pads whose file the test says is gone (by hash: they play the kit).
    userKits: [], drumNotice: null, missingSamples: new Set(), nextUserKit: 1,
    // Pads whose sound is still loading (by name), voices with an import under way; the pad chooser's answer (a path, or
    // null: cancelled) and how often it opened; the row each window's page named under dragged files (desktop_drop_target);
    // a decision alert's answer (true: its action).
    loadingSamples: new Set(), importingVoices: [], pick: {path: null, opened: 0}, dropTargets: {}, confirmAnswer: true,
    // A busy engine: loop messages wait (in order) until releaseLoop(), as the native control thread's queue does.
    holdLoop: false,
    // A slow bridge: every desktop_command answers this many ms late (the page's command lanes wait on it).
    commandDelay: 0,
    // A lost delta: the next this-many state polls answer from another base, so the page's state is stale until a
    // full state arrives (src/desktop/client.ts acceptState).
    desync: 0,
    /** A timeline edit's answer waits this long (ms): the editor commits meanwhile. */
    editDelay: 0,
    /** The next n timeline edits are refused (accepted: false), as a stale revision is. */
    refuseEdits: 0,
    // The input cannot start a take: the looper's AudioRecord gets 0, as the engine replies then.
    refuseTakes: false,
    health: {phase: 'ready', ready: true, done: false, error: null, monitor: true, hardMuted: false, midiOutEnabled: false, linkAudioEnabled: false},
    configuration: {tracks: TRACKS, mixerStrips: [...Array.from({length: TRACKS}, (_, i) => 'track' + i), 'master'], masterStrip: TRACKS},
    storage: {label: 'Saved', error: null, notice: null, loading: false, pending: false, needsDecision: false, canRetry: false},
    // buffer: the Buffer step (its size at 48 kHz); bufferFrames: the size in use; bufferRequested: what was asked
    // (null: the device refused it). settings.deviceBuffer stands for a device that refuses every fixed size.
    output: {name: 'MacBook Pro Speakers', sampleRate: 48000, channels: 2, sampleFormat: 'f32', deviceId: null, available: true, changing: false, error: null, notice: null,
      buffer: 256, bufferFrames: 256, bufferRequested: 256},
    midi: {enabled: false, inputs: [], current: 0, off: [], on: [], waiting: [], daw: null, devices: [], configuration: {root: 0, scale: 0, inKey: false, channel: null},
      status: 'Your MIDI keyboard plays the selected instrument.', held: [], pedalled: [], sustain: false, wheel: 0, modulation: 0, messages: 0, overflows: 0, error: null},
    music: {initialized: false, revision: 0, instrument: newTrackInstrument, preferences: {}, piano: {queued: 0, preparing: 0, cached: 0, pending: 0, loaded: 0, error: null}, scene: null, sceneOpened: 0},
    /** The page's scene reports (Message scene: {scene, chosen}), in order. */
    sceneReports: [],
    click: {enabled: false, state: 'off', beat: null, countIn: 1, volume: 25},
    audioTracks: {
      tracks: Array.from({length: TRACKS}, () => ({kind: 'midi', source: 'mono1', monitor: false, attitude: null, environment: null, firstChannel: 0, clipped: false, inputClipped: false, gainDb: 0})),
      input: {devices: [{id: 'builtin', name: 'MacBook Pro Microphone', systemDefault: true, channels: 1}, {id: 'usb-2i2', name: 'Scarlett 2i2 USB', systemDefault: false, channels: 2}],
        selected: null, armed: false, open: false, name: null, sampleRate: null, channels: null, simulated: false, error: null, xruns: 0, droppedFrames: 0,
        pair: null, overs: 0},
      latency: {inputMs: null, outputMs: 10.7, mixerMs: 0, offsetMs: 0, compensationMs: null},
      takes: [], recording: null, notice: null,
      // Takes recovered from the last session; take audio in memory and its budget.
      recovered: [], loadedBytes: 0, budgetBytes: 1024 * 1024 * 1024,
      // Files coming onto tracks, and the question about their tempo (set them to show the page an engine state).
      imports: [], tempoOffer: null,
    },
    // Audio files (drop.rs, audio_tracks_import.rs): the lane each window's page named under dragged files, what was
    // dropped on the lanes and chosen with "Import audio file…", and the page's messages about them. Nothing is decoded.
    dropLanes: {}, audioDrops: [], audioChooser: [], audioLog: [],
    soundFields: {revision: 1, characters: config.characters, song: null, tracks: Array.from({length: TRACKS}, () => ({})), layouts: Array(TRACKS).fill(0), songLayout: 0, notice: null,
      poles: {attitude: config.poles.attitude, environment: config.poles.environment},
      // Per track, the fields its instrument has of its own (a library definition's attitude / environment).
      instrumentFields: Array.from({length: TRACKS}, () => ({instrument: null, attitude: null, environment: null}))},
    library: {revision: 1, root: '/Users/you/Library/Application Support/NOTE/instruments', instruments: config.library, characters: [],
      bytes: 0, instrumentBudget: 512 * 1024 * 1024, libraryBudget: 2048 * 1024 * 1024, notice: null},
    instrumentCapture: {revision: 0, working: false, line: '', instrument: null, name: '', step: null, started: null, outcome: null, made: null, window: false},
    tempo: 100,
    metering: false,
    /** The strip the Mixer display analyses (Message::Spectrum; null: none). */
    spectrumStrip: null,
    /** A synthetic signal on every strip ({peak dB, shape 'low' | 'high' | 'flat'}); null: a level only while voices play. */
    signal: null,
    /** Input level overrides per track (peak dB, or null for silence); absent: the generated level. */
    levels: null,
    /** Input peak-hold overrides per track (dB, or null for none); absent: held from the levels for 1.5 s. */
    holds: null,
    closeRequest: null,
    // The floating side-panel windows (src-tauri/src/panels.rs): each open one's bounds, the endings since the last status
    // (oldest first, each read once), and `refuse`: the next opens fail (a window that cannot be built).
    panels: {open: {}, ended: [], refuse: 0},
    // Settings' native answers (src-tauri/src/settings.rs desktop_settings): the outputs the system lists (the open one
    // and the selection are `output`'s), the folders' display paths, the MCP server beside the app (`mcp: null`: not
    // bundled), the version, and every folder a reveal showed in Finder, in order. `assistant`: Settings → Assistant's
    // native side (src-tauri/src/assistant.rs): each assistant's link as its settings file says it, whether `claude` was
    // found, the last assistant note-mcp recorded, every connect/disconnect asked for, and `fail`: the next change fails
    // with that sentence (the state unchanged).
    settings: {
      devices: [{id: 'BuiltInSpeakerDevice', name: 'MacBook Pro Speakers', systemDefault: true}, {id: 'AppleUSBAudioEngine:Studio', name: 'Studio Display Speakers', systemDefault: false}],
      /** A device that refuses every fixed buffer and runs at this many frames (null: it takes every step). */
      deviceBuffer: null,
      paths: {instruments: '~/Library/Application Support/NOTE/instruments', songs: '~/Library/Application Support/NOTE/songs'},
      mcp: '/Applications/NOTE.app/Contents/MacOS/note-mcp',
      about: {name: 'NOTE', version: '0.1.0'},
      link: {enabled: false, syncStartStop: false, peers: 0, waiting: false,
        audioEnabled: false, audioSending: false, audioFrames: 0, audioDropped: 0,
        midiOut: {enabled: false, port: 'NOTE', notes: 0, messages: 0, held: 0, error: null}},
      linkError: null,
      revealed: [],
      assistant: {codex: 'none', claudeCode: 'none', claudeApp: 'none', found: true, lastUsed: null, changes: [], fail: null},
    },
    // Skills (src-tauri/src/skills.rs over note_core::skills): NOTE's own are the config's (rust/skills, parsed); Yours
    // are `yours` (full skills: parseSkill's shape, with a path), listed by title; `runs` each one's last run (ms);
    // `choose` what Add… → Choose a file… answers (null: cancelled; {error}: refused with that sentence; else a skill
    // to add); `trash` what Remove… moved to the Trash; `revealed` what Show in Finder showed.
    skills: {yours: [], runs: {}, choose: null, trash: [], revealed: [], folder: '/Users/me/Library/Application Support/NOTE/Skills'},
    // Sound's "Add…" (src-tauri/src/make.rs desktop_make): how many times the file chooser opened, and what it answers
    // (true: a recording was chosen; the maker's line is not fabricated).
    // A chosen (or dropped) recording is captured as make.rs does it: its steps over `ms`, held at `hold` (a step's name)
    // while that is set, then made (a library instrument named after it) or failed with `fail`'s sentence.
    make: {opened: 0, chosen: false, name: 'Porch guitar', ms: 1500, hold: null, fail: null},
    /** Every native alert a window asked for (desktop_alert), in order. */
    alerts: [],
    /** The engine publishes no audio tracks (a copy without them): audioTracks is null on the state lane. */
    noAudioTracks: false,
    /** Menu actions a floating window handed to the main window (desktop_menu), in order. */
    menuForwarded: [],
    /** What each window's page last told the menu bar about its Edit items (desktop_edit_menu), by window. */
    editMenus: {},
    /** The window is full screen (Tauri's plugin:window|is_fullscreen, which the title strip asks on a resize). */
    fullScreen: false,
    /** How many of the next note-on commands the native side refuses to receive (the IPC call rejects, as when the
        session stops mid-queue). */
    rejectNoteOns: 0,
    /** An input that does not open when armed (audioArm): null opens at once; {error: null} stays opening; {error: text}
        fails with that error (the same text again on every arm). */
    armFails: null,
    /** The Library's songs (desktop_songs), in memory. The open song's music is the looper's; every other song keeps
        its `document` here. Seed with set({songs: {current, songs: [{id, name, created, modified, firstTake, document}]}}). */
    songs: {current: 'song-1', songs: [{id: 'song-1', name: null, created: Date.now(), modified: Date.now(), firstTake: null, document: null}], trash: [], next: 2},
    /* The Library backups Settings offers ({name, madeMs, daily, audioLeftOut}), and the one it asked to restore. */
    backups: [], restoring: null,
    /** What the songs are doing, published on the state lane ('songs') as src-tauri/src/songs.rs does: an open under
        way ({from, to, step}) and whether an export runs. Set it to show the page an engine phase (one from before a
        reload, say). */
    songsState: {opening: null, exporting: false, export: null, ended: null, exportWindow: false, listen: null},
    /** Song files (desktop_song_file_save / desktop_song_file_open, src-tauri/src/song_file/), on a pretend disk: `files`
        by path ({title, document}); the save sheet answers `saveSheet` ('save': into Desktop, or 'cancel'); the open
        sheet answers `openSheet` (a path, or null: cancelled); `waiting` are paths that came from Finder (the state lane
        counts them: songs.filesWaiting); `fail`: the next open fails with this sentence. */
    songFiles: {files: {}, saveSheet: 'save', openSheet: null, waiting: [], fail: null, leftOut: []},
    /** Instrument files (desktop_instrument_file_export / _import, src-tauri/src/instrument_file.rs), on the same kind of
        pretend disk: `files` by path (the library entry each holds); `saveSheet` 'save' (into Desktop) or 'cancel';
        `openSheet` a path or null; `waiting` paths from Finder (songs.instrumentsWaiting). desktop_instrument_delete
        moves the entry to `trash` (the Trash) and the tracks that played it to note-piano. */
    instrumentFiles: {files: {}, saveSheet: 'save', openSheet: null, waiting: [], trash: []},
    /** Kit, chain and character files and saved sounds (src-tauri/src/library_files.rs), on the same pretend disk: `files`
        by path ({kind, …} what each holds); `saveSheet` 'save' (into Desktop) or 'cancel'; `openSheet` by kind (a path or
        null: cancelled); `trash` what Delete… moved to the Trash. Files from Finder of any library kind wait in
        instrumentFiles.waiting (songs.instrumentsWaiting), as the app's one queue does. `saved` the sounds saved as
        instruments ({track, name, from}). */
    libraryFiles: {files: {}, saveSheet: 'save', openSheet: {kit: null, chain: null, character: null}, trash: [], saved: []},
    /** desktop_midi_import's sheet: null (cancelled), or a file {title, document, bpm, leftOut} to make a song of. */
    midiImport: null,
    /** The dialog windows the main page asked for (src-tauri/src/panels.rs, kind dialog: the Export window): each one's
        fixed size, how many times it was asked for (a second ask brings it back), and whether it is open now. */
    dialogs: {},
    /** How long a song open takes, ms (the published phase says 'loading' meanwhile). */
    openMs: 0,
    /** The next desktop_songs action of this kind fails once with this text: {kind, error}. */
    songsFail: null,
    /** desktop_export's save sheet: 'save' (into Desktop) or 'cancel'. */
    exportSheet: 'save',
    /** How long desktop_export takes to answer, ms (a bounce under way): an audio export prepares for the first fifth
        (no fraction), renders for the next seven tenths (its fraction rising in 2 % steps) and finishes in the last tenth;
        a MIDI file finishes. 0: it answers at once. */
    exportMs: 0,
    /** How long Listen… takes to render its excerpts, ms. */
    listenMs: 200,
    /** How long the save sheet stays open, ms (the published phase says 'choosing' meanwhile). */
    exportSheetMs: 0,
    /** The next export fails once its file is chosen, with this sentence (at its render's middle). */
    exportFail: null,
    /** Hold the export under way where it is: 'preparing', or a fraction it renders up to and waits at (null: go on). */
    exportHold: null,
    /** Hold Listen's excerpts half rendered until this is false. */
    listenHold: false,
    /** desktop_export_cancel was asked (the export under way stops at its next step). */
    exportStop: false,
    /** The file the last export wrote (Show in Finder reveals it). */
    lastExport: null,
    /** Takes an audio export's song plays whose files are gone (the receipt's missingTakes when above 0). */
    exportMissing: 0,
    /** The MP3 add-on (NOTE.app/Contents/Frameworks/libnote_mp3.dylib) is there; false: an MP3 export is refused in words. */
    mp3Addon: true,
  };
  // The next launch's engine (a reload stands for a restart: the engine starts from its defaults): a patch a test left in
  // sessionStorage 'fake-desktop:next-launch' (such as the input device the engine opens), applied once.
  if (!config.peer) {
    const next = sessionStorage.getItem('fake-desktop:next-launch');
    if (next) { sessionStorage.removeItem('fake-desktop:next-launch'); merge(S, JSON.parse(next)); }
  }

  // ===== Events lane: every edge once, in order
  let sequence = 0, voiceId = 0;
  const queue = [], receipts = {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null};
  const voices = new Map(); // `${owner}:${midi}` -> voice id
  // Every voice the engine started, in order (the last 4000): {owner ('player', 'loop:<track>'), midi, velocity}.
  const voicesOn = [];
  function edge(type, fields) {
    const t = now(), e = {sequence: ++sequence, audioFrame: Math.round(t * 48000), audioTime: t, controlSeconds: t, type, ...fields};
    queue.push(e); receipts.received++; receipts.lastSequence = e.sequence; receipts.lastAudioFrame = e.audioFrame; receipts.lastControlSeconds = t;
    if (type in receipts) receipts[type]++;
  }
  function voiceOn(midi, velocity, owner, x, y) {
    const key = owner + ':' + midi;
    if (voices.has(key)) voiceOff(midi, owner);
    const voice = ++voiceId; voices.set(key, voice);
    voicesOn.push({owner, midi, velocity}); if (voicesOn.length > 4000) voicesOn.splice(0, voicesOn.length - 4000);
    edge('voiceOn', {midi, owner, voice, velocity});
    edge('lightOn', {light: voice, midi, owner, velocity, x: x ?? 0, y: y ?? 0, positioned: x != null && y != null});
  }
  function voiceOff(midi, owner) {
    const key = owner + ':' + midi, voice = voices.get(key);
    if (voice === undefined) return;
    voices.delete(key);
    edge('voiceOff', {midi, owner, voice});
    edge('lightOff', {light: voice, midi});
  }
  // Drum hits (the looper's `hit` effect, a live pad): each is seen at its moment as one `hit` edge and a short light
  // with owner `drums` (rust/native-audio/src/control/drum_host.rs); a cancel withdraws the ones not yet due.
  let drumLight = 0x80000000;
  const pendingHits = new Set();
  function hitEdges(pad, velocity, voice, step) {
    edge('hit', {pad, velocity, voice, step});
    const light = drumLight = drumLight + 1 >>> 0 | 0x80000000;
    edge('lightOn', {light, midi: pad, owner: 'drums', velocity, x: .5, y: 0, positioned: false});
    setTimeout(() => edge('lightOff', {light, midi: pad}), 120);
  }
  function scheduleHit(when, pad, velocity, voice, step) {
    const timer = setTimeout(() => { pendingHits.delete(timer); hitEdges(pad, velocity, voice, step); }, Math.max(0, (when - now()) * 1000));
    pendingHits.add(timer);
  }
  function withdrawHits() { for (const timer of pendingHits) clearTimeout(timer); pendingHits.clear(); }
  function releaseAll(owner) { for (const key of [...voices.keys()]) { const at = key.lastIndexOf(':'), o = key.slice(0, at); if (!owner || o === owner || (owner === 'loop' && o.startsWith('loop:'))) voiceOff(+key.slice(at + 1), o); } }

  // ===== Audio takes: the looper asks for one when a pass records an audio track (record), ends it (stop); its seconds
  // grow with the clock meanwhile. Take numbers name the files (take-<n>), as the native host's do.
  const takeRecording = {take: null, from: 0, next: 1};
  const audioHost = {
    record(_track, _beat, when) {
      if (S.refuseTakes) return 0;
      const n = takeRecording.next++, id = 'take-' + n;
      S.audioTracks.takes.push({id, state: 'recording', seconds: 0, sampleRate: 48000, channels: 1, peaksRevision: 0, loaded: false, truncated: false, error: null, imported: false, tempo: null, from: null, speed: null});
      S.audioTracks.recording = id; takeRecording.take = id; takeRecording.from = when;
      return n;
    },
    stop(when) {
      const take = S.audioTracks.takes.find(t => t.id === takeRecording.take);
      if (take) Object.assign(take, {state: 'ready', loaded: true, seconds: Math.max(take.seconds, when - takeRecording.from), peaksRevision: take.peaksRevision + 1});
      S.audioTracks.recording = null; takeRecording.take = null;
    },
    clip() {}, // nothing sounds
  };
  function growTake() {
    const take = takeRecording.take && S.audioTracks.takes.find(t => t.id === takeRecording.take);
    if (!take) return;
    const seconds = Math.max(0, now() - takeRecording.from);
    if (Math.abs(seconds - take.seconds) >= .05) { take.seconds = seconds; take.peaksRevision++; }
  }
  // A take the song names gets a ready file (a loaded song's parts): the fabricated stand-in for the engine's take files.
  function knowTakes() {
    for (const r of looper.regions()) {
      const id = r.audio?.id;
      if (id && !S.audioTracks.takes.some(t => t.id === id)) {
        const seconds = Math.max(.25, r.end - r.audio.at) * 60 / S.tempo;
        S.audioTracks.takes.push({id, state: 'ready', seconds, sampleRate: 48000, channels: 1, peaksRevision: 1, loaded: true, truncated: false, error: null, imported: false, tempo: null, from: null, speed: null});
        const n = +(/^take-(\d+)$/.exec(id)?.[1] ?? 0); if (n >= takeRecording.next) takeRecording.next = n + 1;
      }
    }
  }
  // The track kinds are the looper's (a loaded song brings its own).
  function followKinds() {
    const info = looper.trackInfo();
    for (const [t, track] of S.audioTracks.tracks.entries()) track.kind = info[t]?.kind === 'audio' ? 'audio' : 'midi';
  }

  // ===== The shared Rust looper (website WASM)
  // The newest transport request (a loop message's ticket) the engine has handled or refused (the ticket travels inside
  // the loop command: src-tauri main.rs, native-window session.rs). The engine outlives the page, so it is kept across a
  // reload (sessionStorage 'fake-desktop:answered').
  let answered = +(sessionStorage.getItem('fake-desktop:answered') || 0);
  const heldLoop = [];
  let looper = null, publication = null, loopRevision = 0, loopKey = '', loopValue = null, settingsRevision = 0, loopChangedAt = 0;
  const ready = (async () => {
    const [{createRustLooperBackend}, bytes] = await Promise.all([
      import(new URL('/src/record/rust-looper.js', location.href).href),
      fetch(new URL('/assets/wasm/note_core.wasm', location.href)).then(r => { if (!r.ok) throw Error('fake desktop: assets/wasm/note_core.wasm is missing; run npm run build'); return r.arrayBuffer(); }),
    ]);
    const {instance} = await WebAssembly.instantiate(bytes);
    const create = createRustLooperBackend(instance.exports);
    looper = create({
      // The native looper's floor (Config::audio_count_in): an audio record target counts in at least a bar. The
      // website looper here records no audio, so the fake applies it as the native host's looper does.
      clock: now, tempo: () => S.tempo, meter: () => 4, /* the legacy click setting; a song's signature is the looper's own */ countIn: () => audioTarget() ? Math.max(1, S.click.countIn) : S.click.countIn,
      // Each song its own number of tracks (1 up to TRACKS), as the native looper (loop_host.rs, Config::variable_tracks).
      lookahead: .1, lead: .05, loop: true, interval: 25, tracks: TRACKS, audio: audioHost, variableTracks: true,
      noteOn: (midi, velocity, _when, track) => voiceOn(midi, velocity, 'loop:' + track),
      noteOff: (midi, _when, track) => voiceOff(midi, 'loop:' + track),
      cancel: () => { releaseAll('loop'); withdrawHits(); },
      hit: (voice, pad, velocity, when, _beat, step) => scheduleHit(when, pad, velocity, voice, step),
      click: (_when, _accent, beat, count) => { S.click.beat = beat; if (S.click.enabled || count) S.click.state = 'sounding'; },
      onState: state => {
        publication = state;
        followMoves();
        follow();
        if (state.state !== 'recording' && state.state !== 'overdubbing' && drumPass.gesture != null) { drumPass.gesture = null; drumPass.passes++; }
      },
    });
    looper.clear();
  })();
  ready.catch(error => { S.health.error = String(error && error.message || error); S.health.phase = 'failed'; S.health.ready = false; });

  // ===== Tracks that moved (a track removed from the middle: the later ones move up; its undo moves them back). The
  // looper names each track slot (publication trackIds); a slot's mixer strip and input settings go where its track
  // went, a track that left keeps them aside for its undo, and a place left empty takes a new track's (loop_host.rs
  // follow_track_moves).
  let slotIds = null;
  const stashed = new Map();
  const slotValues = t => ({mixer: clone(S.music.preferences.mixer?.['track' + t] ?? null),
    audio: (a => a && {source: a.source, monitor: a.monitor, firstChannel: a.firstChannel, gainDb: a.gainDb})(S.audioTracks.tracks[t])});
  const FRESH = {mixer: null, audio: {source: 'mono1', monitor: false, firstChannel: 0, gainDb: 0}};
  function followMoves() {
    const ids = publication?.trackIds;
    if (!ids?.length) return;
    if (!slotIds) { slotIds = ids.slice(); return; }
    if (ids.every((id, i) => id === slotIds[i])) return;
    const old = slotIds.map((_, t) => slotValues(t));
    slotIds.forEach((id, t) => { if (!ids.includes(id)) stashed.set(id, old[t]); });
    const moved = ids.some((id, i) => { const j = slotIds.indexOf(id); return j >= 0 && j !== i; });
    if (moved) {
      ids.forEach((id, t) => {
        const j = slotIds.indexOf(id), v = j >= 0 ? old[j] : stashed.get(id) ?? FRESH;
        const mixer = (S.music.preferences.mixer ||= {});
        if (v.mixer) mixer['track' + t] = clone(v.mixer); else delete mixer['track' + t];
        if (S.audioTracks.tracks[t] && v.audio) Object.assign(S.audioTracks.tracks[t], v.audio, {clipped: false, inputClipped: false});
      });
      S.music.preferences = {...S.music.preferences}; S.music.revision = ++settingsRevision;
    }
    for (const id of ids) stashed.delete(id);
    slotIds = ids.slice();
  }

  // The engine's instrument follow (rust/src/instrument_selection.rs FollowNow, run after every looper publish and every
  // song load, loop_host.rs): the selection (what the keys play) takes the armed track's own instrument.
  function follow() {
    if (!looper || !S.music) return;
    const own = looper.instrument(publication?.armed ?? 0);
    if (own && own !== S.music.instrument) { S.music.instrument = own; S.music.preferences = {...S.music.preferences, instrument: own}; S.music.revision = ++settingsRevision; }
  }
  const recordingNow = () => publication && (publication.state === 'recording' || publication.state === 'overdubbing');
  const withAudio = () => publication?.withAudio ?? null;
  const audioTarget = () => { const armed = publication?.armed ?? 0; return S.audioTracks.tracks[armed]?.kind === 'audio' || withAudio() != null; };
  // UI tests model the native automation (volume, and every other lane) separately from the web looper.
  let volume = {}, lanes = {};
  function loopData() {
    // The native host's view (loop_host.rs): every note (inactive takes too), the regions, each track's take groups.
    const view = {notes: looper.notes({all: true, pass: false}), regions: looper.regions(), takes: Array.from({length: TRACKS}, (_, t) => looper.takes(t)),
      instruments: Array.from({length: TRACKS}, (_, t) => looper.instrument(t)), quantize: Array.from({length: TRACKS}, (_, t) => looper.quantized(t)), quantizeStrength: Array.from({length: TRACKS}, (_, t) => looper.quantizeStrength(t)), document: looper.snapshot()};
    if (view.document && Object.keys(volume).length) {
      view.document.version = 8;
      view.document.racks = {...view.document.racks, volume: clone(volume)};
    }
    if (view.document && Object.keys(lanes).length) {
      view.document.version = 10;
      view.document.racks = {...view.document.racks, lanes: clone(lanes)};
    }
    seeSong(view);
    const key = JSON.stringify(view);
    if (key !== loopKey) { loopKey = key; loopRevision++; loopValue = {revision: loopRevision, ...view}; loopChangedAt = Date.now(); }
    return loopValue;
  }
  // ===== Undo for Mute and Solo (rust/native-audio/src/control/settings_undo.rs): a press of a track's or the drums'
  // that changed something is one step of the song's history. The website looper here keeps none for them, so the
  // stand-in keeps the order: `latch` is such a press; `song` is a step of the looper's own, known by the song before
  // it (its Mutes, Solos and instruments left out).
  const steps = {done: [], undone: [], closed: false};
  let song = null;
  function seeSong({document, instruments: _played, ...parts}) {
    const {muted: _m, soloed: _s, instruments: _i, drums: _d, ...rest} = document ?? {}, {strip, selected: _p, ...beat} = looper.drums ?? {};
    const now = JSON.stringify([parts, rest, beat, {level: 0, pan: 0, reverb: 0, lowCut: 0, ...strip, mute: false, solo: false}]), before = song;
    if (now === before) return;
    song = now;
    if (before == null || !looper.canUndo) return;
    steps.done.push({song: before});
    if (!looper.canRedo) steps.undone.length = 0;
  }
  const latches = {
    mute: {get: t => looper.muted(t), set: (t, on) => looper.mute(t, on)},
    solo: {get: t => looper.soloed(t), set: (t, on) => looper.solo(t, on)},
    // Both in one edit are one step; no drums yet: the edit that makes them is the looper's own step.
    drums: {get: () => looper.drums ? {mute: !!looper.drums.strip?.mute, solo: !!looper.drums.strip?.solo} : null,
      set: (_t, change) => looper.drum({kind: 'setStrip', change}, null)},
  };
  function latchStep(latch, track, change) {
    loopData();
    const before = latches[latch].get(track), done = change(), after = latches[latch].get(track);
    if (before != null && JSON.stringify(before) !== JSON.stringify(after)) { steps.done.push({latch, track, before, after}); newStep(); rackRedo.length = 0; }
    return done;
  }
  /** A step the looper does not know of ends what could be redone. */
  function newStep() { steps.undone.length = 0; steps.closed = true; }
  function songHistory(action) {
    loopData();
    const undo = action === 'undo', from = undo ? steps.done : steps.undone, to = undo ? steps.undone : steps.done, top = from[from.length - 1];
    if (top?.latch) { from.pop(); to.push(top); latches[top.latch].set(top.track, undo ? top.before : top.after); return; }
    if (!undo && !canRedo()) return;
    const before = song, kept = steps.done.slice(), ahead = steps.undone.slice();
    looper[action](); loopData();
    steps.done = kept; steps.undone = ahead;
    if (song === before) return;
    if (undo) {
      // The edits of one gesture are one step of the looper's: it goes back past each change seen in it.
      const latch = kept.findLastIndex(s => s.latch), at = kept.findLastIndex(s => s.song === song);
      if (at > latch) kept.length = at; else if (!looper.canUndo) kept.length = latch + 1;
      ahead.push({song: before}); steps.closed = false;
    } else { ahead.pop(); kept.push({song: before}); }
  }
  const canUndo = () => looper.canUndo || steps.done.some(s => s.latch);
  const canRedo = () => { const top = steps.undone[steps.undone.length - 1]; return top?.latch ? true : looper.canRedo && !steps.closed; };
  /** Where a rack's step stands among the song's. */
  const songPlace = () => { if (!looper) return ''; loopData(); return JSON.stringify([steps.done.length, song]); };
  /** The engine publishes each frame: the song a lane edit made is read a moment after the edit's own reply. */
  let unpublished = null;
  const publishedLoop = () => { const value = loopData(); return unpublished && performance.now() < unpublished.until ? unpublished.value : value; };
  function transport() {
    const p = clone(publication) || {state: 'empty', layers: 0, beats: 0, beat: 0, cycle: {start: 0, end: 0}, waiting: false, countIn: false, message: '', armed: 0, loop: true, tracks: [], tracksInUse: 1, playable: false};
    p.tracks = (p.tracks || []).map((info, t) => ({...info, kind: S.audioTracks.tracks[t]?.kind || 'midi'}));
    // The position's renderer time and speed (beats a second, 0 at rest), as the engine says them: the page draws the
    // playhead between its reads by these and the events lane's heard time (src/desktop/playhead.ts).
    const travelling = ['playing', 'recording', 'overdubbing'].includes(p.state) && !p.waiting && !p.countIn;
    return {state: p, position: looper.position, at: now(), rate: travelling ? S.tempo / 60 : 0, tempo: S.tempo, pass: recordingNow() ? looper.pass() : [], canUndo: canUndo(), canRedo: canRedo(), answered};
  }
  function clickState() {
    const running = publication && publication.state !== 'empty' && publication.state !== 'paused';
    if (!publication?.countIn) S.click.state = S.click.enabled ? (running ? 'sounding' : 'armed') : 'off';
    if (!running && !publication?.countIn) S.click.beat = null;
    return S.click;
  }
  // The armed track's input closes when the record target is a MIDI track (the engine's rule).
  function followTarget() {
    const armed = withAudio() ?? publication?.armed ?? 0, input = S.audioTracks.input; // the audio target (audio_tracks.rs follow)
    if ((input.armed || input.open) && S.audioTracks.tracks[armed]?.kind !== 'audio' && S.audioTracks.recording == null) { input.armed = false; input.open = false; input.name = null; }
    // The open input records the target's pair (InputShared::pair against the device's channels).
    const first = S.audioTracks.tracks[armed]?.firstChannel ?? 0, count = input.channels ?? 0;
    const pair = input.open && count > 0 ? [first < count ? first : 0, Math.min((first < count ? first : 0) + 1, count - 1)] : null;
    if (JSON.stringify(pair) !== JSON.stringify(input.pair)) input.pair = pair;
  }

  let dragPaths = [];
  // ===== The drum sampler (src-tauri main.rs DrumSample, rust/native-audio/src/control/drum_samples.rs). A file "imports"
  // at once (the fake reads no disk): its hash is made from its name, so the same name is the same stored sample; MP3,
  // M4A, Ogg and CAF are refused in the native words. Kits live for the page's session.
  const PAD_FORMATS = /\.(wav|wave|aif|aiff|aifc|flac)$/i, REFUSED = [[/\.mp3$/i, 'MP3'], [/\.(m4a|aac|mp4)$/i, 'M4A or AAC'], [/\.(ogg|oga)$/i, 'Ogg'], [/\.caf$/i, 'CAF']];
  function fakeSampleHash(name) {
    let h = 0x811c9dc5, out = '';
    for (let round = 0; round < 8; round++) {
      for (const ch of name + round) { h ^= ch.codePointAt(0); h = Math.imul(h, 0x01000193) >>> 0; }
      out += h.toString(16).padStart(8, '0');
    }
    return out;
  }
  const kitName = name => { const n = String(name ?? '').replace(/\p{Cc}/gu, ' ').replace(/ +/g, ' ').trim().slice(0, 24).trim(); return n || null; };
  function drumKitList() { return [...config.drumKits.map(k => ({...k, user: false})), ...S.userKits.map(k => ({id: k.id, name: k.name, user: true}))]; }
  function drumSamplesState() {
    const m = looper?.drums ?? null;
    const pads = Array.from({length: DRUM_PADS.length}, (_, v) => {
      const i = m?.voices[v]?.sample, sample = i == null ? null : m.samples?.[i];
      return sample ? {kind: 'sample', name: sample.name, missing: S.missingSamples.has(sample.hash), loading: S.loadingSamples.has(sample.name)} : {kind: 'synth'};
    });
    return {pads, importing: [...S.importingVoices], notice: S.drumNotice};
  }
  function kitSound() {
    const m = looper.drums ?? null;
    const voices = Array.from({length: DRUM_PADS.length}, (_, v) => {
      const d = m?.voices[v] ?? {level: .8, pan: 0, tune: 0, decay: .5, tone: .5, drive: 0, choke: v === 4 || v === 5 ? 1 : 0};
      const i = d.sample, sample = i == null ? null : m.samples?.[i];
      return {level: d.level, pan: d.pan, tune: d.tune, decay: d.decay, tone: d.tone, drive: d.drive, choke: d.choke, ...(sample ? {sample: {...sample}} : {})};
    });
    return {kit: m?.kit ?? config.drumKits[0].id, voices};
  }
  /** The pads' sound moved since the kit was chosen, loaded or saved (rust/src/drum_machine.rs, kit_changed). The sound a
      kit's fingerprint names is the pads' own when that fingerprint is first seen: the engine takes it then. */
  const kitSounds = new Map();
  function kitChanged() {
    const m = looper.drums; if (!m) return false;
    const hash = m.kitSource?.soundHash, now = JSON.stringify(kitSound().voices);
    if (hash && !kitSounds.has(hash)) kitSounds.set(hash, now);
    return hash ? kitSounds.get(hash) !== now : m.voices.some(v => v.sample != null);
  }
  /** Import the library file at `path` of `kind` (kit, chain, character), as src-tauri/src/library_files.rs does: the one
      already there by its content, else a new one never over another. */
  function libraryImport(path, kind) {
    const file = S.libraryFiles.files[path];
    if (!file || file.kind !== kind) throw Error('This file can\'t be imported: it is not a ZIP file.');
    const unique = (name, taken) => { let n2 = name; for (let n = 2; taken(n2); n++) n2 = name + ' ' + n; return n2; };
    if (kind === 'kit') {
      const same = S.userKits.find(k => JSON.stringify(k.sound) === JSON.stringify(file.sound));
      if (same) return {kind, id: same.id, name: same.name, existing: true};
      const kit = {id: 'user-' + S.nextUserKit++, name: unique(file.name, n => S.userKits.some(k => k.name === n)), sound: clone(file.sound)};
      S.userKits.push(kit);
      return {kind, id: kit.id, name: kit.name, existing: false};
    }
    if (kind === 'chain') {
      const same = rackOwn.find(c => c.name === file.name && JSON.stringify(c.units) === JSON.stringify(file.units));
      if (same) return {kind, id: same.id, name: same.name, existing: true};
      let id = file.id; for (let n = 2; [...RACK.chains, ...rackOwn].some(c => c.id === id); n++) id = file.id + '-' + n;
      const own = {...clone(file), id, name: unique(file.name, n => [...RACK.chains, ...rackOwn].some(c => c.name === n)), builtin: false};
      delete own.kind; rackOwn.push(own); rack({kind: 'readChains'});
      return {kind, id, name: own.name, existing: false};
    }
    const list = S.soundFields.characters, same = list.find(c => c.id === file.id && c.name === file.name);
    if (same) return {kind, id: same.id, name: same.name, existing: true};
    let id = file.id; for (let n = 2; list.some(c => c.id === id); n++) id = file.id + '-' + n;
    const made = {...clone(file), id, builtin: false}; delete made.kind;
    S.soundFields = {...S.soundFields, revision: S.soundFields.revision + 1, characters: [...list, made]};
    return {kind, id, name: made.name, existing: false};
  }
  function drumSample(action) {
    const receipt = kit => ({revision: loopData().revision, kit: kit ?? null});
    const voice = action?.voice;
    switch (action?.kind) {
      case 'setPadSample': {
        if (!Number.isInteger(voice) || voice < 0 || voice >= DRUM_PADS.length) throw Error('That is not a drum pad.');
        const name = String(action.path ?? '').split(/[\\/]/).pop() || 'Sample';
        const refused = REFUSED.find(([re]) => re.test(name));
        if (refused) S.drumNotice = `${name}: ${refused[1]} files can't go on a pad. Use a WAV, AIFF or FLAC file.`;
        else if (!PAD_FORMATS.test(name)) S.drumNotice = `${name}: That isn't an audio file a pad can play. Use a WAV, AIFF or FLAC file.`;
        else { S.drumNotice = null; looper.drum({kind: 'setSample', voice, sample: {hash: fakeSampleHash(name), name}}, null); }
        return receipt();
      }
      case 'clearPadSample':
        if (!Number.isInteger(voice) || voice < 0 || voice >= DRUM_PADS.length) throw Error('That is not a drum pad.');
        looper.drum({kind: 'setSample', voice}, null);
        return receipt();
      case 'saveKit': {
        const name = kitName(action.name);
        if (!name) throw Error('Give the kit a name.');
        const kit = {id: 'user-' + S.nextUserKit++, name, sound: kitSound()};
        S.userKits.push(kit);
        looper.drum({kind: 'keepKit', id: kit.id}, null);
        return receipt(kit.id);
      }
      case 'updateKit': {
        // "Save kit": the pads' sound over your kit (its id and name stay); a stock kit is refused.
        if (config.drumKits.some(k => k.id === action.id)) throw Error('Built-in kits can\'t be changed. Use Save kit as… to keep this as a kit of yours.');
        const kit = S.userKits.find(k => k.id === action.id);
        if (!kit) throw Error('That kit is gone.');
        kit.sound = kitSound();
        looper.drum({kind: 'keepKit', id: kit.id}, null);
        return receipt(kit.id);
      }
      case 'loadKit': {
        if (config.drumKits.some(k => k.id === action.id)) { looper.drum({kind: 'setKit', kit: action.id}, null); return receipt(); }
        const kit = S.userKits.find(k => k.id === action.id);
        if (!kit) throw Error('That kit is gone.');
        looper.drum({kind: 'loadKit', sound: JSON.parse(JSON.stringify(kit.sound)), id: kit.id}, null);
        return receipt();
      }
      case 'renameKit': {
        const kit = S.userKits.find(k => k.id === action.id), name = kitName(action.name);
        if (!kit) throw Error('That kit is gone.');
        if (!name) throw Error('Give the kit a name.');
        kit.name = name;
        return receipt(kit.id);
      }
      case 'deleteKit': {
        const at = S.userKits.findIndex(k => k.id === action.id);
        if (at < 0) throw Error('That kit is gone.');
        S.userKits.splice(at, 1);
        return receipt();
      }
      default: throw Error('Invalid desktop command');
    }
  }

  // ===== The state lane: revisions and deltas as src-tauri/src/delivery.rs sends them
  const values = new Map(), seen = new Map();
  let revision = 0, previousRevision = 0, lastChanges = [];
  // ===== The Mixer's racks (rust/native-audio/src/control/rack_host.rs, docs/mixer-rack/PROTOCOL.md). Every command answers
  // as the engine does, from the catalog the Rust table writes (tests/fixtures/rack-catalog.json): each menu unit as it is
  // added, the shipped chains' units, the limits. Values clamp and show as the engine shows them; edits are undo steps of
  // the loop's undo (a gesture's moves one), interleaved with the looper's own by its revision; removing a track moves
  // the racks after it up. Saved chains live in memory. The song's shared channels are strips after the master, their
  // controls and sends in `shared` (loop_format/shared.rs). Nothing sounds.
  const RACK = config.racks;
  const rackStrips = () => [...Array.from({length: TRACKS}, (_, t) => ({kind: 'track', track: t})), {kind: 'drums'}, {kind: 'master'}];
  const sameStrip = (a, b) => a.kind === b.kind && a.track === b.track;
  const rackTrim = (v, p) => String(Number(v.toFixed(p)));
  function rackText(d, v) {
    switch (d.kind) {
      case 'hz': return v >= 1000 ? rackTrim(v / 1000, 1) + ' kHz' : v >= 100 ? Math.round(v) + ' Hz' : rackTrim(v, 2) + ' Hz';
      case 'seconds': return rackTrim(v, 1) + ' s';
      case 'ms': { const ms = v * d.scale; return ms >= 10 ? Math.round(ms) + ' ms' : rackTrim(ms, 1) + ' ms'; }
      case 'db': { const r = Math.round(v * 10) / 10; return r > 0 ? '+' + r.toFixed(1) : r < 0 ? '\u2212' + (-r).toFixed(1) : '0.0'; }
      case 'ratio': return rackTrim(v, 1) + ':1';
      case 'percent': { const p = Math.round((v - d.from) / (d.to - d.from) * 100); return String(p === 0 ? 0 : p); }
      default: return d.suffix ? rackTrim(v, 1) + ' ' + d.suffix : rackTrim(v, 2);
    }
  }
  const rackOwn = [];
  const rackChainInfo = c => ({id: c.id, name: c.name, description: c.description, builtin: c.builtin, units: c.units.length, cost: c.cost});
  S.racks = {revision: 1, strips: rackStrips().map(strip => ({strip, chain: null, name: null, changed: false, cost: 0, units: []})), shared: [],
    menu: clone(RACK.menu), chains: RACK.chains.map(rackChainInfo), maxUnits: RACK.maxUnits, stripBudget: RACK.stripBudget,
    sessionBudget: RACK.sessionBudget, sessionCost: 0, notice: null};
  const rackUndo = [], rackRedo = [];
  function rackFresh(kind, units) { let id = kind, n = 2; while (units.some(u => u.id === id)) id = kind + '_' + n++; return id; }
  function rackRename(unit, id) { unit.id = id; for (const p of unit.params) p.id = 'rack.' + id + '.' + p.key; return unit; }
  function rack(action, gesture) {
    // A knob let go (recorded movement it was held over plays again): nothing here plays movement.
    if (action?.kind === 'letGo') return clone(S.racks);
    // The saved chains read again (after an import, a rename, a delete): no strip changes.
    if (action?.kind === 'readChains') { S.racks.chains = [...RACK.chains, ...rackOwn].map(rackChainInfo); rackChanged(); return clone(S.racks); }
    if (action?.kind === 'shared') return sharedEdit(action.edit, gesture);
    const view = S.racks.strips.find(s => sameStrip(s.strip, action.strip));
    if (!view) throw Error('There is no such strip.');
    if (action.kind === 'volume' || action.kind === 'lane') {
      const was = loopData();
      if (action.revision !== was.revision) throw Error('The song changed. Try the ' + (action.kind === 'volume' ? 'volume ' : '') + 'edit again.');
      const [map, key] = action.kind === 'volume' ? [volume, stripId(action.strip)] : [lanes, stripId(action.strip) + ':' + action.to];
      if (action.points.length) map[key] = clone(action.points); else delete map[key];
      unpublished = {value: was, until: performance.now() + 16};
      return clone(S.racks);
    }
    const next = clone(view), units = next.units;
    const find = id => { const i = units.findIndex(u => u.id === id); if (i < 0) throw Error('There is no effect called ' + id + ' on this strip.'); return i; };
    let edit = true;
    switch (action.kind) {
      case 'add': {
        const template = RACK.units[action.type];
        if (!template) throw Error('The Add menu has no ' + action.type + '.');
        if (units.length >= RACK.maxUnits) throw Error('A strip holds ' + RACK.maxUnits + ' effects. Remove one to add another.');
        const unit = rackRename(clone(template), rackFresh(action.type, units));
        // On a shared channel an effect starts fully wet: the tracks already give the dry sound.
        if (action.strip.kind === 'shared') for (const p of unit.params) if (p.key === 'mix') { p.value = p.default = 1; p.text = rackText(p.display, 1); }
        units.splice(Math.min(action.at ?? units.length, units.length), 0, unit);
        break;
      }
      case 'remove': units.splice(find(action.unit), 1); break;
      case 'move': {
        if (!(action.from < units.length && action.to < units.length)) throw Error('There is no effect there.');
        units.splice(action.to, 0, units.splice(action.from, 1)[0]); break;
      }
      case 'setOn': units[find(action.unit)].on = !!action.on; break;
      case 'set': {
        const unit = units[find(action.unit)], p = unit.params.find(q => q.key === action.param);
        if (!p) throw Error(unit.type + ' has no ' + action.param + '.');
        if (!Number.isFinite(action.value)) throw Error('That value is not a number.');
        p.value = Math.min(p.max, Math.max(p.min, action.value)); p.text = rackText(p.display, p.value); break;
      }
      case 'setOption': {
        const unit = units[find(action.unit)], o = unit.options.find(q => q.name === action.option);
        if (!o) throw Error(unit.type + ' has no option ' + action.option + '.');
        if (!o.choices.includes(action.value)) throw Error(action.option + ' cannot be ' + action.value + '.');
        o.value = action.value; break;
      }
      case 'load': {
        const chain = [...RACK.chains, ...rackOwn].find(c => c.id === action.chain);
        if (!chain) throw Error('There is no saved chain called ' + action.chain + '.');
        Object.assign(next, {chain: chain.id, name: chain.name, changed: false, units: clone(chain.units)}); edit = false; break;
      }
      case 'saveAs': {
        if (!units.length) throw Error('There are no effects on this strip to save.');
        const asked = String(action.name || '').trim();
        if (!asked || asked.length > 48) throw Error('A saved chain needs a name of at most 48 characters.');
        // A name that is taken is numbered: a saved chain is never written over.
        let name = asked, copy = 2; while ([...RACK.chains, ...rackOwn].some(c => c.name === name)) name = asked + ' ' + copy++;
        let base = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, ''); if (!/^[a-z]/.test(base)) base = 'chain-' + base;
        let id = base, n = 2; while ([...RACK.chains, ...rackOwn].some(c => c.id === id)) id = base + '-' + n++;
        const own = {id, name, description: '', builtin: false, cost: next.cost, units: clone(units)};
        rackOwn.push(own);
        S.racks.chains = [...RACK.chains, ...rackOwn].map(rackChainInfo);
        Object.assign(next, {chain: id, name, changed: false}); edit = false; break;
      }
      case 'clear': Object.assign(next, {chain: null, name: null, changed: false, units: []}); edit = false; break;
      default: throw Error('Invalid desktop command');
    }
    if (edit && next.chain) next.changed = true;
    if (!next.units.length) Object.assign(next, {chain: null, name: null, changed: false});
    next.cost = next.units.reduce((sum, u) => sum + u.cost, 0);
    if (next.cost > RACK.stripBudget) throw Error('That is more than one strip can run. Remove one, or use a lighter one.');
    const others = S.racks.strips.filter(s => s !== view).reduce((sum, s) => sum + s.cost, 0);
    if (others + next.cost > RACK.sessionBudget) throw Error('That is more than the engine can run at once: every rack together would need ' + (others + next.cost) + ' of ' + RACK.sessionBudget + '. Remove an effect from another strip first.');
    if (JSON.stringify(next) !== JSON.stringify(view)) {
      rackStep(gesture);
      S.racks.strips[S.racks.strips.indexOf(view)] = next;
      rackChanged();
    }
    return clone(S.racks);
  }
  /** A step to undo before an edit (a gesture's edits make one). */
  function rackStep(gesture) {
    const top = rackUndo[rackUndo.length - 1], place = songPlace();
    if (!(gesture != null && top && top.gesture === gesture && !rackRedo.length && top.place === place))
      rackUndo.push({strips: clone(S.racks.strips), shared: clone(S.racks.shared), place, gesture: gesture ?? null});
    rackRedo.length = 0; newStep();
  }
  const emptyStrip = strip => ({strip, chain: null, name: null, changed: false, cost: 0, units: []});
  const stripId = s => s.kind === 'track' || s.kind === 'shared' ? s.kind + s.track : s.kind;
  /** One edit of the shared channels (loop_format/shared.rs SharedEdit). */
  function sharedEdit(edit, gesture) {
    const list = S.racks.shared, c = list.find(c => c.id === edit.id);
    if (edit.kind !== 'add' && !c) return clone(S.racks);
    const before = JSON.stringify(list), was = {strips: S.racks.strips.slice(), shared: clone(list)};
    if (edit.kind === 'mute' || edit.kind === 'solo') { if (edit.on) c[edit.kind] = true; else delete c[edit.kind]; }
    else {
      const next = clone(list), n = next.find(c => c.id === edit.id);
      const put = (o, k, v) => { if (v) o[k] = v; else delete o[k]; };
      const within = (v, low, high) => Math.min(high, Math.max(low, v));
      switch (edit.kind) {
        case 'add': { let i = 1; while (next.some(c => c.name === 'Shared ' + i)) i++; next.push({id: Math.max(0, ...next.map(c => c.id)) + 1, name: 'Shared ' + i}); break; }
        case 'remove': next.splice(next.indexOf(n), 1); break;
        case 'rename': if (!edit.name.trim()) return clone(S.racks); n.name = edit.name.trim(); break;
        case 'set': put(n, edit.control, edit.control === 'pan' ? within(edit.value, -1, 1) : edit.control === 'level' ? within(edit.value, -60, 6) : within(edit.value, 0, 400)); break;
        case 'send': { const sends = n.sends ?? {}; put(sends, stripId(edit.strip), within(edit.value, 0, 1)); if (Object.keys(sends).length) n.sends = sends; else delete n.sends; break; }
        default: throw Error('Invalid desktop command');
      }
      if (JSON.stringify(next) === before) return clone(S.racks);
      rackStep(gesture);
      S.racks.shared = next;
      S.racks.strips = [...was.strips.filter(s => s.strip.kind !== 'shared' || next.some(c => c.id === s.strip.track)),
        ...next.filter(c => !was.shared.some(w => w.id === c.id)).map(c => emptyStrip({kind: 'shared', track: c.id}))];
    }
    rackChanged();
    return clone(S.racks);
  }
  function rackChanged() { S.racks.revision++; S.racks.sessionCost = S.racks.strips.reduce((sum, s) => sum + s.cost, 0); }
  /** The loop's undo or redo: the newest rack edit when nothing in the looper moved since it, else the looper's. */
  function rackHistory(action) {
    const [from, to] = action === 'undo' ? [rackUndo, rackRedo] : [rackRedo, rackUndo];
    const top = from[from.length - 1], place = songPlace();
    if (!top || top.place !== place) return false;
    from.pop(); to.push({strips: clone(S.racks.strips), shared: clone(S.racks.shared), place, gesture: null});
    S.racks.strips = top.strips; S.racks.shared = top.shared; rackChanged(); return true;
  }
  /** Track `k` left the song: the racks after it move up a strip, the last track's empties. */
  function rackTrackRemoved(k) {
    const tracks = S.racks.strips.slice(0, TRACKS);
    for (let t = k; t < TRACKS; t++) {
      const from = tracks[t + 1];
      S.racks.strips[t] = from ? {...from, strip: {kind: 'track', track: t}} : {strip: {kind: 'track', track: t}, chain: null, name: null, changed: false, cost: 0, units: []};
    }
    for (const c of S.racks.shared) {
      const sends = Object.entries(c.sends ?? {}).filter(([key]) => key !== 'track' + k)
        .map(([key, v]) => { const t = /^track(\d+)$/.exec(key); return [t && +t[1] > k ? 'track' + (+t[1] - 1) : key, v]; });
      if (sends.length) c.sends = Object.fromEntries(sends); else delete c.sends;
    }
    rackChanged();
  }
  function changeList() {
    followTarget();
    if (looper) { growTake(); knowTakes(); }
    const list = [['health', S.health], ['configuration', S.configuration], ['storage', S.storage], ['output', S.output], ['midi', S.midi],
      ['music', S.music], ['audioTracks', S.noAudioTracks ? null : S.audioTracks], ['soundFields', S.soundFields], ['click', clickState()],
      ['loop', looper ? publishedLoop() : null], ['transport', looper ? transport() : null],
      ['drums', looper ? {revision: loopData().revision, machine: looper.drums ?? null, kitChanged: kitChanged()} : null], ['drumKits', drumKitList()], ['drumSamples', looper ? drumSamplesState() : null], ['library', S.library], ['instrumentCapture', S.instrumentCapture], ['songs', {...S.songsState, filesWaiting: S.songFiles.waiting.length, instrumentsWaiting: S.instrumentFiles.waiting.length}], ['racks', S.racks]];
    return list.map(([type, value]) => ({type, value}));
  }
  function stateDelta(after) {
    if (S.desync > 0) { S.desync--; return {version: VERSION, revision, baseRevision: after + 1e6, full: false, changes: []}; }
    const changes = [];
    for (const change of changeList()) {
      const key = JSON.stringify(change.value);
      if (seen.get(change.type) === key) continue;
      seen.set(change.type, key); values.set(change.type, clone(change)); changes.push(clone(change));
    }
    if (changes.length) { previousRevision = revision; revision++; lastChanges = changes; }
    const full = after === 0 || (after !== revision && after !== previousRevision);
    return {version: VERSION, revision, baseRevision: after, full, changes: full ? [...values.values()].map(clone) : after === revision ? [] : clone(lastChanges)};
  }

  // ===== The meters lane: the input level moves while the input is open (a sung phrase: 1.6 s of sound, 0.6 s rest)
  function generatedLevel(t, track) {
    const time = now() + track * .37, phase = time % 2.2;
    if (phase > 1.6) return -58 + 2 * Math.sin(time * 9);
    const swell = Math.sin(Math.PI * phase / 1.6), flutter = .5 + .5 * Math.sin(time * 19.3) * Math.sin(time * 7.1);
    return -34 + 26 * swell * (.7 + .3 * flutter);
  }
  // The engine's peak hold: the highest peak of the last 1.5 s, then the level (rust/native-audio audio_tracks.rs).
  const held = [];
  function holdOf(t, peak) {
    const h = held[t] ||= {db: null, at: 0}, time = now();
    if (peak != null && (h.db == null || peak >= h.db)) { h.db = peak; h.at = time; } else if (time - h.at >= 1.5) h.db = peak;
    return h.db;
  }
  function meters() {
    const input = S.audioTracks.input, playing = voices.size > 0;
    const peaks = input.open ? S.audioTracks.tracks.map((track, t) => track.kind !== 'audio' ? null : S.levels && t in S.levels ? S.levels[t] : generatedLevel(now(), t)) : null;
    const inputs = peaks && peaks.map(peak => peak == null ? {peak: null, rms: null} : {peak, rms: peak - 9});
    const inputHolds = peaks && peaks.map((peak, t) => S.holds && t in S.holds ? S.holds[t] : holdOf(t, peak));
    const level = S.signal ? S.signal.peak : playing ? -14 + 3 * Math.sin(now() * 5) : null;
    const strips = S.metering ? S.configuration.mixerStrips.map(() => level == null ? {peak: null, rms: null} : {peak: level, rms: level - 8}) : null;
    // The live spectrum (version 30) of the strip asked for, while metering: the signal's shape over the 29 third-octave
    // bands (SPECTRUM_CENTRES), a band's RMS a few dB under the peak, falling 3 dB a band away from where it sits.
    const shape = S.signal?.shape || 'flat', at = {low: 5, high: 25, flat: null}[shape] ?? null;
    const spectrum = S.metering && S.spectrumStrip != null && level != null
      ? {strip: S.spectrumStrip, bands: Array.from({length: 29}, (_, i) => { const db = at == null ? level - 14 - (i % 3) : level - 4 - 3 * Math.abs(i - at); return db > -100 ? db : null; })}
      : null;
    // The drums' strip (post-fader) while metering and the song has drums: a steady level.
    const drums = S.metering && looper?.drums ? {peak: -12, rms: -20} : null;
    return {version: VERSION, audioTime: now(), peak: playing ? .4 : 0, rms: playing ? .1 : 0, strips, inputs, inputHolds, drums, spectrum,
      shared: S.metering ? S.racks.shared.map(c => ({id: c.id, peak: -18, rms: -26, reductionsDb: S.signal?.sharedReductionsDb ?? [0, 0, 0, 0, 0, 0, 0, 0]})) : null,
      rackReductionsDb: S.metering ? S.signal?.rackReductionsDb ?? null : null,
      outputReductionDb: S.metering ? S.signal?.reduction ?? 0 : null, loudness: S.metering ? S.signal?.loudness ?? {integrated: -14.2, shortTerm: -12.6, truePeak: -1.0} : null};
  }

  // ===== Sound fields: a reply describes the addressed chain
  const character = (id, field) => S.soundFields.characters.find(c => c.id === id && c.field === field) || null;
  const instrumentOf = t => (looper && looper.instrument(t)) || S.music.instrument;
  function describe(track) {
    const own = track == null ? {environment: S.soundFields.song || undefined} : S.soundFields.tracks[track] || {};
    const fields = ['attitude', 'environment'].map(field => {
      const f = own[field], c = f && character(f.character, field);
      return {field, character: f ? f.character : null, name: c ? c.name : null, description: c ? c.description : '', words: c ? c.words : [], axes: f ? f.axes : [.5, .5], home: c ? c.axes : [.5, .5]};
    });
    return {track: track ?? null, revision: S.soundFields.revision, layout: 0, fields, parameters: []};
  }
  function sound(action) {
    const t = action.track, target = t == null ? null : (S.soundFields.tracks[t] ||= {});
    const put = (field, value) => { if (t == null) { if (field === 'environment') S.soundFields.song = value; } else if (value) target[field] = value; else delete target[field]; };
    const get = field => t == null ? (field === 'environment' ? S.soundFields.song : null) : target[field];
    switch (action.kind) {
      case 'choose': { const c = action.character && character(action.character, action.field); put(action.field, c ? {character: c.id, axes: [...c.axes]} : null); break; }
      case 'own': {
        // The instrument's own field (src-tauri: SoundAction::Own), refused when it has none.
        const mine = S.soundFields.instrumentFields?.[t], axes = mine?.instrument === instrumentOf(t) ? mine[action.field] : null;
        if (!axes) throw Error('This instrument has no ' + action.field + ' of its own.');
        if (!(get(action.field)?.own && get(action.field).character === mine.instrument)) put(action.field, {character: mine.instrument, axes: [...axes], own: true});
        break;
      }
      case 'axes': { const f = get(action.field); if (f) f.axes = [action.x, action.y]; break; }
      case 'controls': if (target) target.controls = {instrument: instrumentOf(t), values: {...(target.controls?.instrument === instrumentOf(t) ? target.controls.values : {}), ...action.values}}; break;
      case 'reset': if (target && !action.id) { if (action.field) delete target[action.field]; else { delete target.attitude; delete target.environment; } } break;
      default: break;
    }
    if (action.kind !== 'describe') S.soundFields.revision++;
    return describe(t);
  }

  // ===== Timeline edits (TimelineAction) on the shared looper; the receipt names the loop revision that shows them
  const regionIndex = layer => looper.regions().findIndex(r => r.layer === layer);
  // The native host's edit gate (loop_host.rs apply_note_action): an edit made against another revision is refused, and
  // so is every edit while a pass runs: only a stopped looper with music, or a playing one, takes edits. A locate also
  // runs during an overdub (its count-in too), and a paste into an empty looper runs. A refusal names the revision the
  // engine has and why (a pass under way first, then a stale revision), nothing else (no selection, no region).
  function editGate(action, revision) {
    const mode = publication?.state ?? 'empty', current = loopData().revision;
    const emptyPaste = mode === 'empty' && (action.kind === 'regionPaste' || action.kind === 'place' && action.initializeLength != null);
    const open = emptyPaste || action.kind === 'locate' && mode === 'overdubbing' || mode === 'paused' || mode === 'playing';
    const refusal = !open ? (mode === 'recording' || mode === 'overdubbing' ? 'pass' : 'engine') : revision !== current ? 'revision' : null;
    return refusal ? {revision: current, accepted: false, refusal} : null;
  }
  function edit(action, revision) {
    const refused = editGate(action, revision);
    if (refused) return refused;
    let accepted = true, extra = {};
    const at = i => { if (i < 0) accepted = false; return i; };
    switch (action.kind) {
      case 'edit': accepted = looper.editNotes(action.edits) > 0; break;
      case 'delete': accepted = looper.deleteNotes(action.ids) > 0; extra = {selection: []}; break;
      case 'place': {
        const ids = [];
        looper.batch(() => {
          if (action.initializeLength && !looper.length) looper.setLength(action.initializeLength);
          for (const n of action.notes) { const note = looper.addNote(action.track, {beat: action.at + n.beat, duration: n.duration, midi: n.midi, velocity: n.velocity}); const id = typeof note === 'number' ? note : note?.id; if (id != null) ids.push(id); }
        });
        accepted = ids.length > 0; extra = {selection: ids}; break;
      }
      case 'cycle': looper.setCycle(action.start, action.end); break;
      case 'length': looper.setLength(action.length); break;
      case 'locate': looper.locate(action.at); break;
      case 'chooseTake': accepted = looper.chooseTake(action.group, action.take) !== false; break;
      // As the native host (loop_host.rs apply_note_action): the layer is the Looper's own index.
      case 'deleteTake': accepted = !!looper.deleteTake(action.group, action.take); if (accepted) extra = {region: null, selection: []}; break;
      case 'section': accepted = !!looper.section(action.op, action.to); if (accepted) extra = {region: null, selection: []}; break;
      case 'audioShape': { const {kind: _, layer, ...change} = action; accepted = !!looper.shapeAudio(at(regionIndex(layer)), change); if (accepted) extra = {region: layer, selection: []}; break; }
      case 'regionTrim': accepted = !!looper.regionTrim(action.layer, action.start, action.end); if (accepted) extra = {region: action.layer, selection: []}; break;
      case 'regionMove': accepted = !!looper.regionMove(at(regionIndex(action.layer)), {dBeat: action.delta, ...(action.track != null ? {track: action.track} : {})}); break;
      case 'regionLoop': accepted = !!looper.regionLoop(at(regionIndex(action.layer)), action.times); break;
      case 'regionCopy': { const clip = looper.regionsCopy([at(regionIndex(action.layer))]); if (clip) extra = {clipboard: clip}; else accepted = false; break; }
      case 'regionDuplicateAt':
      case 'regionDuplicate': {
        const target = action.kind === 'regionDuplicateAt' ? {to: action.at, track: action.track} : undefined;
        const r = looper.regionDuplicate(at(regionIndex(action.layer)), target);
        accepted = r != null;
        if (accepted) extra = {region: r, selection: []};
        break;
      }
      case 'regionDelete': accepted = !!looper.regionDelete(at(regionIndex(action.layer))); if (accepted) extra = {region: null, selection: []}; break;
      case 'regionSplit': accepted = !!looper.regionSplit(at(regionIndex(action.layer)), action.at); if (accepted) extra = {region: null, selection: []}; break;
      case 'regionPaste': { const r = looper.regionsPaste(action.clip, {track: action.track, beat: action.at}); accepted = r != null; if (accepted) extra = {region: Array.isArray(r) ? r[0] ?? null : r, selection: []}; break; }
      case 'clearTrack': looper.clearTrack(action.track); extra = {region: null, selection: []}; break;
      default: accepted = false; unsupported.push(action.kind); break;
    }
    return {revision: loopData().revision, accepted, ...(accepted ? {} : {refusal: 'engine'}), ...extra};
  }
  const unsupported = [];

  // ===== Songs (desktop_songs): src-tauri/src/songs.rs's actions over an in-memory list (rust/native-window/src/songs.rs
  // keeps the real one on disk). The open song's music is the looper's; an open moves it into its entry's document.
  function songList() {
    const store = S.songs, music = looper ? looper.snapshot() : null;
    const rows = store.songs.map(song => {
      const current = song.id === store.current;
      const modified = current && music ? Math.max(song.modified, loopChangedAt) : song.modified;
      return {id: song.id, name: song.name ?? null, created: song.created, modified, firstTake: song.firstTake ?? null, current, empty: current ? !music : !song.document};
    });
    rows.sort((a, b) => (b.current - a.current) || (b.modified - a.modified) || (b.created - a.created));
    const deleted = [...store.trash].sort((a, b) => b.deleted - a.deleted).map(({id, name, created, modified, firstTake, deleted}) => ({id, name: name ?? null, created, modified, firstTake: firstTake ?? null, deleted}));
    return {current: store.current, undoable: store.undoable ?? null, songs: rows, deleted};
  }
  // An open as the engine runs it (rust/native-window/src/songs.rs open_song): refused while another opens or a pass
  // runs; the open song's music goes to its entry, the target's into the looper; the target is open.
  const passingNow = () => recordingNow() || !!publication?.countIn || !!publication?.waiting;
  function openSong(id) {
    const store = S.songs, find = id => store.songs.find(song => song.id === id);
    if (S.songsState.opening) throw Error('One moment: a song is still opening.');
    if (passingNow()) throw Error('Stop recording first.');
    if (id === store.current) throw Error('That song is already open.');
    const target = find(id), from = find(store.current);
    if (!target) throw Error('That song is not in the list.');
    const music = looper.snapshot();
    // The song you leave keeps its mix (here: the scene it showed).
    from.document = music ? {...music, bpm: S.tempo, ...(S.music.scene ? {mix: {scene: clone(S.music.scene)}} : {})} : null;
    if (music) from.modified = Math.max(from.modified, loopChangedAt);
    if (target.document == null) {
      looper.clear();
      looper.setKind(0, 'midi');
      looper.setInstrument(0, newTrackInstrument);
      S.soundFields.tracks = Array.from({length: TRACKS}, () => ({}));
      S.soundFields.revision++;
      followKinds();
      follow();
    } else if (!looper.load(target.document, 'Opened')) throw Error('The arrangement could not be read.');
    if (Number.isFinite(target.document?.bpm)) S.tempo = target.document.bpm;
    // The song's mix opens with it (song_mix_host.rs open_song_document): here its scene, which the page then shows.
    const scene = target.document?.mix?.scene;
    if (scene && typeof scene === 'object') S.music = {...S.music, scene: clone(scene), sceneOpened: (S.music.sceneOpened || 0) + 1};
    store.current = id; target.document = null;
    return loopData().revision; // the looper's receipt: the page's view waits for it
  }
  function makeSong() {
    const store = S.songs, now = Date.now(), id = 'song-' + store.next++;
    store.songs.push({id, name: null, created: now, modified: now, firstTake: null, document: null});
    return id;
  }
  function songAction(action) {
    const store = S.songs, find = id => store.songs.find(song => song.id === id);
    const known = id => { const song = find(id); if (!song) throw Error('That song is not in the list.'); return song; };
    const clean = name => String(name).split(/\s+/).filter(Boolean).join(' ').slice(0, 80) || null;
    if (S.songsFail?.kind === action.kind) { const {error} = S.songsFail; S.songsFail = null; throw Error(error); }
    switch (action.kind) {
      case 'list': return songList();
      case 'new': {
        const id = makeSong();
        let revision;
        try { revision = openSong(id); } catch (error) { store.songs = store.songs.filter(s => s.id !== id); throw error; }
        return {id, list: songList(), revision};
      }
      case 'open': { const revision = openSong(action.id); return {...songList(), revision}; }
      case 'rename': known(action.id).name = clean(action.name); return songList();
      case 'versionHistory':
        return (known(action.id).versions || []).map(({id, savedAt, recovered}) => ({id, savedAt, recovered}));
      case 'restoreVersion': {
        const song = known(action.id), version = song.versions?.find(v => v.id === action.version);
        if (!version) throw Error('That version is no longer available. Reopen Version history.');
        const id = makeSong();
        Object.assign(known(id), {name: (song.name || clean(action.name) || 'Song') + ' restored', document: clone(version.document)});
        return {id, list: songList(), missingAudio: version.missingAudio || 0};
      }
      case 'duplicate': {
        if (passingNow()) throw Error('Stop recording first.');
        const source = known(action.id), base = source.name || clean(action.name) || 'Song';
        const document = source.id === store.current ? looper.snapshot() : source.document;
        let name, n = 1;
        do {
          const suffix = ' copy' + (n === 1 ? '' : ' ' + n);
          name = base.slice(0, 80 - suffix.length).trimEnd() + suffix;
          n++;
        } while (store.songs.some(s => s.name === name));
        const id = makeSong();
        Object.assign(known(id), {name, document: document ? clone(document) : null});
        return {id, list: songList()};
      }
      case 'touch': { const song = known(store.current); song.modified = Date.now(); if (action.firstTake && song.firstTake == null) song.firstTake = song.modified; return songList(); }
      case 'delete': {
        const song = known(action.id);
        let revision;
        if (action.id === store.current) {
          const other = songList().songs.find(s => !s.current);
          revision = openSong(other ? other.id : makeSong());
        }
        store.songs = store.songs.filter(s => s !== song); store.trash.push({...song, deleted: Date.now()}); store.undoable = song.id;
        return revision == null ? songList() : {...songList(), revision};
      }
      case 'remove': {
        const at = store.trash.findIndex(s => s.id === action.id); if (at < 0) throw Error('That song is not in Recently deleted.');
        (store.macTrash ||= []).push(...store.trash.splice(at, 1)); if (store.undoable === action.id) store.undoable = null;
        return songList();
      }
      case 'restore': {
        if (!find(action.id)) {
          const at = store.trash.findIndex(s => s.id === action.id); if (at < 0) throw Error('That song is not in the trash.');
          const [song] = store.trash.splice(at, 1); delete song.deleted; store.songs.push(song); if (store.undoable === song.id) store.undoable = null;
        }
        if (action.open && action.id !== store.current) return {...songList(), revision: openSong(action.id)};
        return songList();
      }
      default: throw Error('fake desktop: unknown song action ' + action.kind);
    }
  }
  // ===== Song files (src-tauri/src/song_file/): the open song saved to a file (refused while recording or empty), and a
  // file opened: the song the Library keeps already (same music), else a new song named by its title, opened.
  function songFileSave(name) {
    if (recordingNow()) throw Error('Stop recording before saving the song.');
    const music = looper.snapshot();
    if (!music?.layers?.length && !music?.drums) throw Error('This song is empty: record something first.');
    const F = S.songFiles;
    if (F.saveSheet === 'cancel') return null;
    const file = (String(name).replace(/[\/:]/g, ' ').trim() || 'Song') + '.notesong', path = '/Users/me/Desktop/' + file;
    F.files[path] = {title: String(name).trim(), document: {...clone(music), bpm: S.tempo}};
    return {path, folder: 'Desktop', bytes: 4096, leftOut: clone(F.leftOut)};
  }
  function songFileOpen(source) {
    const F = S.songFiles, store = S.songs;
    if (passingNow()) throw Error('Stop recording first.');
    const path = source === 'waiting' ? F.waiting.shift() : F.openSheet;
    if (path == null) return null;
    if (F.fail) { const why = F.fail; F.fail = null; throw Error(why); }
    const file = F.files[path];
    if (!file) throw Error('This file can\'t be opened: it is not a ZIP file.');
    const same = d => JSON.stringify({...d, bpm: undefined, mix: undefined}) === JSON.stringify({...file.document, bpm: undefined, mix: undefined});
    const music = looper.snapshot();
    if (music && same(music)) return {song: store.current, existing: true, title: file.title, revision: null, notice: null};
    const kept = store.songs.find(song => song.document && same(song.document));
    if (kept) return {song: kept.id, existing: true, title: file.title, revision: openSong(kept.id), notice: null};
    const id = makeSong(), song = store.songs.find(s => s.id === id);
    song.name = file.title || null; song.document = clone(file.document);
    return {song: id, existing: false, title: file.title, revision: openSong(id), notice: null};
  }
  // ===== Export (desktop_export): src-tauri/src/export.rs's answers. Refused while recording or for an empty song; the
  // save sheet is S.exportSheet; nothing is rendered, the receipt says where it went and how long it plays.
  function exportAction(request) {
    if (recordingNow()) throw Error('Stop recording before exporting.');
    const store = S.songs, other = request.song && request.song !== store.current;
    const song = other ? store.songs.find(s => s.id === request.song) : null;
    if (other && !song) throw Error('That song is not in the list.');
    const music = other ? song.document : looper.snapshot();
    if (!music?.layers?.length && !music?.drums) throw Error(other ? 'This song is empty: record something first.' : 'Record something before exporting.');
    // Before the save sheet, as export.rs asks for the add-on (rust/native-audio/src/bounce/mp3.rs MISSING).
    if (request.kind === 'mp3' && !S.mp3Addon) throw Error('MP3 export needs the MP3 add-on, which is missing from this copy of NOTE.');
    if (S.exportSheet === 'cancel' && !request.__sheet) return null;
    // A video (src-tauri/src/export/video.rs): the open song only; its picture the page's (here never asked for).
    if (request.kind === 'video' && other) throw Error('Open this song to export its video: the visual films the open song.');
    const audio = request.kind !== 'midi', bpm = (other ? music.bpm : S.tempo) || S.tempo, extension = request.kind === 'video' ? 'mp4' : audio ? request.kind : 'mid';
    const seconds = music.length * 60 / bpm + (audio ? 1.5 : 0);
    const missing = audio && S.exportMissing > 0 ? {missingTakes: S.exportMissing} : {};
    // Stems: a folder, `<Song> stems` (src-tauri/src/export/stems.rs), never a file.
    const path = '/Users/you/Desktop/' + request.name + (request.kind === 'stems' ? ' stems' : '.' + extension);
    return {kind: request.kind, path, folder: 'Desktop', seconds, ...missing};
  }

  // ===== Drum pads: the General MIDI note of each voice (rust/src/drum_machine.rs PADS); live recording's undo gesture
  // per pass (it ends when the looper stops recording).
  const DRUM_PADS = [36, 37, 38, 39, 42, 46, 41, 45, 48, 49, 51, 56];
  const drumPass = {gesture: null, passes: 0};

  // ===== Commands (Message)
  function command(message) {
    switch (message.type) {
      case 'initialize': {
        const settings = isObject(message.settings) ? clone(message.settings) : {};
        // The page sends its built-in 'piano' on first boot. A saved selection still follows the legacy migrations.
        S.music.instrument = !S.music.initialized && settings.instrument === 'piano' ? newTrackInstrument : migrate(settings.instrument);
        // (The engine keeps its startup selection on every track that names none; the suite takes over the tracks the song
        // does not use too, player_controls.rs adopt_suite: the fake leaves them empty, which reads the same.)
        // Then the selection follows the armed track's own instrument, as after any restore (FollowNow).
        follow();
        // The tempo, count-in and click have their own fields (transport.tempo, click.countIn and click.enabled), as
        // src-tauri/src/delivery.rs leaves them out of the preferences.
        const {bpm: _bpm, countIn: _countIn, metronomeOn: _metronomeOn, metronomeVolume: _metronomeVolume, ...preferences} = settings;
        S.music.preferences = {...preferences, instrument: S.music.instrument};
        if (Number.isFinite(settings.bpm)) S.tempo = settings.bpm;
        if (Number.isInteger(settings.metronomeVolume)) S.click.volume = settings.metronomeVolume;
        if (Number.isFinite(+settings.countIn)) S.click.countIn = +settings.countIn;
        // A session still loading its song: the engine's preferences come later (sessionStorage
        // 'fake-desktop:initialize-delay', ms, once), as the native session holds them until its saved song is read.
        const delay = +(sessionStorage.getItem('fake-desktop:initialize-delay') || 0);
        if (delay > 0) { sessionStorage.removeItem('fake-desktop:initialize-delay'); setTimeout(() => { S.music.initialized = true; S.music.revision = ++settingsRevision; }, delay); return null; }
        S.music.initialized = true; S.music.revision = ++settingsRevision; return null;
      }
      case 'ensure': return null; // the native session opens its device; nothing to show
      case 'release': releaseAll('player'); return null;
      case 'on': voiceOn(message.midi, message.velocity, 'player', message.x, message.y); looper.capture(true, message.midi, message.velocity); return null;
      case 'off': voiceOff(message.midi, 'player'); looper.capture(false, message.midi); return null;
      case 'monitor': S.health.monitor = !!message.enabled; return null;
      case 'metering': S.metering = !!message.enabled; return null;
      case 'spectrum': {
        const strip = message.strip;
        if (strip != null && !(Number.isInteger(strip) && strip >= 0 && strip <= TRACKS)) throw Error('That is not a mixer strip.');
        S.spectrumStrip = strip ?? null; return null;
      }
      case 'tempo': S.tempo = message.bpm; return null;
      case 'clickVolume': S.click.volume = message.percent; return null;
      case 'countIn': S.click.countIn = message.bars; return null;
      case 'click': {
        const a = message.action;
        if (a === 'set') S.click.enabled = !!message.enabled; else if (a === 'start') S.click.enabled = true; else if (a === 'stop') S.click.enabled = false;
        // A tap (no action): the engine turns a sounding click off and anything else on (with a free click); the fake
        // fabricates no free click, so a tap toggles it.
        else if (a == null) S.click.enabled = !S.click.enabled;
        return null;
      }
      case 'instrument': {
        S.music.instrument = message.id; S.music.preferences = {...S.music.preferences, instrument: message.id}; S.music.revision = ++settingsRevision;
        looper.setInstrument(publication?.armed ?? 0, message.id); return null;
      }
      case 'trackInstrument': looper.setInstrument(message.track, message.id); follow(); return null;
      // A track's own name (main.rs RenameTrack: a track the engine has; the looper cleans it and refuses one not in use).
      case 'renameTrack': {
        if (!Number.isInteger(message.track) || message.track < 0 || message.track >= TRACKS) throw Error('Invalid track');
        if (message.name != null && (typeof message.name !== 'string' || message.name.length > 400)) throw Error('Invalid track name');
        looper.renameTrack(message.track, message.name ?? null); return null;
      }
      case 'loop': {
        if (S.holdLoop) { heldLoop.push(message); return null; }
        const {action, track, value} = message;
        // The songs' one rule (src-tauri/src/main.rs): while an open holds the looper, no record or clear.
        if ((action === 'record' || action === 'clear' || action === 'addTrack' || action === 'duplicateTrack' || action === 'duplicateTrackEmpty' || action === 'removeTrack') && S.songsState.opening && S.songsState.opening.step !== 'loaded') throw Error('One moment: a song is opening.');
        switch (action) {
          case 'undo': case 'redo': if (!rackHistory(action)) songHistory(action); break;
          case 'record': case 'finish': case 'play': case 'stop': case 'clear': looper[action](); break;
          case 'arm': looper.arm(track); break;
          case 'targets': looper.recordTargets(track ?? null, value ?? null); break; // the engine's checks (looper.rs record_targets)
          case 'mute': case 'solo': latchStep(action, track, () => looper[action](track, !!value)); break;
          case 'clearTrack': looper.clearTrack(track); break;
          // One track more or fewer in the song (main.rs "addTrack"/"removeTrack"): the looper refuses past either end.
          // The track comes in empty (looper.rs add_track) on Studio Piano (loop_host.rs NEW_TRACK_INSTRUMENT).
          case 'addTrack': if (looper.addTrack()) { looper.setInstrument(looper.tracksInUse - 1, newTrackInstrument); follow(); } break;
          case 'duplicateTrack': case 'duplicateTrackEmpty':
            if (looper.duplicateTrack(track, action === 'duplicateTrack')) follow();
            break;
          case 'removeTrack': {
            // The track that went takes its input settings with it (audio_tracks.rs forget_track).
            // Any track (`track`; none: the last); the tracks after it move up, their strip and input settings with them
            // (followMoves, as loop_host.rs follow_track_moves). The last's leaving resets its input settings, as before.
            const last = track == null || track === looper.tracksInUse - 1, at = track ?? looper.tracksInUse - 1;
            const removed = looper.removeTrack(track ?? undefined);
            if (removed) rackTrackRemoved(at);
            if (removed && last) {
              const gone = S.audioTracks.tracks[looper.tracksInUse];
              if (gone) Object.assign(gone, {source: 'mono1', monitor: false, firstChannel: 0, clipped: false});
            }
            break;
          }
          case 'loop': looper.setLoop(!!value); break;
          case 'clearMovement': looper.regionClearMovement(value); break;
          case 'quantize': looper.quantize(track, value); break;
          case 'quantizeStrength': looper.setQuantizeStrength(track, value, message.gesture ?? undefined); break;
          case 'length': looper.setLength(value); break;
          case 'meter': looper.setMeter(Math.floor(value / 100) + '/' + (value % 100)); break;
          case 'locate': looper.locate(value); break;
          default: unsupported.push('loop:' + action);
        }
        if (action === 'stop' || action === 'clear') releaseAll('loop');
        if (message.ticket != null) { answered = Math.max(answered, message.ticket); sessionStorage.setItem('fake-desktop:answered', String(answered)); }
        return null;
      }
      // A fresh session has no past notes to review.
      case 'recall':
        if (message.action.kind === 'open') return null;
        throw Error('fake desktop: no phrase to review');
      case 'edit': return edit(message.action, message.revision);
      // The drum machine (src-tauri main.rs, rust/native-audio drum_host.rs): an edit answers the looper's value and the
      // loop revision that shows it; a live pad is a drumHit, never a recordHit edit.
      case 'drum': {
        if (message.edit?.kind === 'recordHit') throw Error('A live pad is a drumHit, not an edit.');
        if (message.edit?.kind === 'setKit' && !config.drumKits.some(k => k.id === message.edit.kit)) throw Error('There is no drum kit called ' + message.edit.kit + '.');
        const change = message.edit?.kind === 'setStrip' ? message.edit.change : null, edit = () => looper.drum(message.edit, message.gesture ?? null);
        // Mute and Solo alone are a step of their own (hand_drum); every other edit is one of the looper's.
        const drum = change && change.level == null && change.pan == null && change.reverb == null ? latchStep('drums', null, edit) : edit();
        return {drum, revision: loopData().revision};
      }
      case 'drumSample': return drumSample(message.action);
      case 'rack': return rack(message.action, message.gesture ?? null);
      case 'drumFill': looper.drumFill(!!message.on); return null;
      case 'drumHit': {
        const voice = DRUM_PADS.indexOf(message.pad);
        if (voice < 0) throw Error('Invalid desktop command');
        // Recorded first while a pass records (one undo step a pass), so its edge names the step it wrote.
        let step = null;
        const p = publication;
        if (p && (p.state === 'recording' || p.state === 'overdubbing') && !p.waiting && !p.countIn) {
          drumPass.gesture ??= 2 ** 52 + drumPass.passes;
          step = looper.drum({kind: 'recordHit', pad: message.pad, velocity: message.velocity, quantize: message.quantize ?? 'sixteenth',
            strength: message.strength ?? 1, erase: !!message.erase}, drumPass.gesture);
        }
        if (!message.erase) hitEdges(message.pad, message.velocity, voice, step);
        return null;
      }
      case 'captureLoop': return {revision: loopData().revision, settingsRevision, tempo: S.tempo, document: looper.snapshot()};
      case 'captureMusic': return {arrangement: {revision: loopData().revision, settingsRevision, tempo: S.tempo, document: looper.snapshot()}, preferences: S.music.preferences, muted: !S.health.monitor, hardMuted: S.health.hardMuted};
      case 'loadLoop': {
        if (S.songsState.opening && S.songsState.opening.step !== 'loaded') throw Error('One moment: a song is opening.');
        if (message.document == null) looper.clear(); else if (!looper.load(message.document, 'Opened')) throw Error('The arrangement could not be read.');
        followKinds();
        if (Number.isFinite(message.tempo)) S.tempo = message.tempo;
        return {requestId: message.requestId, revision: loopData().revision, settingsRevision, tempo: S.tempo};
      }
      case 'mixer': { const prefs = S.music.preferences; const strip = S.configuration.mixerStrips[message.strip]; ((prefs.mixer ||= {})[strip] ||= {})[message.key] = message.value;
        // A reverb and a low cut come back published, as the engine publishes each strip's.
        if (message.key === 'reverb' || message.key === 'lowCut') { if (message.key === 'reverb') prefs.mixer[strip].reverbAdded = true; S.music.preferences = structuredClone(prefs); S.music.revision = ++settingsRevision; }
        return null; }
      case 'trackKind': {
        const info = publication?.tracks?.[message.track];
        if (!info || info.layers > 0 || S.audioTracks.recording != null) return null; // the engine refuses by not changing
        if (looper.setKind(message.track, message.kind)) S.audioTracks.tracks[message.track].kind = message.kind; return null;
      }
      case 'audioInput': {
        const t = S.audioTracks.tracks[message.track]; if (message.source != null) t.source = message.source; if (message.monitor != null) t.monitor = !!message.monitor;
        if (message.firstChannel != null && S.audioTracks.recording == null) t.firstChannel = message.firstChannel;
        if (message.gainDb != null) {
          // The engine refuses out of range (a notice); in range it is the track's from the next sample.
          if (!Number.isFinite(message.gainDb) || message.gainDb < -24 || message.gainDb > 24) { S.audioTracks.notice = 'The input gain is between -24 and +24 dB.'; return null; }
          t.gainDb = message.gainDb;
        }
        return null;
      }
      case 'audioClearClip': { for (const [t, track] of S.audioTracks.tracks.entries()) if (message.track == null || message.track === t) track.clipped = track.inputClipped = false; return null; }
      case 'audioArm': {
        const input = S.audioTracks.input, on = !!message.enabled;
        if (S.audioTracks.recording != null) return null;
        if (on && S.armFails) { Object.assign(input, {armed: true, open: false, name: null, sampleRate: null, channels: null, error: S.armFails.error ?? null}); return null; }
        input.armed = on; input.open = on;
        const device = input.devices.find(d => d.id === input.selected) || input.devices.find(d => d.systemDefault);
        Object.assign(input, on ? {name: device?.name || null, sampleRate: 48000, channels: device?.channels ?? 1} : {name: null, sampleRate: null, channels: null});
        Object.assign(S.audioTracks.latency, on ? {inputMs: 5.3, compensationMs: 16 + S.audioTracks.latency.offsetMs} : {inputMs: null, compensationMs: null});
        return null;
      }
      case 'audioImportCancel': S.audioLog.push({...message}); S.audioTracks.imports = S.audioTracks.imports.filter(i => i.id !== message.id); return null;
      case 'audioFollow': S.audioLog.push({...message}); return null;
      case 'audioTempoAnswer': S.audioLog.push({...message}); S.audioTracks.tempoOffer = null; return null;
      case 'audioDevice': S.audioTracks.input.selected = message.deviceId; return null;
      case 'audioOffset': S.audioTracks.latency.offsetMs = message.ms; if (S.audioTracks.latency.compensationMs != null) S.audioTracks.latency.compensationMs = 16 + message.ms; return null;
      case 'audioPeaks': {
        const take = S.audioTracks.takes.find(t => t.id === message.id);
        if (!take) throw Error('No audio take ' + message.id);
        const n = Math.max(1, Math.round(take.seconds * 50)), min = [], max = [];
        for (let i = 0; i < n; i++) { const a = .15 + .6 * Math.abs(Math.sin(i * .13) * Math.sin(i * .031 + 1)); max.push(a); min.push(-a * .9); }
        return {id: take.id, bucketsPerSecond: 50, seconds: take.seconds, min, max};
      }
      case 'soundFields': return sound(message.action);
      case 'library': return S.library;
      case 'selectOutput': {
        // A device that is not listed (unplugged) is refused, as the native output owner refuses it.
        const device = message.deviceId == null ? S.settings.devices.find(d => d.systemDefault) : S.settings.devices.find(d => d.id === message.deviceId);
        if (!device) throw Error('That output is not connected.');
        S.output.deviceId = message.deviceId; S.output.name = device.name; return S.output;
      }
      case 'outputBuffer': {
        // As the native output owner: a step, never while a take records; the same device reopens with it, and the size in
        // use is what the device runs (its own when it refuses fixed sizes).
        if (![128, 256, 512, 1024].includes(message.step)) throw Error('Choose a buffer of 128, 256, 512 or 1024.');
        if (S.audioTracks.recording != null) throw Error('Finish recording before changing the buffer.');
        const frames = Math.min(4096, 2 ** Math.ceil(Math.log2(Math.ceil(message.step * S.output.sampleRate / 48000))));
        const refused = S.settings.deviceBuffer != null;
        Object.assign(S.output, {buffer: message.step, bufferRequested: refused ? null : frames, bufferFrames: refused ? S.settings.deviceBuffer : frames});
        return S.output;
      }
      case 'midiConnect': {
        if (!S.midi.enabled) { S.midi.enabled = true; S.midi.off = clone(message.off); S.midi.on = clone(message.on); }
        midiPorts(); return null;
      }
      case 'midiSwitch': {
        const d = S.midi.devices.find(d => d.id === message.id) || {id: message.id, name: ''};
        S.midi.off = S.midi.off.filter(x => x.id !== d.id);
        S.midi.enabled = true;
        if (!message.on) S.midi.off.push(clone(d));
        midiPorts(); return null;
      }
      case 'midiChannel': {
        const input = S.midi.inputs.find(i => i.id === message.device.id);
        if (input) input.channel = message.channel;
        return null;
      }
      // The scene the page shows, kept with the open song's mix (song_mix_host.rs).
      case 'scene': S.sceneReports.push({scene: clone(message.scene), chosen: !!message.chosen}); S.music = {...S.music, scene: clone(message.scene)}; return null;
      case 'midiDisconnect': S.midi.enabled = false; S.midi.inputs = []; S.midi.current = 0; S.midi.status = 'MIDI keyboard disconnected.'; return null;
      case 'midiModulation': case 'midiDisplay': case 'midiVelocity': return null;
      case 'midiConfigure': S.midi.configuration = clone(message.configuration); return null;
      default: return null; // chooseOutput, testOutput, midi*, organ, sound, bend, drag, audioRefresh: accepted, no state
    }
  }

  let exportEndings = 0;
  // ===== Making an instrument (src-tauri/src/make.rs): the capture's steps on the state lane, then how it ended.
  async function capture(name) {
    const C = S.instrumentCapture, wait = ms => new Promise(resolve => setTimeout(resolve, ms)), bump = patch => { Object.assign(C, patch); C.revision++; };
    if (C.working) { bump({line: 'Still capturing. Drop ' + name + ' again when it\'s done.'}); return; }
    bump({working: true, line: 'Capturing ' + name + '…', instrument: null, name, step: 'reading', started: Date.now(), outcome: null, made: null});
    for (const step of ['reading', 'analysing', 'fitting', 'writing', 'loading']) {
      bump({step});
      await wait(S.make.ms / 5);
      while (S.make.hold === step) await wait(20);
    }
    if (S.make.fail) { const line = S.make.fail; bump({working: false, step: null, outcome: 'failed', line, instrument: null}); return; }
    const id = 'my-' + name.toLowerCase().replace(/[^a-z0-9]+/g, '-'), base = config.library[0];
    if (!S.library.instruments.some(i => i.id === id)) S.library = {...S.library, revision: S.library.revision + 1, instruments: [...S.library.instruments, {...clone(base), id, name, bundled: false, origin: 'recording', description: 'Made from ' + name + '.'}]};
    bump({working: false, step: null, outcome: 'made', made: name, instrument: id, line: 'Captured · ' + name});
  }
  // ===== Skills, as src-tauri/src/skills.rs answers them (camelCase; plain sentences for refusals).
  function skillAction(name, args) {
    const K = S.skills, mine = () => [...K.yours].sort((a, b) => a.title.localeCompare(b.title));
    const all = () => [...config.skills, ...mine()];
    const summary = s => ({name: s.name, title: s.title, summary: s.summary, description: s.description, say: s.say ?? null, icon: s.icon, builtIn: !!s.builtIn, lastRun: K.runs[s.name] ?? null});
    const find = n => { const s = all().find(x => x.name === n); if (!s) throw Error('NOTE has no skill called “' + n + '”.'); return s; };
    const unique = base => { let n = base; for (let i = 2; all().some(s => s.name === n); i++) n = base + '-' + i; return n; };
    const fileOf = n => K.folder + '/' + n + '/SKILL.md';
    switch (name) {
      case 'skills_list': return all().map(summary);
      case 'skill_read': { const s = find(args.name); return {...summary(s), intro: s.intro || '', steps: s.steps || [], notes: s.notes || [], path: s.builtIn ? null : fileOf(s.name)}; }
      case 'skill_copy': {
        const s = find(args.name), n = unique(s.name + '-mine');
        K.yours.push({...clone(s), name: n, title: s.title + ', my version', builtIn: false, path: fileOf(n)});
        return summary(K.yours.at(-1));
      }
      case 'skill_remove': {
        const s = find(args.name);
        if (s.builtIn) throw Error(s.title + ' ships with NOTE, so it can\'t be removed. Copy it to Yours to change it.');
        K.yours = K.yours.filter(x => x.name !== s.name); K.trash.push(clone(s)); delete K.runs[s.name];
        return null;
      }
      case 'skill_reveal': { const s = find(args.name); if (!s.builtIn) K.revealed.push(fileOf(s.name)); return null; }
      case 'skill_choose': {
        const c = K.choose; if (c == null) return null;
        if (c.error) throw Error(c.error);
        const n = unique(c.name);
        K.yours.push({builtIn: false, say: null, icon: 'spark', intro: '', steps: [], notes: [], ...clone(c), name: n, path: fileOf(n)});
        return summary(K.yours.at(-1));
      }
      case 'skills_folder': return K.folder;
      default: throw Error('fake desktop: unknown skills command ' + name);
    }
  }
  // A dialog closes (its Done, Escape or its close button): the Export window's close reaches the state lane, and once
  // the export is over its ending goes with it (main.rs on Destroyed: songs.rs export_window(false)).
  function dialogCloses(panel) {
    const d = S.dialogs[panel]; if (!d?.open) return false;
    d.open = false;
    if (panel === 'instrument') { S.instrumentCapture.window = false; S.instrumentCapture.revision++; return true; }
    if (panel !== 'export') return true;
    S.songsState.exportWindow = false;
    S.songsState.listen = null;
    if (!S.songsState.exporting && !S.songsState.export) S.songsState.ended = null;
    return true;
  }
  // A floating panel's window ends (its Put back, or closed by its owner): the main page reads it in its next status.
  function panelWindowEnds(panel, outcome) {
    const P = S.panels; if (P.open[panel] === undefined) return false;
    P.ended.push({panel, outcome, bounds: P.open[panel]}); delete P.open[panel]; return true;
  }
  // ===== The Export window's page (config.peer): a second page, as the native side's second webview, on the same
  // native state. Its state lane's songs are the main page's (sent over a BroadcastChannel as they change), and what it
  // asks of the export (Stop, dismiss, its own close, Show in Finder) is answered by the main page's fake, as the one
  // native side answers both windows.
  // A panel window's page (config.peer the panel's id) asks the main page's fake everything but its own events lane: one
  // native side behind both windows (the state lane, the meters, every command), as the app has.
  const PEER = config.peer === true ? 'export' : config.peer || null;
  const FORWARDED = PEER === 'export' ? new Set(['desktop_export', 'desktop_export_cancel', 'desktop_export_dismiss', 'desktop_finish_listen', 'desktop_panel', 'desktop_settings'])
    : {has: name => name !== 'desktop_events'};
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('note-fake-desktop') : null;
  const asked = new Map();
  let asks = 0;
  if (channel && PEER) {
    channel.onmessage = ({data}) => {
      if (data?.type === 'songs') { S.songsState = clone(data.songsState); S.lastExport = data.lastExport; }
      else if (data?.type === 'answer' && data.to === PEER && asked.has(data.id)) { const {resolve, reject} = asked.get(data.id); asked.delete(data.id); if (data.error != null) reject(Error(data.error)); else resolve(data.value); }
    };
    channel.postMessage({type: 'hello'});
  } else if (channel) {
    let posted = '', mirroring = 0;
    const post = force => { const k = JSON.stringify([S.songsState, S.lastExport]); if (!force && k === posted) return; posted = k; channel.postMessage({type: 'songs', songsState: S.songsState, lastExport: S.lastExport}); };
    channel.onmessage = async ({data}) => {
      if (data?.type === 'hello') { post(true); mirroring ||= setInterval(() => post(false), 15); return; }
      if (data?.type !== 'invoke') return;
      try {
        // The window may close only itself, as main.rs allows a panel window's own close.
        if (data.name === 'desktop_panel' && data.args?.request?.action !== 'paint' && !(data.args?.request?.action === 'close' && data.args.request.panel === data.from) && !(data.args?.request?.action === 'open' && data.args.request.kind === 'dialog')) throw Error('Only the main window manages panel windows.');
        channel.postMessage({type: 'answer', to: data.from, id: data.id, value: clone(await invoke(data.name, data.args, data.from)) ?? null}); post(false);
      } catch (error) { channel.postMessage({type: 'answer', to: data.from, id: data.id, error: String(error?.message ?? error)}); }
    };
  }
  async function invoke(name, args, from = null) {
    if (PEER && channel && FORWARDED.has(name)) {
      commands.push({name, args: clone(args), at: now()});
      const id = ++asks;
      return new Promise((resolve, reject) => { asked.set(id, {resolve, reject}); channel.postMessage({type: 'invoke', id, from: PEER, name, args: clone(args)}); });
    }
    commands.push({name, args: clone(args), at: now()});
    if (commands.length > 5000) commands.splice(0, 1000);
    await ready;
    switch (name) {
      case 'desktop_events': {
        const events = queue.splice(0);
        return {version: VERSION, closeRequest: S.closeRequest, health: clone(S.health), clock: {time: now(), heard: now(), sampleRate: 48000, held: voices.size, leases: 0}, events, receipts: clone(receipts)};
      }
      case 'desktop_state': return stateDelta(args?.afterRevision ?? 0);
      case 'desktop_meters': return meters();
      case 'desktop_command': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (args.message?.type === 'on' && S.rejectNoteOns > 0) { S.rejectNoteOns--; throw Error('The native session is busy or closed.'); }
        if (S.commandDelay > 0) await new Promise(resolve => setTimeout(resolve, S.commandDelay));
        if (args.message?.type === 'edit' && S.editDelay > 0) await new Promise(resolve => setTimeout(resolve, S.editDelay));
        if (args.message?.type === 'edit' && S.refuseEdits > 0) { S.refuseEdits--; return {revision: loopData().revision, accepted: false, refusal: 'revision'}; }
        return clone(command(args.message));
      }
      case 'desktop_release': releaseAll('player'); return null;
      case 'desktop_restart': setTimeout(() => location.reload(), 0); return null;
      case 'desktop_songs': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const action = args.action, opens = action.kind === 'new' || action.kind === 'open' || (action.kind === 'restore' && action.open)
          || (action.kind === 'delete' && action.id === S.songs.current);
        if (opens && S.openMs > 0 && !S.songsState.opening) {
          // The engine publishes where the open is while it runs.
          S.songsState.opening = {from: S.songs.current, to: action.id ?? 'new', step: 'loading'};
          await new Promise(resolve => setTimeout(resolve, S.openMs));
          S.songsState.opening = null;
        }
        return clone(songAction(action));
      }
      case 'desktop_export': {
        // As src-tauri/src/export.rs: refused before the save sheet; the sheet ('choosing' while it is open); then the
        // phases and the fraction on the state lane (the time counting from the file chosen, the last ending giving way);
        // Stop ends it with EXPORT_STOPPED and nothing saved. Once its file was chosen, how it ended is kept on the state
        // lane (songs.ended) until it is dismissed.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (S.songsState.opening) throw Error('One moment: a song is still opening.');
        if (S.songsState.exporting) throw Error('An export is still running.');
        S.songsState.exporting = true; S.exportStop = false;
        const request = args.request, wait = ms => new Promise(resolve => setTimeout(resolve, ms));
        let started = null, chosenAt = 0;
        // Stems render the mix, then each strip as heard and dry (a track with notes, the drums): "render N of M".
        const strips = (() => { const m = request.kind === 'stems' ? (request.song && request.song !== S.songs.current ? S.songs.songs.find(s => s.id === request.song)?.document : looper.snapshot()) : null;
          return m ? new Set((m.layers || []).map(l => l.track)).size + (m.drums ? 1 : 0) : 0; })();
        const phase = (p, fraction = null) => {
          if (p !== 'choosing' && started == null) { started = Date.now(); chosenAt = performance.now(); S.songsState.ended = null; }
          const total = 1 + 2 * strips, renders = strips && fraction != null && p !== 'preparing' ? {done: Math.min(total, Math.floor(fraction * total + 1e-9)), total} : null;
          if (p !== 'choosing') S.songsState.listen = null;
          S.songsState.export = {kind: request.kind, name: request.name, ...wears, phase: p, fraction, renders, started};
        };
        const wears = request.finish && request.finish !== 'asis' ? {finish: request.finish} : {};
        if (S.songsState.listen) S.songsState.listen.playing = false;
        const end = (outcome, extra) => {
          if (started == null) return;
          const fraction = outcome === 'finished' ? 1 : S.songsState.export?.fraction ?? null;
          S.songsState.ended = {id: ++exportEndings, kind: request.kind, name: request.name, ...wears, outcome, receipt: null, message: null, fraction, took: (performance.now() - chosenAt) / 1000, ...extra};
        };
        try {
          // The refusals and the receipt (nothing written yet); the sheet's answer.
          const receipt = exportAction({...request, __sheet: true});
          phase('choosing');
          if (S.exportSheetMs > 0) await wait(S.exportSheetMs);
          if (S.exportSheet === 'cancel') return null;
          const stopped = () => { if (S.exportStop) throw Error(STOPPED); };
          const ms = S.exportMs, audio = request.kind !== 'midi';
          if (audio && ms > 0) {
            phase('preparing'); const until = Date.now() + ms * .2;
            while (Date.now() < until || S.exportHold === 'preparing') { stopped(); await wait(20); }
            for (let f = 0; f <= 1.0001; f += .02) {
              while (typeof S.exportHold === 'number' && f >= S.exportHold) { stopped(); phase('rendering', S.exportHold); await wait(20); }
              stopped(); phase('rendering', Math.min(1, +f.toFixed(2)));
              if (S.exportFail && f >= .5) { const why = S.exportFail; S.exportFail = null; throw Error(why); }
              await wait(ms * .7 / 50);
            }
            stopped(); phase('finishing', 1); await wait(ms * .1);
          } else {
            phase('finishing', audio ? 1 : null);
            if (ms > 0) await wait(ms);
            if (S.exportFail) { const why = S.exportFail; S.exportFail = null; throw Error(why); }
          }
          stopped();
          // An audio file comes back measured (BS.1770).
          if (audio && ['wav', 'flac', 'm4a', 'mp3', 'aiff'].includes(request.kind)) Object.assign(receipt, {loudness: -14.2, truePeak: -1.0});
          S.lastExport = receipt.path;
          end('finished', {receipt: clone(receipt)});
          return clone(receipt);
        } catch (error) {
          const text = String(error?.message ?? error);
          end(text === STOPPED ? 'stopped' : 'failed', text === STOPPED ? {} : {message: text});
          throw error;
        } finally { S.songsState.exporting = false; S.songsState.export = null; S.exportStop = false; }
      }
      case 'desktop_finish_listen': {
        // As src-tauri/src/export/listen.rs: open (the excerpts render for listenMs), choose, play, stop, close.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const r = args.request, l = S.songsState.listen;
        if (r.action === 'open') {
          if (S.songsState.exporting) throw Error('An export is still running.');
          exportAction({...r.request, __sheet: true});
          const view = {request: clone(r.request), ready: false, fraction: 0, playing: false, message: null};
          S.songsState.listen = view; S.songsState.ended = null;
          const ms = S.listenMs;
          setTimeout(() => { if (S.songsState.listen === view) view.fraction = .5; }, ms / 2);
          const ready = () => {
            if (S.songsState.listen !== view) return;
            if (S.listenHold) setTimeout(ready, 20); else { view.ready = true; view.fraction = 1; }
          };
          setTimeout(ready, ms);
          return true;
        }
        if (r.action === 'close') { S.songsState.listen = null; return true; }
        if (r.action === 'stop') { if (l) l.playing = false; return true; }
        if (!l) return false;
        if (r.action === 'choose') l.request.finish = r.finish;
        else if (r.action === 'play') { if (!l.ready) return false; l.playing = true; }
        else throw Error('fake desktop: unknown listen action');
        return true;
      }
      case 'desktop_song_file_save': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (S.songsState.opening) throw Error('One moment: a song is still opening.');
        return clone(songFileSave(args.name));
      }
      case 'desktop_song_file_open': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (S.songsState.opening) throw Error('One moment: a song is still opening.');
        if (args.source !== 'choose' && args.source !== 'waiting') throw Error('fake desktop: unknown song file source');
        return clone(songFileOpen(args.source));
      }
      case 'desktop_instrument_file_export': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const entry = S.library.instruments.find(i => i.id === args.id);
        if (!entry) throw Error('That instrument is no longer in your library.');
        if (entry.bundled) throw Error(entry.name + ' ships with NOTE and can\'t be changed here.');
        if (S.instrumentFiles.saveSheet === 'cancel') return null;
        const path = '/Users/me/Desktop/' + entry.name + '.noteinstrument';
        S.instrumentFiles.files[path] = clone(entry);
        return {path, folder: 'Desktop', bytes: 4096};
      }
      case 'desktop_instrument_file_import': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const F = S.instrumentFiles, path = args.source === 'waiting' ? F.waiting.shift() : F.openSheet;
        if (path == null) return null;
        const file = F.files[path];
        if (!file) throw Error('This file can\'t be imported: it is not a ZIP file.');
        const list = S.library.instruments, same = list.find(i => i.id === file.id && i.name === file.name);
        if (same) return {id: same.id, name: same.name, existing: true};
        let id = file.id;
        for (let n = 2; list.some(i => i.id === id); n++) id = file.id + '-' + n;
        S.library = {...S.library, revision: S.library.revision + 1, instruments: [...list, {...clone(file), id}]};
        return {id, name: file.name, existing: false};
      }
      case 'desktop_instrument_delete_question': {
        // Worded as src-tauri/src/instrument_file.rs delete_question words it, from the song's tracks in use.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const entry = S.library.instruments.find(i => i.id === args.id);
        if (!entry) throw Error('That instrument is no longer in your library.');
        if (entry.bundled) throw Error(entry.name + ' ships with NOTE and can\'t be changed here.');
        const data = loopData(), named = data?.instruments || [], inUse = Math.min(data?.tracks ?? named.length, named.length);
        const tracks = named.slice(0, inUse).flatMap((n, t) => n === entry.id ? [t] : []);
        const words = tracks.length === 1 ? 'Track ' + (tracks[0] + 1) : 'Tracks ' + tracks.slice(0, -1).map(t => t + 1).join(', ') + ' and ' + (tracks.at(-1) + 1);
        const playing = !tracks.length ? '' : words + ' of this song ' + (tracks.length === 1 ? 'plays it and will play the Piano instead, keeping its notes. ' : 'play it and will play the Piano instead, keeping their notes. ');
        return {message: 'Delete the instrument “' + entry.name + '”?', detail: playing + 'It goes to the Trash, so you can still get it back from there.', tracks};
      }
      case 'desktop_instrument_delete': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (passingNow()) throw Error('Stop recording before deleting an instrument.');
        const entry = S.library.instruments.find(i => i.id === args.id);
        if (!entry) throw Error('That instrument is no longer in your library.');
        if (entry.bundled) throw Error(entry.name + ' ships with NOTE and can\'t be changed here.');
        const tracks = (loopData()?.instruments || []).flatMap((named, t) => named === entry.id ? [t] : []);
        for (const t of tracks) looper.setInstrument(t, 'note-piano');
        S.instrumentFiles.trash.push(clone(entry));
        S.library = {...S.library, revision: S.library.revision + 1, instruments: S.library.instruments.filter(i => i.id !== entry.id)};
        follow();
        return {id: entry.id, name: entry.name, tracks};
      }
      case 'desktop_kit_file_export': case 'desktop_chain_file_export': case 'desktop_character_file_export': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const kind = name.split('_')[1], L = S.libraryFiles;
        const thing = kind === 'kit' ? S.userKits.find(k => k.id === args.id) : kind === 'chain' ? rackOwn.find(c => c.id === args.id)
          : S.soundFields.characters.find(c => c.id === args.id && !c.builtin);
        if (!thing) throw Error(kind === 'kit' ? 'That kit is no longer one of yours. Built-in kits ship with every NOTE.'
          : kind === 'chain' ? 'That chain is no longer one of yours. Shipped chains come with every NOTE.' : 'That character is not in your library (shipped ones come with every NOTE).');
        if (L.saveSheet === 'cancel') return null;
        const path = '/Users/me/Desktop/' + (kind === 'character' ? thing.id : thing.name) + '.note' + kind;
        L.files[path] = {kind, ...clone(thing)};
        return {path, folder: 'Desktop', bytes: 2048};
      }
      case 'desktop_kit_file_import': case 'desktop_chain_file_import': case 'desktop_character_file_import': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const kind = name.split('_')[1], path = S.libraryFiles.openSheet[kind];
        if (path == null) return null;
        return libraryImport(path, kind);
      }
      case 'desktop_library_file_import': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const path = S.instrumentFiles.waiting.shift();
        if (path == null) return null;
        const kind = /\.notekit$/i.test(path) ? 'kit' : /\.notechain$/i.test(path) ? 'chain' : 'instrument';
        if (kind !== 'instrument') return libraryImport(path, kind);
        S.instrumentFiles.waiting.unshift(path);
        return {kind, ...(await invoke('desktop_instrument_file_import', {version: VERSION, source: 'waiting'}, from))};
      }
      case 'desktop_chain_rename': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const c = rackOwn.find(x => x.id === args.id), name2 = String(args.name ?? '').replace(/\s+/g, ' ').trim();
        if (!c) throw Error('That chain is no longer in your library.');
        if (!name2 || name2.length > 48) throw Error('A chain\'s name is 1 to 48 characters.');
        if ([...RACK.chains, ...rackOwn].some(x => x.id !== c.id && x.name === name2)) throw Error('You have a chain called “' + name2 + '” already. Choose another name.');
        c.name = name2; rack({kind: 'readChains'});
        return {kind: 'chain', id: c.id, name: c.name, existing: true};
      }
      case 'desktop_chain_delete': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const at = rackOwn.findIndex(x => x.id === args.id);
        if (at < 0) throw Error('That chain is no longer one of yours. Shipped chains can\'t be deleted.');
        const [gone] = rackOwn.splice(at, 1); S.libraryFiles.trash.push(clone(gone)); rack({kind: 'readChains'});
        return {kind: 'chain', id: gone.id, name: gone.name, existing: false};
      }
      case 'desktop_track_save_instrument': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const t = args.track, from = loopData()?.instruments?.[t];
        const entry = S.library.instruments.find(i => i.id === from);
        if (!entry) throw Error('This track\'s instrument can\'t be saved as one of yours. Choose an instrument from the Sound panel first.');
        const wanted = String(args.name ?? '').replace(/\s+/g, ' ').trim().slice(0, 48);
        if (!wanted) throw Error('Give the instrument a name.');
        const list = S.library.instruments;
        let named = wanted; for (let n = 2; list.some(i => i.name === named); n++) named = wanted + ' ' + n;
        let base = named.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, ''); if (!/^[a-z]/.test(base)) base = 'my-' + base;
        let id = base; for (let n = 2; list.some(i => i.id === id); n++) id = base + '-' + n;
        S.library = {...S.library, revision: S.library.revision + 1, instruments: [...list, {...clone(entry), id, name: named, bundled: false, origin: 'import', description: 'Saved from ' + entry.name + '.'}]};
        S.libraryFiles.saved.push({track: t, name: named, from});
        return {kind: 'instrument', id, name: named, existing: false};
      }
      case 'desktop_midi_import': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (S.songsState.opening) throw Error('One moment: a song is still opening.');
        if (passingNow()) throw Error('Stop recording first.');
        const file = S.midiImport;
        if (!file) return null;
        if (file.error) throw Error(file.error);
        const id = makeSong(), song = S.songs.songs.find(s => s.id === id);
        song.name = file.title; song.document = {...clone(file.document), bpm: file.bpm};
        const revision = openSong(id);
        return {song: id, title: file.title, bpm: file.bpm, tempoChanges: false, leftOut: clone(file.leftOut || []), revision};
      }
      case 'desktop_export_dismiss': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (S.songsState.ended?.id !== args.id) return false;
        S.songsState.ended = null; return true;
      }
      // A video's film (src-tauri/src/export/video.rs): the fake renders nothing, so it never asks the page for one.
      case 'desktop_film_job': return null;
      case 'desktop_export_cancel': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (!S.songsState.exporting) return false;
        S.exportStop = true; return true;
      }
      case 'desktop_panel': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const r = args.request, P = S.panels;
        if (r.action === 'paint') { P.paint = {color: r.color, light: r.light}; return null; }
        if (!/^[a-z][a-z0-9-]{0,31}$/.test(r.panel ?? 'status') && r.action !== 'status') throw Error('Unknown panel.');
        // A dialog (panels.rs Kind::Dialog): the Export window, at its own fixed size, over the main window; not in the
        // panels' book. Its open and close reach the state lane (songs.exportWindow).
        if (r.action === 'open' && r.kind === 'dialog') {
          // Each dialog's fixed size (panels.rs dialog_size): Export and the instrument window, a skill's window, the add pop-up.
          const SIZES = {export: [460, 264], instrument: [460, 264], skill: [560, 640], 'skill-add': [520, 280]};
          if (!SIZES[r.panel]) throw Error('Unknown dialog.');
          const d = S.dialogs[r.panel] ||= {width: SIZES[r.panel][0], height: SIZES[r.panel][1], asked: 0, open: false, title: r.title};
          d.asked++; d.open = true;
          if (r.panel === 'instrument') { S.instrumentCapture.window = true; S.instrumentCapture.revision++; } else if (r.panel === 'export') S.songsState.exportWindow = true;
          return null;
        }
        if (r.action === 'close' && S.dialogs[r.panel]) { dialogCloses(r.panel); return null; }
        if (r.kind != null && r.kind !== 'panel') throw Error('fake desktop: unknown window kind ' + r.kind);
        switch (r.action) {
          case 'status': { const ended = P.ended; P.ended = []; return {open: Object.keys(P.open), ended, bounds: Object.fromEntries(Object.entries(P.open).filter(([, b]) => b))}; }
          case 'open':
            if (P.open[r.panel] !== undefined) return null; // one window per panel: focused
            if (P.refuse > 0) { P.refuse--; throw Error('The panel window could not open.'); }
            P.open[r.panel] = r.bounds || {x: 360, y: 120, width: 720, height: 760};
            P.ended = P.ended.filter(e => e.panel !== r.panel);
            return null;
          case 'focus': if (P.open[r.panel] === undefined) throw Error('That panel has no window.'); return null;
          case 'close': panelWindowEnds(r.panel, r.dock ? 'dock' : 'closed'); return null;
          default: throw Error('fake desktop: unknown panel request ' + r.action);
        }
      }
      case 'desktop_update':
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (args.request?.action === 'progress') return {phase: 'idle'};
        // The Library backups Settings lists: whatever the test put in `backups`; what it asked to restore is kept.
        if (args.request?.action === 'backupList') return S.backups ?? [];
        if (args.request?.action === 'restore') { S.restoring = args.request.name; return {scheduled: true}; }
        throw Error('Updates require a packaged release.');
      case 'desktop_settings': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const r = args.request ?? {}, T = S.settings;
        const only = keys => { const extra = Object.keys(r).filter(k => k !== 'action' && !keys.includes(k)); if (extra.length) throw Error('fake desktop: unknown field ' + extra[0]); };
        switch (r.action) {
          case 'linkStatus': only([]); return {...T.link, tempo: S.tempo};
          case 'setMidiOut':
          case 'setLinkAudio': {
            only(['enabled']);
            if (typeof r.enabled !== 'boolean') throw Error('Expected an output switch.');
            if (r.action === 'setMidiOut') T.link.midiOut = {...T.link.midiOut, enabled: r.enabled, notes: 0, held: 0};
            else {
              if (r.enabled && !T.link.enabled) throw Error('Turn on Link first.');
              T.link.audioEnabled = r.enabled; T.link.audioSending = false;
            }
            S.health.midiOutEnabled = T.link.midiOut.enabled;
            S.health.linkAudioEnabled = T.link.audioEnabled;
            return clone({...T.link, tempo: S.tempo});
          }
          case 'setLink': {
            only(['enabled', 'syncStartStop']);
            if (typeof r.enabled !== 'boolean' || typeof r.syncStartStop !== 'boolean') throw Error('Expected Link switches.');
            if (T.linkError) { const error = T.linkError; T.linkError = null; throw Error(error); }
            if (!r.enabled) { T.link.peers = 0; T.link.waiting = false; T.link.audioEnabled = T.link.audioSending = false; }
            S.health.linkAudioEnabled = T.link.audioEnabled;
            T.link.enabled = r.enabled; T.link.syncStartStop = r.enabled && r.syncStartStop;
            return {...T.link, tempo: S.tempo};
          }
          case 'outputs': only([]); return clone({devices: T.devices, selected: S.output.deviceId ?? null,
            current: S.output.available ? {name: S.output.name, sampleRate: S.output.sampleRate, bufferFrames: S.output.bufferFrames} : null});
          case 'reveal': only(['folder']); if (r.folder !== 'instruments' && r.folder !== 'songs' && r.folder !== 'export') throw Error('Unknown folder.');
            if (r.folder === 'export' && !S.lastExport) throw Error('That export is no longer there. Export the song again to make it.');
            T.revealed.push(r.folder === 'export' ? S.lastExport : r.folder); return null;
          case 'paths': only([]); return clone(T.paths);
          case 'mcp': only([]); {
            const path = T.mcp, quoted = path == null ? null : /^[A-Za-z0-9_@%+=:,.\/-]+$/.test(path) ? path : "'" + path.replaceAll("'", "'\\''") + "'";
            return {installed: path != null, path: path ?? null, command: path == null ? null : 'claude mcp add --scope user note -- ' + quoted};
          }
          case 'about': only([]); return clone(T.about);
          case 'assistant': case 'connect': case 'disconnect': {
            const A = T.assistant, server = T.mcp ?? null;
            if (r.action !== 'assistant') {
              only(['assistant']);
              if (r.assistant !== 'codex' && r.assistant !== 'claudeCode' && r.assistant !== 'claudeApp') throw Error('fake desktop: unknown assistant ' + r.assistant);
              A.changes.push(r.action + ' ' + r.assistant);
              if (A.fail) { const f = A.fail; A.fail = null; throw Error(f); }
              if (r.assistant === 'claudeCode' && !A.found) throw Error('Claude Code was not found on this Mac. Copy the line instead and paste it in Terminal.');
              if (r.action === 'connect') {
                if (!server) throw Error('This copy of NOTE has no bundled MCP server.');
                if (A[r.assistant] === 'missing') throw Error('The Claude app is not on this Mac yet. Install it, open it once, then press Connect again.');
                if (A[r.assistant] === 'unreadable') throw Error('The Claude app was not connected. Its settings file is not one NOTE can read, so NOTE left it alone.');
                A[r.assistant] = 'connected';
              } else if (A[r.assistant] !== 'missing') A[r.assistant] = 'none';
            } else only([]);
            const quoted = server == null ? null : /^[A-Za-z0-9_@%+=:,.\/-]+$/.test(server) ? server : "'" + server.replaceAll("'", "'\\''") + "'";
            return {server, lastUsed: clone(A.lastUsed), codex: {state: A.codex},
              claudeCode: {state: A.claudeCode, found: A.found, add: server == null ? null : 'claude mcp add --scope user note -- ' + quoted, remove: 'claude mcp remove --scope user note'},
              claudeApp: {state: A.claudeApp}, snippet: server == null ? null : JSON.stringify({mcpServers: {note: {command: server}}})};
          }
          case 'exports': only([]); return {mp3: !!S.mp3Addon};
          default: throw Error('fake desktop: unknown settings request ' + r.action);
        }
      }
      case 'skills_list': case 'skill_read': case 'skill_copy': case 'skill_remove': case 'skill_reveal': case 'skill_choose': case 'skills_folder':
        return clone(skillAction(name, args || {}));
      case 'desktop_drop_target': {
        // The page names the drum row under dragged files (src-tauri/src/drop.rs): kept per window.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const v = args.voice;
        if (v != null && !(Number.isInteger(v) && v >= 0 && v < 12)) throw Error('That is not a drum pad.');
        const lane = args.lane ?? null;
        if (lane && !((lane.lane == null || (Number.isInteger(lane.lane) && lane.lane >= 0 && lane.lane < TRACKS)) && Number.isFinite(lane.at))) throw Error('That is not a lane.');
        S.dropTargets[from ?? 'main'] = v ?? null; S.dropLanes[from ?? 'main'] = clone(lane); return null;
      }
      case 'desktop_import_audio': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        S.audioChooser.push(clone(args.target)); return null;
      }
      case 'desktop_pick_drum_sound': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        S.pick.opened++; return S.pick.path;
      }
      case 'desktop_fake_drop': {
        // A drop as drop.rs routes it: on the row the window's page named, the first file goes on that pad; elsewhere
        // the main window makes an instrument (a panel's window does nothing).
        const window = from ?? 'main', voice = S.dropTargets[window] ?? null, paths = args.paths || [];
        const lane = S.dropLanes[window] ?? null;
        S.dropTargets[window] = null; S.dropLanes[window] = null;
        if (!paths.length) return {voice: null};
        if (lane) { S.audioDrops.push({...lane, names: paths.map(p => String(p).split('/').pop())}); return {voice: null, lane: true}; }
        if (voice != null) { drumSample({kind: 'setPadSample', voice, path: paths[0]}); return {voice}; }
        if (window === 'main') { const name = String(paths[0]).split('/').pop(); if (/\.(wav|wave|aif|aiff|aifc|flac)$/i.test(name)) void capture(name.replace(/\.[^.]+$/, '')); else { const C = S.instrumentCapture; C.line = 'NOTE makes instruments from WAV, AIFF or FLAC recordings.'; C.revision++; } }
        S.makerDrops = (S.makerDrops || 0) + (window === 'main' ? 1 : 0);
        return {voice: null};
      }
      case 'desktop_make': {
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const r = args.request ?? {};
        if (r.action !== 'fromRecording') throw Error('fake desktop: unknown make request ' + r.action);
        const extra = Object.keys(r).filter(k => k !== 'action'); if (extra.length) throw Error('fake desktop: unknown field ' + extra[0]);
        S.make.opened++; if (S.make.chosen) void capture(S.make.name); return !!S.make.chosen;
      }
      case 'desktop_alert': {
        // A native alert (src-tauri/src/alert.rs): recorded (state().alerts), answered at once as its OK would be.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        const r = args.request ?? {}, extra = Object.keys(r).filter(k => !['message', 'detail', 'kind', 'confirm'].includes(k));
        if (extra.length) throw Error('fake desktop: unknown field ' + extra[0]);
        if (!String(r.message || '').trim()) throw Error('An alert needs a message.');
        S.alerts.push({message: r.message, detail: r.detail ?? null, kind: r.kind ?? 'warning', confirm: r.confirm ?? null, from: from ?? 'main'});
        return r.confirm ? !!S.confirmAnswer : false;
      }
      case 'desktop_menu': {
        // A floating window hands the main window's page a menu action (src-tauri/src/menu.rs desktop_menu): recorded.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        if (typeof args.action !== 'string' || !/^[a-z0-9-]+$/.test(args.action)) throw Error('Unknown menu action.');
        S.menuForwarded.push(args.action); return null;
      }
      case 'desktop_edit_menu': {
        // Which of Duplicate, Split and Delete apply in the window that asks (src-tauri/src/menu.rs Edits): recorded.
        if (args?.version !== VERSION) throw Error('Unsupported NOTE desktop bridge version');
        for (const [key, on] of Object.entries(args.edits)) if (!['duplicate', 'split', 'delete'].includes(key) || typeof on !== 'boolean') throw Error('invalid args `edits`');
        S.editMenus[from ?? 'main'] = args.edits; return null;
      }
      case 'plugin:window|is_fullscreen': return S.fullScreen;
      case 'desktop_save': case 'desktop_panic': case 'desktop_close_ready': case 'desktop_cancel_loop_load': case 'desktop_diagnostic': return null;
      default: throw Error('fake desktop: unknown command ' + name);
    }
  }

  window.__TAURI_INTERNALS__ = {fake: true};
  window.__TAURI__ = {core: {invoke}, event: {listen: async () => () => {}, emit: async () => {}}};
  window.__fakeDesktop = {
    ready,
    get looper() { return looper; },
    /** Deep-merge a patch into the fabricated state (arrays replace). `loop` loads a document into the looper; `levels`
        sets the input level per track (peak dB; null = silence; the key absent = the generated level); `holds` the
        peak holds the same way (absent: held from the levels for 1.5 s). */
    set(patch) {
      const p = clone(patch) || {};
      if ('loop' in p) { const doc = p.loop; volume = clone(doc?.racks?.volume || {}); lanes = clone(doc?.racks?.lanes || {}); delete p.loop; if (doc == null) looper.clear(); else if (!looper.load(doc, '')) throw Error('fake desktop: the loop document was refused'); followKinds(); }
      if ('tempo' in p) { S.tempo = p.tempo; delete p.tempo; }
      if ('levels' in p) { S.levels = p.levels; delete p.levels; }
      if ('holds' in p) { S.holds = p.holds; delete p.holds; }
      for (const [k, v] of Object.entries(p)) { if (!(k in S)) throw Error('fake desktop: no state called ' + k); if (isObject(v) && isObject(S[k])) merge(S[k], v); else S[k] = v; }
      return true;
    },
    /** Run a desktop_songs action as the page would (list, create, beginOpen, finishOpen, rename, delete, restore…). */
    songs: action => clone(songAction(action)),
    /** Run a desktop_command message as if the page had sent it. */
    send: message => clone(command(message)),
    /** An engine event on the events lane, as the native side would send it (a chord's readout: {type: 'chord', chord}). */
    emit: (type, fields) => { edge(type, type === 'midi' ? {device: S.midi.current || S.midi.inputs[0]?.handle || 0, ...fields} : fields); return true; },
    /** Every invoke so far: {name, args, at}. */
    commands: () => clone(commands),
    /** The desktop_command messages the page sent, optionally of one type. */
    messages: type => commands.filter(c => c.name === 'desktop_command' && (!type || c.args.message.type === type)).map(c => clone(c.args.message)),
    clearCommands() { commands.length = 0; },
    /** The voices the engine started since the last clearVoices(): {owner ('player', 'loop:<track>'), midi, velocity}. */
    voicesOn: () => clone(voicesOn),
    clearVoices() { voicesOn.length = 0; },
    /** The busy engine catches up: every held loop message runs, in order (and holdLoop ends). */
    releaseLoop() { S.holdLoop = false; for (const message of heldLoop.splice(0)) command(message); return true; },
    /** A floating panel window ends as its owner would end it: 'dock' (its Put back) or 'closed' (its close button);
        'move' sets its bounds. */
    panelWindow(panel, what, bounds) {
      if (S.dialogs[panel]) return what === 'closed' ? dialogCloses(panel) : false;
      if (what === 'move') { if (S.panels.open[panel] === undefined) return false; S.panels.open[panel] = bounds; return true; }
      return panelWindowEnds(panel, what);
    },
    /** A recording dropped on the main window (make.rs dropped): captured; `name: null` drops a file that is no recording. */
    /** Files dragged over this window from Finder, as the native side hands them (drop.rs): enter / over / leave go to
        the page's NoteDesktop.fileDrag with the files' names; a drop is routed by the row the page named, then told to
        the page with the voice it went on. */
    async nativeDrag(phase, x = null, y = null, paths = null, alt = false) {
      if (paths) dragPaths = paths;
      const names = dragPaths.map(p => String(p).split('/').pop()), count = dragPaths.length;
      if (phase !== 'drop') { window.NoteDesktop.fileDrag({phase, x, y, names: phase === 'over' ? [] : names, count, voice: null, alt}); if (phase === 'leave') dragPaths = []; return null; }
      const {voice, lane} = await invoke('desktop_fake_drop', {version: VERSION, paths: dragPaths});
      window.NoteDesktop.fileDrag(voice == null && !lane ? {phase: 'leave', x: null, y: null, names: [], count: 0, voice: null} : {phase: 'drop', x, y, names, count, voice});
      dragPaths = [];
      return voice;
    },
    /** The sampler's per-pad states: sounds missing or loading (by name), voices importing. */
    samples({missing = null, loading = null, importing = null} = {}) {
      if (missing) { S.missingSamples = new Set(missing.map(fakeSampleHash)); }
      if (loading) S.loadingSamples = new Set(loading);
      if (importing) S.importingVoices = [...importing];
      return true;
    },
    drop(name) {
      if (name == null) { const C = S.instrumentCapture; C.line = 'NOTE makes instruments from WAV, AIFF or FLAC recordings.'; C.revision++; return true; }
      void capture(name); return true;
    },
    /** The fabricated state and the looper's publication, as JSON. */
    state: () => clone({...S, publication, unsupported, loop: looper ? loopData() : null}),
  };
}

/** The classic script that installs the fake before any page script runs. */
export function fakeDesktopScript(options = {}) {
  return `(${runtime.toString()})(${JSON.stringify(fakeDesktopConfig(options))});`;
}

/** The desktop page's address, as the app opens it (src-tauri/tauri.conf.json: index.html?desktop=1&strip=1, the page's
    own title strip; src-tauri/src/main.rs: the QA flags) plus the harness flags: ?test (window.__vizi) and ?mute=1.
    `strip: false` opens it without the strip. `pro` adds the hidden pro flag (NOTE_PRO=1). `mute: false` drops
    ?mute=1 so the page looks as the app does (sound on, no "Sound off"): still silent, because the desktop page builds
    no Web Audio graph (the native host owns sound; tests/desktop-ui/smoke.mjs asserts no AudioContext is made), this
    fake plays nothing, and Chrome runs with --mute-audio. */
export function desktopPath({scene = 'cloud', pro = false, mute = true, strip = true, query = ''} = {}) {
  return `index.html?desktop=1${strip ? '&strip=1' : ''}&test${mute ? '&mute=1' : ''}&scene=${scene}&welcome=0${pro ? '&pro=1' : ''}${query ? '&' + query.replace(/^[?&]/, '') : ''}`;
}

/** Install the fake in a page from tests/lib/browser.mjs's launch() (before navigating), and return its Node handle. */
export async function installFakeDesktop(page, options = {}) {
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source: fakeDesktopScript(options)});
  const call = (method, ...args) => page.eval(`window.__fakeDesktop.${method}(${args.map(a => JSON.stringify(a)).join(',')})`);
  const fake = {
    /** Load the desktop page and wait until the desktop UI has booted on the fake (its first native state is in). */
    async boot(opts = {}) {
      await page.goto(page.url(desktopPath(opts)));
      const booted = `!!(window.__fakeDesktop && window.NoteDesktop && window.__vizi && window.NoteDesktop.snapshot().audio?.initialized && document.getElementById('tracks-toggle'))`;
      try { await page.waitFor(booted, {timeout: 30000, what: 'the desktop UI on the fake host'}); }
      catch (error) {
        const parts = await page.eval(`JSON.stringify({fake: !!window.__fakeDesktop, bridge: !!window.NoteDesktop, facade: !!window.__vizi, initialized: !!window.NoteDesktop?.snapshot().audio?.initialized, tracks: !!document.getElementById('tracks-toggle'), url: location.href, fakeError: window.__fakeDesktop?.state?.().health?.error ?? null})`).catch(e => e.message);
        throw Error(error.message + ' ' + parts);
      }
      await page.eval(`window.__fakeDesktop.ready`);
      return fake;
    },
    set: patch => call('set', patch),
    send: message => call('send', message),
    songs: action => call('songs', action),
    messages: type => call('messages', type ?? null),
    commands: () => call('commands'),
    clearCommands: () => call('clearCommands'),
    voicesOn: () => call('voicesOn'),
    clearVoices: () => call('clearVoices'),
    releaseLoop: () => call('releaseLoop'),
    state: () => call('state'),
    panelWindow: (panel, what, bounds) => call('panelWindow', panel, what, bounds ?? null),
    drop: name => call('drop', name ?? null),
    nativeDrag: (phase, x, y, paths, alt) => call('nativeDrag', phase, x ?? null, y ?? null, paths ?? null, !!alt),
    samples: o => call('samples', o ?? {}),
    /** The Export window as the native side would open it: once the main page has asked for it (desktop_panel open,
        kind dialog), a second page of `launched` (tests/lib/browser.mjs launch()) at the dialog's own size, loading
        panel.html?desktop=1&panel=export on a fake that shares this one's export (openExportWindow). */
    exportWindow: launched => openExportWindow(launched, options),
    /** A popped-out panel's window as the native side would open it (desktop_panel open): a second page of `launched` at
        the window's size, loading panel.html?desktop=1&panel=<id> on a fake whose native side is this page's (every
        command, the state lane and the meters are this fake's). */
    openWindow: (launched, id, size) => openPanelWindow(launched, id, size, options),
  };
  return fake;
}

/** Open the Export window's page in a second page of `launched` at the size the main page's fake was asked for (460 x
    264), on a peer fake whose export is the main page's. Resolves the page (tests/lib/browser.mjs): its close() closes
    its tab, as the native window going; window.__exportStates and __exportPercents list what it showed, in order. */
export async function openExportWindow(launched, options = {}) {
  const page = await launched.newPage({width: 460, height: 264});
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source: fakeDesktopScript({...options, peer: true})});
  // Every state and percent the window shows, from its first paint (window.__exportStates, __exportPercents).
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source: `(() => { window.__exportStates = []; window.__exportPercents = [];
    const seen = () => { const e = document.getElementById('export-screen'); if (!e) return; const s = e.dataset.state, p = e.dataset.percent;
      if (s && __exportStates.at(-1) !== s) __exportStates.push(s); if (p && __exportPercents.at(-1) !== p) __exportPercents.push(p); };
    new MutationObserver(seen).observe(document, {subtree: true, attributes: true, attributeFilter: ['data-state', 'data-percent'], childList: true}); })();`});
  await page.goto(page.url('panel.html?desktop=1&panel=export&test&mute=1'));
  await page.waitFor(`!!document.getElementById('export-screen') && !!window.NoteDesktop`, {what: 'the Export window', timeout: 20000});
  return page;
}

/** A panel's own window (a popped-out panel, Settings, the instrument window) on a peer fake whose native side is the main
    page's (tests/lib/browser.mjs launch()'s second page, at `size`, default the native first size 720 x 760). Resolves the
    page once the window's page has booted; `ready` is an expression to wait for as well. */
export async function openPanelWindow(launched, id, size = {}, options = {}, ready = null) {
  const page = await launched.newPage({width: size.width ?? 720, height: size.height ?? 760});
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source: fakeDesktopScript({...options, peer: id})});
  await page.goto(page.url(`panel.html?desktop=1&panel=${id}&test&mute=1${size.query ? '&' + size.query : ''}`));
  await page.waitFor(ready || `!!window.NoteDesktop && !!document.querySelector('#side-panel:not([hidden]), #instrument-screen, #export-screen')`, {what: 'the ' + id + ' window', timeout: 20000});
  return page;
}
