# The audio engine

The same Rust renderer makes NOTE's sound in the Mac app, in the browser (an AudioWorklet) and offline for exports. It was ported from a Web Audio graph and is still checked against it, primitive by primitive.

```mermaid
flowchart LR
  Voices[Instrument voices] --> Tracks[Track strips: EQ, pan, level, effects rack]
  Drums[Drum machine] --> Tracks
  Audio[Audio tracks and monitored input] --> Tracks
  Tracks --> Bus[Instrument chains, compression, shared room]
  Bus --> Master[Master strip]
  Master --> Out[Make-up gain and true-peak limiter]
  Click[Metronome click] -.-> Monitor[Monitor volume and mute]
  Out --> Monitor
```

## Ownership

| Owner | Responsibility |
| --- | --- |
| Music and control code ([`rust/src`](../../rust/src)) | Note intents, transport, sequencing and logical lifetime |
| Renderer ([`rust/audio-render`](../../rust/audio-render/README.md)) | Fixed storage, the audio clock, ordered commands, the DSP graph, meters and retirement of resources |
| Primitives ([`rust/dsp`](../../rust/dsp/README.md)) | Oscillators, filters, shapers, convolution, compression, mixer |
| Device adapters ([`rust/native-audio`](../../rust/native-audio/README.md), [`rust/web-session`](../../rust/web-session)) | Devices, sample conversion, randomness and operating system services |

The renderer depends on neither CPAL nor operating system randomness. Its rules for queues, preparation, output layout and teardown are in [the crate contract](../../rust/audio-render/README.md).

## Real-time rules

Tables, impulse responses, FFT plans, filter states and scratch buffers are prepared before rendering. Rendering, live controls and reset allocate and free nothing, and do no file work or locking. Retired resources are returned to an ordinary thread, which destroys them. Allocation guards in the tests enforce this.

The native build holds 96 voice slots (32 held notes, 32 release tails and one retiring 32-note chord); the other build holds 64. A short stop fade keeps its slot until the callback acknowledges retirement.

## Samples

Recordings are decoded before the renderer sees them ([`rust/audio-assets`](../../rust/audio-assets/README.md): encoded input up to 16 MiB, mono or stereo FLAC, up to 8,000,000 frames per channel). Publication is ordered: a recording is resident before anything can bind to it, a waiting note starts only once its samples are ready, and a retired recording is returned only when no voice reads it. The Salamander cache holds at most 64 entries and 192 MiB, with four preparation jobs at once.

## Portable math

Native and WebAssembly builds must agree. Where the platform math library differed (continuously modulated pitch, swept low-pass coefficients and wavetable band blending), the engine uses `libm` for those functions and keeps the `f32` boundaries and operation order.

## Primitives

- **Oscillators.** Band-limited sine, square, sawtooth and triangle wavetables: 2,048, 4,096 or 16,384 samples depending on sample rate, three bands per octave, linear crossfades between neighbouring bands and three or five point interpolation at small phase increments. Phase is kept in double precision; steady playback uses four `f32` lanes within each 128-frame quantum.
- **Filters.** One biquad serves low-pass, high-pass, band-pass, low shelf, high shelf and peaking. Low and high-pass Q is in dB, band-pass and peaking Q is linear, and shelves ignore Q. History is kept in doubles; retuning preserves it.
- **Shaping.** An immutable curve with linear lookup, run directly, at 2x (128 frames of delay at the base rate) or, for the output guard curve, at 4x (192 frames). The oversamplers are Blackman half-band filters.
- **Convolution.** The first 128 taps are direct, so a tap at sample zero adds no latency. Later stages use larger FFTs; the long tail uses 2,048-frame partitions starting at frame 4,096, spread across quanta. Impulses are limited to 1,048,576 frames, at sample rates from 8 to 384 kHz. The room's response is 2.4 s long, with 16 ms pre-delay.
- **Compression.** A linked stereo compressor following Chromium's Web Audio compressor, with a fixed 1,024-frame delay line, envelopes in 32-frame steps and parameters in 128-frame quanta ([licence notice](../../rust/dsp/licenses/chromium-compressor.txt)).
- **Meters.** Peak and RMS in dBFS over the latest 2,048 samples mixed to mono, so phase cancellation shows as it sounds in mono. Track meters read the sum of the track; the master meter reads after the master EQ and fader. Click, monitor volume and mute do not reach them.
- **Strips.** Low shelf at 120 Hz, peak at 1,000 Hz (Q 0.8), high shelf at 6,000 Hz, pan and a linear fader with a -60 dB silence floor. Track and master changes glide with a 7 ms time constant; room and monitor volume changes use 50 ms, mute 10 ms.

## Output stage and click

After the master strip come 1 dB of make-up gain and a true-peak limiter with 1 ms look-ahead, a -1 dBFS ceiling and 200 ms release. The click and all other paths are held back by the same delay, so they stay aligned. A monitor guard at 0.99 keeps click plus music under full scale by turning down the music.

The click is a short synthesized wood knock: a broadband tick and damped resonances, silent within 60 ms. The accent is a fourth higher and 3 dB louder. It never enters a recording. [`click.rs`](../../rust/dsp/src/click.rs) holds the numbers, and the fallback in [`metronome.ts`](../../src/audio/metronome.ts) uses the same ones.

## Checks against references

The comparisons in [`tests/dsp/`](../../tests/dsp) render the same input natively, as WebAssembly and, where a Web Audio reference exists, in an offline browser context. No output is aligned, gain-fitted or normalized before comparison.

| Gate | Maximum sample error | Minimum signal to error |
| --- | ---: | ---: |
| Against Web Audio | 1e-5 | 80 dB |
| Native against WebAssembly | 5e-7 | 100 dB |

The full mixer graph is held to 1e-4 and 80 dB at its three taps. Chrome's own render of that graph differs between runs by up to 1.3e-5 at 192 kHz, because tiny float differences in summing and convolution grow through filter feedback during live shelf automation, so a tighter limit would fail the reference against itself.

Run `node scripts/test-dsp.mjs` for the primitives, or `node scripts/test-render-host.mjs` for the renderer as a whole. `test-room.mjs`, `test-strip.mjs`, `test-mixer.mjs`, `test-meter.mjs`, `test-output-guard.mjs` and `test-compressor.mjs` run one module each. The frozen browser references live in [`tests/reference/`](../../tests/reference/README.md). Numerical agreement says nothing about listening or device performance.
