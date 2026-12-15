# Shared voice control

`note-audio-control` executes the Suite and Rhodes control models for
the nine original instruments. See the [stock instrument definitions](../instrument/suite/)
for the current eleven instruments. It prepares the canonical construction message, retains
source identities and original detunes, and translates model effects into the
shared renderer's typed commands. It also owns logical voice IDs, renderer leases
and a deterministic wall-clock timer queue. It contains no synthesizer, audio
device, browser object or sample cache.

The native audio host now uses this crate. Its previous Suite/Rhodes effect
loops are removed. The browser has an ordinary-thread WASM boundary and a small
borrowed-buffer adapter; application/session adoption remains work. Website
synthesis still uses its previous backend.

## Effect ownership

Call `Voice::prepare`, submit its construction through the owned transport, then
drive each `begin`/`advance` operation one effect at a time. Execute the effect
after the Rust call returns. Clock reads remain separate for each source; Rhodes
envelope anchors use the renderer's actual generation-stamped gain, with its
initial intrinsic value represented by an absent publication.

Effects cancel pending sampled-note holds, update Organ key ownership, enqueue
render commands, manage cleanup timers and notify logical completion. Native
services execute these through the existing shared cache/key models and real
queue. The browser's full session/lease/cache/worker owner is not wired yet.
Prepared sampled sources become visible only after accepted attachment; a
released voice refuses late adoption.

An operation is bound to its logical owner and renderer token generation. A reply
for an old graph cannot advance a new owner even if that graph restarted numeric
lease generations. Invalid reply types leave the outstanding request
retryable. Queue refusal must retain/retry that effect or enter the host's failure
path; it must not be reported as `Reply::Error` and silently suppressed. That
reply represents an original host execution exception, including the controller's
existing stop/disconnect catch behavior.

Logical cleanup and renderer retirement are separate. `NotifyEnded` does not
release a physical lease. Only the matching real retirement acknowledgment, or
explicit accounted teardown after renderer destruction, can release it.

## Browser boundary

The ABI is version 1. Configuration is a canonical 32-field construction packet
from `note_audio_render::voice_wire`, including its original parameter clock.
`new` consumes its temporary configuration on success or failure. Operations and
owners have separate explicit free calls. Handle counts distinguish temporary
configurations, owners and operations.

Output view kinds are construction (0, 32 f64s), yielded effect (1, 12), outgoing
command (2, 32) and current state (3, 10). Commands use the same encoder/decoder
as the production AudioWorklet, not a second JavaScript message definition.
`boundary.rs` is authoritative for numeric fields and return statuses.

`src/audio/rust-voice-control.js` copies borrowed views and owns these handles.
It refreshes views on every access and runs no host callback under a Rust borrow.
Its disposal frees control resources; the application still owns timer
cancellation, sample holds, pending asynchronous effects and renderer cleanup.
`rust-render-node.js` supplies the actual Rhodes gain query through MessagePort;
the query neither estimates the envelope nor advances audio time.

## Verification and remaining integration

`npm run test:voice-control` builds native/WASM control and render binaries and
checks the real production AudioWorklet. Twelve all-nine programs cover six
rates and early/late construction. Native and WASM effects/state match exactly;
actual four-channel Worklet PCM matches native replay byte-for-byte. Host clocks
are frozen during each operation, timers are recorded and cleanup is explicitly
driven. This does not prove live application timers, queue-pressure scheduling,
first-gesture readiness or full interruption/recording/export behavior.

Native tests cover actual wall timers, cache preparation, logical/render
ownership and retirement. New independent tests cover per-note volume/pitch,
late sample adoption, generation isolation, invalid replies and actual gain
anchors. The full native suite includes a regression for Suite volume before
and after release; this previously lacked a native effect handler.

## Session and timer ownership

`session::Session` now replaces the native host's voice map, ID counter, lease
pool and lifecycle accounting. Reserve a token before instrument preparation
(Organ key admission needs it), then commit after construction enters the owned
transport. Abort only an unsubmitted or synchronously refused construction.
Reservation IDs and physical generations never wrap or reuse an old identity.
Aborted reservations do not count as accepted voices or renderer retirements.

`Session::run(id, command, &mut impl Effects)` is the one effect loop for every
host that owns voices: the host implements `session::Effects` (clock, pending
recordings, Organ keys, Rhodes gain, renderer messages, cleanup timers, end) and
the session advances the controller to completion. The native host and
`note-instrument-lab` both use it.

Begin and advance managed operations through the session. The original model
stays alive across reentrant host effects without holding a Rust borrow. Logical
removal occurs only after the notifying operation completes, exactly once.
Matching renderer retirement independently releases the physical slot. Source
end lookup still finds an older logical model after physical retirement/reuse.
`after_renderer_drop` requires prior renderer destruction and permanently closes
the session, accounting forced slots separately from successful retirement.

`timers::Timers` replaces the native cleanup, backing, Looper and metronome timer
map. All kinds share deadline-then-ID order. Delayed repeating timers fire once,
reschedule from the current wall sample and keep their IDs; cancellation and
clear never reset the ID history. IDs exhaust before insertion. Invalid or
non-advancing time geometry cannot create an infinite repeating dispatch loop.

Native adoption and its evidence are recorded in [voice session](../../docs/rust/VOICE-SESSION.md).
`session_boundary.rs` now exposes the same session/timer owner to the browser
service through `src/audio/rust-audio-session.js`. Its separate owner/operation/
batch handles share the single-voice codec. Views 0/1/2/3 contain 12 effect,
32 command, 10 voice-state and 15 session-state values respectively. Construction
assigns its token inside Rust. Temporary configurations are consumed on refusal.

`outbox::Outbox` retains confirmed refused suffixes ahead of new arrivals. Exact
scoped receipts remove accepted prefixes once; known non-delivery permits retry,
while uncertain delivery retains/faults the flight until renderer destruction.
The facade reports local queue fullness without advancing the outstanding effect
or translating it into a controller exception. The browser node now reports
typed admission refusals and failures before `postMessage` delivery.

See [browser voice session](../../docs/rust/BROWSER-VOICE-SESSION.md) for the
six actual-browser service cases and the distinction from application adoption.

The remaining application work is shared cache/pending/worker orchestration,
the application effect pump, readiness and all recording/export services.
The subsequent [audio preparation service](../../docs/rust/AUDIO-PREPARATION-SERVICES.md)
now executes Organ-key effects through the same Rust ledger as native and supplies
pre-reserved four-worker FLAC preparation. Connecting shared cache/pending policy
and the application pump remains work. Session view 4 reports retained Organ keys.
Website polyphony and track-capacity parity must be verified before activating
the new backend. The full visual/UI/session/native product goal remains active.
