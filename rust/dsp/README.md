# Shared instrument DSP

This standalone, dependency-free Rust crate renders NOTE's **Glass, Wurlitzer, Vibraphone, Waves, Ice, Rhodes, Organ, Piano and Felt voices**.
The native app currently connects the first seven sounds; [native Organ](../native-audio/src/control/organ_host.rs) adds its track routing, key ownership, controls and stored preferences. Earlier [native Rhodes](../native-audio/src/control/rhodes_host.rs) connects its shared controller, OS entropy preparation and generation-stamped gain feedback. Ice adds its shared tape motion, deterministic strike and oversampled graph. The website still uses its established Web Audio backend;
isolated native/WASM sound comparisons do not activate a different website backend. See
[the current instrument checkpoint](../native-audio/src/control/organ_host.rs).

The [Organ audio checkpoint](../../docs/rust/ORGAN-CABINET.md) adds four registrations, percussion,
key click, foldback and prepared scanner/rotary destinations. Notes share each destination's phase
and the host's bounded key ledger supplies the percussion decision. Prepared destinations continue
through silence; the documentation records the legacy browser's dormant-graph migration difference.
Native routing, controls and settings are connected by the later Organ application checkpoint.

The [prepared sample-source component](../../docs/rust/SAMPLE-SOURCE.md) passes 204 native/WASM/browser
comparisons with zero processing allocations/frees. The complete [Piano/Felt graphs](../../docs/rust/PIANO-FELT.md)
now compose its two recorded layers, stereo filters and the shared voice controller. All 288 full-graph
comparisons pass at six rates. The [audio preparation crate](../audio-assets/README.md) now verifies
Rust FLAC decoding/resampling in 732 comparisons. The native selector remains at seven sounds while
background cache/loading, readiness and application integration are completed.

[Sample ownership and pending notes](../../docs/rust/SAMPLED-OWNERSHIP.md) now add generation-stamped
runtime PCM transfer, retained readers and deferred return. A pending Piano/Felt envelope can precede
source readiness without retiming its musical onset. The complete graph matrix now has 408 cases,
including 120 controlled pending cases. Background loading/cache policy and native selection remain work.

The current voice lowpass now uses `biquad::Biquad`, the same allocation-free mono state offered for the
remaining instrument/effect graph. `Coefficients::new` supports the six filter types used by NOTE; retuning
preserves history and `reset` clears it explicitly. The isolated scalar `note_biquad_*` ABI verifies actual WASM
execution with fixed input/output storage. All 432 native/WASM/browser filter comparisons pass at four rates,
including Ice's closing tone and its post filters. See [filter ownership and evidence](../../docs/rust/FILTERS.md).

`waveshaper` now provides prepared Ice/Rhodes curves, a shared half-band kernel and independent streaming
`Shaper2x` states. Prepare the curve/kernel before rendering and borrow them from each mono state. All 576
browser/native/actual-WASM comparisons pass, including original delay, reset and arbitrary chunk sizes; preset
curves and native/WASM PCM are byte-identical. The isolated `note_shaper_*` ABI also tests copied preparation
and stable buffers. Ice and the verified Rhodes sound graph now use this component. See
[shaper ownership and remaining composition](../../docs/rust/WAVESHAPER.md).

The shared engine owns each instrument's source slots (nine for Ice, up to eleven for Organ), decay or sustain, filters, pan, output envelope, pitch bend and note-volume smoothing. Waves uses prepared sawtooth/triangle/sine tables, original source detunes, a moving filter and adjustable attack. Suite voices retain their original release guards; Rhodes permits bends after release and keeps its own exponential envelope, FM and shared stereo modulation. The engine preserves mode cutoff, release floors, scheduled-release behavior and the shorter forced stop. It does not include the instrument bus compressor, room, mixer, master trim or output guard; those remain separate systems.

## Native API

