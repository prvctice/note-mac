# Prepared sample playback for Piano and Felt

The shared Rust DSP crate now has an immutable mono/stereo PCM resource and a
one-shot sample cursor. Native and actual WebAssembly playback pass 204 browser
comparisons at 8, 22.05, 44.1, 48, 96 and 192 kHz. This is the source component
needed by Piano and Felt; their complete voice graphs and application loading
are still being built. The native selector remains at seven instruments.

`piano::Plan` also expresses the existing nearest-minor-third root, recorded
velocity pair, blend weights, tone, level and damper envelope in Rust. Its three
unit tests check those construction decisions. It is not yet connected to the
shared instrument renderer, and the source comparisons do not establish a
complete Piano/Felt sound match.

## Resource and clock boundaries

`sample::Pcm` consumes prepared planar float buffers, checks their shape and
finite samples and offers immutable channel views. It supports mono or stereo,
8–384 kHz resources and at most eight million frames per channel. This is a
per-resource admission bound, not the application's complete cache budget.
The caller owns and retains the same PCM resource for a cursor's lifetime.
Decoding, cache changes, allocation and resource disposal remain outside playback.

`sample::Source` retains its own absolute frame clock, requested onset, grain
position, playback ratio, detune timeline, stop time and natural completion.
It fills caller-owned stereo buffers without allocation or deallocation. Mono
upmix duplicates the original channel; stereo channels retain their recordings.
Fractional starts, sample-rate ratios, linear interpolation and final-sample
extrapolation follow the browser source. Unity playback snaps the initial grain
offset to a sample. Stop rescheduling cannot revive a naturally ended source.
The browser's [buffer-source implementation](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/audio_buffer_source_handler.cc)
provides the reference scheduling, grain and interpolation rules.

Detune is evaluated once per 128-frame quantum. Current-clock target insertions
retain the last event and the new target in fixed storage; no future target
queue is implied. New events clamp at the first parameter pull, and predecessor
spans may be empty. The [browser parameter implementation](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/audio_param_handler.cc)
provides the insertion, pruning and target-evaluation rules. A 96 kHz pre-onset
retarget case exposed a missing predecessor in the first implementation. The
fix preserves both events and the multiplied-time/ceil boundary; frozen PCM
samples and completion frame now guard that regression. Existing oscillator
and Organ controllers were not changed.

`note_sample_source_*` is an isolated proof ABI with bounded upload/output storage.
Preparation copies the upload into immutable PCM once. Tests deliberately mutate
the upload afterward, reject repeated preparation and invalid commands, require
stable memory/pointers during processing, and check that all handles are freed.
This ABI does not select a website synthesis backend.

## Verification and artifacts

- **204 native/WASM/browser cases:** mono/stereo, five playback ratios, pre-roll
  offsets, fractional onset, future and repeated detune, same-frame targets,
  observed suspend boundaries, Stop extension, no revival, zero playback rate,
  offsets past the buffer, late construction and differing buffer/context rates.
  Twelve cases use the existing stereo `C4v7.flac` recording decoded by Web Audio
  at each tested rate, then give the identical PCM to all three source renderers.
  They prove playback from prepared samples; they do not prove a Rust decoder or
  decode-time sample-rate converter.
- The unchanged gates are maximum absolute error **1e-5** and SNR **80 dB**, with
  no alignment, normalization or fitting. The worst reference error is
  **9.704381227493286e-7** and minimum finite SNR is **122.30915949246734 dB**.
  Native and WASM bytes match for all 204 cases. Memory remains stable in every
  WASM processing run.
- **107 DSP library tests and 69 integration tests** pass, including all prior
  instrument/control tests and both allocator guards. The new sample-source
  guard measures zero allocations and frees while processing stereo PCM,
  changing detune targets, stopping and reaching natural completion.
  Formatting and strict all-target DSP lint checks pass.
- The native audio consumer still passes **63 unit tests and three callback
  tests**, including Organ, Rhodes and click. No new GUI/device session, native
  bundle, website package or deployment was needed or produced for this isolated
  source component. Other instrument browser comparison suites were not rerun.

`artifacts/sample-source-matrix-v3` retains the accepted inputs, traces and three
PCM outputs. The validation receipt binds the
sources, binaries and reports. The standard `npm run test:dsp` now builds the
source example and runs this comparison alongside the existing DSP gates.
The new runner also passes with disposable outputs outside the checkout and
removes its own temporary input directory.

Earlier probe/matrix reports remain retained. The first matrix lost its DevTools
connection while returning a large decoded recording in one message. Bounded
transfers corrected that test-harness problem. The next matrix exposed the
96 kHz target defect and failed its sound gate; its failed vectors are archived
without changing the thresholds. Superseded generated PCM is hashed, checked for
finite samples, archived and verified before deleting those copies.

## Later composition and remaining integration

The later [Piano/Felt graph checkpoint](PIANO-FELT.md) combines these sources with
their two-layer gain sum, stereo tone/body filters and the shared voice
lifecycle/envelope/volume controller. Its separate 288-case matrix accepts that
prepared-resource composition.
Prepared-resource identity, ownership across render leases, bounded cache/loading,
retry/cancellation and readiness must be connected to both hosts. The existing
64-entry/192 MiB decoded-cache policy and held-source ownership need explicit
shared treatment. The later [audio asset checkpoint](AUDIO-ASSETS.md) verifies
Rust decoding and decode-time resampling for all 120 recordings at six rates;
application loading and decoder activation remain work.

Full native selection, saved settings, two-track editing/playback, website
activation, listening and performance remain application acceptance work.
The complete shared Rust rewrite remains active.
