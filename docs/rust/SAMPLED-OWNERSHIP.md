# Sample ownership and pending Piano/Felt notes

The shared renderer now accepts prepared PCM while its clock is running, retains
recordings across cache eviction and returns retired PCM to the control thread.
Piano/Felt can also create a silent logical voice before samples arrive and attach
sources later without restarting its envelope. The native audio queue carries
these operations. [Native Piano/Felt integration](../../rust/native-audio/src/control/piano_host.rs) now adds
the background loader, shared cache policy, Sound controls and packaged recordings;
the native selector has nine instruments. The graph proofs below remain distinct
from the real application and worker verification.

## Resource lifetime

`piano::SampleToken` identifies one slot and generation. A `PreparedSample` owns
immutable PCM, its key and token. Runtime installation moves that owner into the
bank; rejection returns it intact. The bank allocates 256 ownership slots before
rendering and publishes at most 64 cache entries/192 MiB. This is a cache limit,
not a total memory bound for held, returned or preparing recordings.

Cache residency and ownership are separate. `evict` removes the cache mapping;
pending users with a valid grant can still attach that generation. `retire`
withdraws new uses, while existing voices retain their original recording.
Actual source readers are acquired atomically for the entire validated pair and
released at logical cleanup. A zero-weight readiness neighbor has no render
reader. Natural source completion alone does not reclaim a logical voice or PCM.

`take_retired` moves an unused retired owner back to the host. It never destroys
PCM on the callback. A full return path must keep that owner in the bank or a
bounded pending handoff until the control thread can receive it. Slot generations
never wrap into an old identity; a stale token cannot evict or bind a replacement.
The earlier `prepare_piano_sample` is still a before-clock compatibility API;
runtime hosts use explicit tokens and ownership-preserving installation.

## Waiting notes

`StartPendingPiano` admits the existing logical envelope at its requested onset,
with zero actual sources. Volume and envelope time continue while waiting; the
most recent pitch bend is retained. `attach_piano_sources` validates both required
resources, including a zero-gain neighbor, then starts actual sources at the
later of requested onset and current frame. Its envelope keeps the original
clock. Partial or stale pairs acquire no readers.

Release, stop, Clean and an authoritative controller envelope prevent late
attachment. Cleaned/released voices intentionally remain silent rather than
reviving when loading finishes. The shared `VoiceControl` remains the logical
authority; it already asks the host for the current source array per operation.
No replacement music controller is introduced.

## Native handoff

Voice controls, Organ controls and sample install/evict/retire operations share
one ordered bounded queue. Native `CommandPort` reserves a sample credit before
loading and publishes it once. Failed queue submission returns PCM to the caller.
Only unpublished reservations can be withdrawn locally. A published credit stays
occupied through queueing, rendering and the return queue; the control thread
releases it after receiving the actual returned owner.

Sample operations have typed resource acknowledgments, independent of voice
tokens. An attachment carries the latest logical bend and uses the existing voice
generation guard. The return queue has the same capacity as the 256 credits;
the renderer bounds normal retirement work to eight owners per block and retains
ownership under backpressure. File access, decoding, cache LRU/loading policy and
final destruction belong on the other side of this boundary.

## Verification

All **408** native/actual-WASM/frozen-browser graph comparisons pass at six rates:
the previous 288 prepared-voice cases plus 120 controlled pending cases. They
cover late and before-onset readiness, attack-time attachment, stored bend/volume,
release/stop/Clean before readiness, failed loading, shared layers/overlap and
natural endings. Only fetch/decoder readiness is controlled in the pending oracle;
the frozen load/cache/voice-start implementation remains unchanged. These cases
do not accept actual background jobs or application cache behavior.

All 448 other modal and 80 Glass comparisons pass. DSP tests cover resource
replacement while held, incomplete-pair atomicity, eviction with pending grants,
pool saturation, old generations, failed voice admission, zero-weight neighbors
and cleanup. The shared allocator guard observes zero allocations/frees across
runtime transfers, attachment, eviction, rejection, delayed returns and reuse.

The native callback guard additionally covers a full command queue with ownership
returned for retry, after-clock installs, delayed pending notes, held eviction,
natural completion before cleanup, actual handbacks/credit reuse, stale voice
controls and release-before-attach. It returns all four PCM owners, drains credits
and voices, and measures zero callback allocations/frees. The existing native
audio and window tests pass. These are simulated callback and widget checks;
there is no new Piano/Felt device/window session or listening/performance claim.

The validation receipt identifies exact
sources, reports, binaries and logs. The standard DSP command now includes the
pending graph cases. [Rust decoding/resampling](AUDIO-ASSETS.md) is accepted
separately. Connect shared cache/loading policy, bounded background jobs, pending
requests, cancellation/retry and shutdown, then expose both sounds and verify the
actual native playing, Tracks and save/reopen workflows. Website activation and
the complete Rust rewrite remain active work. No package, push or production
deployment changed at this checkpoint.
