# Shared audio asset preparation

`decode_flac(encoded_bytes, target_rate)` prepares an immutable
`note_dsp::sample::Pcm` for the host's actual sample rate. This crate runs outside
the audio callback and is shared by native Rust and WebAssembly. Hosts supply
encoded bytes; decoding performs no network/file access or playback commands.
The separate `cache` module owns shared ordinary-thread metadata and loading policy.

Claxon 0.4.3 decodes bounded, known-length mono/stereo FLAC with 4–24-bit samples.
Input is limited to 16 MiB and input/output PCM to 8,000,000 frames per channel.
Rates range from 8 to 384 kHz. Metadata geometry, decoded length, frame CRC errors
and truncation are checked before returning a complete recording. Unsupported or
failed input never returns partial PCM. The limits are preparation bounds, not a
claim about total asynchronous loader/cache residency.

At the original rate, conversion preserves the browser decoder's integer sample
policy, including asymmetric positive/negative scaling for signed 16-bit data.
Other rates use a zero-padded 32-tap, 32-phase windowed-sinc converter with the
original browser's cutoff, output length and bounded phase accumulation. Channels
remain independent. No alignment, fitting, level normalization or recording trimming
is applied. [Third-party notices](THIRD-PARTY.md) identify the algorithm reference.

The scalar `note_asset_*` ABI is an isolated preparation interface. One exclusive
host owns a handle and writable encoded scratch. Decode can retry after failure;
successful preparation is immutable and cannot be replaced. Channel pointers are
read-only and invalid after free. All handles and buffers must be freed outside
the audio callback. The website does not yet select this decoder.

`npm run test:audio-assets` runs Rust unit/error/lifecycle checks, strict lint and
native/WASM/browser comparisons on original mono and stereo FLAC fixtures at the
configured sample rates. It keeps one native PCM file at
a time, records complete output hashes and metrics, and retains full failed
vectors. Set `NOTE_ASSET_ARTIFACTS` to retain reports. `NOTE_ASSET_FILES` and
`NOTE_ASSET_RATES` select focused runs. Fixture authoring uses
`tests/dsp/audio-assets-fixtures.mjs`; ffmpeg is unnecessary for the tests.

The shared `cache` module tracks LRU order, four concurrent preparations, generation
checks, pending-note holds, entry/byte limits and actual ownership return. It does
not own PCM or perform I/O. The [native Piano/Felt integration](../native-audio/src/control/piano_host.rs)
supplies worker/file services and the ordered renderer handoff. Website adoption
remains work. Prepared sound graphs are described in [Piano/Felt](../../docs/rust/PIANO-FELT.md).
## Browser worker services

The [reserved preparation service](../../docs/rust/AUDIO-PREPARATION-SERVICES.md)
uses this decoder/resampler in four browser workers, sized by the exported Rust
preparation bound. Each job receives an actual renderer reservation first; decode
failure/cancellation settles before that credit is released. Fetch/worker glue
contains no LRU or resampling policy. Shared cache/pending application adoption,
readiness and media acceptance still precede selecting the website's Rust backend.
