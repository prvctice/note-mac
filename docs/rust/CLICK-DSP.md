# Isolated Rust click renderer

This is an isolated sample-renderer port, exported by `note-dsp` for native and WebAssembly proof. All 124 click PCM comparisons and eight existing-graph routing checks passed in the corrected v2 pipeline. The website still creates its click with Web Audio; no website or native device route selects this renderer.

Against the frozen Web Audio helper, maximum absolute error was `1.5655532479286194e-6` and the lowest finite signal-to-error ratio was `113.68984376058472 dB`. Native and WebAssembly output matched exactly in every case. All click resources retired, both recording taps remained exactly silent, and mute/hard-silence and monitor gain checks passed. The unchanged limits are `1e-5 / 80 dB` against Web Audio and `5e-7 / 100 dB` between native and WebAssembly. The initial five failures among 92 cases remain recorded; the correction added 32 cases and removed none. Validation record and hashes bind both runs, tested sources, native executable and WASM. The full v2 pipeline also passed 41 DSP unit tests, one allocation test, 16 prepared-event integration tests, strict Clippy and the existing Glass matrices and host checks.

The sound's reference is `src/audio/metronome.ts`, lines 55–65 at checkpoint `087499d`, frozen verbatim in `tests/reference/metronome-click.mjs`. `src/audio/click.ts` supplies the click's UI/transport behavior; it does not synthesize the sound. The existing Rust metronome cursor continues to own beat, accent and free/grid scheduling decisions.

| Click property | Existing sound |
| --- | --- |
| Waveform | Sine |
| Downbeat frequency / peak gain | 1180 Hz / 0.5 |
| Other beat frequency / peak gain | 840 Hz / 0.28 |
| Gain at requested onset | 0.0001 |
| Attack | Exponential ramp to peak at onset + 0.002 s |
| Decay | Exponential ramp to 0.0001 at onset + 0.045 s |
| Tail | Hold 0.0001 until source stop at onset + 0.060 s |
| Stereo | Mono upmixed equally, with no panner attenuation |

The separate engine click bus applies a gain of 0.5 at full click volume. Both hosts scale the monitor click and count-in by the saved percentage (25% by default, 0% for silence). That graph gain is deliberately outside the sample renderer. `audio-engine.ts` connects `metroGain` directly to `masterGain`; it bypasses the master strip, room/output guard, `preMaster` recording tap and `recordingInput`. Monitoring volume/mute still affects it. Hard silence leaves the engine output disconnected from the destination. The staged fixture feeds the candidate PCM through the actual existing `buildGraph()` and checks those paths, including a muted master strip and both take taps.

## Shared native API

`rust/dsp/src/click.rs` owns `ClickEngine<N>`, `ClickId`, `ClickParams`, `Completion` and `Error`. `start()` allocates from fixed render storage, `cancel()` is immediate gain-disconnect/source-stop silence, and `cancel_all()` ends owned clicks. Cancellation is idempotent until the completion is consumed. `process(left, right)` fills the separate monitor samples without allocating or calling hosts.

Completed entries remain owned until `pop_ended()` consumes their completion. Capacity includes these unacknowledged entries; a full engine reports an error without dropping or replacing a sound. The proof uses 64 slots as a bounded fixture capacity, not as a claim that the website's public `at()` API has a 64-click bound. A production host must size/admit independently and pair renderer identifiers with generation-safe leases. Reusing a slot must wait for its matching retirement acknowledgment.

Times passed directly to the original Web Audio helper may already be in the past. The model retains that behavior: source start and each gain automation endpoint clamp independently to the call's audio clock. Source stop retains its requested endpoint, so an expired source completes without sounding. The exponential interpolation follows the [Web Audio AudioParam definition](https://www.w3.org/TR/webaudio-1.1/#dom-audioparam-exponentialramptovalueattime), and immediate past-time source behavior follows [AudioScheduledSourceNode](https://www.w3.org/TR/webaudio-1.1/#AudioScheduledSourceNode). Those are caller-time semantics; they must not hide a command that arrived late across an asynchronous host bridge.

Source eligibility is compared in integer frames. Chromium's [source scheduler](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/webaudio/audio_scheduled_source_handler.cc) uses its [1/1024-frame rounding helper](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/platform/audio/audio_utilities.cc) before rounding upward. Its [oscillator](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/webaudio/oscillator_handler.cc) then corrects a positive fractional start offset, making effective onset the ceiling of the raw start-frame product. Source stop retains the rounded boundary. This avoids division rounding moving a frame across onset or extending the very quiet floor tail by one sample.

