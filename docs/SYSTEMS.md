# System boundaries

The Mac app and the web player use the same musical rules. The plug-in has a narrower job. It processes the host's notes and audio buffers and keeps its own patch state. The toolkit exposes individual modules for other projects.

[Follow a note](architecture.md) · [Desktop diagram](ARCHITECTURE-MAP.md) · [Standalone packages](../packages/README.md)

## Systems and ownership

| System | Owns | Receives / produces | Must not own |
| --- | --- | --- | --- |
| Music | Pitch rules, note ownership and lifecycle, musical time, sequencing, tracks, instruments and DSP | Normalized input commands and clock readings; ordered musical effects and read-only state | DOM elements, GPU objects, browser timers, persistence transactions |
| Visual | Scene models, response to notes/audio analysis, simulation, camera and rendering state | Musical events, analysis frames, viewport and frame time; rendered scene and capture frame | Keyboard ownership, note scheduling, audio-device lifecycle, UI panel state |
| UI | Layout, accessible controls, focus, gestures, presentation state | Read-only application state; commands describing user intent | Tempo/loop calculations, voice ownership, note scheduling, storage formats |
| Platform | Device and OS/browser services: audio output, MIDI/input, timers, render surfaces, storage, media encoding | Typed requests and results at each system's boundary | Musical decisions, instrument-specific product policy |
| Composition | Which inputs, scenes, controls and services form an experience; startup/shutdown wiring | Concrete instances of the systems above | Copies of their internal state or rules |

Session models and versioned saved-data formats are shared Rust domain code. Platform storage executes their reads
and writes. The original frontend owns layout, controls, focus and presentation;
it retains its existing Rust helpers and does not become a second musical owner.

The visual system must not care whether a note came from a key, MIDI, backing playback or a track. Audio analysis is
a separate input with energy/time information; it does not invent pitched notes. The current external audio-pulse
path already demonstrates this distinction. UI controls address capabilities and commands rather than reaching into
a particular scene's or instrument's internals.

## Host contracts

- **Capacity.** The engine supports six tracks plus a separate drum part. Generate interface constants from Rust. The mixer sends one strip per engine track followed by the master.
- **Audio.** Prepare instruments, files and buffers outside the callback. Keep file access, graphics and UI work off the render path. See the [renderer](../rust/audio-render/README.md) and [audio control](../rust/audio-control/README.md) guides.
- **Browser.** The main thread sends commands and receives state. The [processor](../src/web/engine-processor.js) applies them through [EngineSession](../src/web/engine-session.js). The [browser bridge](../rust/browser-audio/) exposes the Rust session to WebAssembly.
- **Storage.** A Mac library is persistent. Web file sessions support explicit open and save. The [plug-in](../plugins/instrument/README.md) delegates project recall to the DAW.
- **UI.** The [kit](../src/ui/kit.ts) consumes a resolved palette. The app adapter owns page preferences. A [standalone consumer](../packages/ui/README.md) can supply a palette without opening a song.

## Verification

Run the [build checks](release/BUILD.md), then test the affected host. The [browser wire test](../tests/dsp/browser-audio-wire.mjs) compares the JavaScript layout with the compiled engine. [Web control](../tests/web/web-control.mjs) checks the mixer, recording, editing and file round trips. The [plug-in probe](../plugins/instrument/tests/HostProbe.cpp) checks host integration without a playback device.

## Migration history

<details>
<summary>Earlier ownership decisions and checkpoint notes</summary>

These records predate the current host contracts. References to unfinished work and the track counts used in these experiments are historical.

## Historical engine-foundation checkpoints

The following entries retain earlier implementation observations and artifact
identities. Their remaining-work statements are historical; use the current
desktop handoff and owner-confirmed phases for present integration status.

[Organ audio](rust/ORGAN-CABINET.md) now has shared registrations, voices, scanner/rotary destinations
and percussion key ownership. Rust owns destination clocks through silence; the verification record
distinguishes this lifetime from the old browser's dormant-graph cleanup. Native app routing and
controls are not connected yet.

