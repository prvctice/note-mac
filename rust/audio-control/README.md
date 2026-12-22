# Shared voice control

`note-audio-control` executes the Suite and Rhodes control models for
the nine original built-in instruments. The fifteen stock instruments are
[definitions](../instrument/suite/). It prepares the canonical construction message, retains
source identities and original detunes, and translates model effects into the
shared renderer's typed commands. It also owns logical voice IDs, renderer leases
and a deterministic wall-clock timer queue. It contains no synthesizer, audio
device, browser object or sample cache.

The native audio host uses this crate, and it has a WASM boundary with a small
borrowed-buffer adapter for the browser.

## Effect ownership

Call `Voice::prepare`, submit its construction through the owned transport, then
drive each `begin`/`advance` operation one effect at a time. Execute the effect
after the Rust call returns. Clock reads remain separate for each source; Rhodes
envelope anchors use the renderer's actual generation-stamped gain, with its
initial intrinsic value represented by an absent publication.

Effects cancel pending sampled-note holds, update Organ key ownership, enqueue
render commands, manage cleanup timers and notify logical completion. Native
services execute these through the existing shared cache/key models and real
queue.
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

A caller refreshes views on every access, since WASM memory can grow, and runs no
callback under a Rust borrow. Freeing the handles frees control resources only;
timer cancellation, sample holds, pending effects and renderer cleanup stay with
the caller.

## Verification

Native tests cover actual wall timers, cache preparation, logical/render
ownership and retirement. New independent tests cover per-note volume/pitch,
late sample adoption, generation isolation, invalid replies and actual gain
anchors. The full native suite includes a regression for Suite volume before
and after release, which needs a native effect handler.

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

`session_boundary.rs` exposes the same session/timer owner to WASM. Its separate owner/operation/
batch handles share the single-voice codec. Views 0/1/2/3 contain 12 effect,
32 command, 10 voice-state and 15 session-state values respectively. Construction
assigns its token inside Rust. Temporary configurations are consumed on refusal.

`outbox::Outbox` retains confirmed refused suffixes ahead of new arrivals. Exact
scoped receipts remove accepted prefixes once; known non-delivery permits retry,
while uncertain delivery retains/faults the flight until renderer destruction.
The facade reports local queue fullness without advancing the outstanding effect
or translating it into a controller exception.
