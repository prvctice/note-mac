# Engine parity: the WebAssembly build against the desktop's

How closely NOTE's engine built for the browser (`wasm32-unknown-unknown`) matches the same engine built for the Mac (`aarch64-apple-darwin`).

## Answer

- The **152 renders** of `render_hashes` (the built-in, signature, stock and kit instruments of the time on their phrases, and every shipped character at its default and four corners) were all bit-identical in WebAssembly.
- Of 60 wider renders of ten stock instruments (whole key range, every velocity, four corners of their controls, 44.1 kHz), 56 were bit-identical and 4 differed, by at most **-135.0 dBFS** (peak of the difference; RMS -163 dBFS or lower), at least 128 dB under the music.
- In all, 208 of 212 cases were bit-identical. The differences are far below hearing and below 24-bit resolution (-144 dBFS is 1 LSB of 24-bit at full scale).
- **Every difference has one cause: platform math.** Rust's `f64::tan`, `powf`, `sin` and `cos` call Apple's libm on macOS and Rust's own `libm` (a musl port) in WebAssembly, and the two disagree in the last bit on 0.1–39 % of inputs. No fused multiply-add, float-to-int, SIMD or ordering difference was found. With Apple's math swapped for WebAssembly's functions in the native build (measurement only), all 212 cases are bit-identical.

Longer playing feeds the same functions more inputs: 20-second dense renders through the desktop mix differed for four instruments, by at most **-132.5 dBFS** (Organ, the worst measured anywhere). A test pins the bound at **-130 dBFS**.

## The four differing cases

| Case | Difference peak | RMS | Below the music | First differs | Cause |
|---|---|---|---|---|---|
| Organ, wide phrase at 44.1 kHz | -135.0 dBFS | -168.9 dBFS | 128.3 dB | 3.15 s | Apple's `__sincos_stret`: `a.cos(), a.sin()` of the same angle, fused into one call by Apple's compiler: the tonewheel generator's rotation (`rust/dsp/src/organ.rs:610`, `:616`, `Wheels::new`) |
| Clav, pad 0,1, knobs 1,0,1 | -139.6 dBFS | -163.5 dBFS | 128.7 dB | 0.78 s | Apple's `__exp10`: `10f64.powf(x)` turned into `exp10(x)` by Apple's compiler: the environment reverb's decay gains (`rust/dsp/src/chain/reverb.rs:328-331`) |
| Waves, pad 0,0, knobs 0,0,0 | -141.0 dBFS | -167.8 dBFS | 128.1 dB | 0.35 s | `f64::tan`: the plate's allpass/shelf coefficients as its parameters glide (`rust/dsp/src/chain/plate.rs:112`, `:139`) |
| Phase 77, attitude 1,1, environment 1,1 | -146.3 dBFS | -181.3 dBFS | 136.0 dB | 4.03 s | `f64::tan`: the environment reverb's shelf (`rust/dsp/src/chain/reverb.rs:127`) |

Each was located by cutting the definition down stage by stage (environment, attitude, bus, voice chain) until the two builds agreed, then swapping each C math function in the native build for WebAssembly's implementation. The single function named above is the only one whose swap makes each case identical.

All four are coefficient math (run at preparation and while parameters glide), not per-sample signal math, which is why the differences stay at the rounding level and do not grow. They appear only where a control position, rate or glide feeds such a function an input the two libraries round differently. The default positions happen to agree.

## Platform math, function by function

Each function on 200,000 inputs (a third in [-8, 8], a third in [0, 2π], a third log-uniform over [2^-20, 2^20]), native against WebAssembly (`engine-parity.mjs math`):

| Function | Inputs that differ | Worst |
|---|---|---|
| `sin` / `cos` / `tan` (f64) | 3.6 % / 3.8 % / 39 % | 1 / 1 / 3 ulp |
| `exp` / `exp2` / `ln` | 7.7 % / 0.1 % / 6.3 % | 1 ulp |
| `log2` / `log10` / `powf` | 0.6 % / 0.7 % / 9.6 % | 1 ulp |
| `tanh` / `atan` / `atan2` / `hypot` | 9.1 % / 4.8 % / 19 % / 16 % | 2 / 1 / 1 / 1 ulp |
| `sinf` / `cosf` / `tanf` (f32) | 2.9 % / 1.1 % / 17 % | 1 ulp |
| `expf` / `exp2f` / `lnf` / `log2f` / `log10f` | 7.4 / 0.5 / 6.3 / 5.4 / 5.9 % | 1 ulp |
| `powf` (f32) / `tanhf` / `atanf` / `atan2f` / `hypotf` | 9.8 / 8.3 / 7.2 / 15 / 11 % | 1–2 ulp |
| `sqrt`, `sqrtf`, `powi`, `powif` | 0 | exact |