[Native musical preferences](../rust/native-audio/src/control/settings_host.rs) now restore supported sound controls, count-in, tempo
and instrument selection through a shared Rust projection. The existing native autosave adapter handles both
settings and track records; filesystem work remains in bounded ordinary storage owners.


On Mac and the web, the metronome and count-in share a monitor level. The Play panel sends
`clickVolume` and reads `audio.click.volume`. NOTE saves the level as `metronomeVolume`
(0–100%, default 25%). The click starts off on launch. Changing the level leaves timing,
beat lights, song audio, recordings and exports alone.


The current local test package is `e728debe52ff029c`. Both hosts now use shared Rust note selection,
marquee, move/resize, region selection/movement/repeat, cancellation, note clipboard/commands,
authored part spans and editor transactions, alongside the music, viewport, visual, UI and session models.
[Canonical movement constraints](rust/REGION-SPANS.md) keep displayed/original timing valid across all
takes and align the part-envelope preview with commit, history and reload. See the
[current architecture map](ARCHITECTURE-MAP.md) for the broader boundaries.
[Complete part-note feedback](rust/PART-INTERIORS.md) now uses shared normalization, song reach and
document capacity for same/cross-track moves and repeated originals/copies.
[Complete part clipboard data](rust/PART-CLIPBOARD.md) retains alternatives, rests and original timing;
[shared editor commands](rust/REGION-COMMANDS.md) now own the note/region clipboard and command
planning in Rust and route region actions through native menus/keys. Shared ruler transactions
retire the browser cycle/length drag owner and connect native cycle grips and take choices. Count-in, full
musical sessions, complete website DSP, native parity and remaining UI/visual/session migration are still work.

### Historical migration snapshot: Paper checkpoint 39

The website now requires thirty-nine Rust domains at startup and in the default build: pitch, note ownership,
transport, backing-score sequencing, metronome, looper, stored-loop schema, session export, take model, take journal,
visual expression, instrument selection, mixer policy, settings schema, application store, application settings/scene
switching, MIDI import, scene catalog policy, backing selection/orchestration, Constellation note-response state,
keyboard layout, musical naming, readout/hint state, Tracks edit planning, computer-key input, click/tempo control,
Constellation orb light, live MIDI input, shared water computation, setup capture/recall, adaptive scene quality,
playing-surface input, on-screen keyboard pointer input, UI layer policy, scene lifecycle/registry, focused-key activation, take-shelf policy, recording-controller policy and Paper drawing. Migrated algorithms are frozen under `tests/reference/`
and excluded from the runtime. The catalog's parser-time metadata and default projections remain classic; five
policy methods require Rust.

At that checkpoint the accepted local package was `d45a70fcd15c8eb3`. Shared Rust owns Paper's
seeded drawing, contour/material state, phrase/drag/release behavior, stroke geometry and paint instructions.
The browser executes Canvas calls; Ink's existing timeline, morphs and renderer remain. Native callers can use
the same typed model, while native raster/window adoption remains a separate checkpoint.

It passes 197 core and 15 visual-model native tests, strict Clippy for both packages, 44 original fixture suites
and 135 serial regressions with no failures/timeouts (six skipped). Actual WASM matches 16,149 checkpoints across
13,771 musical frames, including all 16 drawing kinds and 11 line patterns; Float32 material state is exact.
All 55 paired direct-Paper/actual-Ink Canvas captures match decoded pixels exactly, independently verified.
Trusted input reached a real Paper hold and recorded a 4.096333-second stereo film; persisted and repeated exports
are byte-identical, full decode passes, and seven sampled interior frames are distinct and nonblank.
Packaged offline recording/export/reload and restored-loop playback pass. The 537-file release includes a
2,550,850-byte import-free core and 209 precache entries. See `paper-validation.json`
and the Paper system diagram.

