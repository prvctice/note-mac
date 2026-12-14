# Shared fourfold output guard

Rust now provides the authored master safety curve and a streaming 4x waveshaper.
The original 8193-point curve is unity through magnitude 0.7 and has the same
smooth 0.19 knee above it. Curve lookup still clamps outside its input domain;
this is the website's existing behavior, not a newly designed hard limiter.
Neither application selects this new master processor yet.

`Curve::output_guard()` prepares the immutable curve. `Shaper4x` applies two 2x
interpolation stages, applies the curve once to the four resulting samples,
then applies two decimation stages. Both stages borrow the existing prepared
Blackman half-band kernels but retain independent histories. Channel states can
share the curve/kernels without sharing audio history. The established 2x
instrument processor and its sample arithmetic are unchanged.

The outer filters contribute 128 base-rate frames of delay and the inner pair
contributes another 64, preserving the browser's **192-frame group delay**.
The finite input-history bound is **384 base-rate frames**. The original guard
maps zero to zero, so it drains to exact silence; generic biased curves can
continue generating DC and do not have that silence guarantee. Processing and
reset allocate/free nothing and preserve prepared storage. Final destruction and
preparation remain outside audio rendering.

## Verification

`artifacts/output-guard-gate-v1/comparison/report.json` accepts **252** actual
stereo Web Audio/native/actual-WASM comparisons: the authored guard, identity and
biased curves; 14 fixtures; 8, 22.05, 44.1, 48, 96 and 192 kHz. Fixtures cover
positive/negative impulses, level sweeps, silence, DC, noise, over-range input,
low/high tones, late bursts, reset, source-curve mutation, and isolated left/right
signals. The oracle obtains the guard curve by calling the frozen original
`NoteAudioSuite.outputGuard`, rather than reproducing its equation in the test.

All 8193 authored curve points match byte for byte in native, WASM and browser.
Native/WASM output PCM is byte-identical throughout this matrix. Maximum browser
error is `0.0000006258487701416016`, and minimum finite SNR is
`133.35406493262863 dB`. Gates remain maximum error `0.00001`, minimum SNR 80 dB
and native/WASM difference `0.000001`. No delay alignment, gain fitting or
comparison-time normalization is applied. The real browser is the installed
macOS Chrome 156.0.8078.80; other browser/OS implementations remain separate work.

Every case also passes with independent mixed host chunks and fixed 2048-frame
chunks. Silent opposite channels remain silent, full zero-centered tails drain,
and resets preserve channel independence. WASM has no imports, prepared memory
and scratch pointers remain fixed, and all proof handles return to zero. Maximum
observed post-preparation WASM memory in this primitive matrix is 1,310,720 bytes;
that is not a full application memory bound.

The existing **576** unoversampled/2x comparisons also pass through the extended
proof host, with unchanged maximum error `0.00000095367431640625` and minimum
finite SNR `135.60220899895435 dB`. All **207** DSP tests pass (123 library and 84
integration), strict lint passes, and audio-assets/native-audio/native-window
consumer checks pass. The mixed render allocation guard now exercises two 4x
states and reset with zero allocations/frees in debug and release. These are
numerical/lifecycle checks, not device performance or audible listening acceptance.

`npm run test:output-guard` runs the isolated module gate; the guard comparison
also joins `npm run test:dsp`. `NOTE_GUARD_RATES`/`NOTE_GUARD_CASE` select diagnoses;
`NOTE_GUARD_ARTIFACTS` retains evidence. `NOTE_GUARD_NATIVE`/`NOTE_GUARD_WASM` select
frozen binaries. Successful default gate runs remove temporary data and failed
runs retain it. The existing waveshaper matrix now hashes passing PCM before
discarding it; `NOTE_SHAPER_KEEP_PCM=1` retains passing vectors when needed.
Failed vectors remain available. Transfers are bounded to 131072 PCM bytes.

Frozen native/WASM binaries, both comparison reports and an 18-file source
snapshot are in `artifacts/output-guard-evidence-v1`. The pinned browser filter
sources remain in `artifacts/waveshaper-source-v1`, and redistribution notices are
included in the DSP license directory for future development bundles. Existing
application bundles and preview servers were preserved. No application was
rebuilt, changed on the website, pushed or deployed.

## Graph assembly next

Compose the [track/master strips](STRIP-DSP.md), per-instrument compression and
trim, [shared room](ROOM-DSP.md) and this output guard in their original routing
order. Preserve the pre-monitor recording tap, click bypass, external inputs and
monitor mute/volume. Then select the complete graph in native/web hosts and
verify real workflows and listening. The compressor's separate broad-parameter
edge discrepancy remains open; full rewrite completion remains unproven.

Validation receipt ·
[Architecture map](../ARCHITECTURE-MAP.md)
