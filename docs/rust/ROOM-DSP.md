# Shared room and streaming convolution

The Rust room primitive now passes native, actual-WASM and actual Web Audio
comparisons. It remains separate from application adoption: the full instrument
bus/strip/master graph is unfinished, the compressor candidate has its recorded
extreme-case discrepancy, and neither application selects this new room yet.

`rust/dsp/src/convolver.rs` separates immutable impulse/FFT preparation from live
convolution state. The original 2.4-second stereo response retains its one RNG
across both channels, 16 ms pre-delay, damped low/high-frequency noise, onset ramp
and channel-offset early reflections. The frozen browser function is
`tests/reference/room-impulse.mjs`. It is preserved independently of the Rust
implementation. Normalization retains the -58 dB calibration, RMS power floor
and 44100/sample-rate correction.

The convolver supports mono or stereo impulses and independent stereo input. Its
leading 128 taps use direct convolution, so a tap at sample zero has no added
latency. Later stages use preplanned, progressively larger FFTs. The long tail
uses 2048-frame partitions beginning at a 4096-frame offset. That offset gives
one input block of scheduling room: frequency-domain multiplication is spread
across 128-frame quanta, and a separate history slot protects the following input
block from overwriting a pending job's readers. Every contribution still lands
at its original impulse sample. Zero input histories skip unnecessary FFT work.

All coefficients, histories, scratch and future-output rings are allocated before
rendering. RustFFT 6.4.1 uses its scalar planner in both targets; preparation and
runtime buffers are distinct. Reset retains their storage. The raw impulse stays
immutable. The API reports a conservative processing tail that includes FFT
partition padding; that tail is not additional onset latency.

Impulse inputs are bounded to 1,048,576 frames, at actual context rates from
8–384 kHz; the existing 2.4-second room fits those bounds. The proof matrix covers
8, 22.05, 44.1, 48, 96 and 192 kHz. File/network services, worker lifetime and
application resource admission remain host responsibilities. All final owner
destruction belongs outside audio rendering.

## Verification

`artifacts/room-matrix-v1/report.json` accepts **54** cases: nine stimuli at six
rates. They cover the authored room with normalization, an unnormalized room,
first/future impulses, stereo chords, a three-second sustained stream, silence,
mono identity, dense stereo impulses and sparse taps across every partition
boundary. Every full tail is checked and ends with exact silence. No output
alignment, gain fitting, comparison-time normalization or forced stereo override
is applied.

The generated impulse is byte-identical to the frozen browser generator in every
case. Native and WASM output PCM are also byte-identical throughout this matrix.
The maximum browser output error is `0.000005245208740234375`, and minimum finite
SNR is `100.76259042805383 dB`. The existing gates remain `0.00001` maximum error
and 80 dB minimum SNR. WASM memory and scratch pointers stay fixed during rendering;
prepared impulses remain unchanged and all proof handles return to zero.

All **201** DSP tests pass: 118 library tests and 83 integration tests. Independent
direct summation checks dense convolution, impulse tests cover partition timing,
and a long sparse test verifies deferred history under continued stereo input.
Native allocation guards report zero allocations and zero frees through sustained
input, deferred jobs, silence and reset, in debug and release. Strict lint and
all native consumer compile checks pass.

`npm run test:room` runs the module gate. `NOTE_ROOM_RATES` and `NOTE_ROOM_CASE`
select diagnosis cases; `NOTE_ROOM_ARTIFACTS` retains evidence. Default successful
runs remove temporary files; failures retain their artifact directory. Passing
vectors are represented by hashes and failed full vectors are retained. Only a
bounded set of disposable native PCM files exists at a time; browser transfers
are limited to 131072 PCM bytes each. `NOTE_ROOM_NATIVE` and `NOTE_ROOM_WASM` can
select frozen binaries. Native/WASM timing fields are diagnostics, not a real
device benchmark, audible listening acceptance or full-app performance result.

Redistribution notices for the algorithm references, FFT and transitive crates
are included in `rust/dsp/licenses`; the development bundler collects that whole
notice directory. Existing application bundles were preserved.

## Application work ahead

Implement/verify the track EQ/pan/faders, shared per-instrument compression/trim,
master EQ/fader/output guard and complete routing. Preserve the pre-master
recording tap, monitor mute/volume, click bypass and external/recording inputs.
Then connect the complete graph in the native host and website and verify their
actual workflows. Do not substitute a convolver after the existing dry sum for
the original per-track/per-instrument signal routing.

Validation receipt ·
[Architecture map](../ARCHITECTURE-MAP.md) ·
[Chromium normalization/reference](https://github.com/chromium/chromium/blob/156.0.8078.80/third_party/blink/renderer/platform/audio/reverb.cc)
