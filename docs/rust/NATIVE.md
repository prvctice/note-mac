# Native integration hosts

The current product host is Tauri with the original frontend and native Rust
music services. Phase 1 is accepted; the Phase 2 handoff
documents native two-track save/reopen, editing, controls and queue-pressure checks.
The egui window below is a retained diagnostic harness. Its interface and renderer
recreation are no longer the product plan.

## Historical integration checkpoints

Latest: [native Tracks](NATIVE-TRACKS.md) now records, overdubs and plays the shared Looper, with two-track
controls, undo/redo, repeat and the shared timeline viewport. Backing and loop cancellation keep their owners
separate. This development preview is session only; native persistence, full editing and remaining product
workflows remain ahead. The final combined silent window/device scenario and independent PCM/cleanup checks pass.

The window host now has a first native NOTE interface slice: the existing casing,
scene opening, control rail and keyboard connected to Glass and the shared Paper response. It is a partial
product interface; complete Ink, instruments/effects, Tracks, persistence, media and native presentation remain.

The continuous-session foundation supplies no-argument launch, replayable
backing, Stop that keeps keyboard/device ownership alive, bounded diagnostics and explicit Sound control.
The earlier plain preview was an integration harness. The existing website remains the visual and interaction reference.

NOTE now has three validated native integration hosts. `note-native` drives shared music systems with a simulated clock and writes deterministic event traces or validated loops. `note-native-audio` drives those same systems through a real device callback and the shared Rust Glass renderer. `note-native-window` adds a real Rust window, pointer/keyboard input, shared Store state and expression feedback. These are development integration slices; the complete website interface, scene rendering, instrument graph, persistent editing and distributable desktop packaging remain work toward the finished app.

The website remains the user-facing app. The native audio slice is isolated from its production audio path. Device verification sends silence by default while independently capturing the rendered music; audible playback requires explicit `--audible` opt-in.

```mermaid
flowchart LR
  Score[Score JSON] --> Core[Shared Rust sequencer, transport and note bus]
  Sim[Simulated clock] --> Core
  DeviceClock[Native device frame clock] --> Core
  Core --> Trace[Deterministic JSON trace host]
  Core --> Voice[Shared logical voice controller]
  Voice --> Queue[Bounded generation-safe commands]
  Lease[Render-slot lease pool] --> Queue
  Queue --> DSP[Shared Glass sample renderer]
  DSP --> Capture[Independent dry WAV capture]
  DSP --> Gate[Silent device gate / explicit audible opt-in]
  Gate --> Device[CPAL device stream]
  DSP -->|matching retirement acknowledgments| Lease
  Loop[Stored loop JSON] --> Schema[Shared Rust loop schema]
  Schema --> Clean[Validated v2 JSON or null]
```

## Deterministic trace host

The executable drives `note_core::demo::Sequencer` through its typed commands and yielded actions. It supplies a deterministic clock, executes timer requests, and hands notes to `TransportQueue`. Due callbacks enter `NoteBus`, which owns voice allocation and release decisions. Pitch functions supply the existing demo velocity and note-position rules. There is no second score iterator or note-ownership implementation in the executable.

This trace host records voice handles and lifecycle effects; it does not synthesize sound. Every completed run checks that timers, queued callbacks, held voices, allocated handles and lights are released. Its simulated clock advances immediately, so a two-minute piece does not require two minutes of wall time.

## Build and run

Build the native executable separately from the website's WASM library:

```sh
cargo build --manifest-path rust/Cargo.toml --bin note-native
rust/target/debug/note-native render-events --score demos/invention.json --out /tmp/note-invention-trace.json
rust/target/debug/note-native validate-loop --input /tmp/my-loop.json --out /tmp/my-loop-validated.json
```

`rust/src/bin/note-native.rs` is active. Native compilation, strict Clippy with `--all-targets`, and the native/browser parity fixture passed. The fixture completed 14 full score traces and 6 stored-loop cases with zero retained resources; its log is `rust-native-parity.log`.

Both commands require an explicit output path. They read the requested input file and write only the requested output file; they do not create parent directories or choose an autosave location. Invalid input syntax, invalid score events and missing options return an error before writing output. Input and output must be different paths.

`render-events` accepts the shipped score format: a positive finite `bpm`, optional `meter` and `loopBeats`, and nonempty `events` containing `[beat, on, midi, velocity]`. Events must be in beat order; `on` is 0 or 1, MIDI is an integer from 0 through 127, and velocity is from 0 through 1. It plays the score once, including final held-note releases. Output contains:

