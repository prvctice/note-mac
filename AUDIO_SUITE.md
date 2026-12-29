# NOTE Audio

NOTE Audio is NOTE's Rust audio engine. It synthesizes each voice, processes the sound of the instrument and mixes the tracks. On Mac it runs natively. In the browser it runs as WebAssembly.

The [stock suite](rust/instrument/suite/) contains fifteen instruments. The Mac app, web player, [NOTE Instruments](plugins/instrument/README.md) and the [NOTE Audio JavaScript module](packages/audio/README.md) draw on the same instrument definitions.

| Family | Instruments |
| --- | --- |
| Keys | Studio Piano, Piano, Phase 77, Electric piano, Organ, Clav, Reed 71 |
| Melodic and sustained voices | Bells, Waves, Bass, Pocket Bass, Analog synth, Parlor Poly, Strings, [Star Saw](docs/instruments/star-saw.md) |

## Rendering

The [instrument crate](rust/instrument/README.md) prepares voices. [DSP](rust/dsp/README.md) implements synthesis and processing. The [renderer](rust/audio-render/README.md) combines the app's tracks, drum part and master output.

The Mac app sends the mix to your audio device. In the browser, an AudioWorklet hosts [the playback session](rust/web-session/). The [DAW plug-in](rust/note-plugin/src/lib.rs) uses the instrument code from NOTE Audio and leaves track and master processing to the DAW. The JavaScript module can also render a phrase offline.

## Signal chain and gain staging

Each instrument's voices run through that instrument's own chain. The six track strips and the drum strip are mixed into the master strip, with the song's [shared effect channels](docs/gain-staging.md#shared-channels) when it has any. The master is followed by make-up gain and a true-peak limiter, and recording and export are taken after the limiter. The drum meter is reported separately.

The Mac listening level changes what you hear without changing the exported mix. The metronome is for monitoring. See [gain staging](docs/gain-staging.md) for output levels and measurements.

## Piano synthesis

The stock Piano uses a [resonator model](docs/rust/STOCK-PIANO.md) fitted to measurements of the [Salamander reference recordings](docs/piano/reference-bank/README.md). The recordings are not bundled. Native and web playback use the same stock piano definition and its bundled parameter table. The [piano design](docs/rust/STOCK-PIANO.md) describes how the resonators work and the [measurement credits](docs/piano/reference-bank/README.md) identify the source of the calibration data.

## Verification

`npm test` compares renders against [the reference hashes](tests/fixtures/render-hashes.txt) and checks recording, playback, export and file recovery. The [toolkit tests](packages/README.md) cover audio at 44.1 and 48 kHz. Test real devices and host applications separately.

## Thanks

Thank you to [stagebench](https://github.com/wustep/stagebench) by wustep, an
independent benchmark for recreating a stage keyboard as a browser instrument,
which helped fine-tune the instruments.