`InstrumentEngine<const VOICES: usize>` has fixed voice capacity, prepared on the heap for larger pools and inline for the allocation-free single-voice validation probe. `prepare_ice()` prepares its immutable waveform/strike/curve resources before the callback. `command(Command)` starts a voice or applies release, stop, bend, volume and cleanup. `process(left, right)` fills caller-owned float buffers and advances the sample clock. Commands happen on that clock; a start or release can specify an exact time between samples. Voice capacity is explicit, with no implicit stealing policy. Allocation, I/O, locks and host callbacks are absent from the command/render path. The allocator regression checks mixed instruments after engine creation. The original `GlassEngine`, `GlassVoice` and `GlassParams` names remain compatibility aliases.

The native audio callback uses this API. The isolated AudioWorklet proof below wraps it for browser verification.
For the Rhodes graph, call `prepare_rhodes(uniforms)` before the sample clock starts; the input has exactly
`floor(rate * 0.06)` values in `[0, 1)`. Noise shaping, waveform/curve/kernel preparation and fixed per-slot
delay allocation happen once. Its aggregate controls require explicit cleanup. The Suite linear-envelope
effect and requested-clock stop helper refuse Rhodes; its dedicated effect bridge uses the exponential-envelope command and actual `rhodes_output_value` feedback.
The crate does not depend on the app's WASM marshaling or browser APIs. Wurlitzer/Vibraphone mode profiles,
filtering and tremolo are shared construction data. Source-ended observation, logical cleanup and render-slot
retirement remain distinct; hosts deliver a source-ended reply to the existing VoiceControl policy.

For Organ, `prepare_organ()` prepares the deterministic click and waveform bank. For the complete graph,
`prepare_organ_destinations(count)` prepares fixed cabinet capacity before voices/rendering begin.
`Command::StartOrgan` captures registration, percussion and a destination index (`None` selects dry output).
`OrganSpeed`/`OrganChorus` update existing cabinets and the settings of future destinations. These destinations
retain their clocks through silence. Organ requires explicit logical `Clean`/disconnect after source stops.
The [ownership and verification record](../../docs/rust/ORGAN-CABINET.md) describes the legacy idle difference
and the currently unsupported skipped-pull clock jump for prepared Organ graphs.

For Piano/Felt, install immutable PCM with `prepare_piano_sample(piano::Key, sample::Pcm)` before
rendering or voice admission. The bounded bank rejects duplicate keys and excess residency; it performs
no live eviction. `StartInstrument` uses the common engine and source controls. Natural completion is
separate from logical cleanup, and hosts must deliver `Clean`/disconnect. Active sampled voices reject
positive skipped-pull clock jumps. Scalar `note_piano_sample_*` functions provide copied preparation for
WASM. `tests/dsp/piano-compare.mjs` and the allocator/lifecycle tests cover this prepared-resource boundary.

`tests/dsp/modal-compare.mjs` defaults to 448 actual native/WASM/frozen-browser comparisons at 44.1/48 kHz:
48 each for Wurlitzer/Vibraphone, 62 Waves, 60 Ice, 90 Rhodes and 140 Organ. Cases include natural completion,
fractional onset, release/stop, pitch, brightness, velocity, volume, chords and instrument-specific controls.
It is included in `npm run test:dsp`; artifacts are under its `modal` subdirectory. It uses the unchanged
`1e-5` / `80 dB` gates and bounded transfers of complete PCM. The original Glass scalar WASM ABI remains;
`note_instrument_*` adds profile/start/source-state entry points on the same engine and buffers.

Waves uses the prepared `waveform` module: immutable band-limited sine/square/saw/triangle tables and source-owned
phase. Call `prepare_waveforms()` before starting the audio callback or advancing the renderer. An unprepared
Waves start fails without admitting the voice; preparation after rendering begins fails. Repeated preparation
reuses the bank. Preparation allocates; note commands and rendering do not. The native host prepares the bank
before opening the stream. Scalar WASM adds `note_instrument_prepare` and `note_instrument_start_with_attack`;
the older start export retains its default attack and Glass ABI. Actual WASM buffer pointers and memory remain
stable after preparation throughout the current comparisons. The earlier 176 native/browser primitive cases remain
documented in [the waveform checkpoint](../../docs/rust/WAVEFORMS.md).

