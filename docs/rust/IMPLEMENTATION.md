# Rust application implementation

Current desktop integration evidence: Phase 2 checkpoint.
It reuses the original frontend and native engine; older entries below remain historical.

> Scope clarification, November 3: preserve the original UI and Three.js/Canvas
> renderers with the Rust engine. The revised phases
> supersede earlier remaining-work statements requiring Rust-native UI or
> graphics. This ledger retains the historical implementation evidence.

Historical goal/authorization, October 31: a shared Rust application with website and desktop hosts, then continuous implementation.
The owner subsequently paused implementation, required phase stops, and confirmed the original frontend/visuals
with the Rust engine. Use the revised phase plan; do not resume the old continuous UI/graphics rewrite.
The listening experience still motivates reusable systems and is not a feature to build in this project.

## Completion criteria

- Rust owns music, sequencing, audio processing, mixer, editing/history and shared session models.
- The original HTML/CSS/TypeScript UI and Three.js/Canvas renderers remain product code; recreating them in Rust is not a completion requirement.
- The website and native desktop host use those systems through explicit platform contracts.
- Retire duplicated musical algorithms after their shared replacement is verified. Frozen behavioral references may remain under tests.
- The website retains its interaction, appearance, instruments, scenes, recordings, exports, saved-data compatibility
  and offline behavior. A replacement is complete only after behavioral and live verification.
- The native app is a working host for the shared systems; choosing a framework or adding an empty shell is not
  completion. Native device/rendering/UI decisions must be validated with a working slice.
- Current architecture diagrams and migration evidence stay aligned with the actual code.

## Historical system inventory

The inventory below records earlier foundation checkpoints. Counts, localhost
previews and package identities describe those observations, not a fresh check
of the current checkout. Current native work is documented in the Phase 2 handoff.

The default website installs 45 required Rust domains. The latest validated package adds the shared instrument catalog,
`6339b65011f642c7`, with bound catalog and packaged workflow evidence.
The existing `http://127.0.0.1:8803/note/?mute=1` preview still serves loop-persistence package `b8d46e6fa18d0854`
(preview evidence). Ports 8788 through 8803, production
and the user's open tab were not replaced. The new package was checked in fresh muted headless browsers.
Current evidence and the complete inventory are maintained in `RUST-REWRITE.md` and
[the architecture map](../ARCHITECTURE-MAP.md). The older per-system counts below describe their original checkpoints.