- `notes`: sequencer effects, their exact scheduled times and the clock time when issued.
- `voices`: effects actually delivered through the transport and note bus, with voice identities and delivery times.
- `states`: loading, playing, progress and finished publications.
- `cleanup`: final playback/disposal states and resource counts, including matching allocated/released voice totals.

`validate-loop` uses `note_core::loop_format::sanitize` with the website's two-track format. A valid v1 or v2 input produces the normalized v2 document, including repaired IDs and take groups. A parseable but invalid stored loop produces JSON `null`. The native JSON reader uses valid Unicode strings; JavaScript-only values such as isolated UTF-16 surrogate units are not a native interchange format.

## Browser/native parity

```sh
node tests/rust-native.mjs
# To use a binary built in another target directory:
NOTE_NATIVE_BIN=/absolute/path/to/note-native node tests/rust-native.mjs
```

The fixture executes every score in the website's backing catalog and additional retrigger, simultaneous-note, voice-cap and held-final-note cases. It compares complete native traces with the frozen browser sequencer, transport and note bus, using the same deterministic host clock. It also compares stored-loop normalization and checks that CLI failures leave output files untouched. The fixture never compiles a binary itself.

The standard `npm test` command builds the native executable before running this fixture. `npm run test:rust` also builds and verifies it. `node scripts/build-rust.mjs --native` builds both targets without running tests; the website's WASM build explicitly compiles only the library.

The JavaScript build driver stores compiler output in a checkout-specific directory under the operating system's
temporary directory and prints the native executable path. `CARGO_TARGET_DIR` overrides that location; the parity
fixture uses the same setting. Direct `cargo` commands above retain Cargo's usual `rust/target` default. This
separation keeps disposable build output off the removable source drive: repeated builds on this checkout's exFAT
volume produced zero-filled cached WASM files. The browser asset is still validated before copying into
`assets/wasm/note_core.wasm`; an invalid compiler artifact stops the build.

Passing these checks proves portable music-system integration and deterministic host cleanup. The separate native audio host below verifies the real callback boundary, and the audition window adds bounded live interaction. The complete native UI, additional instruments, full mix/effects graph, MIDI devices and desktop packaging remain later work.

The music/application state belongs on the host's control thread. Several shared state machines use `Rc<RefCell>`
and allocate; they are not `Send`/`Sync` real-time audio callback state. A desktop host must deliver their scheduled
effects to the bounded sample renderer through an explicit audio-thread boundary. The trace CLI's clock loop does not
validate that boundary; the isolated audio host uses the bounded boundary below. Likewise, the native take and session APIs supply metadata, frame rules, MIDI and handoff
documents; the host still supplies recorded PCM, media encoding, storage and devices.


## Native device and PCM capture

The isolated crate at [rust/native-audio](../../rust/native-audio/README.md) uses CPAL for the device and bounded rtrb queues between the control and audio threads. Only the shared `Sequencer` iterates a performance. The host executes `TransportQueue`, `NoteBus` and `VoiceControl` effects, while `GlassProfile` and authoritative per-mode render commands supply the instrument behavior. Application state never runs in the audio callback.

Logical cleanup follows wall-clock timers independently of the audio frame clock. Render slots have generation-safe leases; a matching renderer acknowledgment releases the lease. Late starts are rejected and reported, preserving the requested onset and envelope instead of silently moving the note. Normal completion drains all owners before dropping the stream; device failure is explicitly reported and tears down resources after the renderer owner is destroyed.

```sh
npm run test:native-audio
```

This portable command checks formatting, runs eleven native fixtures, runs strict Clippy and builds the native audio executable. It does not open a device. Compiler artifacts use `nativeAudioTarget`/`nativeAudioExecutable` from `scripts/rust-target.mjs`; `CARGO_TARGET_DIR` still overrides the base directory.

The first real device checks passed at 48 kHz through the MacBook Pro Speakers stream, with zero nonzero samples sent to the device. The complete Aquarium run captured 1,502,720 stereo frames with 48 allocated, logically ended and renderer-retired voices; all 528 render commands were acknowledged. The explicit 0.3-second stop captured 18,944 frames with one fully released voice and 16 acknowledged commands. Both drained their tails and ended with zero retained resources, deadline misses, callback faults or forced lease teardown.

These captures were independently checked by `native-device-report.mjs`: valid RIFF/fmt/fact/data chunks, finite stereo float samples, matching byte fingerprints/peak/RMS and a silent final tail. Complete score emission order and scheduled times matched the frozen browser sequencer; the stop run matched its ordered prefix and executed shared stop envelopes. The device validation record binds the source and artifact hashes. See also the finite report, stop report and native test/Clippy log.

