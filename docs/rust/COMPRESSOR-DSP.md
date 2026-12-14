# Shared bus compressor candidate

The next audio-graph stage is implemented in `rust/dsp/src/compressor.rs`.
It is an engineering candidate, not an activated application effect or completed
effects/mixer migration. The website still uses Web Audio and the native preview
still uses its previously accepted dry instrument path.

The stereo detector, static knee/ratio curve, adaptive release, 32-frame envelope
divisions, 128-frame parameter updates, lookahead, makeup gain and reduction meter
follow the installed Chrome 156.0.8078.80 implementation. Fixed storage retains
1024 lookahead frames per channel; its 6 ms delay clamps to 1023 frames at high
rates, matching that implementation. Host chunk sizes do not restart its clocks.
Invalid settings/input batches are rejected before changing the live state.

Pure Rust `libm` 0.2.16 is pinned for consistent native/WASM math. Ordinary float
helpers and Chromium's double-evaluated float wrappers remain distinct. No host
math imports, fitting, alignment or PCM normalization are used. Redistribution
notices are in `rust/dsp/licenses`; future bundles include both new notices.

## Evidence and remaining discrepancy

`artifacts/compressor-production-v1/report.json` accepts **144** comparisons:
the two actual NOTE profiles (Suite and Rhodes), 12 stimuli and six sample rates
(8, 22.05, 44.1, 48, 96 and 192 kHz). They include silence, impulses, mono upmix,
linked/asymmetric stereo, steps, bursts, hot noise, chords, k-rate changes,
ragged host chunks, three-second releases and subnormal samples. Native and WASM
PCM are byte-identical throughout this matrix. Maximum browser PCM error is
`0.000005841255187988281`; minimum finite SNR is `111.8120209364968 dB`.
The reduction-meter error stays below `0.000005245208740234375 dB`. WASM scratch
and memory remain fixed and every exclusive proof handle is freed.

All 195 DSP tests pass (113 library + 82 integration), including zero allocations
and zero frees during compressor processing, parameter changes and reset in both
debug and release allocation guards. Strict DSP lint and native consumer compile
checks pass. Existing instrument algorithms are unchanged.

**Broader compressor acceptance is incomplete.** The default comparison command
also tests default, unity-ratio and hard-knee settings. The final high-rate edge
probe (`artifacts/compressor-probe-v5`) accepts 23/24 cases, but hard-knee hot noise
at 192 kHz, threshold -30 dB, ratio 20, zero attack/release still exceeds the fixed
absolute PCM gate: `0.0000247955322265625` versus `0.00001`. Its SNR is about
140.37 dB and native/WASM agree exactly. This is an unresolved rounding/processing
difference, not an accepted pass. Earlier failed vectors/reports and the separate
native standard-math diagnostic are retained. The limits were not relaxed.
Resolve this discrepancy before claiming the complete primitive matrix passes.

Run `npm run test:compressor` for the complete engineering gate (currently expected
to expose the unresolved edge). `NOTE_COMPRESSOR_PROFILES=suite,rhodes` selects
the NOTE profile matrix; this narrower pass does not replace the broader result.
`NOTE_COMPRESSOR_RATES`, `NOTE_COMPRESSOR_CASE` and `NOTE_COMPRESSOR_ARTIFACTS`
support focused diagnosis and retained results. The comparison uses one disposable
native PCM file and bounded 131072-byte browser PCM transfers. Successful full
vectors are represented by hashes; failing vectors are retained when an artifact
directory is kept. Test pages run only in a muted headless browser.

## Remaining graph work

Keep one instrument compressor shared across its track strips and backing route;
do not compress each voice independently. Implement/verify room impulse generation
and streaming convolution, stereo track EQ/pan/faders, master EQ/fader, output
guard, recording/external inputs and monitor/click separation. Then integrate the
complete graph and its settings in the native host and website, verify actual
recording/export and output, and retire the replaced TypeScript implementations.
The working Piano/Felt bundle has not been rebuilt or replaced for this candidate.

[Chromium compressor source](https://github.com/chromium/chromium/blob/156.0.8078.80/third_party/blink/renderer/platform/audio/dynamics_compressor.cc)
· [Float wrappers](https://github.com/chromium/chromium/blob/156.0.8078.80/third_party/fdlibm/ieee754.cc)
· [Architecture map](../ARCHITECTURE-MAP.md)