One Film fixture initially waited for Ink's first-note readiness before playing a note; the failed run and
corrected test are retained, with no product change. Diagnostic batch durations show added adapter cost
(2,804.8 ms versus 2,561.9 ms over the fixed 1,270-frame Ink trace); this is not a browser FPS or speedup claim.
The user-facing preview remains `e86e76e93d896d37`; no push or production deployment occurred.

The preceding recording-controller checkpoint moved start/stop lifecycle, byte admission, interruption notices, frame
cadence/deduplication, fixed-surface fitting and final take metadata into Rust. Typed effects/completions make the same
policy available to native hosts; the website retains actual MediaRecorder, PCM worklet, streams, canvases,
Blobs and storage resources. Per-frame checks use scalar calls, with no JSON lifecycle request per frame.

The 38-domain package `d7dd00c35631bc80` passes 197 core and six visual-model native tests, strict Clippy,
42 original fixture suites, 73 exact recorder lifecycle/resource comparisons and 16 terminal ownership cases.
All 134 default regressions pass, with zero failures/timeouts and six skips. The 536-file release contains a
2,460,500-byte import-free core and 208 precache entries. Actual baseline/candidate UI checks preserve the
second-click scene confirmation, sound-only continuity, fixed film capture through two renderer resizes,
scene-change stop notices, original state publication order and ended media tracks. A baseline test initially
omitted the second click; that failed fixture and its correction are retained without product changes.

Packaged offline reload, a 4.98-second WAV, eight MIDI notes, identical four-entry Session ZIP re-export and
restored-loop playback pass. Garden Film + sound independently decodes to 4.0985 seconds with stereo audio,
seven distinct nonblank sampled frames and identical persisted/repeated exports. The actual resized candidate
screenshot was inspected. No new GPU equivalence, performance or native recorder acceptance is claimed.
See `recorder-validation.json`. The preview remains `e86e76e93d896d37`; no push
or production deployment occurred.

The user-facing preview remains the earlier 24-domain package `e86e76e93d896d37`, documented in
`timeline-edit-validation.json`. It is not the current accepted local package.
No push or production deployment is claimed; these website checkpoints do not activate native recording, Library or Paper rendering.
Historical visual and recording evidence remains linked from `RUST-REWRITE.md`.

### Current ownership boundaries

