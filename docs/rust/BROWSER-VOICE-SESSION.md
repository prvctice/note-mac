# Browser voice session and retained transport

The subsequent [Organ and sample preparation services](AUDIO-PREPARATION-SERVICES.md)
connect the real Rust key ledger and pre-reserved FLAC worker/resource lifecycle.
The prepared-fixture evidence below retains its original scope; cache and full
application adoption remain separate gates.

The ordinary-thread browser service now uses the same Rust `session::Session`
and `timers::Timers` adopted by the native host. A bounded `outbox::Outbox`
retains ordered packets through MessagePort admission. This is a service
integration checkpoint; the website still selects its previous audio backend.

`session_boundary.rs` exposes opaque session, managed-operation and batch
handles. `src/audio/rust-audio-session.js` copies views, dispatches service calls
and submits one bounded batch at a time. Rust owns logical voice IDs, renderer
tokens, timer deadlines, queue capacity, batch identity and receipt policy.
Single-voice and session boundaries share construction, command, reply, state
and effect codecs rather than maintaining two numeric protocols.

## Delivery ownership

Configuration buffers are consumed on success and refusal. Construction reserves
its renderer token inside Rust and enters the retained queue before returning a
logical ID. The browser service defaults to 4,096 queued packets, with a supported
configuration range of 1–16,384. A batch contains at most 256 packets; the
production renderer independently has a 4,096-command admission queue.

Only an exact session-scoped batch receipt removes its confirmed accepted prefix.
The refused suffix remains ahead of commands added while that batch was out.
Synchronous `postMessage` failure proves non-delivery and permits retry. Missing,
malformed or otherwise uncertain receipts fault and retain the original batch;
they cannot replay it or free admission. Disposal after confirmed renderer
destruction accounts discarded commands separately from delivery and real voice
retirement. Freeing an opaque batch handle alone never removes queued commands.

The worklet reports the numerical refusal status and accepted prefix. The node
adapter distinguishes confirmed refusal from a failure before submission. A full
renderer queue is an ordinary retained suffix, never `Reply::Error` to a voice
controller. Local outbox pressure likewise requires retaining the outstanding
operation/effect until admission succeeds, or entering explicit fault teardown.
The facade's operation and batch objects are scoped by object identity, including
when independent WASM instances happen to use identical numeric addresses.

## Evidence

`npm run test:audio-session` checks Rust tests/strict Clippy, builds both WASM
modules and uses an actual muted headless browser. The receipt
binds the source snapshot, binaries and reports. Six service cases pass:

- Scoped/stale/malformed receipts and known non-delivery preserve ownership.
- A locally refused voice effect remains outstanding and retries after capacity
  returns, without inventing renderer retirement.
- A simulated lost acknowledgment after actual worklet admission prevents
  replay and retains ownership until acknowledged renderer destruction.
- Actual renderer pressure accepts three packets from a 20-packet batch after
  4,093 queued commands. Rust retains the other 17; all 4,113 mixer commands are
  subsequently acknowledged exactly once. A real wall timer cleans a logical
  voice while audio is suspended, retaining its slot until real retirement.
- Live 44.1 and 48 kHz MediaStream sinks exercise all nine instruments, actual
  Rhodes gain queries, volume/pitch/release, timer/source-end cleanup and real
  voice/sample returns. No node connects to the speaker destination.

These prepared fixtures publish two deterministic sampled recordings in advance
and record delegated cache/Organ-key effects. They do not establish browser
asset-cache/worker or multi-key Organ services, real user-gesture readiness,
long-running application pumping, full interruptions, recording/export, device
performance or website capacity parity. They do not replace those acceptance
gates. The established six-rate controller/actual-PCM and browser-renderer
regressions also pass: 12 prepared native/WASM controller programs with exact
four-channel worklet PCM, 12 renderer replay cases, four input-bus cases, eight
live suspension contexts, transferred-PCM refusal/retry and debug/release pull
guards with zero allocations/frees. Rust control passes ten unit tests, seven
session integration tests and five operation tests, plus strict Clippy. The
native audio host passes all-target compilation; no new native window/device or
listening run is claimed for this browser-only checkpoint.

Next: connect shared sample-cache/reservation/worker and Organ-key ownership to
the service, compose its ordinary-thread effect pump with the existing graph,
then verify full website readiness, interruptions, recording/export and capacity
before selecting the Rust backend. Native preview `0d94230833a66638` and its
listening-test instructions remain unchanged. The full Rust visual/UI/session
and native product goal remains active; nothing was pushed or deployed.
