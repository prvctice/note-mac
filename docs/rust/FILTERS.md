# Shared Rust filters for the remaining audio graph

The DSP crate now has one reusable biquad state for lowpass, highpass, bandpass, lowshelf, highshelf and peaking
filters—the six filter types used by NOTE's current instruments and mixer. The four implemented Rust instruments
now use that state through their existing lowpass interface. Their coefficient operation order and voice controls
remain unchanged. Ice and the remaining effect graph can compose the same state rather than adding another filter
implementation.

```mermaid
flowchart TB
    PARAM["Instrument / mixer policy<br/>Filter kind · frequency · Q · gain"] --> COEF["Shared Rust coefficient construction<br/>Float32 parameters · type-specific Q · endpoint limits"]
    CLOCK["Existing host / voice clock<br/>Automation supplies each frequency value"] --> COEF
    COEF --> STATE["Shared Rust Biquad<br/>One state per channel · double history · float32 output"]
    INPUT["Float32 input samples"] --> STATE
    STATE --> CURRENT["Current Rust voices<br/>Glass · Wurlitzer · Vibraphone · Waves"]
    STATE -.-> ICE["Next: Ice composition<br/>Tone / noise filters · shelves / highpass"]
    STATE -.-> GRAPH["Remaining instruments and mixer<br/>Piano · Rhodes · organ · EQ"]
```

Coefficient construction follows the [Web Audio filter equations](https://webaudio.github.io/web-audio-api/#filters-characteristics).
Low/highpass Q is in dB; bandpass/peaking Q is linear, and shelves ignore Q. Parameters retain their float32
boundaries; the recurrence and its four history values use doubles. Each output sample is float32. Changing
coefficients preserves history. Reset explicitly clears history while retaining coefficients. The filter owns
no clock: current voices keep their existing envelopes/automation, and future graphs must supply their own
ordered parameter values.

Construction rejects invalid rates/parameters or nonfinite coefficients before admitting a new scalar host or
changing an existing one. Processing and retuning allocate nothing and perform no I/O, locking or callbacks.
The allocation regression now exercises all six kinds, changing coefficients alongside the existing voices,
oscillators, clicks and leases. The CLI example's file operations remain outside that path.

## Verification

- 432 complete actual-browser/native/actual-WASM comparisons pass across 24, 44.1, 48 and 96 kHz. They include
  Ice/Rhodes/piano/EQ parameter values, positive/zero/negative Q, zero/Nyquist/out-of-range frequency and 48
  opening/closing sweeps. Browser and native rendering receive identical float32 excitation. Samples retain
  their original positions and levels; there is no alignment, normalization or parameter fitting.
- The gates remain maximum sample error `1e-5` and minimum SNR `80 dB`. Worst native/reference and
  WASM/reference error is `2.981e-6`; minimum finite SNR is `109.61 dB`. Worst native/WASM error is
  `1.137e-13`. WASM input/output pointers and memory stay stable after each host's preparation.
- The scalar proof ABI uses two fixed 2,048-sample mono buffers. It rejects oversized renders and invalid
  retunes without changing state, supports explicit reset and shares the same filter implementation.
- The complete regular DSP pipeline passes: 142 native tests, formatting, strict Clippy and release builds;
  the original 80 Glass native/browser, 80 actual Worklet, 36 SuiteVoiceWorklet, 158 multi-instrument and
  176 oscillator cases; and the existing click, ownership, prepared-source, ticket, pending and first-pull
  checks. The new filter comparisons are part of `npm run test:dsp`.
- Native audio and window regressions pass: 36 audio tests, 66 main window tests and both eight-test raster
  targets, with strict checks and release builds. No new window or audio device was opened for this change.

The first native build exposed an old test's direct access to the private lowpass history field; the test now
checks all four history values through a test-only accessor. Strict Clippy also required the current fixed-array
chunk API in the offline driver. Both failed build logs remain retained. Every PCM comparison passed its original
gate on the first run.

## Remaining Ice work

Ice still needs its full nine-source voice, deterministic felt strike, shared tape-modulation phase, decaying
gain/filter automation, oversampled tape shaper, complete cleanup and host composition. Its existing website
voice remains the sound reference. The shared waveform bank and these filters are dependencies; this checkpoint
does not make Ice selectable in the native app.

The website stays on package `6339b65011f642c7` as the latest validated candidate, with Web Audio synthesis
selected. Existing preview ports are unchanged. This is neither website Rust DSP activation nor complete
instrument/effects, audible listening, performance, native OS interaction or complete-product acceptance.
Earlier native raster/click limitations retain their own outcomes. No push or deployment occurred.

Bound validation · [Audio host map](AUDIO-HOST.md) ·
Four-instrument composition
