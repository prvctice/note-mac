# The desktop engine in the browser build (stage 2)

The website is to become the app's own interface in a browser, with the same
Rust engine making the sound, compiled to WebAssembly and run in an
AudioWorklet. This stage makes the browser build of `rust/browser-audio`
able to build the desktop's renderer and play the ten stock instruments, and
proves it against the native build. Nothing is wired to a page yet.
Measured 2026-11-18 on `web/engine`.

## What was built

- `note_audio_render::Renderer::desktop_at_frame(rate, frame, entropy)`
  (additive): the desktop's graph (aligned mixer, output stage, make-up gain,
  true-peak limiter: `mixer::DESKTOP`, `Mix::FULL`) joining a host clock at
  `frame`. It is the same `prepare` call `Renderer::desktop` makes; at frame
  0 it is `desktop`.
- `rust/browser-audio`, feature **`desktop`** (off by default; the website's
  nine-instrument build and its tests are unchanged): turns on
  `native-headroom` (96 voices), `bundled-piano` (the stock Piano's
  `note-grand` tables, compiled in) and the suite engine:
  - `src/suite.rs`, `SuiteEngine`: the desktop renderer, an
    `InstrumentSet` inside the instance, the shared voice session and
    controllers (`note_audio_control::session::Session`, `Voice::prepare_custom`)
    and the lab's host-side work (cleanup timers, ended and retired voices,
    plan answers). `install_suite` compiles the ten `SUITE` definitions
    inside the instance (plans hold boxes and cannot cross instances), puts
    each in the set (slot and generation, as the desktop's `put_instrument`)
    and queues its plan (`CommandPort::install_plan`); they bind to ten of
    the twelve custom buses on the next pull. Notes route by **track index**
    (`destination = track`), track 0 used now. The pedal is the desktop's:
    `CommandPort::sustain` on a change, and key-ups held until it lifts.
  - `src/suite_boundary.rs`: the minimal test surface, `note_suite_*`:
    `fields`, `new(rate, first_frame, seed_lo, seed_hi)`, `free`,
    `install`, `count`, `id_ptr`/`id_len`, `bound`, `select(track, index)`,
    `note_on(track, key, velocity, at_frame)` → voice id, `note_off(id,
    at_frame)`, `pedal(track, down)`, `pull(frames)`, `service`,
    `script_add`/`script_commit`/`step(frames)` (a scheduled script for
    tests), `frame`, `output`/`capture` (interleaved views), `state`
    (frame, active voices, fault, refused notes, sounding voices, bound
    instruments, then every strip's peak and RMS).
  - Host noise comes from a seed (splitmix64, the native host's seeded
    entropy); a page would pass a random seed.
  - Profile **`web`** (`--profile web`): `opt-level=3`, `lto`,
    `codegen-units=1`, `panic=abort`; built with `-C target-feature=+simd128`.
- Not built at this stage: the page protocol, MIDI, audio tracks, recordings, the
  drums. (Stages 5 and 6, `WEB-HOST.md`: the production AudioWorklet processor
  and the in-page web host the desktop interface runs on, play-only.)
  (At this stage every instrument played at its defaults with the app's
  default attack, release and brightness. Stages 3 and 4, `SOUND-CORE.md`,
  added the pad, knobs, Sound square, mono voices and each instrument's own
  starting sound through the sound core the desktop host shares; the engine
  is now `rust/web-session`, which `src/suite.rs` re-exports.)

## Proof

| Test | What | Result |
|---|---|---|
| `cargo test --features desktop` (`rust/browser-audio/tests/suite.rs`, 4 tests) | all ten bind on distinct buses; each plays the probe phrase audibly, finite and deterministic; the pedal holds a released note; notes refused before binding and on an unselected track | pass |
| `tests/dsp/suite-engine.mjs` (Node) | each stock instrument plays `render_hashes`' phrase (and the Piano a pedalled phrase) through the suite engine natively (`examples/suite-render`) and in Node's WebAssembly; plus the same in the build without simd128 | at the renderer's 256-frame block: **10 of 11 bit-identical**, the pedalled Piano differs by -160.6 dBFS (RMS -192 dBFS), inside the -130 dBFS bound; in the AudioWorklet's 128-frame steps: **10 of 10 bit-identical**. simd128 on and off: **bit-identical in all** |
| `tests/dsp/browser-render-worklet.mjs --suite=` (headless test Chrome) | an `OfflineAudioContext` renders each of the ten instruments' phrase through a real AudioWorklet processor (`tests/dsp/suite-engine-processor.js`), one 128-frame quantum per `process()` | **byte-identical to Node's render of the same build in 128-frame steps, all ten**; so Chrome's AudioWorklet = Node = native for every stock instrument's phrase |
| the existing browser-audio tests | nine-instrument renderer, wire, worklet against native replay | unchanged, pass |

`scripts/test-browser-audio.mjs` runs all of these, and the engine parity
check (`ENGINE-PARITY.md`).

Step size is part of the result: events apply at step boundaries and the
resonator piano renders ahead to each step's end, so the Piano's output at
128-frame steps differs (by design, not by platform) from its output at
256; every other stock instrument renders the same bits at either. Compare
builds at the same step size.

## Size

| Build | Raw | gzip -9 | brotli 11 |
|---|---|---|---|
| desktop engine, simd128 (`web` profile) | 9,030,102 B (8.6 MiB) | 2,662,374 B (2.5 MiB) | 1,836,790 B (1.75 MiB) |
| same without simd128 | 9,037,188 B | 2,662,370 B | 1,823,011 B |

The stock Piano's tables (`note-grand.json`, 1.5 MB of JSON compiled in) are
a large share. Not yet tried: `wasm-opt`, stripping the other crates'
`#[no_mangle]` exports the cdylib re-exports (`note_audio_control_*`,
`note_audio_session_*`), shipping the tables as a separate fetched file, or
a binary table format.

## Start-up

Node 22 and headless Chrome (one engine, on the page's main thread; the processor does the same in its constructor):

| Step | Node | headless Chrome |
|---|---|---|
| `WebAssembly.compile` (9 MB) | 6 ms (lazy tier-up) | 3.6 ms |
| instantiate | 0.8–2.5 ms | 0.5 ms |
| `new` (desktop renderer, 96 voices, resonator piano pool) | 47 ms | 41 ms |
| `install` (compile ten definitions, plans; first engine also parses the Piano tables) | 68 ms | 63 ms |
| `install` in the same instance again (tables already parsed) | 37 ms | `new` + `install` again: 58 ms (vs 104 ms the first time) |
| bind (pull blocks until the plans answer) | 9 ms | 9.7 ms |
| native, `new` + `install` + bind | 66 ms | — |

So the tables' parse is about 30 ms of the first install, and an engine is
ready about 125 ms after the module is compiled. A real page should do
construction and install off the audio thread, or in the processor before
it starts pulling (the processor's constructor does it here).

## First speed figure (offline throughput, not real time)

Each stock instrument plays 20 s of a dense pattern (a three-note chord
every eighth of a second held 0.3 s, a bass note every half second; with
the default 0.7 s release this keeps 14–44 voices sounding) at 48 kHz,
rendered as fast as possible, single thread. Native is the same suite
engine built with the same `web` profile (`examples/suite-render`) on this
Mac (Apple silicon). This is offline throughput: it says nothing yet about
AudioWorklet callback deadlines, garbage, or a browser's thread priority.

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

- WebAssembly with simd128 runs at **1.4–1.9× the native time**; simd128
  matters most for the Piano (2.31 → 1.48), elsewhere 2–6 %.
- In these dense renders WebAssembly matched native bit for bit for six
  instruments; Electric piano, Organ, Waves and Strings differed by at most
  **-132.5 dBFS** (Organ), the platform-math cause of `ENGINE-PARITY.md`.
  This is close to the pinned -130 dBFS bound, which holds only for the
  pinned cases; long dense playing reaches more coefficient inputs.
- Note for the next stages: this pattern costs the native engine
  0.22–0.66 of one core in real time (the Electric piano at 44 voices the
  most), so in a browser at 1.4–1.9× the heaviest instruments under this
  density would need 0.4–1.25 of a core on the audio thread. The
  Electric piano and Waves at this density would not keep up in one
  AudioWorklet on this Mac; ordinary playing is far lighter, but voice
  limits or cost-aware stealing for the web are a real question.

## For the next stage (sharing the pad/knob/Sound-square logic)

Done in stages 3 and 4: see `SOUND-CORE.md`. The notes below are as
written at stage 2.

- The browser engine already has everything below the native host's
  player controls: the set, plans, binding, the voice session and
  controllers, timers, pedal. What it lacks is exactly the native host's
  `player_controls.rs` / `custom_host.rs` logic: control values per track
  (`controls_on_track`), the pad/knob → macro mapping and Sound square axes,
  chain parameter batches (`MixerControl::Chain`) as controls move, mono and
  legato voices, `voice_destination` by owner. The next crate needs those as
  platform-free functions of (set, track state) → (ControlValues, chain
  batches, messages), so `SuiteEngine::note_on` can take its values from it
  instead of `default_controls()`.
- Keep the split this stage uses: allocation and parsing in `install`
  (ordinary work), `pull` touching only the renderer, `service` doing the
  session's ordinary work. In the AudioWorklet everything runs on one
  thread, so `service` (which can allocate in the session and timers) runs
  inside `process`; a later stage should measure or move it.
- Entropy is a seed here; the page must pass a random one.
- Chain glides call `tan`/`pow` per control step: live knob moves in the
  browser will diverge from native at the rounding level more often than
  the static tests show (still inaudible).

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

The simd128 build lives in the `web` profile directory and the plain one in
its own target directory, so the release-profile builds the website's tests
use are not rebuilt by either.
