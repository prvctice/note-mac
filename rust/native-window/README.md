# Native window host

**Current role: native engine test harness.** The owner-confirmed product
approach reuses the original UI and Three.js/Canvas scenes in a desktop webview,
connected to this Rust engine. See the revised phases.
The UI-port notes below are historical checkpoints, not the next product work.

The historical original UI port was the earlier direction. The
Instrument page now follows the original layout, controls, type and icon assets,
while retaining the Rust engine. The original Display port
adds the authored rail layout/assets, separate tempo/note fields, click control,
and fixed native hit areas. Current development bundle: `f38b33a569e0c8b6`.
Full UI/scene parity remains unfinished. `--interactive --silent --qa sound-port`
checks native Piano/Felt selection, typed Reverb entry and capture at 1440 × 900.

[Native MIDI export](../native-audio/src/bounce/midi.rs) adds **Tracks → Export MIDI…**
with the macOS Save dialog. Its preceding development bundle was `ef8e61048df4f838`.
Its actual native record/edit/save/reopen/export workflow and fresh Piano/Felt checks
are retained in `artifacts/native-export-v1/`. Full native parity remains unfinished.

[Native Piano and Felt](../native-audio/src/control/piano_host.rs) adds all nine sounds,
background sample workers and bundled recordings. The preceding development bundle
was `0d94230833a66638`, including [shared voice-session ownership](../../docs/rust/VOICE-SESSION.md)
and the latest Piano/Felt filter-tail fixes, with [shared mixer/room/master processing](../../docs/rust/NATIVE-MIXER.md) and [native mixer controls and saved values](../native-audio/src/control/mixer_host.rs). Use `--interactive --silent --qa piano|felt` with an isolated
`--data-dir`, then `piano-restore|felt-restore` to reopen; verify saved reports/WAVs
with `verify-piano-workflow.mjs`. Sound starts off in ordinary launches.

Use `--interactive --silent --qa mixer --data-dir <isolated-directory>` and then
`mixer-restore` for the mixer widget/save/reopen workflow, with explicit new capture,
report and screenshot paths. `verify-mixer-workflow.mjs` reads those artifacts.
[Live RMS/peak meters](../../docs/rust/METERS.md) now follow the original analyzer window.
The website still uses Web Audio synthesis. The production callback now lives in
the [shared real-time renderer](../../docs/rust/SHARED-RENDERER.md); native audio
supplies the device and OS adapters. Its native/WebAssembly verification module
is separate from website backend activation.

Native note editing adds shared Rust selection, preview and gesture
transactions: timing/pitch movement, right-edge resizing, Shift multiselection and batch history.
`--interactive --silent --qa notes --data-dir <directory>` exercises record/edit/undo/cancel/save;
`--qa notes-restore` with that directory reopens and plays it. Use explicit new report/capture/screenshot
paths and `verify-note-edit.mjs`. [Shared marquee selection](../../docs/rust/MARQUEE.md) now adds cross-lane
boxes, Shift-add and cancellation. Notes QA captures the live selection frame alongside the final frame:
`--screenshot notes.rgba` also writes `notes-marquee.rgba`, with dimensions in the report. Both paths are
preflighted and use create-new writes. That checkpoint used development bundle `dc588858515912c7`.

[Shared note commands](../../docs/rust/NOTE-COMMANDS.md) add the Tracks edit menu, copy/paste,
duplicate, Select All and arrow/octave nudges. `--interactive --silent --qa commands --data-dir
<directory>` verifies the normal widgets and command path; use `verify-note-commands.mjs` with
its report/WAV. A fresh command/restore pair passes with exactly two player-note pairs, saved-byte
identity and no retained owners. That checkpoint's development bundle is `c9f6d4308b66f733`.

The ruler/take checkpoint has development bundle `628faead20994407`.
Cycle grips and locate use the shared Rust editor; take badges route revision-checked choices from the
Looper snapshot. Its widget workflow records three passes, chooses alternatives while a live note
stays held, and reloads the saved document. A separate hard-muted real-window Restore/GPU check
passes and was inspected. Count-in and full native parity remain unfinished.

The earlier [shared region command checkpoint](../../docs/rust/REGION-COMMANDS.md) has development
bundle `0d12bfd1b989d05e`. The Rust editor owns the note/region clipboard and command plans;
the Tracks menu and keys execute region actions through revision-checked control replies.
Its 85 window tests include whole-folder empty paste, duplicate, split and stale copy replies
at both widget sizes. This adds no new device/listening or full-app parity claim.

