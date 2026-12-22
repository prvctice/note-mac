# Instrument DSP

A standalone Rust crate with the engine's oscillators, filters, shapers, convolution, compression, mixer and instrument voices. See [the audio engine](../../docs/rust/SHARED-RENDERER.md) for how the pieces join, and [the instrument pages](../../docs/instruments/) for what each stock instrument uses.

## Rules

Preparation allocates; commands and rendering do not, and do no I/O, locking or host callbacks. Prepare waveforms, curves, sample banks and convolution state before the audio callback starts. Voice capacity is fixed, with no implicit voice stealing. Commands happen on the sample clock, and a start or release can fall between samples.

## Modules worth knowing

- `instrument`: `InstrumentEngine<const VOICES: usize>`, the voice engine. `command` starts, releases, stops, bends or cleans a voice; `process` fills float buffers and advances the clock.
- `biquad`, `waveform`, `waveshaper`, `convolver`, `compressor`, `meter`, `strip`, `mixer`: the graph primitives.
- `sample` and `piano`: prepared recordings. The bank rejects duplicate keys and excess residency and never evicts a sounding recording.
- `chain`: the effects and body blocks instruments and racks are built from.

The builtin voices keep their original behaviour: Glass's low-pass `Q=.6` is 0.6 dB, AudioParam values and time constants are `f32` while event times are doubles, and target smoothing converges at 128-frame boundaries so a caller's buffer size never changes the samples.

## Checks

From the repository root:

```sh
node scripts/test-dsp.mjs
```

It builds native and WebAssembly and compares them with the frozen Web Audio references in muted Chrome at maximum error `1e-5` and at least `80 dB` signal to error, with no alignment or level fitting. `NOTE_DSP_CASE`, `NOTE_DSP_RATES` and `NOTE_DSP_ARTIFACTS` narrow a run or keep its output.

## Offline renderer

`note-glass-render` turns a text command trace into a stereo float WAV, for comparisons. The trace is not a song format.

```sh
cargo build --release --manifest-path rust/dsp/Cargo.toml --bin note-glass-render
```

The first line is `note-glass-dsp-v1 <sample rate> <frames>`; each following line is a frame, a command (`on`, `release`, `bend`, `volume`, `stop`, `clean`) and a voice ID, then that command's values.

Licence notices for algorithm references are in [`licenses/`](licenses/).
