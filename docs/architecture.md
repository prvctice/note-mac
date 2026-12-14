# NOTE architecture

For a visual planning guide, see [ARCHITECTURE-MAP.md](ARCHITECTURE-MAP.md).

The accepted target after the rewrite is the shared Rust architecture in [SYSTEMS.md](SYSTEMS.md). This document
describes the current browser host during migration, not the final architecture. `RUST-REWRITE.md`
tracks the Rust implementation and separately dated validation evidence. The website now requires Rust by default.
Remaining TypeScript UI, DSP, scene and application algorithms are still migration work; no parallel TypeScript
application is part of the target.

NOTE is a browser instrument: you play notes (on-screen keys, the computer keyboard, a MIDI keyboard, touching the
scene) and they sound through a Web Audio engine and light a live scene (Galaxy's fluid light, Ink, Pool, Aquarium,
Constellation, Night Passage, Signal, Living Garden, Prism, Nature, Dance Floor). You can record takes (film and sound,
or sound only), loop two tracks, save setups and export WAV, MIDI and a DAW session. This file explains how the code
is put together, so you can change it without breaking the rest. The rules the code keeps, and why, are in **bold**.
How to run the tests is docs/testing.md; how a release is built and shipped is RELEASE.md; the record of how the code
got here is docs/system-pass/PLAN.md.

## The shape of the code

- **Portable Rust with browser adapters.** `rust/src/` owns pitch, note lifecycle, transport, backing-score sequencing,
  the metronome cursor, full looper state/edits/sequencing, stored-loop validation, session/MIDI export, take
  metadata, recording lifecycle/capture policy, take-shelf policy and statistics, the take journal, shared visual expression, instrument selection, mixer policy, settings/store,
  input (including focused-key activation), UI and scene lifecycle models. The current domain inventory and accepted checkpoints are in `RUST-REWRITE.md`.
  `rust/visuals/` contains portable visual computation: Paper drawing/geometry/paint plans, Pool currents/waves,
  shared spring/turn helpers and adaptive render quality.
  `rust/src/water.rs` retains the numeric host boundary; the browser adapter keeps stable texture arrays and
  the existing renderer. The visual crate is optimized for speed while the main browser core stays size-optimized.
  `npm run build` compiles Rust to WebAssembly and builds the remaining browser host. The former algorithms
  are frozen under `tests/reference/`, never imported by the app.
- **Shared real-time audio.** `rust/audio-render` owns the production renderer, queues, audio clock,
  capture, meters and sample/voice retirement. It builds on native and WebAssembly without platform
  imports. `rust/native-audio` supplies device conversion and OS services; website synthesis adoption
  remains work. See [the renderer contract](rust/SHARED-RENDERER.md).
  `rust/browser-audio` and its small AudioWorklet/MessagePort adapters now expose that same engine
  through borrowed stereo buses, with explicit observed suspension clocks. They pass isolated real-browser
  checks; main application wiring and the website's selected backend are still migration work.
  `rust/audio-assets` owns decoding, cache/LRU policy and pending Piano/Felt sample holds/readiness.
  The native loader uses that pending model; browser controller adoption remains next. See
  [sample readiness](rust/SAMPLE-READINESS.md).
  `rust/audio-control` now owns all-nine ordinary-thread voice preparation and controller-to-renderer effects.
  Its shared session also owns logical IDs, reservations, renderer leases, lifecycle accounting and the
  deterministic cleanup/backing/Looper/metronome wall-timer queue used by the native host.
  The browser session service now binds that owner/timer queue to WASM with a bounded Rust outbox;
  confirmed suffixes retry in order and uncertain receipts retain/fault their batch.
  Browser Organ effects now execute the native host's shared key-ledger model, and a four-worker Rust
  FLAC service reserves renderer resources before decoding and preserves them through refusal/retry.
  The native adapter uses it; the browser interface passes prepared native/WASM/AudioWorklet checks.
  Browser application pumping, shared cache/pending/worker orchestration and readiness adoption still precede backend selection. See
  [voice control](rust/VOICE-CONTROL.md), [voice session](rust/VOICE-SESSION.md) and
  [browser session](rust/BROWSER-VOICE-SESSION.md) and [preparation services](rust/AUDIO-PREPARATION-SERVICES.md).
- **A native integration executable.** `rust/src/bin/note-native.rs` runs selected shared systems without a browser
  and writes validated event/loop JSON. Separate native audio and egui/wgpu audition hosts reuse shared music,
  state and input systems; their scope and evidence are in [rust/NATIVE.md](rust/NATIVE.md). Complete desktop
  interface, scenes and audio parity remain migration work.
- **Remaining TypeScript, transpiled file for file.** Every `src/**/*.ts` and `scenes/**/*.ts` compiles to the `.js` beside
  it (`scripts/build-ts.mjs`; `npm run build:ts`, `npm run check`). There is no bundler: pages, tests and the release
  builder load the emitted `.js`, which is gitignored (the build keeps the list in `.gitignore`). `package.json` says
  `"type": "module"`. TypeScript is the npm dev dependency; Rust dependencies are declared in `rust/Cargo.toml`.
  three.js is vendored for the scenes that still use it (`scenes/shared-pool/vendor/`).
- **ES modules that import what they use.** Nothing is shared through `window` except the handful of globals listed
  below, each for a reason.
