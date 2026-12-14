# Shared loop persistence coordinator

Accepted local package `b8d46e6fa18d0854` moves autosave/restore policy into `LoopPersistence` in [`loop_persistence.rs`](../../rust/src/loop_persistence.rs). The website continues using its current loop format, timers, Promise chain and IndexedDB store. Native callers can execute the typed policy against a file store without browser objects. The checked preview is [port 8803](http://127.0.0.1:8803/note/?mute=1). Bound validation records the accepted source, tests and package. Nothing was pushed or deployed.

```mermaid
flowchart LR
  Looper["Existing shared Rust Looper<br/>Notes and snapshots"] --> Capture["Host captures record, tempo and timestamp"]
  Changes["Change · flush · restore"] --> Policy["Rust LoopPersistence<br/>Readiness · restore protection · write admission"]
  Policy -->|ordered write ticket| Executor["One serial platform executor"]
  Capture --> Executor
  Executor --> Storage["IndexedDB now<br/>Native file service later"]
  Storage -->|read / failure replies| Policy
```

Rust owns ready, pending, restoring, unreadable and timer-admission state, plus ordered captured-write tickets. The adapter does not retain a competing copy of those flags. Timer handles and record/Promise references stay in the host. The existing Rust loop-format validator checks the captured record; the coordinator chooses Put, Remove or TooLarge. No note catalog, generic persistence framework, alternate serializer or audio-thread state is introduced.

A ticket authorizes an admitted write to **start**, in admission order. It is not an acknowledgment that storage committed. The host's single Promise chain owns the actual operation through completion before beginning the next ticket. A native host must honor the same serial-executor contract. Records, tempo and timestamp are captured before waiting for earlier writes; `storage.put/remove` is resolved against the current storage object only when the queued effect starts.

The normal methods keep their original synchronous/async boundaries. An idle, unreadable or oversized `flush()` returns the same existing chain. Synchronous timer callbacks run before their returned handle is installed. The restore predicate observes pending edits before reading `looper.state`; a reentrant state getter cannot retroactively change that observation. Loading suppresses save notifications with the original boolean semantics. Read or load failure permanently protects that instance's existing stored loop from replacement and deletion. No latest-request-wins policy was added to overlapping restores.

Explicit `dispose()` is additional lifecycle support. It rejects new synchronous change/flush calls, cancels an unentered timer, drains already admitted writes and keeps the native owner until the write chain and entered reads settle. A read finishing after disposal is still observed and returns false without loading. An already entered IndexedDB operation is not described as cancelled. Cleanup attempts owner release even if timer cancellation throws; the first cleanup error is reported through the disposal Promise. Ordinary calls add no Promise turns.

The scalar ABI has five exports (`version`, `new`, `free`, `live`, `command`), no borrowed memory views and no new dependency. Owners are nonreused IDs and free idempotently. Structural flags, operation codes and ticket identities are strict. The typed API is directly usable from Rust; browser numeric opcodes do not define the native application architecture.

Validation uses the exact pre-migration TypeScript transpilation in `tests/reference/loop-autosave.mjs`, with compiler/source/output hashes in the reference manifest. The test relocates only its two imports to current shared validation/storage modules. It compares complete effect traces and intermediate microtask observations against the actual emitted host and compiled WASM. Separate original persistence and Looper-host suites remain unchanged and require that the Rust coordinator was actually used.

The application-level browser gate runs in a fresh muted profile against an immutable package and real IndexedDB. It injects failures at the actual loop request boundary, independently reads stored records and reloads the app. The required outcomes are preservation after unreadable restore, failed write and failed deletion; recovery of later writes; successful deletion across reload; and no unexpected page exceptions. This does not claim physical-disk fault coverage, native file integration or performance improvement.

## Verified result

- 292 native core tests, including eight new typed/ABI cases; strict Clippy; 202 TypeScript files.
- 18 unchanged-original scenarios, 467 exact effect-trace rows and 261 intermediate microtask observations; 12 lifetime/ABI cases, plus explicit queued-ticket order/rejection/recovery.
- All 149 default regressions pass, with zero failures/timeouts and six skips. Both unchanged persistence/Looper-host fixture suites explicitly construct the Rust coordinator.
- Eleven actual packaged-browser checks cover unreadable restore, exact last-good-record preservation after write/delete failure, recovery, successful deletion and reload, with zero page exceptions. The retained records and injected request traces were independently recomputed.
- Packaged offline boot, keys/MIDI sound, a stored Sound take, WAV/MIDI/Session export, identical re-export after reload and restored eight-note loop playback pass.

The required domain count is 44. The 2,792,056-byte core remains import-free and adds five scalar exports. No native file host, native persistence interface or audio-backend switch is claimed by this policy port. Earlier previews remain available, including [the timeline checkpoint](TIMELINE.md).
