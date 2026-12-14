# Prepared Piano and Felt sound graphs

Piano and Felt now render through the common Rust instrument engine from prepared
mono/stereo PCM. This completes their dry sound graphs: recorded velocity-layer
selection and gain sum, sample pitch/detune, stereo tone/body filters, authored
envelopes, note volume and source completion. The native app still offers its
seven connected instruments. The later [Rust asset preparation](AUDIO-ASSETS.md)
accepts FLAC decoding/resampling. Dynamic loading and host ownership must be
connected before these two become selectable there or replace Web Audio
on the website.
The later [ownership checkpoint](SAMPLED-OWNERSHIP.md) accepts runtime resource
transfer, native returns and waiting-note source attachment; the actual background
loader and Sound controls remain integration work.

## Ownership and execution

`piano::Plan` selects one recorded root and the original adjacent velocity layers.
Readiness includes the zero-weight neighbor at a layer boundary; only layers with
gain at least 0.001 become render sources. Source identities are compact and match
the existing voice controller's effect indices. Piano and Felt share resources
and source construction; Felt supplies its original attack, release, level, darker
lowpass and body shelf.

`InstrumentEngine::prepare_piano_sample` installs immutable `sample::Pcm` into a
bounded `piano::Bank` before the clock or any voice starts. The bank has at most
64 entries and 192 MiB of PCM; it rejects duplicate keys and excess residency.
Each voice retains fixed source/filter state and borrows PCM by its stable key.
There is no eviction, replacement, decoding, allocation or PCM destruction in the
render path. This preparation bank is a foundation for resource ownership, not a
complete dynamic decoded cache.

Piano and Felt use the existing `StartInstrument`, voice controls and stereo
output. Their numeric codes are additive (7 and 8); earlier codes remain stable.
Natural source completion is observable separately from logical voice cleanup.
Release/stop do not silently recycle the owning render slot; the host/controller
must deliver `Clean`/disconnect. Stale IDs cannot disconnect a reused slot.
Positive skipped-pull clock jumps with active sampled voices remain rejected.

The additive scalar `note_piano_sample_*` WASM functions copy planar upload
scratch into immutable bank PCM before rendering. Mutating or cancelling scratch
cannot mutate a prepared recording. Calls are exclusive to the owning host
thread; scratch allocation and cancellation are preparation operations outside
the audio callback. The proof driver accepts `--sample root layer rate channels
input.f32` for interleaved prepared test inputs. These are engineering interfaces,
not new session or save formats.

## Sound and lifecycle evidence

The accepted matrix compares complete Rust native and actual WASM output against
the frozen original browser instruments using identical PCM. It covers **288
cases** at 8, 22.05, 44.1, 48, 96 and 192 kHz: velocity boundaries, root selection,
fractional onset, tone/level, release/stop, pitch and volume targets, overlap,
explicit cleanup, natural endings, mono/stereo and unequal layer lengths.
Twenty-four cases use all four existing C4 velocity recordings, decoded by the
browser at each rate. This isolates complete graph playback; it does not establish
a Rust FLAC decoder or decode-time resampler.

Unchanged sound gates are maximum absolute error **1e-5** and SNR **80 dB**, without
alignment, fitting or normalization. Native/WASM PCM is byte-identical in every
case, and WASM memory remains stable after preparation. The
validation receipt records exact final metrics,
binaries, reports and regression checks. `npm run test:dsp` includes the matrix.

The allocator guard starts, targets, releases, stops and cleans sixteen mixed
Piano/Felt/Glass voices, then reuses the slots. It observes zero allocations and
frees during those operations and rendering. Separate tests cover incomplete
readiness, immutable residency, capacity, source identities, natural completion,
explicit cleanup, old IDs, upload error/retry and late preparation rejection.
These tests do not accept the future asynchronous host-loading protocol.

## The natural-tail correction

The first complete comparison exposed a Felt tail difference after the final
stereo sample ended. The original browser graph's maximum-channel input then
falls back to mono and reinitializes its biquad kernels. That clears filter
history at the next render quantum. Rust now tracks the active source channel
count at that boundary and resets its existing fixed filter storage.

This interpretation follows Chromium's [input channel calculation](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/audio_node_input.cc)
and [biquad channel reinitialization](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/biquad_filter_handler.cc).
A controlled diagnostic forcing the original filters to stay stereo removed the
mismatch with Rust's previous tail. Acceptance uses the original automatic
channel behavior; the diagnostic override is disabled. A regression retains the
last partial quantum and checks the following silent block without retiring its
logical voice. Failed vectors and diagnostic results remain retained.

## Next application work

Connect generation-safe prepared-resource ownership to renderer leases, then
bounded loading/cache concurrency, cancellation, retry and readiness. The later
[asset checkpoint](AUDIO-ASSETS.md) verifies Rust FLAC decoding and decode-time
resampling against all 120 existing recordings. Native Piano/Felt selection, saved preferences, track
sound changes, recording/playback/reopen and device teardown require application
acceptance. Website startup, suspension and complete DSP activation remain work.

This checkpoint changes no production deployment, website backend, preview
package or native development bundle. It establishes sound and lifecycle behavior
from prepared resources; listening and performance remain separate checks. The
complete shared Rust rewrite goal remains active.