- **Factories with typed hosts.** A module that needs collaborators exports `create…(host)` and is handed them as typed
  arguments (`createLiveAudio(host: LiveAudioHost)`, `createPanel(options: PanelOptions)`, …). Tests hand in fakes.
- **Focused keyboard activation.** `rust/src/key_activation.rs` owns captured pitch/held-state and ordered release
  policy behind `src/input/key-activation.ts`. `src/ui/release-ui.ts` retains Enter/Space/repeat and focus navigation,
  DOM elements and accessible presentation; normalization and voice ownership remain the existing NoteBus path.
  Terminal cleanup is distinct from ordinary focus/key release. See its local evidence.
- **Shared note editing.** `rust/src/timeline_notes.rs` owns ordered note selection, move/resize previews,
  cancellation and completed batches for the website and native Tracks. `src/ui/rust-timeline-notes.ts`
  supplies copied packets; [marquee selection](rust/MARQUEE.md) shares that controller. The Canvas host retains
  rendering, DOM capture and remaining region/cycle and clipboard/command behavior.
- **Shared Paper drawing.** `rust/visuals/src/paper.rs` owns the performed drawing and paint instructions;
  `rust/src/paper.rs` exposes the typed native API and numeric WASM boundary. The browser adapter executes Canvas
  calls. Ink retains its timeline/morph renderer and consumes the same Paper geometry, with terminal child ownership.
  See the Paper diagram and ownership contract and accepted evidence.
- **Shared recording policy.** `rust/src/recorder.rs` owns start/stop, admission, interruption, capture-frame and
  take-finalization decisions through typed host effects and explicit async completions. The browser adapter
  owns actual encoder/PCM/stream/canvas/Blob resources; its scalar frame path avoids lifecycle serialization
  on every render. Native encoder integration remains future host work. See recorder evidence.
- **One writer per piece of state, one path per kind of thing.** One store, one storage layer, one note bus, one panel
  system, one scene table, one export registry, one release id.

```
index.html            the page: the casing, the rail, the panel, the keys (all markup is here, in its final form)
help.html, sw.js, manifest.webmanifest
rust/src/             portable Rust systems and their WebAssembly adapters
rust/src/bin/         native integration CLI
rust/audio-render/    portable real-time renderer, queues, graph, capture and resource ownership
rust/audio-assets/    portable decoding, cache policy and pending sampled-voice ownership
rust/audio-control/   portable voice lifecycle and ordinary-thread renderer effects
rust/browser-audio/   AudioWorklet buffer/command boundary over the shared renderer
rust/native-audio/    device conversion, OS services and native music/control host
rust/native-window/   egui/wgpu audition window; complete desktop parity remains work
src/rust-app.ts       required website entry: load Rust, validate and install its implementations
src/app.ts            browser composition root, evaluated after Rust is ready
src/core/             the instrument's boot (main.ts), state, storage, settings, the note bus, scenes' host and table
src/audio/            the engine, the voices, the transport clock, the click, the mixer, the backing
src/input/            the keys, computer keys, the canvas, MIDI, Audio & MIDI devices, the shared musical expression
src/record/           takes (recorder, take log, shelf, library, exports), setups, the looper (engine, format, autosave)
src/ui/               the interface surfaces and their shared vocabulary
scenes/<id>/          one folder per scene (ink, prism, walk = Nature's host, trek, overflow, shared-pool = Pool,
                      galaxy, aquarium, constellation, living-garden, night-passage, signal, systems = shared water)
styles/               the stylesheets; assets/, demos/: images, models, samples, the house accompaniments
scripts/              build, test runner, release builder and verifier, preview, smoke, ui-shots, verify-same
tests/                node tests (*.cjs, *.mjs), browser harness pages (*.html, *.js), shared plumbing (tests/lib)
tests/reference/      frozen pre-migration algorithms used only for behavioral comparison
```

## How the page loads

`index.html` runs, in order:

1. **`src/core/startup.js`** (classic, in `<head>`): recovery, armed before the first paint. It catches every error
   that comes from the app's files and shows the recovery screen (`window.NoteRecovery`): download your takes, reload.
   A lost WebGL context is not an interruption when the app recovers it itself (`NoteRecovery.recovers`): a canvas
   already off the page (a scene the host retired and released), Galaxy's `#light-canvas` (it waits up to 5 s for the
   browser to restore the context and rebuilds itself there; `createRestorableGalaxy` in `scenes/galaxy/app-scene.ts`),
   and the scene host's current scene canvases (the scene reloads on a fresh canvas, three times, then the automatic
   retries). Those losses neither show the recovery screen nor stop a take; Galaxy's context not coming back, or any
   other canvas, still does.
