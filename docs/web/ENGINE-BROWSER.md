# NOTE's engine in the browser build

The web player is the app's own interface in a browser, with the same Rust engine making the sound, compiled to WebAssembly and run in an AudioWorklet. This page describes the browser build of `rust/browser-audio` that carries the desktop renderer, its size and start-up cost, and how it is checked against the native build. The page side is in [the web host](WEB-HOST.md).

## The build

- `note_audio_render::Renderer::desktop_at_frame(rate, frame, entropy)`: the desktop's graph (aligned mixer, output stage, make-up gain, true-peak limiter: `mixer::DESKTOP`) joining a host clock at `frame`. It makes the same `prepare` call as `Renderer::desktop`; at frame 0 it is `desktop`.
- `rust/browser-audio`, feature `desktop` (off by default): turns on `native-headroom` (96 voices), `bundled-piano` (the stock Piano's tables, compiled in) and the playing session, [`rust/web-session`](SOUND-CORE.md), which `src/suite.rs` re-exports. The exports are `note_suite_*` (`src/suite_boundary.rs`).
- Profile `web` (`--profile web`): `opt-level=3`, `lto`, `codegen-units=1`, `panic=abort`, built with `-C target-feature=+simd128`.
- Host noise comes from a seed (splitmix64, the native host's seeded entropy). The page passes a random seed.
- Allocation and parsing happen at install and in `service`, never in `pull`.

## Checks

`scripts/test-browser-audio.mjs` runs these, and the [engine parity check](ENGINE-PARITY.md).

| Test | What it shows |
|---|---|
| `tests/dsp/suite-engine.mjs` (Node) | each stock instrument plays a phrase natively (`examples/suite-render`) and in Node's WebAssembly, with and without simd128 |
| `tests/dsp/browser-render-worklet.mjs --suite=` (headless Chrome) | an `OfflineAudioContext` renders each phrase through a real AudioWorklet processor; the output is byte-identical to Node's render of the same build in 128-frame steps |
| `rust/web-session/tests/session.rs` | every instrument binds on its own bus, renders the same twice, and the pedal and controls behave |

simd128 on and off give identical bits. Block size is part of the result: events apply at step boundaries and the resonator piano renders ahead to each step's end, so the Piano's output at 128-frame steps differs from its output at 256, by design and not by platform. Compare builds at the same step size. Where native and WebAssembly differ, the cause is [platform math](ENGINE-PARITY.md).

## Size

Measured with ten stock instruments (there are now fifteen).

| Build | Raw | gzip -9 | brotli 11 |
|---|---|---|---|
| desktop engine, simd128 (`web` profile) | 9,030,102 B (8.6 MiB) | 2,662,374 B (2.5 MiB) | 1,836,790 B (1.75 MiB) |
| same without simd128 | 9,037,188 B | 2,662,370 B | 1,823,011 B |

The stock Piano's tables (`note-grand.json`, 1.5 MB of JSON compiled in) are a large share. Possible reductions that have not been measured: `wasm-opt`, stripping re-exported symbols, fetching the tables as a separate file or using a binary table format.

## Start-up

Node 22 and headless Chrome on an Apple silicon Mac, one engine with ten instruments:

| Step | Node | headless Chrome |
|---|---|---|
| `WebAssembly.compile` (9 MB) | 6 ms (lazy tier-up) | 3.6 ms |
| instantiate | 0.8–2.5 ms | 0.5 ms |
| `new` (desktop renderer, 96 voices, resonator piano pool) | 47 ms | 41 ms |
| `install` (compile ten definitions, plans; first engine also parses the Piano tables) | 68 ms | 63 ms |
| `install` in the same instance again (tables already parsed) | 37 ms | `new` + `install` again: 58 ms (vs 104 ms the first time) |
| bind (pull blocks until the plans answer) | 9 ms | 9.7 ms |
| native, `new` + `install` + bind | 66 ms | — |

The tables' parse is about 30 ms of the first install, and an engine is ready about 125 ms after the module is compiled. Construct and install before the processor starts pulling.

## Offline throughput

Each stock instrument plays 20 s of a dense pattern (a three-note chord every eighth of a second held 0.3 s, a bass note every half second; 14–44 voices sounding) at 48 kHz, rendered as fast as possible on one thread, on an Apple silicon Mac. Both builds use the `web` profile. This is throughput only. It says nothing about AudioWorklet callback deadlines; see [web speed](WEB-SPEED.md) for those.

| Instrument | Voices (peak) | Native | WebAssembly, simd128 | ratio | without simd128 | ratio |
|---|---|---|---|---|---|---|
| Piano | 27 | 5.51 s | 8.14 s | 1.48 | 12.72 s | 2.31 |
| Electric piano | 44 | 10.37 s | 17.21 s | 1.66 | 18.33 s | 1.77 |
| Organ | 14 | 5.23 s | 8.35 s | 1.60 | 8.55 s | 1.63 |
| Clav | 17 | 5.55 s | 10.44 s | 1.88 | 10.74 s | 1.94 |
| Bells | 17 | 5.45 s | 9.60 s | 1.76 | 9.93 s | 1.82 |
| Waves | 43 | 13.23 s | 18.61 s | 1.41 | 18.94 s | 1.43 |
| Bass | 27 | 4.34 s | 7.63 s | 1.76 | 7.98 s | 1.84 |
| Synth | 23 | 6.54 s | 9.66 s | 1.48 | 9.83 s | 1.50 |
| Strings | 36 | 6.80 s | 10.88 s | 1.60 | 11.14 s | 1.64 |
| Phase 77 | 30 | 8.40 s | 14.39 s | 1.71 | 15.12 s | 1.80 |

- WebAssembly with simd128 runs at 1.4–1.9× the native time. simd128 matters most for the Piano (2.31 → 1.48), elsewhere 2–6 %.
- In these dense renders WebAssembly matched native bit for bit for six instruments. Electric piano, Organ, Waves and Strings differed by at most -132.5 dBFS (Organ).

## Reproduce

```text
T=$CARGO_TARGET_DIR
cargo rustc --manifest-path rust/browser-audio/Cargo.toml --profile web --lib --crate-type cdylib \
  --target wasm32-unknown-unknown --features desktop \
  --config 'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]'
CARGO_TARGET_DIR=$T/web-nosimd cargo rustc ... (the same without --config)
cargo build --manifest-path rust/browser-audio/Cargo.toml --profile web --features desktop --example suite-render
node tests/dsp/suite-engine.mjs $T/wasm32-unknown-unknown/web/note_browser_audio.wasm $T/web/examples/suite-render \
  --compare=$T/web-nosimd/wasm32-unknown-unknown/web/note_browser_audio.wasm --bench
```

The simd128 build lives in the `web` profile directory and the plain one in its own target directory.