This is rendered PCM captured before the device gate, not a speaker loopback recording or an audible listening review. The [crate guide](../../rust/native-audio/README.md) includes explicit silent device commands, artifact verification commands, bounds and lifecycle limits. Device runs require explicit capture/report paths and reject existing output files. The verifier only reads existing artifacts; it never opens a device or builds a binary.

## Ordered native visual events — checkpoint B1

The current audition host copies typed events at the actual shared NoteBus destination call. It retains raw
VoiceOn/VoiceOff identities and the resolved LightOn/LightOff/Move events used by website scenes. This preserves
a complete short tap between UI frames and avoids retriggering a visual merely because a second voice joins an
already-lit pitch. Source audio-frame and most recent control-wall timestamps remain unchanged during delivery;
they are observations, not promised audio onset times.

A bounded 4,096-event ordinary-thread queue connects the control owner to the GUI. The audio callback is unchanged.
The GUI drains each event into bounded receipt telemetry. The optional B3 Paper view below now consumes the same
events; default rings, controls and keyboard remain available. Overflow/disconnection retains the first undelivered edge, finishes
the entered bus transition and reaches the existing safe terminal path. A queue failure never proves audio voice
retirement. After the worker joins, any final queue tail is counted separately from GUI-delivered events.

```mermaid
flowchart LR
    BUS["Shared Rust NoteBus"] -->|actual ordered calls| SOURCE["Voice + resolved light events"]
    SOURCE -->|bounded ordinary-thread queue| GUI["Native UI event drain"]
    GUI --> RECEIPTS["Bounded receipts · sequence · original clocks"]
    GUI -->|optional --paper| PAPER["Shared Paper model + native raster texture"]
    BUS --> AUDIO["Existing VoiceControl + device renderer"]
```

B1 passes 18 device-library and 32 window tests, strict Clippy and both release builds. Five actual silent native
window scenarios preserve audio/input/cleanup checks and reconcile every published edge: Keyboard 20, FocusLoss 8,
CloseHeld 4, Stop 12 and Complete 192. All reached the GUI before it ended in these runs; post-window tail counts
are zero. Controlled tests separately cover retained final tails, short taps, overlapping owners, ordering faults,
queue overflow, consumer closure and cleanup. B1 itself did not claim rendered Paper or actual OS-input acceptance.

The B1 development bundle is `artifacts/native-window/bundles/dd155e844b93f5a2/NOTE Audition.app`.
See `native-visual-events-validation.json` for exact sources, binaries, reports and WAVs. Overall native app
acceptance remains incomplete; the newer shared keyboard's manual OS/visual review is still pending after the
locked-Mac attempt. B1 does not change that earlier result.

## Native audition window

The separate headless Paper raster checkpoint replays 42 accepted browser
captures through the shared Rust model and tiny-skia. All model/script states
match, but **0/42 are pixel-exact**. See the measured raster outcome
and bound evidence; that fidelity result is unchanged.

The optional `--paper` B3 window now presents the shared model with one reusable native raster texture.
It passes 48 unique window tests (64 executions across the three binaries), 18 audio tests, strict Clippy,
both release builds and four actual silent native-window cases. The existing no-Paper keyboard still passes;
Paper's short tap, repeated notes, resize, focus loss, held close, backing/Stop and injected visual failure
pass independent event, PCM and ownership checks. Pixel fidelity, actual OS review and performance remain
separate. See the B3 diagram/outcome and
exact evidence.

The unchanged B3 binary additionally completes the full Aquarium score with all 192 events delivered after
its 64-entry diagnostic prefix fills, and clean model/texture/audio release. The
full-score supplement preserves the original B3 evidence and its limits.
The B3 development bundle is `artifacts/native-window/bundles/b5a42b2dc3db03a1/NOTE Audition.app`;
explicit score/capture/report arguments are still required, with silent output by default.

The current candidate replaces the eight pads with a playable native white/black
keyboard using the accepted `keyboard_view`, `keyboard_input` and `pitch` models.
The shared computer-key model remains authoritative for bindings, captured held
pitches and octave changes. Native input combines computer/pointer ownership
before the existing NoteBus Player source; pointer depth is normalized once and
preserved by the same Glass voice/renderer path.

The host consumes visible input after egui allocates the current keyboard, then
applies Play/Stop actions. Hidden/minimized release is independent of drawing and
ignored hidden presses do not populate repeat history. Close retains the existing
bounded device drain and control-thread join. The native OS adapter exposes one
mouse contact; physical multitouch is not established.