## Isolated AudioWorklet proof

`src/audio/rust-glass-worklet.js.pending` is a test-only host for the same Rust
renderer. It is not connected to the website's instrument graph. The standalone
crate also builds a no-import `cdylib` for `wasm32-unknown-unknown`; its scalar ABI
is in `src/wasm.rs`. Each instance allocates one engine with 64 voice slots and two
stable 2,048-frame buffers. Command/render calls do not allocate, grow memory or
cross back into JavaScript. The adapter copies those buffers into the supplied
stereo worklet output, splitting blocks at exact command frames.

Prepare the module on the main thread and provide the compiled
`WebAssembly.Module` in `processorOptions.module`. The processor emits `ready`
after instance/storage preparation and `render-started` with its actual first
`currentFrame`. These are separate acknowledgments. In a running context, the
clock continues advancing while messages travel between threads: schedule with
lead time and await the `accepted` response. There is no promise that a command
posted for the current instant can reach the rendering thread in time. Late
commands are rejected, never shifted silently. An initial complete schedule can
be supplied in `processorOptions.events` for deterministic offline rendering.

Messages are `enqueue` (an `events` array), `inspect`, and `dispose`, with a
caller-chosen `token` echoed in the response. Event fields match the native
comparison trace's named event objects. The queue holds at most 1,024 events;
batch validation is atomic and equal-frame insertion order is stable. Invalid
batches produce `rejected`; engine command failures produce `command-error` and
leave other voices running. A clock discontinuity, output-layout error or WASM
failure is terminal. `dispose` frees the engine, rejects subsequent work and
acknowledges; the host then disconnects the node and closes its port.

`npm run test:dsp` now builds both native and WASM targets, retains the native comparison long enough to run this
AudioWorklet proof, and removes temporary artifacts unless `NOTE_DSP_ARTIFACTS` was supplied. All 80 worklet cases
and 19 lifecycle checks per sample rate pass. Worklet output is exact against direct same-WASM rendering; the
largest difference from the native build is below `4.5e-8` per sample. See
the worklet validation record.

The proof consumes the retained, successful native/browser comparison artifacts
so its sound cases and gates are identical. It can also be run separately:

```sh
NOTE_DSP_REFERENCE_ARTIFACTS=/path/to/native-comparison \
NOTE_DSP_WASM=/path/to/note_dsp.wasm \
node tests/dsp/glass-worklet-compare.mjs
```

It compares actual AudioWorklet samples with both the frozen browser voice and
native WAV, requires exact equality with direct calls to the same WASM module,
and checks 73/2,048-frame caller chunk invariance. Separate cases cover a node
created after the context reaches frame 4,096, commands inside render quanta,
late/invalid/overflow batches, recoverable domain errors, fixed memory, clean,
and disposal. This asynchronous host contract is deliberately not a replacement
for the website's synchronous voice handles and separate destination buses.

## Checks and offline output

From the repository root:

```sh
NOTE_DSP_ARTIFACTS=/private/tmp/note-glass-comparison npm run test:dsp
```

The comparison harness launches muted Chrome, renders the **frozen original audio-suite implementation** in a real `OfflineAudioContext` at 44.1 and 48 kHz, records actual suspension times, and gives the same command trace to the native renderer. It compares every sample without shifting time, normalizing levels or fitting parameters. Cases include attack, fractional onset, held decay, early/scheduled/late/repeated release and stop, pitch changes, velocity, brightness, panning, volume smoothing, high-note mode removal and a chord. The harness defers the voice host's wall-clock cleanup timers until rendering finishes: an offline suspension must not tear down audio early. The oracle's AudioParam automation and scheduled oscillator stops run unchanged. Both native and reference WAVs are retained for listening when an artifact directory is specified.