With `libm` 0.2.16 (the version `note-dsp` pins) put in Apple's place,
every function matches WebAssembly bit for bit except `hypot`: WebAssembly's
std `hypot` (the toolchain's own copy of `libm`, Rust 1.99.1) is correctly
rounded and `libm` 0.2.16's is not (1 ulp on 13 % of inputs). A correctly
rounded `hypot` matches it on every input.

Beyond the named functions, Apple's compiler rewrites two patterns into
Apple-only library calls that WebAssembly never makes: `x.sin()` beside
`x.cos()` becomes `__sincos_stret(x)`, and `10f64.powf(x)` becomes
`__exp10(x)`. Two of the four differences come from these rewrites, so a
code search for `.tan()` alone does not find every diverging site.

## Why the builds are not forced to be identical

Bit-for-bit equality everywhere needs native and WebAssembly to run one implementation of every math function the sound path calls. Apple's libm cannot be linked into WebAssembly, so the only route is to call `libm::` functions explicitly in `rust/dsp` (and `rust/instrument` where it computes sound). That changes the native output too, by the same rounding-level amounts, so the reference renders and the Mac app's sound would move by about -130 dBFS. The differences are inaudible, so NOTE keeps the platform functions where they are. A correctly rounded `hypot` would also be needed.

## The pinned bound

`node tests/dsp/engine-parity.mjs <probe.wasm> check <parity-native>` (run by `scripts/test-browser-audio.mjs`) renders all cases in both builds and fails if any case errors in one build and not the other, or differs by more than `BOUND_DBFS` = **-130 dBFS**. It prints how many are bit-identical. It does not require bit identity, so an engine change that adds another platform-math difference passes as long as it stays inaudible.

## The tools

- `rust/engine-parity` (crate `note-engine-parity`, in no product build): a
  copy of the instrument lab's JSON-definition render path
  (`note_instrument_lab::render`) that reads the Salamander recordings
  through a host import in WebAssembly. `parity-native` prints
  `render_hashes`' 152 lines exactly (checked: identical to
  `cargo run --release --example render_hashes`), so the copy has not
  drifted from the lab. Modes: `dump`, `wide`, `line`, `case`, `variants`,
  `spec`, `math`.
- `--features interpose` (native macOS, measurement only): the probe
  binary defines `sin`, `pow`, `tanhf`, `__sincos_stret`, `__exp10`, ...
  itself; `NOTE_PARITY_LIBM=all,hypot-cr,-tan` selects which run
  WebAssembly's implementation.
- `tests/dsp/engine-parity.mjs`: the WebAssembly side and the comparisons
  (`compare`, `variants`, `spec`, `math`, `check`).

```text
cargo build --release --manifest-path rust/engine-parity/Cargo.toml --bin parity-native
cargo rustc --release --manifest-path rust/engine-parity/Cargo.toml --lib --crate-type cdylib --target wasm32-unknown-unknown
node tests/dsp/engine-parity.mjs $TARGET/wasm32-unknown-unknown/release/note_engine_parity.wasm check $TARGET/release/parity-native
```

## Limits

- The 212 renders are at 48 kHz (and one set at 44.1 kHz), with default sound settings and no automation. Other rates, live control glides and long sessions feed the coefficient functions more inputs; expect more cases to differ, at the same rounding level. A self-oscillating or chaotic patch, where a rounding difference could grow, was not measured (none of the stock sounds is one).
- Measured on one Apple silicon Mac with Rust 1.99.1. A different macOS libm or Rust `libm` changes the counts, not the kind.
- WebAssembly float arithmetic is deterministic IEEE except NaN payloads, so Node and Chrome compute the same bits.