The earlier [complete-part clipboard foundation](../../docs/rust/PART-CLIPBOARD.md) has development
bundle `84153b204968a820`. Shared model/native control tests retain all alternatives and raw
timing through folder copy/duplicate/paste, history and save admission. Native region clipboard
and take menus still need wiring; this adds no device-run or full-app parity claim.

The preceding [part-interior checkpoint](../../docs/rust/PART-INTERIORS.md) has local development
bundle `eb618ba1c4722c6f`: cross-track and repeat-note feedback uses shared Rust projection,
including original notes and take-group capacity. Its 83 window tests include both-size
committed-geometry/history checks. This checkpoint adds no device run or full-app parity claim.

[Shared region gestures](../../docs/rust/REGION-GESTURES.md) add region bodies, selection,
move/repeat previews and typed Looper transactions. `--qa regions` records and edits two parts;
`--qa regions-restore` with the same isolated data directory verifies that arrangement, playback,
audition and close while held. Use new explicit report/capture/screenshot paths and
`verify-region-edit.mjs` / `verify-region-restore.mjs`. That checkpoint's development bundle is
`74eef2db72b396be`, with [authored part boundaries and canonical limits](../../docs/rust/REGION-SPANS.md).
It preserves rests and spans through editing/history/reopen, and the native widgets use the
same displayed/original-timing limits for active and inactive takes. `6e7058a66cd2fcdc` is
the preceding device checkpoint. [Shared quantized interior-note previews](../../docs/rust/REGION-NOTE-PREVIEWS.md) now have a newer
local development bundle, `4de833ff0c9e66a3`, verified through widget/control tests and release build
without a new device run. Cross-track/repeat interiors, region commands/takes,
physical MIDI, meter controls and complete native recording workflows remain work.

Per-track Quantize now uses the shared Looper's Off/1/4/1/8/1/16
commands and original timing/history. `--interactive --silent --qa quantize --data-dir <directory>`
records two parts and exercises the menus; `--qa quantize-restore` with that directory verifies Off,
undo and playback after reopening. Use new report/capture/screenshot paths and reconcile them with
`verify-quantize.mjs`. Its historical development bundle is `4ee3a471bda0a819`.

The shared first-record target fix keeps the earlier part on its
original track without rewinding. `--interactive --silent --qa target-switch --data-dir <directory>`
exercises the held-key switch and undo/redo; `--qa target-restore` with the same directory reopens it.
Use explicit new report/capture/screenshot paths. `verify-track-target.mjs` reconciles the actual device
captures and audio-clock placement; all broader Tracks/editor requirements remain separately tracked.

Instrument names, descriptions, minimum attacks and control declarations now come from the
[shared Rust instrument catalog](../../docs/rust/INSTRUMENT-CATALOG.md). The current native renderer supports all nine sounds. The individual instrument
checkpoints below retain their original scope and evidence.

Current: [native Organ](../native-audio/src/control/organ_host.rs) adds shared destination cabinets, percussion/key ownership,
Registration/Chorus/Rotary controls and saved Organ preferences. `--interactive --silent --qa organ --data-dir
<isolated-directory>` records and plays two track sounds; `--qa organ-restore` reopens them. Use new
report/capture/screenshot paths and `verify-organ-workflow.mjs`. The fixture turns count-in off through
the real control and plays through a full cycle. Hard-muted device output is separate from listening QA.

Earlier: [native musical preferences](../native-audio/src/control/settings_host.rs) save count-in, tempo, selected instrument
and supported sound controls beside the existing loop. Both stores use the same Rust admission/order policy and
ordinary file-worker implementation, with independent record locks and shutdown. `--no-save` disables both.

The native count-in and metronome use the shared Rust controller, cursor, and DSP.
Sessions default to a one-bar count-in. Short recording fixtures use zero bars.
[Audio preferences](../native-audio/src/control/settings_host.rs) save the count-in and
metronome volume. The default level is 25%. At 100%, the click matches its previous level.
The metronome and device monitoring start off. The click enters the monitor path after
the recording tap, so it stays out of recordings and note visuals.

Earlier: [native Rhodes](../native-audio/src/control/rhodes_host.rs) extends shared selection to Glass, Wurlitzer,
Vibraphone, Waves, Ice and Rhodes. Shared authored defaults, per-track assignments and armed-track follow are reused.
Waves exposes Attack; Ice and Rhodes expose Release/Tone/Level. The later preferences checkpoint persists the supported sound controls; loop instrument IDs
continue to persist. `--qa rhodes` exercises selection, Release, two-track recording/playback and held-note closure;
`--qa rhodes-restore --data-dir <directory>` reopens the fixture. `verify-instrument-workflow.mjs` checks both modes; the earlier struck-source checker is retained.
The earlier `ice` / `ice-restore`, `waves` / `wave-restore` and struck-source modes remain available.
The GarageBand track workflow checks remain a separate product acceptance gate.

