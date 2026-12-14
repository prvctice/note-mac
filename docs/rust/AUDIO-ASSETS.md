# Rust audio asset preparation

Shared `note-audio-assets` now decodes NOTE's piano FLAC recordings and prepares
PCM at the host sample rate in native Rust and WebAssembly. It returns the same
immutable `note_dsp::sample::Pcm` used by the accepted Piano/Felt sound graphs.
The native selector remains seven sounds: dynamic resource ownership, background
loading and pending-note integration must still connect this component to the app.

## Boundary

The host supplies encoded bytes. Claxon 0.4.3 performs pure Rust FLAC decoding;
the shared offline converter uses the original browser's 32-tap/32-phase
windowed-sinc construction, zero padding, output length and bounded phase clock.
Mono and stereo channels remain independent. At the original rate no resampling
occurs. Signed 16-bit conversion retains the original browser's asymmetric
positive/negative scaling; 24-bit piano data uses power-of-two conversion.
See [the crate API and limits](../../rust/audio-assets/README.md) and
[third-party notices](../../rust/audio-assets/THIRD-PARTY.md).

Encoded input is bounded to 16 MiB. Known-length, mono/stereo 4–24-bit FLAC is
supported, with input/output at most 8,000,000 frames per channel and rates from
8 to 384 kHz. Geometry, decoded length, truncation and decoder CRC errors reject
incomplete recordings. These are per-preparation bounds, not a total cache or
worker-memory acceptance claim. This component owns no file/network operations,
voice commands, platform queues or playback state. Decoding, allocation, sample
conversion and destruction belong outside the audio callback.

The scalar `note_asset_*` ABI is isolated preparation evidence. One exclusive
host owns encoded scratch, can retry a failed decode and gets read-only PCM after
success. Repeated successful decode is refused. Scratch mutation cannot change
prepared PCM, and output views become invalid after free. Actual WASM has no
browser imports; every compared handle is freed and the live count returns to zero.
Preparation may grow WASM memory; allocation-free rendering is a separate contract.

## Verification

All **732** native/actual-WASM/browser comparisons pass: every one of the **120
existing recordings** and two generated short mono/stereo edge fixtures, each at
8, 22.05, 44.1, 48, 96 and 192 kHz. Input hashes match the existing recording
manifest. Comparison covers complete decoded/resampled PCM with unchanged
**1e-5 maximum-error / 80 dB SNR** gates, without alignment, fitting, level
normalization or trimming. Worst reference error is
**5.960464477539062e-07**; minimum finite SNR is
**138.55976389553777 dB**. Native/WASM output is byte-identical
in all cases, and all **122 original-rate** results are byte-identical to browser
decoding. These observed rates are narrower than the API's accepted rate range.

Six Rust tests cover integer/channel fixtures, rates, geometry/capacity,
truncation/CRC damage, declared-length disagreement and ABI retry/immutability.
Formatting and strict all-target lint pass. `npm run test:audio-assets` performs
these checks and the comparison; four focused cases verify its default temporary
output path. Only one disposable native PCM file is kept during the full matrix.
All complete output hashes and metrics are retained; failed probe vectors remain
available. The validation receipt binds the
sources, binaries, dependency, report and logs.

The first edge probe exposed the browser's asymmetric 16-bit integer conversion.
Matching that documented conversion fixed the comparison; no sound gate changed.
The 24-bit production recordings were unaffected. This is codec/preparation
acceptance, not full application or cross-browser listening/performance acceptance.

## Next native integration

The later [sample ownership checkpoint](SAMPLED-OWNERSHIP.md) implements typed
generation identities, allocation-free renderer transfers/returns and pending
voice attachment. Background loading/cache policy and native Sound integration
still need to connect these verified pieces.

A loader must retain immutable recordings across cache eviction until the last
renderer use retires. Generation identities, bounded handoffs and reclamation
must prevent stale results and final PCM frees in the audio callback. Original
cache policy is 64 entries/192 MiB with four concurrent preparation jobs; playing
sources retain buffers independently of cache residency.

Missing-sample notes also need their original lifecycle: create the logical
envelope at requested time, attach sources at readiness, retain the most recent
bend and prevent a released/cleaned note from starting later. The existing native
renderer rejects past starts, so silently retiming the whole voice cannot replace
that behavior. Native selection/preferences, track playback/recording, failure,
queue saturation and device close/reopen remain required integration checks.

The website still selects Web Audio synthesis/decoding. No native development
bundle, website package, push or production deployment changed here. The full
shared Rust rewrite goal remains active.