| System / boundary | Implementation | Verification / next step |
| --- | --- | --- |
| Pitch, note bus, shared transport | Rust; old algorithms moved to test fixtures | Verified in default release `5c0ee8445c8f1af9` |
| Default website entry | Rust initializes before application composition | Required Rust entry, no application fallback; release/offline/reference-exclusion checks passed |
| Instrument catalog and sound rules | Rust authors all nine records, controls/defaults/minimums, release conversions and per-voice source/read policy; native metadata and controls use the same records | 2,232 exact comparisons, three native catalog cases, six packaged workflow checks and nine trusted selections; ten UI pairs match exactly. Native DSP now supports five sounds; see Ice. [Scope and evidence](INSTRUMENT-CATALOG.md) |
| Backing score sequencing | Rust state machine + browser effect adapter | Native, differential, original fixtures and real-browser playback passed |
| Backing selection / orchestration | Rust owns chosen/imported scores, transposition, cache and notification policy; uses the existing sequencer | 721 differential checkpoints, five native fixtures and actual packaged file import/playback/retune/replacement pass |
| Metronome beat cursor | Rust + existing browser click synthesis | Reentrant cleanup and live clock/grid transitions passed; DSP migration remains separate |
| Click and tempo controls | Shared Rust state, handoff, tap history, UI/session effects and LED policy | Four native cases, 916 exact comparisons, trusted tempo/backing controls and fourteen pixel-identical UI captures pass; synthesis remains separate |
| Stored loop schema / take groups | Rust typed models, validation, normalization | Native, exact schema/serialization comparisons, persistence and reload passed |
| Looper runtime | Rust owns tracks, notes, edits, history, playback and cycle recording | 1,260 differential traces; original persistence/host fixtures and trusted browser editing passed |
| Timeline viewport/navigation | Shared typed Rust zoom, scroll, fit, follow/wrap, split and lane layout; copied read-only paint snapshot | 284 native tests, 3,618 differential checkpoints, 148 default regressions, 30 exact Canvas pairs, trusted full-app editing and Film/offline/session pass; [timeline map](TIMELINE.md), validation. Native editor presentation remains |
| Loop autosave/restore coordination | Shared Rust readiness, debounce/flush admission, restore protection and ordered write tickets; host retains actual timers, Promise queue and storage | 18 exact scenarios, 149 default regressions and eleven real IndexedDB failure/reload checks pass; [persistence architecture](LOOP-PERSISTENCE.md), validation. [Native file integration](../../rust/native-window/src/persistence.rs) now saves/restores the current loop through a background worker |
| Take metadata, MIDI and session export | Rust models and encoders; host retains media/storage references | 806 take and 1,487 session comparisons; real Session ZIP validates and re-exports identically after reload |
| Recording controller | Shared typed Rust lifecycle, byte admission, interruption and capture-frame policy; browser owns actual media resources | 197 core/6 visual native tests, 73 exact recorder comparisons, 16 terminal cases, 134 default regressions and packaged recording/export checks pass; see `recorder-validation.json` |
| Take event journal | Rust owns note/control log, session capture and PCM-clock alignment | 257 differential traces, original recording fixtures and real recording/export/reload pass |
| Audio DSP / effects | Website still uses Web Audio; native host uses the shared Glass/Wurlitzer/Vibraphone/Waves/Ice renderer and voice control | Five-instrument checkpoint: 218 dry native/actual-WASM/browser cases, 149 DSP tests and actual native Ice/Vibraphone track assignment/save/reopen/held-close pass. Original 80 Glass native/browser, 80 Worklet and 36 SuiteVoiceWorklet cases pass again. Complete effects and website timing/capacity admission remain; prior Glass bridge evidence retains its original scope |
| Shared filter kernel | Current Rust voices use the reusable mono biquad state; six types cover current instrument/mixer needs | [Filter checkpoint](FILTERS.md): 432 native/actual-WASM/browser cases across four rates, 48 sweeps, stable WASM storage, 142 DSP tests and the full DSP pipeline pass. Ice now composes these filters; full effects and website host composition remain |
| Prepared tape/tube shaping | Rust prepares the original curves and an allocation-free per-channel 2x resampler; Ice composes it; Rhodes integration remains | [Shaper checkpoint](WAVESHAPER.md): 576 browser/native/actual-WASM cases, original curve bytes, original latency, 48 resets, immutable preparation, exact chunk invariance and 146 DSP tests pass. Ice integration reruns all 576 cases and brings native availability to five sounds |
| Metronome DSP / prepared events | Isolated shared Rust click renderer, per-source output planes, fixed ownership/admission, renewing clock, graph reuse, running-bank preparation and a consumer source facade; default website remains Web Audio | Actual metronome/transport/engine trial passes nine controlled cases and 17/17 actual gates per rate; 407,808 exact background samples, old-bank clicks during preparation, scoped cancellation, quiet, recording exclusion, Sound mute/unmute and cleanup independently verified. Later warmed packaged controls pass 82 gates across five fixed cases, including actual recordings, exact ingress, stereo-silent recorder output and explicit capability/loading refusals. Cold first-input readiness, positive suspension and website activation remain open; packaged proof, consumer proof, historical index |
| Visual response | Rust owns shared musical envelopes; browser keeps the stable value object | 41,903 differential frames, scalar storage reuse and trusted-key browser response pass |
| Constellation note-response state | Shared typed Rust voice bank; fixed uniform buffer copied into existing render objects | Six native cases, 4,019 differential checkpoints, 26 exact packaged GPU-frame comparisons and actual film export pass |
| Constellation orb light | Shared typed Rust palette/tint/pattern, Float32 energy ranking, four-light colors, pulse, nod/turn springs and camera fit; consumes existing voices | 2,736 comparisons and five initialization-failure cases pass. Final orb package passes 52 exact logo/Tim GPU frames, Film export and offline/session reload. Lazy Three adapter retains object identity and unchanged shaders. See `orb-light-validation.json` |
| Paper performed drawing | Shared typed Rust contour, material, phrase/drag/release, geometry and paint plans; Canvas adapter and existing Ink composition | 15 visual-model native tests, 16,149 WASM/reference checkpoints, 55 exact Canvas pairs and actual Ink Film/export/decode pass; native raster remains separate. See `paper-validation.json` |
| Ink performance and timeline | Shared typed Rust musical response, 54-part timeline, camera, ripple/texture state and bulk analytic deformation; existing morph/Canvas host | 200 core/29 visual native tests, 2,594 differential checkpoints, 60 exact browser image pairs, real Film/export and offline/session reload pass; Ink validation and system diagram |
| Ink shape preparation | Shared typed Rust healing, width smoothing, filtering, resampling, pigment and principal-axis frames; owned native Shape/Ring values | 191 shapes, 1,727 rings and 1,880,985 exact Float32 values; 115 actual Canvas pairs, Film export and offline/session gates pass; generators and morph/rendering remain; validation |
| Ink transition compiler and retained sampler | Shared typed Rust assignment, correspondence, paired/ghost/static/scatter tracks, grouping, flow tangents and contour sampling; scene-owned retained plans and reusable output slab | 214 plans, 4,796 sampling cases, 3,448,718 exact Float32 values and 28 lifetime cases; native allocation check, 115 exact Canvas pairs and Film/offline/session gates pass. Existing compiler comparisons remain intact; validation. Material/Canvas presentation remain |
| Ink procedural generators | Shared typed Rust figure/helix/wave contours, pose/gait and face splitting; same sampler registry, scoped sources and fused static holds | 122 plans, 1,916,718 exact Float32 values, 27 source lifetime and 11 scene cases; 115 exact Canvas pairs plus Film/offline/session checks. Per-scene timelines prevent source/store coupling; validation. Material and renderer remain |
| Ink progressive reveal | Shared typed Rust stable selection, eased prefixes/closure and normalization; same source registry and borrowed compiler views with late fill/erase/Frame overlays | 645,897 exact Float32 values, 24 lifetime and six scene cases; 115 exact Canvas pairs plus Film/offline/session checks. Captured-array mutation/reassignment remains distinct; validation. Material/render planning remains |
| Ink pen and stroke projection | Shared pen mixing, reveal gate, boil/camera projection, pressure and taper; existing slab and leases preserve draw arrays and callback stages | 313,590 exact Float32 values, 53,321 scalar/Canvas comparisons with zero drift, four path reentry and ten terminal/failure cases; 142 default regressions, 115 exact image pairs and Film/offline/session pass. Cached native projection allocates no storage; fill materials and path/render planning remain; validation |
| Ink paint materials | Shared hatch/opacity, Lab/sRGB, wash/edge and hatch alpha with original alias/callback stages; same owner and fixed packet | 291 exact RGB channels and 72,980 numeric comparisons with zero drift; 143 regressions, 115 exact image pairs and Film/offline/session pass. Native material calls allocate no storage; texture/path planning remains; validation |
| Ink texture pixels | Shared tooth, grain, paper mottle and fibre RGBA kernels with exact clamped-byte conversion; same controller owns reusable output storage | 8,803,464 exact bytes across 58 images, eight callback and nine terminal cases; 144 regressions, 115 exact Canvas pairs and Film/offline/session pass. Canvas factories and procedural drawing remain host work; validation |
| Ink procedural drawing | Shared invocation-local hatch/fibre cursors, PRNG and vignette geometry; same fixed controller packet, original late DPR/style callback stages | 28 factories, 12,025,872 exact pixel bytes and 12,727 numeric comparisons with zero drift; eight callback and nine terminal cases, 145 regressions, 115 exact Canvas pairs and Film/offline/session pass. Per-frame paths and Canvas remain; validation |
| Paper-to-Ink projection | Shared stroke filtering, reference-space projection, radius conversion, wash/style and normalization in the existing retained source store; scene-owned Paper closures | 66 shapes, 72 plans, 238,614 exact Float32 values, 147 regressions, 115 exact Canvas pairs and Film/offline/session pass. Original callback captures retained; initial scope build failure corrected and preserved. Preparation allocates; validation |
| Ink staged film appearance | Shared pen-blend amount, stroke controls, exit/warp timing, tint and fade; current metadata, separate clock reads and Frame aliases remain captured at original stages | 80 stages, seven alias/clock/Frame cases and 17,221 numeric comparisons with zero drift; four reentry/seven terminal cases, 146 regressions, 115 exact Canvas pairs and Film/offline/session pass. No frame snapshot or new owner; validation |
| Scene simulation / rendering | Remaining TypeScript / existing scene renderers | Port remaining state, geometry and simulation; preserve event response and stable recording surface |
| Instrument selection | Rust owns per-track selection, sound stashes, sample-request generations and armed-track follow | 1,521 differential checkpoints; actual release audio routing and UI pass |
| Mixer models and policy | Rust owns strip shape, normalization, gain/routing and change ordering | 23,279 comparisons; 41 audio goldens, gain limits and trusted mixer controls pass; Web Audio nodes remain platform DSP |
| Settings schema / migrations | Rust owns schema versions, ordered steps, value decisions and legacy saved formats | 1,926 comparisons, six native fixtures, eager-import and actual saved-setup restoration pass |
| Application state / subscriptions | Rust owns defaults, comparisons, change stamps, batching and notification policy | 1,493 comparisons, seven native fixtures, singleton ordering, original store/UI contracts and actual packaged setup behavior pass |
| Application settings / scene switching | Rust owns defaults, settings model, saved looks and draft application | 872 comparisons, seven native fixtures and actual trusted scene/look selection, reload and musical-setting isolation pass |
| Live MIDI input | Shared Rust packet/running-status parser, wheel/pedal/control decisions, held pitches and device/reconnect generations; host retains permission, ports, DOM and timers | Six native cases, 1,483 parser cases, 16,432 wheel checks and 654 exact controller comparisons plus disposal/reentry checks pass; see `midi-input-validation.json` |
| MIDI file import | Rust parser returns the shared sequencer score | 2,100 exact comparisons, six native tests and actual file-input playback/replacement/recovery pass |
| Scene catalog policy | Rust owns clamps, saved-look traversal, ordered migrations and matching; parser-time metadata remains classic | 2,325 comparisons, six native tests and actual scene/look selection, saved reload and independent sound settings pass |
| Keyboard view model | Shared typed Rust complete layouts, geometry, spoken-name fields, octave limits, dimming and glow | Four native tests, 852 exact DOM/callback comparisons, ten exact packaged desktop/mobile UI captures and trusted input/recording/export pass |
| Musical names and catalog | Shared Rust root/scale/chord metadata, note/key names and chord recognition | Three native tests, 4,882 exact naming comparisons and live website input/exports pass |
| Readout and first-note hint | Shared typed Rust label state, settling, silence and ordered host effects | Four native tests, 1,074 exact DOM/timer/callback comparisons, original readout fixture and ten exact UI captures pass |
| Tracks edit model | Shared Rust gesture plans, clipping/snapping bounds and ordered commands; reuses Looper undo/note store | Seven native tests, 3,056 exact comparisons, original edit contract and trusted browser drag/delete/undo/cycle/zoom/playback pass |
| Computer-key input | Shared Rust key catalog, held-note state, event gates and ordered actions in both browser and native host | Six native cases, 351 exact comparisons and 19 native-window tests pass; packaged offline/export/reload and ten exact UI comparisons pass |
| Remaining UI / application models | Remaining TypeScript / DOM / CSS | Migrate the remaining models; preserve layouts, focus, gestures and accessibility |
| Native desktop host | Continuous real-device host and NOTE layout, five shared Rust instruments/Paper, shared Looper record/overdub/playback, basic two-track editor, shared viewport and current-loop file saving/restoration | 67 main window, two eight-test raster targets and 37 device tests, strict checks and actual muted Ice/Vibraphone record/playback/save/reopen pass, including held-note shutdown; current evidence and scope. Complete instrument/effects catalog, editor/UI/scenes/media, other saved data, raster fidelity, listening and full OS review remain |

