# Prepared Rust tape and tube shaping

This document records primitive checkpoint `71212ff`: immutable Ice/Rhodes curves and a streaming 2x
oversampler, before voice composition. The later Ice checkpoint integrates it, optimizes
the filter loop and reruns the complete matrix. Native now supports five sounds; Rhodes remains work.

```mermaid
flowchart TB
    PREP["Prepare once before rendering<br/>Immutable curve · half-band kernels"]
    INPUT["Mono float32 samples"] --> UP["2x interpolation<br/>Delayed even samples · interpolated odd samples"]
    UP --> CURVE["Curve lookup<br/>Clamped float32 index · linear interpolation"]
    CURVE --> DOWN["2x decimation<br/>Odd-sample filter · delayed even samples"]
    DOWN --> OUTPUT["Mono float32 samples<br/>Original 128-frame processing delay"]
    PREP --> UP
    PREP --> CURVE
    PREP --> DOWN
    STATE["Independent state per voice/channel<br/>History · reset · caller-owned clock"] --> UP
    STATE --> DOWN
    OUTPUT -.-> ICE["Next: complete Ice voice"]
    OUTPUT -.-> RHODES["Later: complete Rhodes voice"]
```

`Curve` owns immutable float32 samples; `Kernel2x` owns the prepared interpolation/decimation coefficients.
Many `Shaper2x` states can borrow those same objects without sharing channel history. Processing and reset
allocate nothing, perform no I/O/locking/callbacks, and own no audio clock. The unoversampled path uses the
same curve lookup directly. Arbitrary caller buffer boundaries cannot change the output.

The [Web Audio interface](https://webaudio.github.io/web-audio-api/#WaveShaperNode) specifies linear curve lookup
and resample/shape/resample ordering, while leaving the resampling filters implementation-defined. The Rust
implementation independently constructs Blackman-windowed half-band kernels matching the observed conventions
of the installed browser's [128-tap upsampler](https://chromium.googlesource.com/chromium/src/+/156.0.8078.80/third_party/blink/renderer/platform/audio/up_sampler.cc)
and [decimator](https://chromium.googlesource.com/chromium/src/+/156.0.8078.80/third_party/blink/renderer/platform/audio/down_sampler.cc).
Coefficients and history samples are float32; dot products accumulate in doubles. Curve indexing/interpolation
retains the original float32 operation boundaries. No PCM is shifted to hide filter latency.

The 2x path retains 128 base-rate frames of group delay and at most 256 frames of finite resampler history.
A curve whose zero input produces nonzero output continues producing DC after that history drains. Reset clears
the histories and retains the prepared curve/kernels. The component leaves source activation, scheduling,
release/cleanup, shared modulation and mix routing to the existing engine/host.

## Verification

- The browser oracle instantiates the unchanged original Ice/Rhodes voices in a bounded offline context and
  captures each actual shaping curve. It then renders an isolated real browser WaveShaper with that curve.
  The new Rhodes reference matches the unchanged base TypeScript's emitted JavaScript byte for byte; the
  earlier frozen suite remains unchanged. No shaping equation is reimplemented in the browser oracle.
- Native and actual WASM prepare both authored curves byte for byte: 2,048 tape samples and 2,049 Rhodes
  samples. Four additional generic curves test even/odd lookup, saturation and a biased zero-input response.
- 576 native/actual-WASM/browser cases pass at 24, 44.1, 48 and 96 kHz, with unoversampled/2x modes. Inputs
  cover positive/negative impulses, amplitude sweeps, silence, DC, seeded noise, over-range clipping, low/high
  tones, late bursts, source-array mutation after preparation and 48 actual suspended-context reset cases.
- The original gates remain maximum error `1e-5` and minimum SNR `80 dB`, with original sample positions and
  levels. Worst browser comparison error is `9.537e-7`; minimum finite SNR is `135.60 dB`. Native and WASM
  output files are byte-identical in every case. Mixed `1/73/2048/17/128/511`-frame chunks and fixed 2,048-frame
  chunks produce identical actual WASM samples. Processing leaves prepared memory and all buffer pointers stable.
- The scalar proof ABI refuses unprepared rendering, invalid curve/mode construction and oversized requests.
  Preparation copies upload storage; changing that storage later cannot change the prepared curve. Presets use
  the actual Rust preparation functions. Native tests verify these boundaries and independent channel state.
- The complete regular DSP pipeline passes with 146 native tests, the enhanced mixed allocation check, strict
  Clippy, formatting and release builds. Existing 80 Glass, 80 actual Worklet, 36 SuiteVoiceWorklet, 158 instrument,
  176 oscillator and 432 filter cases pass, along with the existing click/ownership/prepared-source/ticket/pending/
  first-pull checks. The new 576-case matrix is included in `npm run test:dsp`.

A warm native microprobe at 48 kHz rendered 12,000 samples per state after 1,024 warm-up samples.
The isolated oversampler used approximately 1.1% of one core at one voice and 33.3% at 64 voices in
that run. This measures neither the full Ice graph nor callback deadlines, cold start or WASM cost;
the composed voice still needs a real load test before native admission. The probe source and results
are retained with the validation evidence. No filter optimization was needed for this preparation step.

Both the preliminary 24 impulse cases and the full matrix passed on their first runs. Pinned primary-source
files retain their original headers in the evidence directory. One initial source-download read timed out;
the missing file was retrieved while successful downloads were retained.

## Remaining integration at this primitive checkpoint

At this original checkpoint, Ice still needed its deterministic strike/sample playback, shared tape-modulation clock, full nine-source voice,
gain/filter automation and composition with the existing voice authority, cleanup and native controls. Rhodes
still needs its own complete source and motion graph. Neither sound becomes native-selectable at this checkpoint.

The website's selected Web Audio backend, validated package `6339b65011f642c7`, existing preview ports and user's
tab are unchanged. This establishes primitive sound/lifetime evidence on the installed macOS browser; it does not
establish full voice/effects, audible listening, performance, cross-browser/OS equivalence, complete desktop
interaction or website Rust synthesis activation. No native window or new native device session was launched.
Nothing was pushed or deployed.

Bound validation · [Shared filters](FILTERS.md) · [Audio host map](AUDIO-HOST.md)
