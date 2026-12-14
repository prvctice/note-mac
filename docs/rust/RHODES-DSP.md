# The shared Rust Rhodes sound graph

The shared instrument engine now renders the complete dry Rhodes graph in native Rust and WASM. It keeps
the original FM tine, tonebar, bell, prepared hammer noise, nonlinear tube shaping, amp filters, moving chorus
delay and stereo tremolo. It uses the existing engine, voice slots and sample clock. This is the sound graph
checkpoint; native NOTE still exposes **five instruments** until its Rhodes control bridge is connected.

The website still uses its existing Web Audio synthesis and the already migrated
[Rust Rhodes lifecycle](RHODES-CONTROL.md). Its validated package remains `e645cd8e4b45ccdf`. No preview,
browser tab or native window was opened or replaced for this checkpoint. Nothing was pushed or deployed.

```mermaid
flowchart TB
    OWNER["Shared Rhodes control — already implemented<br/>Release · stop · per-source bend · cleanup"]
    OWNER -.-> BRIDGE["Next native integration<br/>Ordered exponential-envelope effects<br/>Native entropy · timers · generation leases"]
    BRIDGE -.-> ENGINE["Existing shared instrument engine<br/>One clock · fixed voice capacity · prepared slot storage"]
    ENGINE --> SOURCES["Four sine oscillators<br/>Tonebar · carrier · 14.02x FM modulator · bell"]
    NOISE["Host supplies uniform entropy before rendering<br/>Rust prepares one decaying hammer buffer"] --> HAMMER["Fifth source<br/>Fractional playback · bandpass · velocity gain"]
    SOURCES --> MIX["Original float32 mix boundaries<br/>Per-source exponential gain curves"]
    HAMMER --> MIX
    MIX --> TUBE["Drive · shared 2x tube shaper<br/>Original 128-frame processing delay"]
    TUBE --> AMP["DC removal · post gain<br/>Body shelf · air shelf · velocity lowpass"]
    AMP --> DRY["Dry signal"]
    AMP --> DELAY["Prepared per-slot fractional delay<br/>11 ms base · 28 percent wet"]
    CLOCK["One Rhodes modulation clock<br/>Shared 3.9 Hz pan and 0.38 Hz chorus<br/>Retains phase across notes and disconnected gaps"] --> DELAY
    DRY --> SUM["Dry + chorus"]
    DELAY --> SUM
    SUM --> PAN["Equal-power stereo panner"]
    CLOCK --> PAN
    PAN --> OUTPUT["Original exponential output envelope<br/>Then note-volume smoothing"]
```

The dotted lines identify the remaining desktop integration. Registering `Instrument::Rhodes` in the DSP
engine does not add it to the native host's supported selection list. The ordinary app continues to use its
accepted Glass/Wurlitzer/Vibraphone/Waves/Ice workflow and its existing bundle.

`prepare_rhodes(uniforms)` validates and consumes exactly `floor(sample_rate * 0.06)` uniform values in
`[0, 1)`. Rust applies the original noise shaping once. The curve, kernel, sine tables and one delay buffer per
fixed voice slot are also prepared before rendering. Repeated preparation reuses the bank. Starts, controls,
buffer resets and rendering allocate nothing and perform no I/O, locking, randomness or application calls.
The native OS entropy adapter is still part of the integration step; the comparison drivers deliberately
provide the same seeded uniforms as the frozen original factory.

Rhodes preserves its own exponential output envelope, short forced stop and bends after release. The
aggregate comparison commands retain the graph until explicit cleanup; the logical controller's wall timer
must own disconnection. Suite linear-envelope effects and its requested-clock stop helper explicitly refuse
Rhodes, so the pending bridge cannot silently apply the wrong envelope. Four oscillators bend; the hammer
is not included in the original voice's bend API. Its buffer onset is independent of an oscillator's possible
one-sample positive-fraction skip.

## Prepared sine periods