The unchanged verification gates are maximum absolute sample error `1e-5` and signal-to-error ratio at least `80 dB`.
All 80 actual native/browser cases passed, along with seven native behavior tests, one allocation test and strict
Clippy. See the measured evidence. The command builds in the local OS
temporary cache and prints the native executable path. The report retains per-block RMS/error and stereo power
ratios. `NOTE_DSP_CASE` selects a case substring, `NOTE_DSP_RATES` selects comma-separated rates, and
`NOTE_DSP_MEASURE_ONLY=1` collects diagnostic results without asserting equivalence. No threshold is automatically
adjusted. Silent cases must remain silent. This validates dry sound; AudioWorklet integration and a native audio
device host remain separate work.

The CLI writes a stereo, 32-bit IEEE-float WAV (including the non-PCM `fact` chunk):

```sh
# Or build directly with Cargo's ordinary local target directory:
cargo build --release --manifest-path rust/dsp/Cargo.toml --bin note-glass-render
rust/dsp/target/release/note-glass-render input.trace.txt output.wav
```

Its text input is an engineering comparison trace, **not a new saved project format**:

```text
note-glass-dsp-v1 48000 72000
0 on 1 60 0.7 0.01 0.7 1 1
8192 bend 1 1.5
32768 release 1 now
```

The header is sample rate and frame count. Each line starts with the frame when the host invokes a command, followed by its kind and voice ID. `on` then carries MIDI pitch, velocity, exact onset seconds, release setting, brightness multiplier and volume. `on:waves` selects Waves and may append attack seconds; `on:wurlitzer` and `on:vibraphone` select the other profiles. The original Glass trace remains compatible. `release` takes exact seconds or `now`; `bend` and `volume` take a value; `stop` and `clean` have no extra fields. Input parsing and file I/O are outside the sample renderer.

## Fidelity details and evidence

The source oracle is `tests/reference/audio-suite.mjs`, frozen from the current emitted implementation. Glass's lowpass `Q=.6` means **0.6 dB**, not a linear Q of .6. AudioParam values and time constants are float32, while their event times are doubles. These details materially affect the sound and are preserved. Target smoothing uses float32 recurrence and convergence at audio-timeline quantum boundaries; changing the caller's buffer size does not change samples. A retained target event continues to select audio-rate oscillator processing after its numerical value converges. A bend scheduled before an oscillator starts follows the existing browser's deferred parameter evaluation and first partial quantum. Late release retains the original voice's fade bookkeeping while separately clamping its audible automation endpoints.

The implementation follows the [Web Audio filter coefficients](https://webaudio.github.io/web-audio-api/#filters-characteristics), [AudioParam automation](https://webaudio.github.io/web-audio-api/#dom-audioparam-settargetattime) and [mono stereo-panning equations](https://webaudio.github.io/web-audio-api/#stereopanner-algorithm). Chromium's [oscillator implementation](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/oscillator_handler.cc) confirms float32 frequency increments and a double phase accumulator; its [parameter implementation](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/audio_param_handler.cc) explains deferred event clamping, target convergence and recurrence. Its interpolated periodic tables can differ slightly from the Rust engine's analytic sine. The comparison measures that difference, including any accumulated phase error. No browser source code is copied into the DSP.

[Shared bus compressor candidate](../../docs/rust/COMPRESSOR-DSP.md) adds fixed
stereo state, adaptive gain and a native/WASM/Web Audio comparison. The NOTE
profiles pass; one extreme-parameter case remains outside its numerical gate.
This module is not yet selected by either application. `npm run test:compressor`
runs its engineering gate and exposes that remaining discrepancy.

[Shared room/convolution](../../docs/rust/ROOM-DSP.md) now verifies the original
stereo impulse, normalization and zero-added-latency streaming convolution against
Web Audio at six rates. `npm run test:room` runs its isolated numerical and
allocation gates. It is not yet selected by either application.
