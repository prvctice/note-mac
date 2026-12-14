# Shared voice-session ownership

The subsequent [browser voice-session service](BROWSER-VOICE-SESSION.md) binds
this owner and timer queue to WASM and adds retained MessagePort batch ownership.
The native adoption/package evidence below retains its original scope.

`rust/audio-control/src/session.rs` now owns the native host's logical voices,
opaque reservations, monotonic IDs, generation-stamped renderer leases and
logical/physical/forced cleanup accounting. `timers.rs` owns one wall-clock queue
for note cleanup, backing, Looper and metronome ticks. Native platform code
executes effects, supplies clocks and submits the existing ordered renderer queue.
The old native maps, counters and timer-dispatch policy are removed.

This continues the [all-nine voice controller](VOICE-CONTROL.md) migration. The
website still selects Web Audio synthesis. The new session and timer models are
portable Rust but are not yet bound into the browser application; this checkpoint
does not claim browser session, queue-pressure or cache/worker acceptance.

## Ownership contract

A reservation exposes its token before preparation so Organ can admit its held
key. Construction that never enters the transport can release that reservation;
an asynchronous missing receipt cannot. A committed note retains its physical
lease until the matching renderer retirement acknowledgment. Logical cleanup
does not grant capacity. Aborted preparations skip IDs without inflating the
accepted-voice or real-retirement counts.

Managed operations hold their original logical model across nested host calls.
No Rust borrow crosses an effect boundary. A notification must finish before
its model leaves the session, and nested/repeated cleanup counts it once.
An old operation or source-end notification cannot remove a replacement voice
whose renderer slot has been reused. Forced teardown is explicit, idempotent,
permanently closes the session and requires renderer destruction first.

All wall timers preserve deadline-then-ID order across musical and cleanup
payloads. A delayed interval fires once and schedules its next deadline from the
current wall time; it never replays an unbounded backlog. Cancel/clear retain ID
history, and exhausted IDs or invalid time arithmetic fail before mutation.

## Verification and delivery

The validation receipt records exact tests,
source/binary hashes and native package checks. Seven new integration tests
cover all-nine cleanup/retirement, reservation scope, wrong preparation,
reentrant notification and older operations, physical reuse before source-end,
and forced teardown. Four new unit tests cover voice ID exhaustion and shared
timer order, delayed repetition, cancellation, exhaustion and invalid clocks.
Existing native audio, callback allocation and window tests remain required.

The refreshed native package is `0d94230833a66638`, executable SHA-256
`d9e431cf3882d49675a5acc03c2c6ecfcbde9ca492ca47ca05220ceb2d0ffde2`.
Four hard-muted real-window checks pass at 48 kHz: Piano/Felt record/play and
reopen. The package resolves its own sample resources even when launched from
`/private/tmp`. Each run returns all warmed samples and real voice leases, joins
all workers, and closes without forced cleanup. The Piano and Felt GPU captures
were inspected; all nine selectors and the selected sound/track assignments
remain visible. This changes internal ownership, not the interface design.
The native audio suite passes 67 unit tests, four mixer integration cases and
five callback allocation guards. The native window passes 101 unit tests and
two sets of eight binary tests, strict Clippy and a release build. Shared control
passes five unit tests, seven session tests and five existing operation tests;
WASM compilation passes, without a new browser-session runtime claim.

Listening, physical MIDI, broader Tracks
acceptance and full native UI/visual/media parity remain separate work. This
does not activate a new website backend or deploy production.

Next: expose the shared session/timer owner to the browser adapter, retain ordered
commands through MessagePort pressure/refusals, connect shared sample-cache and
bounded worker ownership, then verify first-gesture readiness, interruptions,
recording/export and website capacity before selecting the new engine.