| Existing code | Migration boundary |
| --- | --- |
| `src/record/recorder.ts` | Rust owns lifecycle, admission, interruption and capture-frame policy. Typed asynchronous completions preserve resource ordering; browser streams, encoder, PCM worklet and fixed canvas remain host-owned. Terminal disposal retires late resources without saving a new take |
| `src/record/takes.ts` | Rust owns save/retry, commit-before-release, delete/rollback, batch-export decisions and PCM statistics. The one mutable `Take[]`, media references, storage transactions and Library effects remain host-owned; terminal disposal preserves recording payloads |
| `src/ui/layer.ts` | Rust owns stack order, coalesced changes, exclusive takeover and Escape/outside dismissal. Browser descriptors and DOM/focus effects remain in the host; panel publication goes through the existing Store. Terminal disposal releases listeners without closing surfaces |
| `src/input/key-activation.ts` | Rust owns focused-element holds, captured pitches, shared-pitch release and live release-all ordering. Browser accessibility events/focus and exact note objects remain host services; existing NoteBus remains voice authority |
| `src/input/keyboard.ts` | Rust owns held pointer pitches, same-key suppression, touch depth and ordered glissando/release. The browser retains DOM hit testing, capture, events and exact note references; explicit disposal cleans terminal ownership |
| `src/input/computer-keys.ts` | Rust owns the 18 bindings, event gates, octave requests and captured held pitches; browser and native-window adapters reuse the same model |
| `src/input/canvas-touch.ts` | Rust owns scene/toy/music arbitration, captured voices and ordered drag/bend/release; scene objects, DOM capture and listeners remain host effects |
| `src/input/midi.ts` | Rust owns parsing, sustain/wheel/channel policy, held pitches, chosen-device recovery and async generations; the browser keeps permission promises and actual port objects |
| `src/audio/click.ts` | Rust owns tap tempo, off/armed/sounding transitions and backing/loop handoff; the host performs ordered UI/session/LED effects and established Web Audio click synthesis |
| `src/record/setup.ts` | Rust owns setup capture, ordered recall and rollback decisions; existing settings, backing, instrument and looper systems remain authoritative |
| `src/core/scene-quality.ts` | Portable `note-visuals` owns refresh learning, overload windows, scale changes and recovery; the host supplies visibility/time and render callbacks |
| `scenes/systems/water.ts` | Portable `note-visuals` owns currents, waves and springs. The core provides the WASM ABI; stable browser Float32 mirrors feed existing textures and render objects |
| `scenes/constellation/orb-light.ts` | Rust owns energy ranking, colors/pulse, springs and camera fit using existing voice values. Lazy Three adapters retain vector/uniform identity and unchanged shaders |
| `src/ui/timeline-edit.ts` | Rust owns musical planning, snapping, group bounds, clips and ordered edit commands; existing Looper remains the note/undo authority |
| `src/ui/rust-timeline-notes.ts` | Shared Rust `NoteEditor` owns ordered note selection, marquee, move/resize lifecycle, preview/cancellation, note clipboard/commands and completed batches on web/native; browser retains Canvas/DOM input and remaining region/cycle gestures and region clipboard/commands. [Boundary and evidence](rust/NOTE-COMMANDS.md) |
| `src/core/music.ts` | Rust owns the single musical catalog, note/key names and chord recognition; startup installs stable metadata views before consumers |
| `src/ui/readout.ts` | Rust owns label state, 60 ms chord settling, 1.2 s silence and first-note hint policy; browser executes ordered DOM/timer/event/store effects |
| `src/core/note-normalizer.ts` | Rust pitch calculations; browser bridge measures key rectangles and preserves browser objects |
| `src/core/note-bus.ts` | Rust owns ordered pitches, owners, voice identities and lifecycle transitions; host executes effects against actual audio/scene objects |
| `src/audio/audio-transport.ts` | Rust owns event ordering, cancellation scopes and scheduling decisions; host supplies the audio clock and executes timer/audio callbacks |
| `src/audio/demo-player.ts` | Rust owns backing-score playback, beat cursors, held notes, rewind and request generations; the browser adapter executes loading, preparation, timer and note callbacks |
| `src/audio/backing.ts` | Rust owns selection, imported scores, transposition, score cache and notification policy. The existing Rust sequencer remains authoritative; the adapter supplies files, fetch, audio preparation and live callback/reference effects |
| `src/audio/metronome.ts` | Rust owns phase, next beat, accents and free/grid scheduling; the current Web Audio click voice remains a browser effect pending DSP migration |
| `src/record/loop-format.ts` | Rust validates/migrates the stored-loop schema and normalizes take groups; the adapter preserves the browser data shape |
| `src/record/note-looper.ts` | Rust owns recording, edits, undo/redo, cycle takes, quantization and beat progression; `rust-looper.ts` executes host effects and maintains the existing browser-facing views |
| `src/record/note-session.ts` | Rust owns recorded-note routing, MIDI bytes and the existing DAW handoff manifest/README; the adapter retains dates, WAV parts and opaque metadata identity |
| `src/record/note-take.ts` | Rust owns the schema-2 whitelist, legacy defaults, names and rate/frame precedence; the adapter supplies local date components and PCM chunk lengths without copying samples |
| `src/record/take-log.ts` | Rust owns ordered note/control events, source and bend state, session capture, PCM-frame alignment and pre-roll. The adapter reads clocks and host metadata, retains exposed object identity and measures the existing output-chain delay |
| `src/input/note-expression.ts` | Rust owns held note/pulse state and attack, sustain, phrase, energy and chord envelopes. The adapter supplies frame time and maintains the same value object for existing scenes |
| `src/audio/audio-engine.ts` and voices | Existing Web Audio voices and mixer nodes remain active. An isolated Rust Glass AudioWorklet passes native parity and lifecycle checks; the complete SuiteVoice bridge and real native dry-Glass device slice are verified separately; full application audio-path integration remains |
| `src/audio/instruments.ts` | Rust owns selection, per-track policy, outgoing sound stashes, sample-request status generations and deferred armed-track follow. The adapter preserves settings/looper identity and executes catalog, engine and UI effects in order |
| `src/audio/mixer.ts`, `src/audio/mixer-shape.ts` | Rust owns strip shape, value normalization, gain/routing and application change ordering. Adapters retain the existing settings object and execute audio/persistence/UI effects; actual Web Audio nodes remain in the graph |
| `rust/src/scene_registry.rs`, `src/core/scene-registry.ts` | Rust owns scene-entry lifecycle, readiness/fallback, warm retention, ordered routing, quality and capture decisions. `rust-scene-registry.ts` preserves loader/Promise, DOM/canvas and renderer effects; terminal shutdown is separate from hiding/reset |
| `scenes/`, `src/core/scene-wiring.ts` | Concrete renderers, remaining scene simulation and browser composition stay host-owned; existing visual and capture contracts are preserved |
| `src/ui/keyboard.ts` | Rust owns complete white/black key descriptors, geometry, spoken-name fields, octave limits, scale dimming and glow. The browser projects accessible DOM, preserves normalizer/held-note callbacks and formats CSS/decimal strings |
| `src/ui/`, `styles/` | Remaining UI is retained; a later Rust-driven UI must preserve responsive layout, accessibility and interaction |
| `src/core/store.ts`, `src/core/store-backend.ts` | Rust owns session defaults, comparisons, change stamps, batching and ordered subscriptions; the adapter retains live objects and executes persistence/microtask/callback effects |
| `src/core/app-settings.ts` | Rust owns instrument defaults, settings models, visual drafts and scene-switch policy; adapters retain catalog objects and execute storage/renderer/UI effects |
| `src/audio/midi-import.ts` | Rust parses Standard MIDI Files into the shared sequencer score, including bounds, tempo, sustain and track ordering; the host supplies bytes and owns the temporary request |
| `src/core/scene-catalog.ts` | Rust owns clamps, saved-look traversal, eighteen scene migrations and look/subject matching. Classic parser-time metadata, indexes and default projections remain in the browser catalog |
| `scenes/constellation/app-scene.ts` | Rust owns note-response directions, envelopes, wave parameters, ring slots and held identities. A fixed buffer updates existing uniform objects only at note/reset edges. Geometry, shader simulation, pattern/theme/gyro clocks and rendering remain in the scene host |
| `src/core/settings.ts` | Rust owns schema versions, step metadata, ordered migrations and normalization; the browser keeps object/JSON effects and scene callbacks |
| `src/core/storage.ts`, `src/record/` persistence/export adapters | Keep public data formats stable; move domain models/encoding to Rust separately from browser or native storage APIs |
| `src/rust-app.ts`, `src/app.ts`, `src/core/main.ts` | Required Rust startup followed by the current browser composition roots; factories fail if their Rust backend is missing |