The preceding shared-keyboard candidate passes 11 native-audio and 28 window tests, strict Clippy and both
release builds. Five real rendered-window/silent-device cases pass with independent
WAV and ownership verification: shared keyboard overlap/glissando/depth, focus
loss, held close, Stop, and complete Aquarium. The complete score retires all 48
voices and acknowledges all 528 commands. These cases inject egui input. Manual OS input, resize and visual review was
blocked by the locked Mac; no interactions or screenshot were captured, so overall
acceptance remains pending. See
`native-keyboard-validation.json`.

The current development bundle is
`artifacts/native-window/bundles/fa14298d2c26241f/NOTE Audition.app`.
This native-host adoption changes no website package, preview, domain count or
production deployment. It is still the finite audition host, with no finished
desktop persistence/settings UI or signed distribution.

### Earlier shared computer-key checkpoint

The prior 19-test window checkpoint introduced shared computer-key policy while
retaining fixed C4–C5 pointer pads. Its bundle
`artifacts/native-window/bundles/37ecb91a060d4c3a/NOTE Audition.app` passed injected
focus-loss and held-close checks. Those results and the older actual OS captures
are historical evidence for their exact binaries. See
`computer-keys-validation.json`.

### Earlier shared naming checkpoint


The shared naming follow-through uses `note_core::music::sounding_name` in the audition readout. The native host now
retains held pitches in strike order, so two notes name the last one struck and chords use the same recognition as
the website. Ten native-audio and ten window tests, strict Clippy and both release builds pass. The added integration
case enters notes through the real Host and drains the renderer after stop; it opens no device. This checkpoint does
not add the website readout's settle/silence timing to the native window.

A rebuilt development bundle is at `artifacts/native-window/bundles/cfc747bc1afbc662/NOTE Audition.app`.
Its executable hash matches the verified build. The earlier OS/window captures below remain historical evidence;
this new binary has not received a fresh live window/device pass. See `native-music-validation.json`.

The [native window crate](../../rust/native-window/README.md) uses egui/wgpu with no webview. Its main thread translates the shared keyboard controller, pointer controls, Play and Stop into bounded commands. A separate control thread owns the existing Rust Store, Sequencer, TransportQueue, NoteBus, Expression and VoiceControl. The same `DeviceSession` library now serves both the window and audio CLI. UI redraw never advances the audio clock.

```mermaid
flowchart TD
  Input[OS keyboard and pointer] --> Models[Shared Rust keyboard layout, pointer and computer-key models]
  Models --> Window[Native egui/wgpu window]
  Window -->|normalized notes and bounded commands| Control[Control thread: shared Rust systems]
  Control -->|owned state and expression snapshots| Window
  Control -->|bounded render commands| Device[CPAL callback: shared Glass DSP]
  Device -->|clock and retirement acknowledgments| Control
  Device --> Capture[Independent float WAV capture]
  Device --> Gate[Silent output by default]
  Close[Window close or emergency stop] --> Control
  Control -->|drain, drop device, join| Exit[Close window and write report]
```

The earlier native-window checkpoint passed ten window tests and nine device-library tests with strict Clippy and release builds. Five rendered-window fixtures covered full playback, Stop, close while held, focus loss and an injected device error. Separate OS input runs, with no QA event substitution, verify pointer/keyboard notes, Play/Stop, focus-change delivery with continued backing playback, active-window close and repeated relaunch. The active close drained all six voices and acknowledged all 76 commands; normal Stop drained all 30 voices and 345 commands. All device output remained silent, while independent captures contain finite stereo music.

The extracted CLI was rechecked independently: the complete score captured 1,502,720 stereo frames with 48 fully retired voices and 528 acknowledged commands; the explicit stop captured 18,944 frames with one voice and 16 commands. Both match the frozen browser sequencer and retain no resources. See `native-window-validation.json` for exact sources, binary hashes, reports and limitations.

This is a bounded audition interface, not the finished NOTE desktop UI. Held-player-note focus loss and close-while-held have injected-fixture evidence; those exact real-OS combinations, minimize/restore and resizing still need independent review. Full visual parity, multi-session editing, MIDI devices, the rest of the audio graph and audible listening remain outstanding. The local macOS `.app` bundle is a development wrapper that requires explicit capture arguments, not a signed distribution.

The later one-shot Paper precision experiment remains rejected: three
primitive cases improve, two are unchanged and five regress on at least one fixed metric. The native paint
source remains unchanged. All original references, failed comparisons and the isolated candidate are retained.