[Native loop saving and restoration](src/persistence.rs) adds autosave to
[native Tracks and loop transport](../../docs/rust/NATIVE-TRACKS.md), which connect the shared Looper to
record/overdub, play/pause/repeat, two-track controls, history, the live time readout and shared viewport.
The score's Play/Stop are in Play. An ordinary launch saves its current loop under
`~/Library/Application Support/NOTE Native Preview/current-loop.json` on macOS and restores it paused next time.
Use `--no-save` for an in-memory session or `--data-dir <directory>` for a separate store. QA modes disable storage
unless a directory is explicit; `--interactive --silent --qa restore --data-dir <directory>` tests a previously
saved three-note Tracks fixture. Audio shutdown remains independent of the joined background file worker.
Development device checks can use `--interactive --silent --qa tracks` with explicit report/capture outputs.

Current: no arguments open the first native NOTE interface slice, with Sound off and no diagnostic file writes.
The score can replay after completion; Stop retains keyboard input and the device. Ordinary sessions retain only a
bounded PCM tail and diagnostic traces. `--silent` locks monitoring off; explicit capture remains finite.
The new presentation uses NOTE's casing, scene opening, control rail and keyboard, connected to six shared Rust instruments and the
shared Paper response. See the native interface milestone,
continuous-session foundation and [delivery stages](../../docs/ARCHITECTURE-MAP.md#delivery-stages). The finite audition history below retains
its original scope and single-use behavior.

This isolated executable opens a real Rust window and uses NOTE's shared music
systems and native CPAL boundary. It is the first window/control integration,
not the finished desktop app and not a replacement for the website. The website
and its appearance are unchanged.

The main thread owns egui/wgpu and converts pointer/key input to bounded commands.
A separate ordinary control thread constructs the shared Store, Sequencer,
TransportQueue, NoteBus, Expression and VoiceControl. It pumps every 2 ms. The
existing device callback receives fixed queue entries and remains free of locks,
allocations, UI calls and file operations. Window refresh/minimization never
advances the music clock. There is one score iterator and one shared instrument renderer.

The window has Play/Stop, a playable white/black keyboard from the shared Rust layout and pointer-input models, the shared 18-key computer-key catalog with Z/X octave changes, shared expression
feedback, actual captured-PCM level, and shared Store state. The limited palette
comes from `styles/instrument-tokens.css`; this proof does not establish complete
website/native visual parity. Focus loss releases player notes while the score
continues. Key-repeat cannot retrigger a held note.

### Historical finite-audition behavior

The following describes the original finite audition checkpoint. The current
interactive app has reusable playback, autosave, nine sounds and the shared
mixer/room/master graph described above; the old device-gain description below
is historical.

Audio output is **silent by default**. `--audible` is an explicit opt-in at the
existing 0.2 device gain. Dry PCM is captured independently in both modes. Each
session is finite (45 seconds by default, 5–300 allowed), with two seconds reserved
for shutdown. There is no unbounded PCM accumulation or automatic speaker test.
Play is single-use within this bounded session. Close/relaunch starts another
independent session; persistent multi-session editing is future app work.

Close first cancels window termination, stops admission and sequencing, releases
voices, and waits for logical timers plus generation-matching render retirement.
Only after stream destruction and confirmed zero ownership does the window close.
The input queue has an independent atomic shutdown lane: it never silently drops
an Off command and leaves a note held. Drain failure is bounded and reported;
device destruction precedes forced lease cleanup. A control-thread join timeout
reports ownership as unconfirmed rather than claiming successful cleanup.

The native audio CLI now imports the same `DeviceSession` library; its command
line, WAV format and device report schema remain intact. Its original tests are
retained, with additional player/focus/terminal-input cases. No DSP implementation
was copied into this crate.

The current readout uses the shared Rust musical naming catalog. The device host keeps held pitches in strike order,
so note/chord names match the website's naming rules. The naming checkpoint
passes native tests, strict Clippy and release builds; no new live window/device acceptance is claimed for that build.
The website readout's settling/silence controller has not yet been adopted by this development UI.

## Ordered native visual events — checkpoint B1

The current audition host copies typed events at the actual shared NoteBus destination call. It retains raw
VoiceOn/VoiceOff identities and the resolved LightOn/LightOff/Move events used by website scenes. This preserves
a complete short tap between UI frames and avoids retriggering a visual merely because a second voice joins an
already-lit pitch. Source audio-frame and most recent control-wall timestamps remain unchanged during delivery;
they are observations, not promised audio onset times.

A bounded 4,096-event ordinary-thread queue connects the control owner to the GUI. The audio callback is unchanged.
The GUI drains each event into bounded receipt telemetry. The optional B3 Paper view below consumes those same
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

## Optional shared Paper view — checkpoint B3

Pass `--paper` to use the shared Rust Paper model inside the existing 150-point visual rectangle.
The host preserves every resolved note edge, waits for actual layout before positional input and reuses
one egui texture across resizing. Default invocation retains the existing rings. Output stays silent unless
`--audible` is explicitly supplied.

Eighteen audio and 48 unique window tests pass, with strict Clippy and both release builds. Four actual
native-window cases pass independent verification: default keyboard, Paper tap/retrigger/resize/focus/close,
score/Stop and an injected visual failure. Both normal and error paths release model, texture and audio
ownership. These are injected egui events in a real window, not manual OS review. The existing exact-raster
failures remain unchanged. See the B3 outcome and diagram
and validation record.

The same binary also passes the full-score supplement:
192/192 events delivered through song completion after the 64-entry diagnostic prefix fills, with clean model,
texture and audio disposal. Verify that capture with `node tests/native/paper-complete.mjs <report> <wav> [score]`.

The B3 development bundle is `artifacts/native-window/bundles/b5a42b2dc3db03a1/NOTE Audition.app`.
It still requires explicit score/capture/report paths; distributable desktop packaging remains work.
Read-only artifact verification is available through `node tests/native/paper-window.mjs <report> <wav> [score]`.

## Earlier shared playable keyboard checkpoint

The additive `paper-raster` binary is a headless comparison tool. Its 42 captures
match browser model/script state but fail the frozen exact-pixel criterion.
It measures raster fidelity separately from the optional B3 presentation. See the
raster outcome and
validation record.
The package's `default-run` still selects `note-native-window`;
use `--bin paper-raster` to select the measurement tool explicitly.

The native keyboard now uses `keyboard_view`, `keyboard_input` and `pitch` from
the same core as the website. Rust owns the range, geometry, captured pitches,
same-key suppression and off-before-on glissando. The native adapter combines
computer and pointer ownership before the existing Player bus source, preserving
a held pitch until its last owner releases. Pointer depth reaches Glass as a
normalized strike; computer keys retain their existing velocity.

Visible input runs against the keyboard rectangle egui allocates for that frame,
then Play/Stop actions run. Octave changes reproject hit testing within the same
input batch. Hidden/minimized input releases player ownership without a paint;
ignored hidden presses cannot enter repeat history or replay on return. The
current OS adapter exposes one mouse contact; native multitouch is not claimed.

That shared-keyboard candidate passes 11 native-audio and 28 window tests, strict Clippy and both
release builds. Five real rendered-window/device cases pass with silent output:
keyboard overlap/glissando/depth, focus loss, close while held, Stop and complete
Aquarium. Their independently verified captures contain real finite stereo PCM
and zero retained owners. The keyboard case binds five UI strikes to actual bus
and renderer receipts; full Aquarium retires 48 voices and acknowledges all 528
commands. These five cases inject egui events. Manual OS input, resize and visual review was blocked by the locked Mac; no
manual interactions or screenshot were captured. Overall acceptance remains
pending in `native-keyboard-validation.json`.

The development bundle is
`artifacts/native-window/bundles/fa14298d2c26241f/NOTE Audition.app`.
This host adoption adds no application domain and changes no website package,
preview, audio graph or deployment. Complete desktop UI, persistence, settings,
MIDI devices and audible listening remain separate work.

## Earlier shared computer-key input checkpoint

The native host now drives `note_core::computer_keys` directly. Rust owns the same
bindings, modifier/repeat gates and captured pitches used by the website migration.
At that checkpoint, the native adapter combined keyboard and pointer ownership
before sending Player commands, with pointer pads fixed at C4–C5. Focus loss releases musical ownership
and resets repeat history, so an off-window missed key-up cannot swallow the next
new press. Native logical/physical key delivery remains a platform boundary; this
is not a claim that OS repeat flags always survive blur and focus.

Nineteen window tests, strict Clippy and the release build pass. Two fresh rendered
window/device checks pass for focus loss and close while held, with silent output
and independently verified zero retained owners. Those checks inject egui events;
real OS keyboard acceptance is separate. The development bundle is
`artifacts/native-window/bundles/37ecb91a060d4c3a/NOTE Audition.app`.
See `computer-keys-validation.json`.

## Build and validation

The earlier window checkpoint passed ten unit tests, strict Clippy, a release build and five
rendered-window/device scenarios: complete score, Stop, close while held, focus
loss and an injected device fault. Each capture is independently verified. Real
OS input separately exercised pointer notes, held keyboard notes, Play/Stop,
focus change during the score, active-window close and repeated relaunch. These
checks use the same binary with no QA input substitution. See the
validation record for exact
source hashes, captures and remaining acceptance limits.

`npm run test:native-window` runs format, unit, strict Clippy and release-build
checks serially without opening a window or device. It uses the repository's
external Cargo target-directory policy. Set `BIN` to the printed
`note-native-window` executable; every capture/report path must be an explicit
new file in an existing directory.

```sh
npm run test:native-audio
npm run test:native-window

"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/keyboard.wav --report artifacts/native-window/keyboard.json --max-seconds 45 --qa keyboard
"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/complete.wav --report artifacts/native-window/complete.json --max-seconds 45 --qa complete
"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/stop.wav --report artifacts/native-window/stop.json --max-seconds 45 --qa stop
"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/close-held.wav --report artifacts/native-window/close-held.json --max-seconds 45 --qa close-held
"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/focus-loss.wav --report artifacts/native-window/focus-loss.json --max-seconds 45 --qa focus-loss
"$BIN" --score rust/native-window/fixtures/aquarium.json --capture artifacts/native-window/device-error.wav --report artifacts/native-window/device-error.json --max-seconds 45 --qa device-error
node rust/native-window/verify.mjs artifacts/native-window/complete.json artifacts/native-window/complete.wav rust/native-window/fixtures/aquarium.json
```

Run the read-only verifier for each report/WAV pair and the score. The Keyboard case binds ordered UI strikes to actual bus and renderer receipts;
Complete/Stop compare score emissions against the frozen browser sequencer; input-only modes
assert that no score ran. Re-run the original native
audio tests and its complete-score/device report verifier after the extraction.

QA injects key, repeat, pointer and focus events into egui's raw-input path in an
actual rendered native window. While `--qa` is active, its simulated focus state
persists independently of OS focus, including on a locked Mac; the report records
both the simulated boundary and observed OS focus counts. The QA fixture also
replaces OS interaction events and reports how many it suppressed, retaining
viewport lifecycle events, geometry and clocks. Ordinary window mode leaves OS
input unchanged. Close uses the real viewport close request. The
error mode injects a callback fault into the existing failure signal; it is not
evidence of a physically unplugged device. An expected device-error fixture exits
successfully only when its failure and ownership checks pass, while the device
report itself still says `success: false`.

Real OS review confirmed input, expression/PCM feedback, focus-change delivery,
score continuation and active close/reopen. Held-player-note focus loss and
close-while-held are covered by injected fixtures; those precise OS combinations,
minimize/restore and resize still need independent acceptance evidence. Internal
input injection alone does not establish those OS behaviors, complete visual
parity, or audible listening quality. The 64-voice
renderer rejects exhausted admission explicitly; this proof does not infer
universal capacity from held/tail limits.

`node scripts/package-native-window.mjs` assembles a local macOS development
bundle from the verified executable, under a directory named for its binary
hash. It neither builds nor launches the app. Launch its executable with explicit
score/capture/report arguments as above. This is not a signed installer or a
finished double-click desktop product.

## Dependency and lifecycle references

- [eframe 0.37.0](https://docs.rs/eframe/latest/eframe/) supplies native windows,
  wgpu rendering and a potential future web frontend; no webview is involved.
- [Release manifest](https://github.com/emilk/egui/blob/0.37.0/Cargo.toml) requires
  Rust 1.95. Root confirmed the current 1.99.1 toolchain before staging.
- [App lifecycle](https://docs.rs/eframe/latest/eframe/trait.App.html) documents
  `ui`, `logic`, `raw_input_hook`, and `CancelClose`. The UI thread does not serve
  as a music timer.
- [Raw input](https://docs.rs/egui/latest/egui/struct.RawInput.html) and
  [input events](https://docs.rs/egui/latest/egui/enum.Event.html) define the native
  keyboard, pointer and focus boundary used by the fixtures.