This table distinguishes completed ports from remaining migration work, not a claim that every row already runs in Rust. See
`RUST-REWRITE.md` for implemented slices and their evidence.

The [native CLI integration host](rust/NATIVE.md) runs the typed sequencer, queue, bus, pitch and loop-schema APIs
without JavaScript. Its 14 complete score traces and six loop validations match the browser reference, with no
retained resources. A separate real native device host now drives the shared Glass renderer from these music
systems. A complete score and early stop pass with silent device output, independent PCM capture and full resource
drain. A native egui/wgpu audition window reuses the shared Store, expression and music systems with real keyboard/pointer input and active-close verification. Complete UI/scenes, persistent editing and the audio graph remain work; see [NATIVE.md](rust/NATIVE.md).

## Core and host contract

The Rust library exposes typed modules usable directly by a native Rust program. Its WebAssembly ABI is a host
adapter around that library. Core code must not import browser APIs or require a JavaScript runtime. The browser
adapter retains opaque handles to Web Audio voices, scene objects, callbacks and timers; those are not musical state.

For the note bus, effects execute synchronously and in order. Destinations can inspect state, call back into the bus,
or throw. Rust must release its borrows before invoking any host effect, and the adapter must apply each state
transition before the corresponding notification. A whole-operation batch of effects would change this behavior.
The host's held-note map is a compatibility view for existing scenes; it must not independently decide ownership.