Three immutable, normalized sine periods supply the original primitive waveform at the 2,048/4,096/16,384
table sizes. The authoring tool captures one whole unfiltered period
at exactly one table sample per output frame. It captures no played note, performs no timing or level fitting,
and is never a runtime dependency. Rust owns subsequent interpolation, band selection, phase, modulation,
FM, filters and all sound rendering. The independent Fourier tables used by other instruments are unchanged.

This matters because tiny differences between mathematically equivalent sine-table preparations can cross a
float32 delay-position boundary. The direct delay probe confirms
the interpolation arithmetic; immutable waveform data removes the upstream discrepancy without changing
the audio gates. Period hashes, browser version and unadjusted authoring parameters are retained in
[the asset record](../../rust/dsp/assets/sine-periods.json).

The independently written delay and panner follow the primary processing conventions in Chromium's
[delay kernel](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/platform/audio/delay.cc),
[ARM delay arithmetic](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/platform/audio/cpu/arm/delay_neon.cc)
and [stereo panner](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/platform/audio/stereo_panner.cc).
The measured frozen factory remains the sound oracle.

## Verification

- **82 complete Rhodes comparisons** pass in native execution and actual WASM against the unchanged original
  factory at 44.1 and 48 kHz. Cases cover pitch, velocity, brightness, fractional onsets, early release/stop,
  bends before onset and after release, volume changes, chords, individual chord onsets, late construction,
  overlapping notes, disconnected gaps, long holds and release settings. Maximum native/browser and
  WASM/browser sample error is `2.385e-7`; minimum finite SNR is `96.48 dB`. The existing gates remain
  `1e-5` maximum error and `80 dB` SNR. No output alignment, level fitting or comparison normalization occurs.
- The complete normal DSP pipeline passes **153 native tests**, formatting, strict Clippy and native/WASM
  release builds; 80 Glass, 80 actual Worklet, 36 SuiteVoiceWorklet, **300 multi-instrument**, 176 oscillator,
  432 filter and 576 shaper comparisons; and the existing clock, prepared-source, ownership, ticket,
  reservation, pending and first-pull checks.
- The allocation counter now runs two Rhodes voices alongside the existing five sound graphs, oscillators,
  shapers, changing filters, clicks and leases. The older voices still have to finish before the final check;
  only the two Rhodes graphs await explicit host cleanup. Total command/render allocations remain zero.
  Independent graph tests also verify preparation/refusal, unchanged buffer pointers, capacity, onset behavior,
  cleanup and byte-identical output across 1-, 73- and 2,048-frame host chunks.
- Native audio and window checks pass 37 and 67 + 8 + 8 tests, formatting, strict Clippy and release builds.
  They open no device or window. These are regressions for the existing five-instrument host, not proof of a
  sixth selectable instrument. The website package's 544 file hashes and runtime references still verify.

Earlier attempts retain their reports and PCM: the forced-stop graph was initially disconnected before the
reference's deferred timer; near-integer buffer onsets were incorrectly treated like oscillator onsets; and
independently prepared sine tables amplified a small difference through the moving delay. All final sound
comparisons pass without weakening their thresholds. Compiler and strict-lint failures are retained too.

## Subsequent integration and remaining work

The [native Rhodes checkpoint](../../rust/native-audio/src/control/rhodes_host.rs) now connects `note_core::rhodes_control` to native
exponential-envelope/source effects and authoritative gain reads, prepares platform entropy before
device startup, and verifies selection, track follow, recording and save/reopen in the actual native window.
The original counts and validation above retain this earlier DSP-only checkpoint's scope.
Website Rust synthesis activation and its cold-input/clock/media/capacity checks remain separate work.
Piano, Felt, Organ, full bus/effect/master processing and the remaining desktop UI/scenes/media/product
verification are still part of the active full rewrite.

Bound validation · [Audio architecture](AUDIO-HOST.md) · [Overall architecture](../ARCHITECTURE-MAP.md)