Two first-quantum details also affect the frozen sound. Setting [AudioParam.value](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/webaudio/audio_param.cc#L107-L117) creates a call-time automation event. When onset falls in that same quantum, the oscillator's sample-accurate path leaves its fractional phase correction at zero; later onset uses the ordinary fractional correction. Separately, a past attack can collapse the floor and peak events onto one timestamp. Chromium's [zero-duration exponential-ramp branch](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/webaudio/audio_param_handler.cc#L1753-L1772) fills any rounding-induced slot without advancing its frame cursor. The ensuing decay is then one sample behind within that quantum, and returns to its absolute time at the next quantum. The renderer preserves the browser's 128-frame compatibility grid regardless of the host's process buffer size. Captured reference samples on both sides of that boundary are native regressions.

## Staged proof boundary

The proof ABI lives inside the click module. No existing Glass ABI is changed. Its constructor fixes the sample rate and initial absolute frame, and all sample buffers are allocated once:

- `note_click_abi_version`, `note_click_new(rate, frame)`, `note_click_free(handle)`.
- `note_click_start(handle, id, at, accent)`, `note_click_cancel(handle, id)`, `note_click_cancel_all(handle)`.
- `note_click_process(handle, count)` for up to 2048 frames, plus `note_click_left`, `note_click_right`, `note_click_frame`.
- `note_click_active`, `note_click_retained`, `note_click_pop_ended`, and `note_click_ended(handle, field)` for the completion fields `id`, `frame`, and `cancelled`.

Handles are live single-owner pointers, freed exactly once. No call may overlap another call on its handle; buffer views expire on free. Return codes are 0 success, 1 invalid sample rate, 2 invalid time, 3 retained duplicate id, 4 capacity, 5 unknown id, 6 unequal channels, and 7 an oversized render block. The portable typed API does not depend on this numeric encoding.

The separate `note-click-render` binary and `tests/dsp/click-{browser.html,compare.mjs}` fixtures are active. The comparison fixture builds nothing. Root supplies `NOTE_CLICK_BINARY` and `NOTE_CLICK_WASM`; `NOTE_CLICK_ARTIFACTS` optionally preserves its trace, WAV, reference PCM and report files. The native binary accepts an explicit input trace and output WAV. It has no device output.

The corpus has 62 cases at each of 44.1 and 48 kHz: 18 baseline cases plus 44 source-boundary cases. It covers both accents, zero/fractional onsets, cancellation before/during/after sound, repeated cancellation, overlapping clicks, later construction, late endpoint behavior and reuse after completion. Boundary cases include adjacent floating-point values around integer onsets/stops, the source scheduler's half-step rounding threshold, fractional onsets before and after the creation quantum, and past starts clamped to clocks whose rate multiplication rounds above an integer. Native/WASM PCM is compared with the actual frozen helper rendered by `OfflineAudioContext`; WASM is also rendered in 128- and 17-frame blocks to check partition invariance and stable memory. Boundary cases independently require exact silence outside their permitted source frames. Gates remain max absolute error 1e-5 and at least 80 dB signal-to-error ratio against Web Audio, and 5e-7/100 dB between native and WASM. Silence cases must match exact zero. These gates are not relaxed when a case fails.

## Browser adapter design before website adoption

Website integration is still to be implemented. It must consume the same transport `at(t, accent, owner)` operation and retain owner-scoped cancellation, `onTick` scheduling, pending counts and explicit disposal from `rust-metronome.ts`. The click buffer/node connects only to the existing `clickBus()` destination. The transport callback remains responsible for the LED; renderer retirement must not introduce another tick.

The host must prepare the module and AudioWorklet before accepting clicks. Reservation stays synchronous on the control thread. Each command needs the generation token, original call clock, requested onset and delivery frame. A past requested onset at the original call uses the helper's established clamping behavior; a missed delivery deadline must be identified separately. The original direct-render proof invoked commands at the reference call frame. The isolated asynchronous route below also preserves that original endpoint plan across later delivery, and rejects a missed deadline explicitly rather than recomputing clamps at the delivery clock.

`silence()` currently disconnects the click gain, stops its oscillator and removes its pending handle synchronously. The adapter must retain that logical behavior while keeping the render lease until a matching retirement acknowledgment. `onended` remains a host lifecycle notification delivered once; it removes resources without changing beat or transport state. Quiet/dispose must cancel queued future sounds and active monitor clicks, and a stale acknowledgment must not release a replacement generation.

This foundation does not select a website backend, change tempo/tap policy, implement a native click device route, or add click audio to recordings. Those integrations need their own admission, timing and routing checks after the isolated PCM gates pass.

## Historical asynchronous checkpoint: 2867a4b

That checkpoint added `ClickEngine::start_prepared(id, params, call_frame)` and `note_click_start_prepared`. It retains the original source clamp, gain endpoints and creation-quantum phase even when delivery happens later. A call frame ahead of the renderer returns code 9. A source not already expired at its original call must arrive by its first eligible sample; later delivery returns code 8 without allocating a slot or moving onset. Already expired original calls remain silent and retain their original completion frame. Existing `start()` and the 124-case oracle/gates are unchanged. `advance_empty_to` / `note_click_advance_empty` anchors preallocated empty storage to the first actual platform pull; it rejects backward clocks and any retained resource (code 10), and does not allocate during rendering.

At that checkpoint, the `rust-click-{host,worklet}.js.pending` adapters used 64 generation-tagged render leases, 256 tracked commands and 32 outstanding requests as explicit proof bounds. They require a prepared no-import WASM module and an existing monitor destination in the same context. They do not create a speaker or take route, resume a context, select a metronome backend, or infer a capacity bound for the app. An outputless worklet sink lets monitoring-disconnected clicks finish and acknowledge retirement. A renderer clock discontinuity fails closed and frees the renderer before reporting confirmed ownership release; preserving phase/automation across real suspend/resume gaps is not implemented for clicks.

Per-click cancellation marks the logical handle synchronously and hard-zeros samples at the separately reported audio-thread application frame. This asynchronous boundary is explicit: the stage does not claim the original per-click `gain.disconnect()` happens synchronously across a message port. Whole-route `quiet()` disconnects the supplied monitor destination synchronously, then drains queued/active resources. Natural completion, cancellation and disposal release each matching generation once. Stale acknowledgments cannot release replacements; a timeout or ambiguous processor error retains ownership until a confirmed disposal or closed context. No transport/LED callbacks are moved into the renderer.

The `click-worklet-compare.mjs` fixture adds 42 actual AudioWorklet PCM cases, comparing native prepared traces, direct same-WASM output and the frozen Web Audio helper at both rates. It covers delayed delivery into the onset quantum, exact eligible frames, original creation/past/expired calls, explicit late/future rejection, overlaps, cancellation application time and generation reuse. The existing `1e-5 / 80 dB` and `5e-7 / 100 dB` limits remain unchanged. Separate checks cover bounded queue rejection, pre-render disposal, owner-scoped cancellation, quiet, natural cleanup, actual existing-graph recording exclusion/mute/gain, and a real AudioContext connected only to an outputless sink. `click-host-ownership.mjs` injects stale acknowledgments, missing disposal acknowledgments, ambiguous/confirmed terminal failure, command capacity and host cleanup errors without opening a device.

The additive native API passed the root-run 45-unit DSP suite and the unchanged 124 click PCM/eight routing baseline; the controlled click host ownership fixture passed 46 checks. Actual asynchronous AudioWorklet checks passed: 42 PCM cases, two nonzero-creation cases, 24 lifecycle and six protocol checks per sample rate, eight existing-graph routing checks, and two silent live-context cleanup runs. Two additional PCM comparisons deliberately advance an empty OfflineAudioContext to frame 4096 before constructing the route, then schedule onset at frame 8192. They require first actual render and command application at frame 4096, original clock/onset preservation, stable memory, complete retirement and parity with native, direct WASM and frozen Web Audio output. These establish nonzero initial-clock handling only; they do not establish phase preservation across a real suspension gap after a click is active. They use `NOTE_CLICK_BINARY`, `NOTE_CLICK_WASM` and optional `NOTE_CLICK_WORKLET_ARTIFACTS`; the worklet runner reads staged sources directly and builds nothing. The asynchronous validation record binds these results to source and artifacts. The 92b4bb2 checkpoint evidence remains historical proof of the earlier direct renderer. Neither stage activates the website backend.

The first browser lifecycle run exposed a fixture ordering race: offline rendering resumed before all 126 queued start/cancel messages had reached the processor. The fixture now requires receipt and exact queue counts while paused, then resumes and applies the original ownership assertions. Runtime code and sound gates were unchanged. Its failure report now persists partial progress and clock/ownership diagnostics.

That initial processor published JavaScript report objects from `process()`. Those reports were proof instrumentation, not a production callback claim. The current controller below replaces that implementation; Git retains the historical source rather than a parallel runtime path.

## Current bounded Rust command/report controller (isolated)

`click_route.rs` now owns click ingress, original-call dispatch, generation checks, fixed command/report storage, completion and quiet/fault lifecycle. The root-run native suite passed seven new tests and strict Clippy. Its proof configuration is 64 slots, 256 queued commands and 512 reports. Admission reserves one result report per command and one eventual retirement report per accepted start, plus the initial render-clock report. Unconsumed reports therefore cause explicit ingress backpressure; they cannot consume the space promised to an existing click's retirement. Native tests cover saturation with polling stopped, repeated cancels, 1,000 generation-reuse cycles, quiet before the first pull, exact PCM and clock faults. The monitored command/render/cancel/reuse/fault paths allocate and deallocate nothing.

The promoted `rust-click-{host,worklet}.js.pending` adapters move result posting out of `process()`. That callback only clears supplied output, invokes the bounded Rust renderer and copies preallocated samples. A control poll drains typed reports and creates the browser messages. A terminal render fault records fixed status and retains every resource; the later control task performs disposal before publishing ownership-release proof. The main-thread token mirror uses the shared Rust `LeasePool`. One outstanding poll and one timer are allowed while commands or leases remain in a running context. Idle routes stop polling; suspension permits at most one final drain and never resumes the context. Quiet still disconnects monitoring synchronously.

The replacement passed all 44 actual-worklet PCM/clock comparisons, 24 lifecycle and six protocol checks per sample rate, eight existing-graph routing checks and both silent live-context cleanup runs. Output was bit-identical to direct WASM and native in every PCM case. Against the frozen Web Audio helper, maximum absolute error was `1.5655532479286194e-6` and the lowest finite signal-to-error ratio was `114.00562835045721 dB`, within the unchanged gates. The original `click-worklet-compare.mjs` remains the single browser driver; temporary v2 adapter and comparison copies have been removed.

`click-host-ownership.mjs` passed 61 ownership/polling checks, including idle/suspended/disposed timers and confirmed fatal retirement during pending disposal. `click-route-callback.mjs` passed 20 checks guarding against process-time message posting, explicit typed-buffer/Error construction and WASM-memory growth, including deferred fault cleanup. `scripts/test-dsp.mjs` now includes that callback guard before the browser comparison. These guards do not establish browser hard real-time performance or internal engine allocation behavior. The complete driver passed after this promotion, including the unchanged sound corpus and prepared Glass/ticket proofs. See the current evidence. The website still does not select the Rust click route.

## Staged synchronous activation candidates

Actual application callers include a zero-lead first recording click, a 12 ms looper lead, a 10 ms grid join and a 50 ms free-metronome start. The asynchronous proof cannot establish readiness for these paths. A finite synchronous BufferSource adapter is therefore being evaluated separately, using the existing context, monitor destination, gain disconnection and source `onended` lifecycle. Neither candidate is selected by the website.

The first candidate, `click_buffer.rs` / `rust-click-buffer.js.pending`, pre-renders both oscillator and envelope. Its real immediate/short-lead starts passed, but measured suspension during audible attack/decay disproved equivalence. The retained v3 report at `/private/tmp/note-click-buffer-v3/report.json` includes a 44.1 kHz run covering attack and strong decay with maximum error `0.32746` and SNR `14.97 dB`, and a 48 kHz strong-decay run with maximum error `0.54801` and SNR `13.56 dB`. Four offline cases also retained tiny nonzero interpolation leaks outside exact source silence. The error/silence gates were unchanged; these results are failures, not activation evidence. The original candidate and reports remain available.

The separate alternative is `click_oscillator.rs` / `rust-click-oscillator.js.pending`. The shared extraction in `click.rs` gives native rendering and the browser host one typed `ClickPlan`: source frequency/start/stop plus the three gain events. The finite PCM uses the existing oscillator phase kernel without an envelope. A browser GainNode executes the Rust-authored events at their original absolute times, allowing envelope time to advance while an unpulled source cursor remains stationary. JavaScript contains no accent, level or envelope-duration policy. Browser AudioParam interpolation remains a platform operation; this is not a claim that all sample processing has moved out of Web Audio.

The alternative begins PCM at the shared kernel's first eligible frame. To avoid a negative fractional BufferSource offset, Rust selects a representable timestamp on or above that same frame and verifies the original 1/1024-frame scheduler still selects it. The adjustment is bounded to four floating-point steps; it cannot add an eligible frame, omit PCM or choose an anchor before the original call. This follows Chromium's [BufferSource negative-offset handling](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/webaudio/audio_buffer_source_handler.cc), and still requires measured first-sample and exact-silence parity. If synchronous preparation crosses an unrendered onset deadline, the host reports it explicitly. Normal zero-lead application viability must pass independently; a diagnostic rejection does not count as preserved behavior.

Root can select the alternative with `NOTE_CLICK_CANDIDATE=oscillator` for `tests/dsp/click-buffer-{ownership,compare}.mjs`; the default `buffer` retains the failed candidate. The comparison driver keeps the original 134 cases and adds 12 call-boundary/alignment cases for the alternative, then runs the same routing, 80 real immediate/short-lead starts and bounded suspension trials. Suspension acceptance requires observed missing pulls during both attack and strong decay at each rate. Source hashes, partial failures and bounded PCM chunks are retained. The initial staged adapter passed all 146 offline cases with exact outside-source silence, 80 immediate/short-lead starts, eight graph routing checks and real attack/strong-decay gap coverage at both rates. Its report is `/private/tmp/note-click-oscillator-v1/report.json` (WASM SHA-256 `2df04d5650cb6498422775d41b03526ad4096e219b63a9bf652922d7088d81e4`); the 21 ownership/failure checks and full DSP pipeline also pass. This is staged-host evidence, not website release acceptance.

## Finite candidate rejected; website activation withdrawn

The packaged experiment `4b854691f38861cc` passed ordinary application starts,
recording/export/reload and ten unchanged UI captures. The expanded emitted-host
suspension run nevertheless found a real mismatch after suspension crossed onset:
maximum error `0.030725590884685516`, SNR `38.64923065779525 dB` at 48 kHz.
The gates were unchanged. See `click-website-validation.json`.

The deterministic `click-late-first-pull.mjs` fixture constructs both sources at
identical original clocks and connects their equal routes at a later graph pull.
It does not modify the context clock. ABI2 retains the original leading silent
sample and scheduled source frame, fixing the initial 32 cases. Eight additional
same-call-quantum late-pull cases still fail (maximum error `0.08325383067131042`).
The original oscillator selects its phase using the actual first parameter pull;
precomputed PCM cannot know that future pull. This rules out activating this
finite-buffer implementation under the required equivalence contract.

The working website's bootstrap and metronome now use the established click
implementation again. Candidate adapters and gates remain staged, and exact
working-diff/emitted-source evidence is preserved outside the runtime graph at
`/private/tmp/note-finite-click-activation`. The user-facing preview and production
were never changed. The next isolated work puts the existing shared Rust renderer
on the audio thread, with bounded shared-memory command ingress and explicit
first-pull/resume handling. It must pass these counterexamples before activation.

## Isolated audio-thread phase correction

The shared click kernel now initializes phase at its actual first eligible pull,
including a pull that produces no audible samples at the end of a quantum. A
missed first pull and an already-started source therefore remain distinct. This
adds three native regressions without changing the existing PCM gates. All 57
DSP unit tests, strict Clippy, the 124-case click oracle, 44 actual-worklet click
comparisons and the full existing Glass/ownership/prepared-event pipeline pass.
See `click-first-pull-validation.json`.

This is an isolated kernel correction. The current route still needs active-voice
resume handling and bounded shared ingress, then an actual dynamic late-pull
oracle. It does not rehabilitate or activate the rejected finite-buffer adapter.

## Validated dynamic first-pull slice

The explicit `StartAtFirstPull` route operation now renders all 40 retained
late-first-pull cases against the frozen browser click at both rates and accents.
The actual AudioWorklet proof passes all 18 lifecycle checks per case, maximum
error `1.214444637298584e-6` and minimum SNR `113.34453688429002 dB`, within the
unchanged `1e-5 / 80 dB` gates. Its fixture-only barrier mirrors when the reference
graph connects and reports both processor callbacks and Rust renderer pulls;
it does not change the context clock or prove actual suspend/resume behavior.

Gain events initialize on the first relevant parameter pull. Strict prepared
sources reconstruct earlier silent parameter/empty-source state before a valid
delivery, preserving the previous deadline and PCM contract. Opcode `3` exposes
the new capability; opcode `2` remains invalid for the existing worklet protocol.
The complete prior DSP pipeline, 59 unit tests, three new native route tests,
strict Clippy and seven fixture protocol checks pass. Nine shared-wire checks
include 10,000 actual cross-thread records; that transport remains unwired.

The isolated DSP driver now includes these proofs. See
`click-dynamic-pull-validation.json`.
Active-source pause/resume, shared ingress readiness, live deadline/cancellation
behavior and full application integration remain before website activation.