2. **`src/core/scene-catalog.js`** (classic, in `<head>`): `window.NoteScenes`, the catalog of every scene (ids, names,
   groups, posters, copy, looks, each scene's settings with their defaults, ranges and migrations).
3. **Two inline scripts** (`data-note-script`): the first stamps `noteIntroStarted` and puts up the loading cover
   (`html.note-loading`, and `html.pool-loading` while Pool may open the page); the second names the opening scene on
   the cover from `NoteScenes` and the saved settings. Their bytes are hashed into the release's Content Security Policy
   (`headers.json`), so editing them changes the CSP; the release builder recomputes it.
4. **`src/rust-app.js`**, the one module (`type="module" data-note-script`): loads and validates `note_core.wasm`,
   installs the Rust systems, then imports `src/app.js`. A missing backend opens recovery; it never selects an old
   TypeScript implementation. The required loading gate applies to development and release builds alike.

The `<head>` scripts and the inline ones must stay classic: they run during parse, before any module. **A file is
loaded by a script tag or by `import`, never both** (in a dev checkout a tag's `?v=` and an import are two URLs, so
the module would run twice).

### The module graph: src/app.ts

`src/app.ts` is the browser composition root, reached only after `src/rust-app.ts` installs the Rust backends.
Read it top to bottom; it is the page in the order it is made.

1. **Imports that evaluate code, in their old order.** The audio engine and voices, the boot scenes (Ink with its paper,
   Prism, Nature's host), the backing, the musical expression, the looper, the Display's deal and faces, takes and
   exports, the scene notice and tour, the render-scale governor, the scene registry. A module evaluates once, where
   the graph first reaches it, and each of these imports only modules above it (or modules that only define), so none
   moves. `tests/typescript-build.mjs` walks the graph and fails if the order changes.
2. **`./core/main.js`** builds the instrument as it evaluates (below) and exports `instrument` (the API), `parts` (the
   objects the interface wires to), `connectInterface()` and `testReadings`.
3. **The interface**: factories imported after main.js, which evaluate nothing (`tests/typescript-build.mjs` checks
   every one: no top-level statement but declarations, no call outside a function), made in order, each handed what it
   uses:

   ```
   devices   = createDeviceSetup({instrument, openDevices})       Audio & MIDI: the input and the take player's output
   ui        = createNoteUI({window, document, …, layers})          lights, roving focus, layers, selection, search
               createSoundPlayground({instrument, input})           Sound → Sampler, Play → Song
   record    = createRecordMenu({instrument, layers, showRecordings})   the rail's click and the record menu
               createSetupShelf({instrument, ui})                   Library → Setups
   transport = createTransport({instrument, looperHost, ui, recordMenu, sayOnScene})   the Tracks band, the Display
   panel     = createPanel({instrument, parts, ui, display, recordMenu})               Sound, Play, Library, …, Mixer
               createMixerStrips({instrument, panel})
   shell     = createSceneShell({instrument, ui})                   the scene tray, readout, status line
               startIntro()                                         the loading cover lifts
   player    = createNavigation({instrument, parts})                focus rings, About, the take player's layer
   ```

   **A surface made earlier calls one made later only from events, through the forward links the entry declares**
   (`openDevices: () => panel?.openDevices()`, `showRecordings: () => menus?.showRecordings()`, `sayOnScene: text =>
   shell?.say(text)`), never while it is being made.
4. **`connectInterface({panel, menus, player, output})`**: what the instrument's own events reach (Esc dismisses the
   panel, the take view opens Library and routes the player). **There is no shared bag of surfaces**: every collaborator
   is an argument, every late one a typed link.
5. **`?test`**: `window.__vizi = createTestFacade(...)` (below).

Everything runs in one task, so the store's batched notifications, NoteUI's observers and the layers' first sync all
run once after the last factory, as they always did. **A module that throws stops everything after it**; recovery opens
either way and the instrument is out of play under it.

### The instrument's boot: src/core/main.ts

`main.ts` is a module whose top level is the boot, in sections: SCENES, SETTINGS, THE KEYS AND THE READOUTS, WEBGL
SETUP, POOL, AUDIO, THE INSTRUMENT'S API, MIXER, METRONOME, RECORDING, NOTES -> LIGHT, MIDI, CONTROLS, STATS, MAIN
LOOP, BOOT. Each section creates its module(s) with typed hosts. The parts reach one another through callbacks; the
ones a callback names before they exist are declared first (MADE BELOW) and assigned where they are made. Three things
in it are **load-bearing order**:

- **The note bus's destinations subscribe in the order they hear a note** (NOTES -> LIGHT, below).
- **Listeners register where their sections always had them** (the recorder's `visibilitychange` before boot's own
  release, the looper's `pagehide` flush, …).
- **Galaxy's note light runs before the scenes'**: the order of random draws is part of every scene's picture.

Split out of it: `src/core/scene-wiring.ts` (the scene host for this page, which scene draws, the ground's page classes,
Pool opening the page, the 'scenes' destination), `src/core/test-facade.ts` and `src/input/zoom-guard.ts` (the iOS
double-tap and pinch lockout).

## The core

| module | what it owns |
| --- | --- |
| `src/core/store.ts` | the app's state: `settings` (the live object the instrument mutates; `commitSettings()` saves it) and `session` (this page: scene, look, readout, muted, metronomeOn, recording, backing, transport, midi, panel, inputReady, loading, played, recordStatus). `get`, `set`, `subscribe(select, fn)`. Notifications are batched per microtask, and a subscriber hears only changes made after it subscribed |
| `src/core/storage.ts` | the one persistence layer for Web Storage: every key in `STORAGE_KEYS` (key, storage, format version, decode and validate, default, legacy names, coalescing); IndexedDB and the release cache listed in `STORAGE_RECORDS`. Reads never throw; a failed write is answered `false` and reported (`onError`, the `note-storage-error` event). docs/data.md's storage map is generated from it (`node scripts/storage-map.mjs --write`) |
| `src/core/settings.ts` | how a stored settings blob becomes the settings: one ordered pipeline of every-load normalizations and numbered one-time migrations (append only, each with its flag); stored blobs carry `schemaVersion` |
| `src/core/app-settings.ts` | the instrument's defaults (`INSTRUMENT_DEFAULTS`; each scene's are in scene-catalog.ts), the settings model main.ts loads through, `AppSettings` (every consumer's settings type at once), a scene's snapshot and the scene switch (each scene's settings kept in `settings.worlds`) |
| `src/core/note-normalizer.ts` | the typed factory for `rust/src/pitch.rs`; its browser adapter supplies geometry while Rust owns pitch, scale and velocity rules |
| `src/core/note-bus.ts` | the typed factory for `rust/src/note_bus.rs`; the one path every note takes (below), with ordered browser effects executed by `rust-note-bus.ts` |
| `src/core/events.ts` | every custom DOM event with its typed detail (`NoteWindowEvents`, `NoteElementEvents`); send through `windowEvent()` or the emitter built on it (`src/core/host.ts` `windowEmitter`) |
| `src/core/tracks.ts` | the number of loop tracks (`TRACK_COUNT = 2`), the tracks the interface shows (`SHOWN_TRACKS`), their names, channels and checks. The looper, mixer, take log and exports work for any count (`tests/tracks-count.cjs` runs 3 and 4) |
| `src/core/release.ts` | this page's release id (the `?v=<id>` the builder stamps on every module URL, read from `import.meta.url`; unbuilt: `'dev'`): every take records it |
| `src/core/music.ts` | the names: roots, scales, a note's name, the key as the Display reads it, chord names |
| `src/core/host.ts` | small shared types for factories: the `Emit` type and `windowEmitter`, timers, `SessionStore` |
| `src/core/instrument.ts` | the contracts, types only: `Instrument` (the API the interface and scenes use), `Parts`, `InterfaceLinks`, `TestReadings`, `TestFacade` |

**Settings are read through a getter every time** (`settings: () => settings`): opening a setup replaces the object, so
a module that cached it would hold a stale one.

Compatibility that is load-bearing: `note.settings` is the settings key; `vizi-light-v1` is its old name, still read when
`note.settings` is absent and written on every save in the previous release's format (with a fingerprint, so a rollback
and then an upgrade keeps your settings). IndexedDB `note-library`, the take file names and the `?` parameters are
external too. **Persisted and external names are never renamed.**

## The note path

- **Every note goes through the Rust note bus** (the factory in `src/core/note-bus.ts`, made in main.ts). It is synchronous: a note sounds,
  lights and is logged inside the call. An input calls only the bus: `on(raw)` / `off(note)`, and `drag`, `bend`,
  `keyUp`, `pedal`, `control`, `pulse`.
- **Sources and owners.** `keys` (`src/input/keyboard.ts`, with `rust/src/keyboard_input.rs` owning held pitches and
  glissando/release order while the browser retains DOM hit testing and pointer capture), `computer` (`computer-keys.ts`), `midi` (`midi.ts`), `canvas`
  (`canvas-touch.ts`, with `rust/src/canvas_input.rs` owning pointer arbitration and drag state), `a11y`
  (Enter or Space on a focused key: `key-activation.ts`, from release-ui.ts) and `facade`
  (the instrument's `noteOn`/`noteOff`: Pool's own pads, the harnesses) are the player (owner `player`); `demo` is the
  backing (`demo-player.ts` through the transport); `loop` is a loop track (owner `loop:<t>`). Audio-file energy
  (`audioPulse`, source `external`) is a pulse: no pitch, voice, take, loop, key or readout; the scenes see it for 180 ms.
  Every owner sounds its own voice in its own instrument, so the same pitch from Track 1, Track 2 and the keys layers.
- **Inside `on()`**: the request (the tour stops) → the gate (Pool opening, the recovery screen) → the normalizer, once →
  press → the owner's previous voice at that pitch released → the 32-voice cap → the new voice → light.
- **Destinations, in the order they hear a note** (main.ts NOTES -> LIGHT; their lights go out in reverse):

  | destination | what it does |
  | --- | --- |
  | `welcome` | the first-visit tour gives way |
  | `looper` | the player's notes are captured into the armed track |
  | `take-log` | the Rust take journal (every voice, the player's bends, pedal, lifts), through `src/record/rust-take-log.ts` |
  | `galaxy` | Galaxy's water: the strike, the 70 ms sustain, the swirl, the drag current, pulses (it hears every note whichever scene shows) |
  | `keys` | the lit on-screen key (`src/ui/keyboard.ts`) |
  | `expression` | Rust-owned musical envelopes (`rust/src/expression.rs`, through `src/input/note-expression.ts` and `rust-expression.ts`) |
  | `scenes` | the scene host: the active scene plays the note (Pool lights its water once loaded), every loaded scene hears it end |
  | `readout`, `hint` | what is sounding (the Display, the fingertip tag); the first-run hint goes |
  | `midi-controls` | a MIDI keyboard's controllers and program changes as `note-midi-control` (the scene shell steps scenes) |

- **Held notes** are `bus.held` (pitch → voices by owner, x, y, velocity and what destinations keep on it); the scenes are
  handed the same object.

## Scenes

- **The catalog** (`src/core/scene-catalog.ts`, `window.NoteScenes`) is the single source of what scenes exist, their
  names, groups, posters, copy, looks and settings (defaults, ranges, options, migrations). Each module scene names its
  `module`.
- **The contract** (`src/core/scene-registry.ts`, documented at its top, typed `SceneRegistry*`): an entry (`id`,
  `label`, `grounds`, `canvas`, `gl`, `keep`, `replay`, `awaitReady`, `ready`, `capture`, `light`, `core`, `element`,
  `quality`, `fallback`, `load(host)`), the host a scene gets (`canvas`, `settings()`, `notes()`, `expression()`,
  `tempo()`, `quality`, `surface`, `signal`) and the Scene object (`frame`, `noteOn`, `noteOff`, `move`, `setActive`,
  `setRenderScale`, `dispose`, `filmFrame`, `pointer`, `actions`, `stats`). Shared Rust policy in
  `rust/src/scene_registry.rs` owns lifecycle, activation, readiness/fallback, note routing, held-note replay,
  frames, film capture cadence, pointer claims and error isolation (a scene that throws is logged once and paused).
  `src/core/rust-scene-registry.ts` executes ordered host effects and retains actual Promise/thenable, entry, scene,
  DOM/canvas and renderer identity. Warm hiding, entry reset, `disposeQuality()` and terminal `shutdown()` remain
  distinct; shutdown retires late loader acquisitions. The typed native API is available but is not yet adopted
  by the native audition window. Accepted website evidence: SceneRegistry35.
- **The table** (`src/core/scenes.ts`, `createSceneHost`): one entry per renderer, on that contract and nothing else.
  Module scenes import their catalog `module` when they first show, never at boot. Ink, Prism and Nature's host are
  written before the contract and adapted with `legacy()`. **Pool** (`scenes/shared-pool/scene.ts`) is imported only
  when it is the scene (plan fix 2), is kept once loaded, and while it loads or if it could not load its `fallback`,
  Galaxy, draws and is filmed. **Galaxy** (`scenes/galaxy/`) is the instrument's own fluid light, made at boot on the
  playing surface `#light-canvas`; its entry adopts that canvas.
- **The scene wiring** (`src/core/scene-wiring.ts`) makes the page's host, says which scene draws (`sceneActive`,
  `visualWorld`, `poolActive`), wears the ground's page classes (`applyGround`), holds Pool's opening (the cover and the
  note gate wait for Pool's first presented frame when it opens the page) and is the bus's `scenes` destination.
- **Shared musical response** (`rust/src/expression.rs`): ordered held notes/pulses and the attack, sustain,
  phrase, energy and chord envelopes used across scenes. `src/input/rust-expression.ts` supplies frame delta and
  updates the same value object readers already hold. Rust owns these envelopes; scene-specific simulation,
  animation and GPU rendering still live in the current scene modules.
- **Render quality** (`rust/visuals/src/quality.rs`, through `src/core/scene-quality.ts` and
  `rust-scene-quality.ts`): shared Rust frame windows, refresh learning, overload thresholds and gradual recovery.
  Browser adapters supply visibility and live policy reads; renderers consume the scale. The governor learns the
  refresh from the drawn frames it is fed, so under the 60-a-second cap it judges lateness against the capped
  interval (and Garden's headroom line is 1/55 s, so a capped frame counts as headroom). Registry governors retain
  their learned state across scene eviction, and `disposeQuality()` releases them on container teardown. Garden
  owns and disposes its separate controller with its renderer. `?quality=off|auto|0.7` keeps its existing behavior.
- **Around them**: the calm notice
  for a scene that could not load or a stale release (`src/ui/scene-notice.ts`), the first-visit tour
  (`src/ui/welcome-scenes.ts`), the main loop (`src/core/frame-loop.ts`: per frame the take's scene check, Pool's
  opening, the clock, the surface size, the expression, the active scene's frame, stats, then the take copies the
  frame). The loop draws at most about 60 pictures a second: on a faster screen it measures the refresh from the
  requestAnimationFrame timestamps and draws every Nth callback (120/144 Hz every 2nd, 240 Hz every 4th), evenly, with
  dt the real time since the last drawn frame; a film's own frames always draw. A step that throws is reported once
  and the loop carries on. A scene that fails while shown is retried after 2 s, 6 s and 20 s, then waits for the player.
  The warm set is bounded on every machine: the active scene and the three most recent (Galaxy counts), or two on
  constrained machines (touch, 4 GB of memory or less, 4 processor threads or fewer). Scenes take the browser's
  default GPU (no high-performance request).

## Audio

| module | what it owns |
| --- | --- |
| `src/audio/audio-engine.ts` | the graph (buses, room, the output guard, the master), the mixer strip nodes (shape and value policy come from Rust), sample preparation, the voice API every source plays through, the taps a take records (`preMaster`, the recording input) |
| `src/audio/audio-instruments.ts` | one record per instrument (engine, bus, samples, General MIDI program, sound defaults, controls, release calibration) |
| `src/audio/audio-suite.ts`, `rhodes-voice.ts` | the synthesis of the voices; `NoteAudioSuite.trims` holds each voice's measured trim |
| `src/audio/audio-transport.ts` | stable factories/types for Rust's audio-clock queue, scheduling constants and tempo rules; `rust-transport.ts` executes host timers and callbacks |
| `src/audio/live-audio.ts` | the AudioContext and graph, mute and **hard silence** (`?mute=1`: nothing is ever connected to the speakers, whatever the Sound toggle says; `tests/audio-host.mjs` watches every connection), every voice (`voice(midi, vel, owner, at)`), the backing's and loop tracks' notes onto the transport |
| `src/audio/instruments.ts` | the required Rust selection factory; `rust-instruments.ts` executes effects from `rust/src/instrument_selection.rs`. Rust owns track selection, sound stashes, sample-request generations and deferred armed-track follow |
| `src/audio/mixer.ts`, `mixer-shape.ts` | required Rust factories; `rust-mixer.ts` executes effects from `rust/src/mixer.rs`, which owns strip layout, normalized values, gain/routing and ordered changes to `settings.mixer` and `note-mixer` events |
| `src/audio/click.ts`, `metronome.ts` | the browser click controls and voice; `rust/src/metronome.rs` owns its phase, next beat, accents and free/grid scheduling through `rust-metronome.ts` |
| `src/audio/backing.ts`, `demo-player.ts`, `midi-import.ts` | accompaniment selection/import and host loading; `rust/src/demo.rs` owns the player's score cursor, held notes, rewind and request generations through `rust-demo.ts` |
| `src/audio/pcm-recorder.ts` | the PCM tap's AudioWorklet (`note-pcm-recorder`), lossless on the audio thread |

Sound is measured, never listened to, in automation: `tests/gain-staging-run.mjs` (ceilings, loudness, the WAV equals
the monitor tap) and `tests/audio-golden.mjs` (41 rendered cases against `tests/audio-golden.json`).

The [shared renderer AudioWorklet](rust/BROWSER-AUDIO-BOUNDARY.md) executes all nine instruments and the
complete mix, with separate recording/monitor buses and observed suspension handling. Its actual browser
PCM matches native replay at six rates. The website still selects the graph above while its application
controller, readiness and recording/export integration are migrated. Separate native audio-device and
window hosts already use the shared renderer. The earlier isolated Glass worklet
and dry DSP checks remain historical evidence.

## Recording, takes and the looper

- **A take** (`src/record/recorder.ts`): MediaRecorder over the scene's canvas (Film + sound) or sound only, with the
  parallel PCM tap for WAV and DAW exports. Film is copied each frame onto one fixed-size surface (encoders corrupt
  frames when the captured canvas changes size); a take is bounded in memory and time, and stops (with its notice) when
  the scene changes renderer, the page goes to the background, graphics are lost or audio is interrupted.
- **Its MIDI log and session** (`rust/src/take_log.rs`, through `take-log.ts` and `rust-take-log.ts`): Rust owns
  ordered voice/control events, source and bend state, captured session metadata, PCM-frame alignment and pre-roll.
  The host supplies clock and metadata reads one effect at a time, preserving nested callbacks, partial failures
  and the session/scene object identities exposed to the browser. The existing Web Audio impulse measurement of
  output-chain delay remains a platform effect. Framed journal events feed the shared session/MIDI exporter.
- **The shelf** (`rust/src/take_shelf.rs`, through `takes.ts` and `rust-take-shelf.ts`): Rust owns save/retry,
  commit-before-payload-release, delete/rollback, batch-export decisions and PCM statistics. The browser keeps the
  **one mutable `Take[]`**, original media/PCM references and IndexedDB transactions (`note-library.ts`: save is
  confirmed only after commit). Its rows and players are `src/ui/takes-shelf.ts`. Terminal disposal releases owned
  operations/listeners and blocks late UI callbacks without deleting take payloads or cancelling storage work.
- **The take model** (`rust/src/take.rs`, through `note-take.ts` and `rust-take.ts`): schema-2 stored fields, legacy
  row defaults, title/file names and rate/frame precedence. Browser adapters preserve metadata identity, supply
  local date components and read PCM chunk lengths; media and PCM samples stay in their host stores.
- **Exports** (`note-export.ts`): every format is one `register()` call (the take's own file, WAV, MIDI, the session
  zip, share) over
  `note-wav.ts`, `note-session.ts`, `note-zip.ts`, `note-share.ts`; the Library's batch (`note-library-batch.ts`).
  `rust/src/session.rs` owns recorded-note routing, MIDI bytes and the DAW handoff manifest/README;
  `rust-session.ts` transfers those commands while retaining host media parts, dates and opaque metadata.
- **Setups** (`rust/src/setup.rs`, through `setup.ts` and `rust-setup.ts`): Rust owns capture,
  apply and restore sequencing; the browser retains settings, score, loop and callback objects and
  performs host effects. A restore rolls back only when apply resolves to strict `false`; host
  exceptions and rejected promises retain their original behavior. Concurrent restores preserve
  their original completion order, and explicit disposal releases pending operations without
  resuming later setup effects.
- **The looper** (`rust/src/looper.rs`: tracks, layers, takes of a cycle recording, undo history, quantize,
  regions, the cycle, the click's beats) runs through the stable `note-looper.ts` factory and `rust-looper.ts` host
  adapter. Rust owns recording, editing and beat progression; the adapter executes browser effects and maintains
  the current interface's object views. Its stored format is also Rust-owned
  (`rust/src/loop_format.rs`, through `loop-format.ts`: `sanitize`, versions 1 and 2). The browser autosave
  (`loop-autosave.ts`) handles debounced saving and restore. Its home in the core is `looper-host.ts` (made in
  main.ts's BOOT): the looper with the instrument's tracks, saved to IndexedDB after each change, restored paused,
  publishing to `session.transport` and its subscribers. **A failed save is said in words** ("Couldn't save the loop."
  / "… Storage is full." / "This loop is too long to save." / "Couldn't restore the loop."), on the Tracks band and,
  while it is closed, on the scene's status line (plan fix 3).

## The interface

- **One markup**: `index.html` holds the interface as shown. Each module fills and wires the part it owns; nothing moves
  or rebuilds another module's nodes.
- **The UI reads the store.** State is learned from `NoteStore` subscriptions (`session.panel`, `session.metronomeOn`,
  `session.scene`, `session.recordStatus`, …), never by watching another surface's DOM. Where an owner changes what
  another draws it says so directly (`display.refreshIcons()`, `NoteKnob.valueEntry(...).sync()`,
  `takesView.onRender`). Two MutationObservers remain, both a component watching its own children (`NoteUI.light`,
  `NoteUI.select`).
- **One panel system** (`rust/src/layers.rs`, exposed by `src/ui/layer.ts` and made in main.ts as the instrument's `layers`): every surface that opens over
  the instrument is a layer (the panel, the record menu, the scene tray, About, the Tracks band's menus, the take
  player, the Library's selection mode). A surface opens and closes itself and calls `layer.changed()`; the controller
  owns stack and dismissal policy; `rust-layers.ts` executes existing DOM/focus callbacks and publishes through the
  shared Store. It closes other exclusive layers quietly, gives Esc to the most recently opened one, closes those that
  dismiss on a press outside, and publishes `session.panel`.
- **The surfaces** (`src/ui/`): `field-ui.ts` (the panel: groups, tabs, opening and closing, knobs, search, selection,
  row menus) over `sound-controls.ts` (instrument and character, mute, Key & tempo, Backing; made in main.ts);
  `design-system.ts` (the record menu); `transport-ui.ts` (the Tracks band and the Display's doors and caps) over
  `note-display.ts` (the dot-matrix Display: its renderer; `display-glyphs.ts` its glyphs; `display-motion.ts` its
  animators and printing) and `note-timeline.ts` (the lanes: its view; `timeline-edit.ts` the edit model);
  `mixer-ui.ts`; `scene-shell.ts`; `session-ui.ts` (Setups); `sound-playground.ts` (Sampler, Song); `takes-shelf.ts`;
  `keyboard.ts` and `readout.ts` (made in main.ts); `release-ui.ts` (focus rings, About, the player's layer, Enter on a
  key); `note-intro.ts` (the cover's reveal). Shared: `note-ui.ts` (lights, roving focus, layers, selection, search),
  `note-knob.ts` (dials and value entry), `note-deal.ts` (the colour deal of the page load).

## The globals that remain

Declared once, in `src/globals.d.ts`, each with who needs it:

| global | set by | why it stays |
| --- | --- | --- |
| `NoteRecovery` | startup.js (classic) | armed before any module; main.ts fills its `instrument` hook (release every note, stop a take); note-intro, main, Pool and the harnesses read `active` |
| `NoteScenes` | scene-catalog.js (classic) | the inline loading line reads it during parse; node tests and the release builder run the file in `node:vm` |
| `noteIntroStarted` | index.html's first inline script | the cover holds 850 ms from it |
| `NoteInkShapes` | scenes/ink/ink-shapes.js | 1.5 MB of drawing data, a classic script Ink injects on first use |
| `__vizi` | src/app.ts, only with `?test` | the test facade |

## The test facade

With `?test` in the URL, `src/app.ts` publishes `window.__vizi` (`src/core/test-facade.ts`): the instrument's API as its
prototype (every getter live), the test readings main.ts keeps for it (`recordingState`, `metronomeState`, `preMaster`,
`audioEngine`, `releasing`, `sceneStats`, `skateStats`, `prismStats`, `inkStats`, `glStats`, `audioSuite`,
`lastTakeStats`, `sceneStatus`, `renderScale`, the Signal media calls, …) and the parts the harnesses drive (`library`,
`looper`, `looperHost`, `takes`, `bus`, `store`, `storage`, `welcome`, `shell`, `timeline`, `display`, `menus`).
**Nothing in the app reads it, and without `?test` it does not exist.** Every harness loads `index.html?mute=1&test`.
`__vizi` is the one deliberate legacy name in the code: dozens of harnesses, docs and habits use it, and no player sees
it. Everything else is named NOTE.

## Startup recovery

`startup.js` counts an error as the app's when it comes from a `data-note-script` tag (the entry, the inline scripts), a
file under `src/` that no other tag loads (every module the entry imports) or one of the four boot scenes the entry
imports (`BOOT_SCENES`, checked against src/app.ts). Galaxy's files, the module scenes loaded when shown
and anything injected or cross-origin never open it. A failed import names the file the browser answered with an error
status. A slow load offers Keep waiting.

## Release and the service worker

`node scripts/build-release.mjs --play --base=/note/ --out=<folder>` (the web) and `--desktop --base=/` (the app's front end) build Rust/WASM and the page, follows every runtime reference from its allowlist
(imports, dynamic imports, `new URL`, fetches, asset strings), stamps **one content-derived release id** on every script
and stylesheet URL (`?v=<id>`, import specifiers included), writes the release folder (the site, `manifest.json`,
`headers.json` with the CSP and its inline-script hashes) and stamps `sw.js` with the release, its precache list (the
entry pages, `src/rust-app.js`, its Rust binary and boot graph including `src/app.js`, the app scripts, styles,
the opening scene, icons) and
subresource integrity. `scripts/verify-release.mjs` rescans the package. `sw.js` makes each release atomic per page:
`?v=` requests are answered from that release's cache, a file already replaced by a later deploy is refused (the scene
notice offers Reload), a new worker waits until the old release's pages have closed. RELEASE.md has the whole
lifecycle; `tests/e2e-core.mjs --release` runs the critical path and the offline first install on a built release.
The release serves WASM as `application/wasm` and permits it with `wasm-unsafe-eval` in the generated CSP.
Frozen test references are excluded from the published allowlist.

The validated `8b5dee37f3c87cdd` package includes all thirteen Rust domains. It passed 109 regression tests, 52 native
tests, strict Clippy, 21 original fixture suites, browser/offline/export checks, active visual-response checks and
real packaged-page instrument routing/mixer/hard-mute checks. All 41 audio reference cases, gain ceilings and trusted mixer inputs pass. See mixer validation.
Ten desktop/mobile captures preserve pixels, geometry and accessibility against the twelve-domain candidate
`72d849f5ddcecbd4`. Earlier evidence remains in journal/expression validation.
Current and historical evidence are separated in `RUST-REWRITE.md`; this remains a local candidate,
not a production deployment or a finished rewrite. Native CLI usage is in [rust/NATIVE.md](rust/NATIVE.md).

## Recipes

These paths describe the browser host that exists during migration. New domain behavior belongs in the relevant
Rust system; browser files should execute platform effects or present that behavior. UI/scenes/audio recipes below
identify current integration points, not a plan to retain their TypeScript algorithms at the final architecture.

**Add a scene.** Add its catalog entry to `src/core/scene-catalog.ts` (id, name, group, poster, copy, looks, its
settings with defaults and ranges, and `module` for a module scene). Write the scene in `scenes/<id>/` as an ES module
exporting `create(host)` that returns a Scene (`frame`, `noteOn`, `setActive`, …) on the contract in
`src/core/scene-registry.ts`. Add one entry to `src/core/scenes.ts` (`sceneHost.define({id, label, …, load})`). Its
module is published and precached by following imports; tests: `tests/scene-modules.mjs`, `scene-registry.cjs`, and
`node scripts/smoke.mjs --scenes <id>`. If it reads settings, add its settings type to `AppSettings`.

**Add an instrument.** One record in `src/audio/audio-instruments.ts`, its synthesis (`audio-suite.ts` or its own
file), a measured trim in `NoteAudioSuite.trims`; then `node tests/gain-staging-run.mjs` (it must meet the ceilings)
and `node tests/gain-staging-run.mjs --golden --save` to take its golden cases (review the diff of
`tests/audio-golden.json`). The Sound panel lists it from the records; add its id to `INSTRUMENTS` in
`scripts/ui-shots.mjs` (a surface per instrument).

**Add a panel or surface.** Put its markup in `index.html` in its final form. Write `src/ui/<name>.ts` exporting a
factory (`create<Name>(options)`, options typed: the instrument's members it uses as `Pick<Instrument, …>`, the parts,
`ui`, other surfaces it needs). If it opens over the instrument, register a layer (`layers.register({...})` or
`ui.layer(...)`) and call `changed()` when it opens or closes. Import the factory in `src/app.ts` after main.js and call
it at its place in the order; give a surface made later to it as a forward link, used only from events. Add its
surface to `scripts/ui-shots.mjs`.

**Add a track feature.** Per-track state lives in the Rust looper (`rust/src/looper.rs`: one entry per track in each
per-track array, saved in `snapshot()`; `src/record/note-looper.ts` is the host-facing facade); add it to the stored format
(`rust/src/loop_format.rs`, exposed through `loop-format.ts` `sanitize`, so old loops load
and bad ones are refused) and give it an undo step if it changes notes. The interface shows `SHOWN_TRACKS` tracks
(`src/core/tracks.ts`); the band's header (`transport-ui.ts`) and the lanes (`note-timeline.ts`, edits through
`timeline-edit.ts`) follow it. Exports and the mixer already work for any count: run `tests/tracks-count.cjs`.

**Add a stored key** to `STORAGE_KEYS` in `src/core/storage.ts` (never write Web Storage directly) and regenerate
docs/data.md. **Add a window event** to `src/core/events.ts` and send it with `windowEvent()` or the emitter.
**Add a setting** to `INSTRUMENT_DEFAULTS` (or the scene's catalog entry); an old save needing a change is a new
numbered migration in `src/core/settings.ts`, never an edit of an old one.

## Checks that keep this true

`npm run test:quick` before any build goes to the owner (the page's side in Node, the sound against
`tests/fixtures/render-hashes.txt`, the engine's goldens and audio-thread safety, record / export / MIDI, songs saved
and reopened); `npm run test:full` before a merge (every test that needs no browser, once); `npm run test:browser` only
with nobody at the Mac; `npm run check` (strict TypeScript); `tests/typescript-build.mjs` (the module graph's order, the
interface's purity, the tags). docs/testing.md has the commands.