## Sequence and retirement

The first recognizable NOTE presentation now uses the existing website as its visual and interaction reference,
connected to Glass and the shared Paper response. It is an initial product slice, not complete interface parity.
The plain finite audition window remains a diagnostic harness. Extend the NOTE slice through complete
music, Tracks, settings, persistence, scenes and media workflows while finishing shared audio/rendering and
remaining application migrations. See [delivery stages](../ARCHITECTURE-MAP.md#delivery-stages).

Each accepted migration removes its alternate algorithm from `src/`; test-only reference snapshots remain
outside the release allowlist. A working product workflow and visual review are required alongside relevant
system checks; additional isolated checks alone do not establish full desktop progress.

The working branch is `codex/rust-webassembly`. Source changes, a built candidate, a local preview, a commit, a push
and a production deployment are distinct states. This goal does not make a local build a production deployment.

## Earlier isolated observed-resume audio checkpoint

This section describes its original bounded checkpoint. The later continuous
future-ingress proof is linked in the current table above; each historical
record retains its own acceptance and coverage limits.

The existing Rust Click renderer now accepts bounded observations of actual suspension through the same route
owner. Nine route fixtures and two kernel cases cover exact marker/epoch matching, report capacity, retained
ownership, final automation pruning and allocation-free rendering. The complete prior DSP pipeline passes.
The raw Worklet-clock browser runs remain failures: a stale repeated frame label occurs while independently
measured native parameter time advances. The strict route stops and retains resources until confirmed disposal.
The frozen failures, PCM and clock diagnostics are bound in
`click-observed-resume-validation.json`. This is an isolated native/protocol
checkpoint, not website activation or acceptance of a live clock. A separate finite parameter-selected host
passes 43 controlled protocol checks, eleven retained PCM/lifecycle cases across two runs and both sample rates,
and two expected-expiry ownership cases. Its original matrix reports remain failed for missing coverage; one
44.1 kHz nonzero-start case independently exercises gain pruning, while 48 kHz pruning remains unobserved.
See `click-parameter-clock-validation.json`. No website activation, live
ingress or indefinite clock renewal is established.

## Current MIDI input integration

The 28th required domain routes Web MIDI events through shared Rust input policy into the existing note bus and
pitch normalizer. Rust owns held/pedalled input mappings, channel/wheel/control decisions, selected-device recovery
and connection generations; it does not create a second voice authority. Native port adapters can use the same
typed commands and effects, while actual permission requests and port/listener/timer objects remain platform
services. Native MIDI device integration is not yet part of the audition host.

The integrated suite passes 124 website regressions (zero failures/timeouts; six skipped), 134 native core tests,
strict Clippy and 32 original fixture suites. The MIDI-specific checks include 1,483 parser cases, 16,432 wheel
values and 654 exact controller comparisons plus the activity-light reentry cleanup regression.
Candidate `1a752f5513d7ec28` contains 526 verified files and a 1,880,737-byte import-free core. Its real packaged
application passes trusted MIDI controls with simulated ports: channel/running-status/sustain/bend, selection and
name reconnect, panic, real muted audio, take/MID export and clean disconnect. Offline reload, a 4.98-second WAV,
eight-note MID, verified Session ZIP with byte-identical re-export and restored loop playback also pass. Physical
MIDI hardware and real permission prompts were not exercised. See `midi-input-validation.json`.

## Previous accepted orb-light package after that preview

Candidate `894929cf87e4296b` contains 525 verified files and a 1,740,748-byte import-free core. The accepted 27th
Rust domain is Constellation's centre-light model. It consumes the existing voice bank and live theme values;
its fixed frame storage supplies energy/ranking/color, pulse, spring motion and camera-fit results to the existing
NOTE-logo/Tim renderers. Three loads with the scene through constructor injection; shaders, uniforms and camera
objects keep their existing identities. There is no second voice bank or native renderer in this slice.

Confirmed checks are 128 native core tests, strict Clippy, 2,736 orb comparisons and five construction/write-failure
regressions. The earlier package `e8bfa6def588928b` passed 52 exact GPU frames, a 4.10-second Film + sound export with
seven distinct nonblank decoded frames, and packaged offline recording/export/reload with a 4.89-second WAV and
eight MIDI notes. Only initialization cleanup changed afterward: a throwing injected vector constructor now frees
the native owner and preserves the error.

Final candidate `894929cf87e4296b` passes 123 website regressions (zero failures/timeouts; six skipped),
52 exact GPU-frame comparisons and actual 4.10-second Film + sound export with full audio/video decode.
Offline recording/export/reload also passes: 4.98-second WAV, eight MIDI notes, byte-identical Session ZIP re-export
and restored-loop playback. See `orb-light-validation.json`. The preview stays `e86e76e93d896d37`; no push or production
deployment occurred. Native-window evidence remains 19 tests and bundle `37ecb91a060d4c3a`. Remaining scene
simulation/rendering, complete desktop behavior, website DSP and recording/storage orchestration are still work.

## Historical validated click-controller checkpoint after that preview

Candidate `be82e0ac4a681fec` adds required shared Rust click/tempo policy and passes
122 regression tests, 123 native core tests, strict Clippy and 916 exact comparisons.
Trusted browser taps, free click, backing handoff, stop, armed restart and click-off
pass in the packaged app. Offline recording/export/reload passes, and fourteen
desktop/mobile captures including sounding and armed metronomes match the prior
keyboard candidate in every pixel, rectangle and accessibility field. Seven desktop
DOM snapshots differ only in hidden browser-cache storage estimates. Release
verification covers 524 files and a 1,724,074-byte import-free core. The established
Web Audio click still supplies sound; the user-facing preview and production remain
unchanged. See `click-controller-validation.json`.

## Validated computer-key checkpoint after that preview

The working tree adds the shared Rust computer-key controller to the browser and
native development host. Its six new native core cases and 351 exact event/callback
comparisons pass; the native window passes 19 tests plus fresh silent focus-loss
and close-while-held rendered-window checks. Candidate `18dce7d704949ec8` passes
121 regression tests, packaged offline boot/recording/export/reload, and ten exact
UI captures against the current preview. Release verification covers 523 files
and a 1,693,881-byte import-free core. The user-facing preview remains the Tracks
checkpoint below. See `computer-keys-validation.json`.

The finite click renderer has been withdrawn from the working website and retained
as an isolated experiment. Although ordinary starts and export checks passed,
suspension and deterministic late-first-pull cases exposed different sample phases.
The website again uses its established Web Audio click. The next renderer must run
Rust on the audio thread and pass these same cases before activation. See `click-website-validation.json`.

## Validated Tracks editing checkpoint

Local preview `http://127.0.0.1:8788/note/` serves `e86e76e93d896d37`; served HTML and WASM match the candidate bytes.

Candidate `e86e76e93d896d37` passed 120 regression tests, 113 native tests, strict Clippy and 31 original fixture suites.
Tracks editing adds 3,056 exact planning/callback/undo comparisons. Trusted browser gestures pass for track deletion,
undo, region dragging/repetition, cycle edits, zoom and playback. The packaged app passes offline recording/export/reload,
byte-identical Session ZIP re-export and restored-loop playback. Ten desktop/mobile UI captures match `873326c465a6dba4`
exactly in pixels, geometry, accessibility and DOM. Release verification covers 522 files and a 1,682,102-byte import-free WASM.
See `timeline-edit-validation.json`. Production is unchanged.

## Historical music/readout checkpoint

Candidate `873326c465a6dba4` passed 119 regression tests, 106 native tests, strict Clippy and 30 original fixture suites.
The shared naming catalog adds 4,882 exact comparisons; the readout adds 1,074 exact label/DOM/timer/callback comparisons.
Ten desktop/mobile UI captures match `16bca57a3f9c5d08` in every pixel, rectangle, accessibility field and DOM value.
The packaged app passes offline recording/export/reload, byte-identical Session ZIP re-export, saved-loop playback
and hard-mute/setup checks. Release verification covers 521 files and a 1,649,613-byte import-free WASM.
See `music-readout-validation.json`. Production is unchanged.

## Historical keyboard checkpoint

Candidate `16bca57a3f9c5d08` passes 117 regression tests, 99 native tests, strict Clippy and 29 original fixture suites.
Its 852 exact keyboard comparisons preserve DOM and callback ordering, held-note identity, nested builds and cleanup.
Ten desktop/mobile UI captures match the preceding candidate in every pixel, rectangle, accessibility field and DOM
value. The packaged app passes offline recording/export/reload, saved-loop playback and hard-mute/setup checks.
Release verification covers 519 files and the 1,611,457-byte import-free WASM.
See `keyboard-view-validation.json`.

## Historical Constellation checkpoint

Earlier local preview candidate: `5d1da4eaef2106d8`.

The twenty-domain candidate passed 116 regression tests, 95 native tests, strict Clippy and 28 original fixture
suites. Constellation's typed voice bank adds 4,019 comparisons: scalar fields and event decisions match exactly;
maximum directional error is 2.22e-16. Release verification covers 518 files and the 1,596,809-byte import-free WASM.

Twenty-six actual GPU frames match the previous candidate pixel for pixel across two viewports: note attack,
chords, release tails, dragging, shell rotation, wrapped slots and reset. Ten desktop/mobile UI captures also match
in pixels, geometry, accessibility and DOM content. The packaged app passes offline boot/reload, sound recording,
MIDI/WAV/Session ZIP export, byte-identical re-export, saved-loop playback and hard-mute/setup checks.

Actual trusted input and scene switching pass with the Rust bank. A 4.10-second Film + sound take was saved and
exported through the Library; exported bytes match stored media. Independent FFmpeg decoding verifies all 241
video frames and stereo audio; seven sampled interior frames are distinct and nonblank. Earlier film harness
failures were fixed by waiting for a hit-testable panel control and transferring diagnostic bytes in bounded chunks;
no application behavior changed for those fixes.

See `constellation-voices-validation.json`. Earlier website checkpoints remain
in `backing-validation.json`, `midi-catalog-validation.json`
and the preceding domain records. Separate audio/native milestones are in
`glass-resume-validation.json`,
`click-prepared-validation.json` and
`native-window-validation.json`. Nothing has been pushed or deployed.

See [../ARCHITECTURE-MAP.md](../ARCHITECTURE-MAP.md), [../SYSTEMS.md](../SYSTEMS.md) and
`../RUST-REWRITE.md` for diagrams, contracts and completed validation evidence.
