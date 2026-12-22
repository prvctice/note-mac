# Audio asset preparation

`decode_flac(encoded_bytes, target_rate)` prepares an immutable `note_dsp::sample::Pcm` at the host's sample rate. It runs outside the audio callback and builds for native code and WebAssembly. Hosts supply the bytes; decoding reads no files and plays nothing.

Claxon decodes known-length mono or stereo FLAC with 4 to 24-bit samples. Input is limited to 16 MiB and PCM to 8,000,000 frames per channel, at rates from 8 to 384 kHz. Geometry, length, frame CRCs and truncation are checked before a complete recording is returned; failed input never returns partial audio. These are preparation limits, not a bound on the cache.

At the file's own rate, conversion keeps the browser decoder's integer sample policy, including asymmetric scaling of signed 16-bit data. Other rates use a zero-padded 32-tap, 32-phase windowed-sinc converter. Channels stay independent, with no alignment, normalization or trimming. [Third-party notices](THIRD-PARTY.md) name the algorithm reference.

The `cache` module tracks LRU order, four concurrent preparations, generation checks, pending-note holds, entry and byte limits and ownership return. It holds no PCM and does no I/O. The [native piano host](../native-audio/src/control/piano_host.rs) supplies the workers and the ordered handoff to the renderer.

The scalar `note_asset_*` ABI is a preparation interface: one host owns a handle and its encoded scratch buffer, decode may be retried after a failure, a successful result is immutable, and every handle is freed outside the callback.

`node scripts/test-audio-assets.mjs` runs unit checks, lint and native, WebAssembly and browser comparisons on FLAC fixtures. `NOTE_ASSET_ARTIFACTS`, `NOTE_ASSET_FILES` and `NOTE_ASSET_RATES` keep reports or narrow a run.