For transport, the audio clock is authoritative. Host timers only wake the scheduler. Scheduled timestamps, stable
same-time ordering, voice prebuilding and cancellation scopes are domain rules. Native integration can supply its
own wake-up mechanism without changing those rules. This control-plane queue is not yet a real-time DSP callback;
the audio render path requires bounded work and no allocations, locks or host calls in that callback.

The take journal retains actual event delivery order, even when timestamps arrive out of order. It yields each
host read separately so nested callbacks and capture failures keep their established behavior. On stop, Rust moves
events onto the captured PCM clock and computes pre-roll for DAW export. The browser retains mutable session and
scene object identities; native callers use the typed journal and can feed framed events directly into the shared
session exporter. Offline measurement of compressor/output-guard delay stays with the audio host.

Visual expression is separate from scene simulation and rendering. Rust advances the five shared response values
from ordered note/pulse input and frame delta; scenes continue reading the same browser-facing value object.
Migrating these envelopes does not yet migrate any complete scene renderer.

Multiple instances must have independent state and explicit lifetimes. Temporary operations and queues must be
reclaimable. Tests must exercise disposal and nested callbacks as well as the normal play path. Browser glue should
be small enough to explain in terms of platform effects; it must not become a second engine written in TypeScript.

The separate Glass AudioWorklet proof passes 80 cases across 44.1 and 48 kHz:
its output matches direct WASM rendering exactly and the native build within `4.5e-8` per sample, with 19 lifecycle
checks per rate. That demonstrates the
isolated renderer/host boundary. It does not select Rust audio in the application, validate the complete mixer/effect
chain, or provide a native window. The later shared SuiteVoice bridge and native device slice are covered by
[the current audio boundary](rust/AUDIO-HOST.md).

## Adapting the experience later

The instrument composition connects keys/MIDI/touch to music commands, and musical effects to sound, visuals and
recording. A listening composition would connect decoded playback and its clock/analysis to the same visual and
control capabilities. Which controls it exposes is a product choice made at composition time. It should not require
visual scenes to know about a keyboard, or require duplicating the transport and music models.

Do not build a speculative plugin framework or generic message bus now. Establish the concrete interfaces needed by
the running instrument, keep domain code independent of the host, then generalize only where the second experience
demonstrates a real shared requirement.

## Acceptance for every migrated system

- Execute the original and Rust implementations on the same inputs, including timing edges, callback failures,
  reentrancy, cancellation and cleanup; compare observable events and state, not just final output.
- Keep the existing website integration tests and verify the compiled WASM implementation is actually selected.
- Exercise playing, stopping, recording, exports, reload and offline behavior in the built release.
- Compare desktop/mobile UI geometry and imagery, and exercise live scene response. Passing unit tests alone does
  not establish visual or musical parity.
- Treat saved data and export formats as compatibility contracts. Keep release build, local preview, push and
  production deployment as separate steps.
- Retire the old runtime algorithm when its replacement is integrated. Frozen test references can remain to
  detect regressions; application code must never import them or silently select them as a fallback.

## Boundaries intentionally still open

Native UI/rendering frameworks, cross-platform audio-device policy, native media encoding, distribution and updates
still need implementation choices, prototypes and acceptance criteria. The native CLI, dry-Glass audio-device slice
and bounded egui/wgpu audition window exist. A complete desktop interface, scenes, persistent editing and audible
acceptance remain future work. The shared core should make those choices replaceable without forcing the website
onto a desktop-only design.


</details>
