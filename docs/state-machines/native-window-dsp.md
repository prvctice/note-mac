# Implicit state machines: native-window, dsp, instrument

Area: `rust/native-window/src`, `rust/dsp/src`, `rust/instrument/src`. Read-only audit.
All paths below are relative to the worktree root (``).

Where the brief's topics live outside the three directories I read them where they live and say so:
- Voice allocation, release stealing and the custom-plan install handshake are in `rust/native-audio/src/control.rs` and `control/custom_host.rs`.
- The sustain pedal model is `rust/src/midi_input.rs` (core) plus `rust/native-audio/src/control/midi_host.rs`.
- The open-song page driver is `src/desktop/songs.ts` and `src-tauri/src/songs.rs`.
- `dsp` has NO voice stealing: a full engine returns `Error::Capacity` (`dsp/src/lib.rs:2571`), and the policy comment at `lib.rs:1514` says it belongs to the music layer.

Confidence tags: [confirmed] = I traced the code path and it holds as written. [suspected] = plausible but depends on timing or a failure I could not exercise.

## Ranked index

| # | Machine | Location | Risk |
|---|---------|----------|------|
| 1 | Open-song cycle (begin / load / save / finish, journal, recovery) | `rust/native-window/src/songs.rs`, `src/desktop/songs.ts:113-127`, `src-tauri/src/songs.rs` | high |
| 2 | Song-level undo (`pending` delete or clear) | `src/desktop/songs.ts:134-160,239-270` | medium |
| 3 | Sustain pedal: `held` / `pedalled` / `sustain`, and physical vs model pedal | `rust/src/midi_input.rs:1035-1145`, `native-audio/.../midi_host.rs:109-125`, `native-window/src/midi.rs:289-330` | medium |
| 4 | Loop-file persistence pipeline lifecycle | `rust/native-window/src/persistence.rs` | medium |
| 5 | Custom instrument version install and swap (3 parallel slot arrays + renderer bus states) | `native-audio/.../custom_host.rs`, `instrument/src/live.rs` | medium |
| 6 | MIDI keyboard connection lifecycle | `rust/native-window/src/midi.rs:60-330` | medium |
| 7 | Modal voice envelope and release/stop, incl. pending sampled voices | `rust/dsp/src/lib.rs:667-1100,2195-2330` | medium |
| 8 | Release stealing and capacity refusal | `native-audio/src/control.rs:708-870` | medium-low |
| 9 | App window close / stop / input-enable lifecycle | `rust/native-window/src/app.rs:166-182,351-380,512-535,2085-2115` | medium-low |
| 10 | Session control-thread lifecycle (draining, emergency latch, saves) | `rust/native-window/src/session.rs:640-692,880-1560` | medium-low |
| 11 | Computer/pointer keyboard `sounding` mirror | `rust/native-window/src/keyboard_input.rs`, `keyboard_surface.rs` | low-medium |
| 12 | Panel-open booleans | `rust/native-window/src/app/instrument.rs`, `instrument/tracks.rs:814` | low |
| 13 | Dsp engine admission partial failure (organ cabinet) | `rust/dsp/src/lib.rs:2492-2660` | low |
| 14 | Mixer drain sub-phases inside `Phase::Running` | `rust/dsp/src/mixer.rs:408-560` | low |
| 15 | Instrument selection (two-field choice, `follow_queued`) | `native-audio/.../instrument_host.rs` | low |
| 16 | Loop-load control/loader | `rust/native-window/src/loop_load.rs` | low |
| 17 | Note command pending + editor | `app/instrument/tracks.rs:10,145-195` | low |
| 18 | Piano sample state and click voice flags | `dsp/src/piano.rs`, `dsp/src/click.rs` | low |

---

## Explicit machines (one line each, done right)

- The open-song journal has no enum (only `Index.opening: Option<Opening>`), so it is implicit: see #1.
- `instrument/src/live.rs:223` `Bus { Free, Bound, Draining{since} }`, transitions in `install` / `remove` / `poll` / `bind`: explicit and well-formed.
- `dsp/src/mixer.rs:408` `Phase { Free, Running, Done }` for drains (but see #14 for sub-phases inside Running).
- `dsp/src/voice_control.rs:164` `Step` enum (about 20 steps) driving a coroutine-style `Operation`. The `VoiceControl` flags (`initialized`, `finished`, `released`, `fade`, `timer`) are a small implicit lifecycle next to it, ported from the JS reference.
- `dsp/src/prepared_events.rs`: `DeliveryPhase { Queued, Claimed, HandoffAttempted }`, `ReservationPhase { Local, HandoffAttempted, RenderOwned }`. `Reservation.cancelled: bool` is an orthogonal flag beside the phase.
- `dsp/src/glass_pending.rs:13` `Intent`; `dsp/src/click_route.rs` `RenderStatus { Running, Disposed, Faulted }`, `Retirement`, `Report`.
- `native-window/src/session.rs:700` `SessionMode`; `app.rs:22` `Qa` (QA script selector; `qa_step` is a manual step counter indexing time tables, harness only).
- `persistence.rs:36` `RecordKind`; the write ticket admission itself is the core `LoopPersistence` model.
- `native-audio/.../custom_host.rs` `PlanOutcome { Bound, Waiting, Refused }` and `CustomNote { NotCustom, Missing, Waiting, Playable }`. These are explicit derived views over implicit storage (#5).
- `native-window/src/loop_load.rs` `Control` (request identity) and `Loader.active: Option<Pending>`: a tiny Idle/Preparing machine, well guarded.
- Selection and MIDI policy are core `selection::Command` / `midi::Command` coroutines (`rust/src`), explicit effect protocols.

---

## 1. Open-song cycle (HIGH)

**Location.** `rust/native-window/src/songs.rs` (`Songs`, `Index`, `Opening`; `recover` :405, `create` :526, `begin_open` :553, `finish_open` :595, `abort_open` :630, `delete` :668, `restore` :701). Driven by `src/desktop/songs.ts` `openSong` :113-127, `exclusive` :128, and `src-tauri/src/songs.rs` `desktop_songs`.

**States (plain words).**
1. Idle (current song = loop file).
2. Journaled (opening recorded, current song's loop file not yet moved).
3. Moved (current song's music safe in `songs/<from>.json`, `current-loop.json` absent).
4. Target loaded and saved (`current-loop.json` = target's music).
5. Finished (journal cleared, duplicate removed).
Plus the exits: Aborted (previous song back), Interrupted (crash, completed or rolled back by `recover`).

**Representation.** No state enum. The state is the cross-product of:
- Rust: `Index.opening: Option<Opening{from,to,from_empty}>`, `Index.current`, and the presence and equality of three files (`current-loop.json`, `songs/<from>.json`, `songs/<to>.json`), judged by `regular()` and `same_song()`.
- TS: `busy`, `pending`, `list`, plus `revisionNow()` compared before and after.
- Tauri: `Action::BeginOpen` pre-checks (closing, loading, storage.error, recording).
The "phase" is inferred from file presence, never stored.

**Transitions (where).**
- Idle -> Journaled: `begin_open` :553-571 (writes `opening`, `save()`).
- Journaled -> Moved: :572-584 `move_file`, then a second `save()` for `modified`.
- Moved -> Loaded: the page `loadDocument` (`songs.ts:100-107`) and `desktopSave`.
- Loaded -> Finished: `finish_open` :595-627.
- Aborted: `abort_open` :630-655.
- Crash: `recover` :405-452, a decision table over (loop present, from_file present, from_empty, to_file present).

**Invalid or impossible combinations that are representable.**
- `opening = Some` in memory while on disk it is `None` (the journal `save()` failed). Reachable. See B1.
- `opening = Some` with the page not running an open (TS `busy=false`). Reachable by a webview reload or a throw between begin and finish. See B3.
- `current-loop.json` and `songs/<from>.json` both present after a successful move (a late autosave commit from the storage thread re-creates the loop file). Designed for (`abort_open` and `recover` handle it) but the late-commit window is real.

**Duplicated ownership.**
- "An open is in progress" is held by Rust `Index.opening` AND TS `busy`. They are not reconciled: `list` does not return `opening`, and the TS startup `refresh()` never calls `abortOpen`.
- "Recording" is vetoed in three places with different predicates. TS `passing()` (`songs.ts:86`) checks recording, countIn, waiting, and `holds`. Tauri `desktop_songs` checks only `Mode::Recording | Overdubbing`. The engine's looper holds the truth.
- Song-level `modified` in the index vs file mtimes (`list()` takes the max).

**Bugs.**
- B1 [confirmed by reading] `begin_open` :562-571: `self.index.opening = Some(..); self.save()?;` has no rollback on a failed save (the later `move_file` error path does roll back at :576-581). A failed journal write leaves memory `opening=Some`, disk `None`. Every later `begin_open` returns "Another song is still opening." and `export_music` is refused ("a song is still opening", `src-tauri/src/songs.rs`) until restart. Same for the second `save()` at :588 after the move succeeded (`entry_mut(&from)?` or `save()?` fails): loop file already moved, TS never gets `document`, never calls `abortOpen`. After a restart `recover` picks the target and sets the edited current aside under `songs/cleared/interrupted-*.json` (nothing lost, but the session shows a different song than the user had open).
- B2 [suspected, data loss] A save failure after a successful load. TS (`songs.ts:121`) does `desktopSave().catch(fail)` then `finishOpen`. If the load went through but the save to `current-loop.json` failed (disk full or permissions), `finish_open` sees `own` exists, differs from the loop, and the loop is absent. That branch (:604-611) is written for "load refused, page saved the previous song again", so it calls `abort_open`, which moves P back to `current-loop.json` and keeps `current = from`. But the looper holds T's music. The next autosave overwrites P's file with T's music. P's original is gone (only its `from_file` was moved back into the loop slot and then replaced). T also remains in `songs/<to>.json`, so T is duplicated and P lost. A refused load and a failed save are indistinguishable to the engine because the success marker is "a file exists".
- B3 [confirmed by reading] No reconcile after a webview reload or dev HMR mid-open: Rust keeps `opening`, the page restarts with `busy=false`, `list` omits `opening`, and nothing sends `abortOpen`. Opening any song fails with "Another song is still opening" until the process restarts (restart runs `recover`).
- B4 [suspected, corruption] `openSong` catch (`songs.ts:116-118`) treats `revisionNow() !== before` as "the load went through" and continues to `finishOpen` instead of aborting. `before` is read before `beginOpen`. Anything that bumps the loop revision in that window (an audio take committing, a MIDI note recorded by the engine, an undo, a tempo change) makes `desktopLoadLoop` refuse on its revision guard, yet the page proceeds. Then `finish_open` finds loop = P' (the edited previous song), `!same_song(own, loop)` true, but `same_song(loop, from_file)` false because P' differs from the moved P, so it finishes: `current = T` with P's edited music, T's real file moved to `cleared/opened-*.json`, and P's file pre-edit. Song T now plays P's music. Mitigated only by the narrow window and the Rust recording veto.
- B5 [suspected, low] Between `desktopSave()` resolving (`songs.ts:115`) and `begin_open`'s move, a late storage-thread `Commit` of the newest edits can rename a staging file over `current-loop.json` after the move; the target's load then overwrites that file, so the last edits of P (never in `songs/<from>.json`) are lost.
- B6 [confirmed] `create()` makes the song (and saves the index) before `openSong`; a refused open leaves an empty song in the list (documented trade-off).
- B7 [confirmed, low] `restore()` does `move_file(trash -> song)` which silently replaces an existing `songs/<id>.json` (e.g. a leftover). Ids are unique so only reachable after hand edits.
- B8 [confirmed, low] `recover()` when `opening.to` is unknown: keeps `from` (or current) but silently drops `opening` without checking `to_file`.

**Risk.** High. This is the only place where a single sequence can lose a user's only copy of music, the safeguards are file-presence heuristics, and two owners (Rust journal, TS `busy`) are never reconciled.

**Fix.** Make `Opening` carry an explicit phase: `enum OpenPhase { Journaled, Moved, Loaded }`, and have `begin_open`/`mark_loaded(id)`/`finish_open`/`abort_open` be the only transitions, persisted with each step. The page reports "load done" explicitly (with the receipt revision) instead of Rust inferring it from files. Expose `opening` in the `list` reply and have the page call `abortOpen` on startup when it finds a stale journal. Roll back `opening` on any failed `save()` in `begin_open`.

---

## 2. Song-level undo state (`pending`) (MEDIUM)

**Location.** `src/desktop/songs.ts:134-160` `offerUndo`/`endUndo`, `pendingValid` :211-218, `undoesFirst` :221-225, `watch` :239-270, and `clearAll` :200-208.

**States.** None; Delete-undoable (30 s); Clear-undoable-but-revision-unpublished; Clear-undoable; Expired.

**Representation.** `pending: Pending | null` with `kind: 'delete'|'clear'`, `revision: number|null` (null = "the clear has not published yet"), `before`, `expires`, plus the module-level `expiry` timer and the `lastValid`/`lastFirst` change-detection flags.

**Transitions.** `offerUndo` (create), `watch()` subscription (assigns `revision` when the loop revision first exceeds `before`, drops it on any later revision change), `endUndo`, `undo()` (sets `pending = null` before running), timeout.

**Invalid combos / bugs.**
- [confirmed] `undo()` clears `pending` and the timer before `action.run()`. If `run()` throws (e.g. `restore` fails, or the re-open of the deleted open song fails) the undo is gone with no retry.
- [confirmed] A delete-undo restores the song to the list, and `if (wasOpen) openSong(id)` runs `exclusive()` again, which throws "a song is still opening" if another song action got in (the offer is already consumed).
- [suspected] `clearAll`: `clear()` is called with no result. If the clear is refused the toast still offers "Song cleared". `pendingValid` hides it until some revision bump, which can be unrelated.
- Duplicated ownership: loop `revision` is the engine's; the machine's validity is derived from it by hand.

**Risk.** Medium. Wrong-undo outcomes but recoverable files (cleared/ and trash/ keep copies).

**Fix.** Model as `type Undo = {kind:'none'} | {kind:'delete', expires} | {kind:'clearPending', before} | {kind:'clear', revision}` with one `reduce(event)` function; consume the pending only after `run()` succeeds.

---

## 3. Sustain pedal and held notes (MEDIUM)

**Location.** Core: `rust/src/midi_input.rs` `State{held, pedalled: Ordered, sustain: bool}` :464-500, `handle` :1035-1145 (note on/off, CC64, CC121, CC120/123), `panic` :803-820. Native adapter: `rust/native-audio/src/control/midi_host.rs` `MidiPlayer::release` :109, `panic` :115, `reset` :121, `synchronize` :46. Window pump: `rust/native-window/src/midi.rs` `Midi::pump` :289-330.

**States, per MIDI key.** Silent; Held (finger down); Pedaled (finger up, pedal down, still sounding). Global: pedal Up or Down.

**Representation.** Three independent structures: the `held` ordered map, the `pedalled` ordered set, and a `sustain: bool`, plus the voice layer's own record of what is sounding. Per-key state is in `held`, in `pedalled`, or in neither.

**Transitions.**
- Press: insert into `held`, remove from `pedalled`, bus `On` (:1048-1060).
- Release with pedal down: `held` → `pedalled` (:1086-1096), bus `KeyUp` only (voice keeps sounding).
- Release with pedal up: bus release now.
- Pedal up: release every pedaled key not currently held (:1121-1141), clear `pedalled`.
- CC121: only when `sustain` already true, sets `d2=0` and runs the pedal-up path.

**Invalid or impossible combinations.** A key in both `held` and `pedalled` (prevented by the remove-on-press). `pedalled` non-empty with `sustain=false` (prevented by pedal-up clearing). A voice sounding with no entry in either set (see bugs).

**Duplicated ownership.**
- `sustain` is the model's belief about the physical pedal. `Midi::reset` (via `Command::Reset`, :1209-1214) deliberately keeps it (`MidiPlayer::reset` doc: "preserve the shared policy's physical pedal/wheel") but clears `held` and `pedalled`. `MidiPlayer::release` (:109) builds a NEW `MidiInput` model (`self.model = midi::MidiInput::new()`), which sets `sustain=false`.
- Voices in the engine (bus) and the model's `held`/`pedalled` sets both know "sounding".

**Bugs.**
- [confirmed by reading] Overflow handler `Midi::pump` (`midi.rs:~300`) calls `player.release(host)` on a packet-queue overflow. That resets the model's `sustain` to false even though the physical pedal is still down. Subsequent notes release on key-up instead of being sustained until the player re-presses the pedal (no new CC64 message arrives). Same on `close_port` (disconnect, intended) and on any `Midi::select` of another port (intended); the overflow case is the unintended one. Contrast `reset`, which keeps the pedal.
- [suspected] Instrument change while held: `release_player` bumps `player_release_revision` and `synchronize` then runs `reset`, which forgets `held`/`pedalled`. A key still physically down then sends a Note Off with no entry, so `was` is undefined and the code releases `n(data1)`, the raw key number, not the normalized (in-key) midi. With in-key remapping that can release the wrong pitch, which is harmless because the voice was already released, but another sounding note of the remapped pitch could be cut.
- [suspected] Re-striking a key that is pedaled: `pedalled.remove(&midi)` and a new bus `On`, but the earlier voice for the same pitch is not released by this code. Whether the bus retriggers, doubles, or releases it is in the core `bus` machine (not read).
- [confirmed, low] `paused` toggling: `Midi::pump` calls `panic` on the pause edge (clears `sustain`) but nothing restores it when unpausing, even though the physical pedal may still be down.

**Risk.** Medium. Audible only as stuck or missing sustain, but the pedal belief is held in two models with different reset rules.

**Fix.** Store the physical pedal state separately from the sounding-note bookkeeping (`pedal_down: bool` is input state; `{Held, Pedalled}` is note state), and make every reset path say explicitly which of the two it clears. Make `release` preserve the pedal like `reset`.

---

## 4. Loop persistence lifecycle (MEDIUM)

**Location.** `rust/native-window/src/persistence.rs`: `Persistence` struct :166-199; `update` :281-460; `flush` :469, `save` :474, `retry` :483, `discard` :490, `close_if_ready` :607; `StorageStatus`.

**States.** Reading; Idle; Dirty (timer pending); Preparing; Admitted (queued tickets); Writing; Error; Closing; NeedsDecision (closing and unsaved and error); Discarded; Stopping; Joined.

**Representation.** The core `LoopPersistence` model owns admission and tickets (explicit), but the owner adds about twelve flags and queues on top: `read_pending`, `read_error`, `write_error`, `changed_since_start`, `deadline: Option<f64>`, `captures`, `preparing`, `admitted`, `writing`, `closing`, `discarded`, `stopping`, `joined`, `restored`, plus counters. `pending()` (:~500) and `status()` derive the phase.

**Transitions.** `observe` (dirty), `Reply::Read/Prepared/Committed/Stopped` handling, `flush` (closing), `discard`, `retry`, `close_if_ready`.

**Invalid / representable combos.**
- `discarded && !closing` is representable and reachable (`Command::DiscardSaving` is handled outside the closing path, session.rs:~1096).
- `stopping && !closing`, `joined` with `thread` still `Some` (guarded by `Reply::Stopped`).
- After `discard()`, `retry()` still sets `deadline = Some(wall)` (:483-488) and `write_error = None`; `changed()` returns early when discarded, so no write is scheduled, but the status then reports no error although data was dropped.
- `closing` is never cleared once set (`flush` has no inverse); fine at session end, wrong if reused.

**Bugs.**
- [confirmed by reading] `Reply::Read(Ok(Some(record)))` with a non-Empty looper (user pressed record before the read landed), `closing`, or `restore_can_read_state` false falls through to `Ok(Some(_)) => {}` (:~330): the saved song is neither loaded nor reported, `saved` stays None, and the next autosave overwrites it. Only a `changed_since_start` flag and the `suite_admitted` sequencing (`admit_suite_adoption`) protect the common ordering; the window in `session.rs` blocks LoadLoop and CaptureLoop while `loading`, but not direct `Loop(Record)` commands: the `input_ready` flag is `!audio.stopped && !storage.loading` and only the UI honors it.
- [confirmed] `Reply::Prepared` and `Reply::Committed` use `.expect()`/`assert_eq!` on queue heads. A protocol slip panics the control thread (caught by `catch_unwind` in `Worker`, which ends the session with an error).
- [suspected] The storage thread's `Commit` can race the songs module's file moves (see #1 B5): two writers (the storage thread and `Songs`) mutate `current-loop.json` with no shared lock.

**Duplicated ownership.** Save status is mirrored: `StorageStatus` (Rust) is copied into the published `Status` and again into the TS snapshot (`snapshot.storage`). `saves: Vec<reply>` in `session.rs` is a third list of "waiters" that resolve when `!pending`.

**Risk.** Medium. Mostly correct and heavily tested (tests.rs 1000 lines), but the mode flags are unconstrained and an unrestored read is silent.

**Fix.** `enum Lifecycle { Loading, Running, Closing{decision: Option<Decision>}, Stopping, Joined }` owning `closing/discarded/stopping/joined`; make a refused restore an explicit `ReadOutcome::Ignored(reason)` shown in status.

---

## 5. Custom instrument version install and live swap (MEDIUM)

**Location.** `rust/native-audio/src/control/custom_host.rs` (`CustomHost{set, status[slot], refused[slot], last_bound[slot], chains[slot]}`, `put_instrument` :~146, `remove_instrument` :~172, `plan_acknowledged` :~515-565, `custom_note` :~330, `wait_bound`), and `rust/instrument/src/live.rs` (`Plans{current, pending, buses}` + explicit `Bus` enum).

**States, per instrument id / slot.** Absent; Published (plan in the ordered queue, not acknowledged); Pending-in-renderer (no free custom bus; old plan still starting notes); Bound; Refused-then-restored (previous version re-published); Refused-then-removed; Removed.

**Representation.** Four sources of truth that must agree:
1. the `InstrumentSet` (current generation per slot, owned above the session, shared with the library),
2. `status[slot] = Option<(generation, PlanStatus)>` (latest renderer ack),
3. `refused[slot]` / `last_bound[slot]` (parallel arrays),
4. the renderer's `Plans.current/pending/buses`.
`PlanOutcome` and `CustomNote` are explicit views derived from 1 and 2.

**Transitions.** `put_instrument` (set commit after queue push), `plan_acknowledged` (Bound / Pending / Removed / Refused; a Refused triggers an automatic `put_instrument` of the last bound source or `remove_instrument`), `Plans::install/remove/poll/bind`.

**Invalid / reachable combos and bugs.**
- [confirmed] While a replacement version is Published or Pending, `custom_note` returns `Waiting` (status generation != set generation) and the engine refuses every key (`custom-note-refused`, "its new version is still being installed", control.rs:~840). The old plan is still bound and playable in the renderer (it keeps starting notes until the new plan binds, per `Plans::pending` docs), but the host refuses notes during the window. If all 8 custom buses are held by sounding or draining voices (`BUS_QUIET_SECONDS` plus the chain tail up to 60 s, `MAX_CHAIN_DRAIN_SECONDS`), the wait can last tens of seconds: the instrument is silent while the player holds keys, and the only signal is a refused-start counter and a visual refusal.
- [confirmed] `refused[slot]` is only cleared by `put_instrument`; `plan_outcome` for a removed id keeps reporting `Refused` forever (documented).
- [confirmed] Refused-restoration loop guard relies on `refused[slot].restored == Some(generation)`, a fragile derived marker (`restoring`, :~548).
- [suspected] `Plans::poll` binds pending slots in slot order, not request order; starvation of a high slot if low slots keep re-pending.
- `status[slot]` is overwritten unconditionally except for `Removed`; an ack that arrives out of order (shouldn't, ordered queue) would regress a Bound slot.

**Duplicated ownership.** Set generation vs ack generation vs renderer generation; the library (`library_host.rs`) has its own parallel version/ack tracking for sample-folder instruments (`library_plan_acknowledged`).

**Risk.** Medium. Correct by construction in the common case, with explicit tests, but a user-visible silent period and four-way agreement.

**Fix.** One `enum Slot { Empty, Published{gen}, Waiting{gen, active: Option<gen>}, Bound{gen, bus}, Refused{gen, restored: Option<gen>} }` per slot, owned by `CustomHost`, mutated by `put/ack/remove` only; let notes keep playing `active` while a new generation waits.

---

## 6. MIDI keyboard connection lifecycle (MEDIUM)

**Location.** `rust/native-window/src/midi.rs` `Midi` :60-330.

**States.** Disabled; Enabled-no-device; Connected; Lost (waiting for the chosen device to return); Paused (packets dropped, notes released); Overflowed.

**Representation.** `state.enabled`, `connection: Option<MidiInputConnection>`, `state.input: Option<NativeDevice>`, `state.chosen: Option<NativeDevice>`, `lost: bool`, `paused: bool`, `enumerator: Option<MidiInput>`, `generation: u64`, `last_refresh: f64`, `overflow: AtomicBool`, `state.error`, `state.status: String` (human text doubles as state).

**Transitions.** `connect` :144, `select` :152, `open` :163 (sets `lost = true` BEFORE trying, :166), `refresh` :221 (polls every 0.5 s from `pump`), `close_port` :129, `disconnect` :137, `pump` (pause edge -> `panic`, overflow -> `release`).

**Invalid combos.** `connection.is_some() != state.input.is_some()` (set and cleared together except in the `open` failure path, where `lost=true` and both stay None, which is consistent). `enabled=false` with `connection=Some` (prevented by `disconnect`). `lost=true` with `connection=Some` (`open` Ok path clears `lost`).

**Bugs.**
- [confirmed] `connect()` when already enabled ignores the `chosen` argument (:144-150, the body is inside `if !self.state.enabled`).
- [suspected] `select(id)` for an id not in `state.devices` (stale list): `close_port`, `lost=false`, status "No keyboard connected", but `chosen` is untouched. The next `refresh` (≤0.5 s) reconnects to the previous `chosen`, or to `devices.first()` when `chosen` is None, so an explicit pick of a vanished device silently re-opens another one.
- [confirmed] A failed `open` leaves `lost=true`; `refresh` retries every 0.5 s forever, creating a new `MidiInput` each time, with the status text alternating; no backoff.
- Pause: `pump` calls `panic` on the pause edge but there is no resume edge (see #3).
- The status string is the only record of why the state is what it is.

**Duplicated ownership.** Device availability in the OS, the TS `midi` panel state (via `NativeState` snapshot), and the generation counter that tags stale packets.

**Risk.** Medium (annoyance more than data loss).

**Fix.** `enum Link { Disabled, Searching{chosen}, Connected{device, conn}, Lost{chosen} }`, with `paused` as a separate input gate.

---

## 7. Modal voice envelope, release and stop (MEDIUM)

**Location.** `rust/dsp/src/lib.rs`: `ModalVoice` :667-705, `Mode` :485-540, `release` :1063, `stop` :1084, `end` :1017, `apply_envelope` :1036, `render_command` :2195-2330, `attach_piano_sources` :2014. Logical twin: `rust/dsp/src/voice_control.rs` `VoiceControl`.

**States.** Scheduled (before `start`); Held (attack, then sustain/decay); Released (fade over `release`); Stopped (fade over `STOP_SECONDS`); Silent-pending (piano not ready); Finished.

**Representation.** `released: bool`, `finished: bool`, `fade: Option<Fade>`, `audible_fade: Option<Fade>`, `retained_envelope`, `envelope_before_fade`, `released_at`, `clean_at`, `started`, `first_pull_frame`, `initialized_at`, `source_ended`, per-mode `{active, connected, ended, stop, stop_frame, on_release, release_offset, retained_amplitude}`, and per-family sub-states: `rhodes.stopped`, `organ`, `piano{ready, retained}`. `state()` collapses to `{released, ended}`.

**Transitions.** `release` (key-up), `stop` (fast fade), `RenderCommand::Envelope` (authoritative logical ending from `VoiceControl`), `StopMode`/`CleanMode` per source, `Disconnect`/`Clean` (finish), automatic end when `finished`.

**Representable but unreachable (or by design).**
- `released=false, finished=true` (Clean on a held voice): `state().released` ORs them, so consumers see a coherent state.
- `release` after `stop` is ignored (`if !self.released`), and `stop` after `release` re-anchors the fade from the current level (`end(at, STOP_SECONDS, at)`) as intended; the rhodes branch has its own `!rhodes.stopped` guard, so the two families differ in what a second `stop` does.

**Bugs.**
- [confirmed by reading, behavior] A sampled (piano) voice that is released before its recordings are attached stays silent forever: `attach_piano_sources` returns `Ok(false)` for `released`, and `render_command(Envelope)` sets `voice.released = true` for any piano voice (:~2245). A quick tap on a cold key (sample not resident yet) therefore never sounds, by documented design ("later readiness must not revive the key"). It surfaces as dropped quick notes after an instrument switch to Piano/Felt or after the first load; `warm_piano()` after a selection (instrument_host.rs:~360) narrows it.
- [suspected] `release()` for piano calls `piano.key_up(at.max(now))` but `end(at, ..)` uses the unclamped `at`; the damper noise and the envelope fade can start at different times for a release scheduled in the past.
- No voice-stealing exists at this layer: capacity is `Error::Capacity` (:2571), see #8.

**Duplicated ownership.** The same voice lifecycle is kept twice: `VoiceControl` (logical, control thread) and `ModalVoice` (rendered, audio thread), reconciled through `RenderCommand::{Envelope, StopMode, CleanMode, Disconnect}` and `Intent` tagging (`glass_pending.rs`).

**Risk.** Medium. Mature and heavily tested (parity with the web reference), but the flag soup is easy to extend wrongly.

**Fix.** An `enum Life { Pending, Held, Releasing{at}, Stopping{at}, Finished }` in `ModalVoice`, with `released`/`finished` derived; keep the web-parity float state separately.

---

## 8. Release stealing and capacity (MEDIUM-LOW)

**Location.** `rust/native-audio/src/control.rs:708-870` (`voice_capacity_available`, `voice_command`, `bus_command` `Action::Ready`).

**States, per voice.** Held; Releasing (in `self.releasing` queue); Stopped by overflow; Retired.

**Representation.** `self.releasing: VecDeque<id>` bounded by `MAX_RELEASING`, plus the voice's own `state().released`, `refused_voice_starts` counter.

**Behavior.**
- A held note is never stolen. When `active_leases() >= VOICES`, a new note-on is refused (counter plus visual refusal), including a loop playback note.
- Releasing voices beyond `MAX_RELEASING` are Stopped (fast fade) oldest-first (:816-819).

**Bugs / observations.**
- [confirmed] Release-overflow stop applies only when a NEW first release happens; if releasing voices exceed the limit through another path (the backing/loop owner), the queue is not trimmed. Capacity refusal and release trimming are two policies driven by two counts (`active_leases` vs `releasing.len()`), not one allocator state.
- [confirmed] Capacity exhaustion drops loop playback notes the same way as live notes (Owner::Demo has no priority): a held chord plus a dense loop can silently thin the loop.
- Sustain (#3) does not hold voices out of `releasing`; a pedaled voice is Held at this layer.

**Risk.** Medium-low (audible thinning, no corruption).

**Fix.** A single `VoiceAllocator { Free, Held{owner}, Releasing{since}, Stopping }` with an explicit steal order (releasing first, then oldest backing, then oldest live).

---

## 9. App window close / stop / input lifecycle (MEDIUM-LOW)

**Location.** `rust/native-window/src/app.rs`: fields `closing`, `stopping`, `close_sent`, `input_enabled`, `focused`, `pending_input` (:166-182); `begin_close` :512; `focus_lost` :525; `apply_pending_input` :351; `ui` :2100-2115; close handling :2085-2095. Tauri twin: `src-tauri/src/closing.rs` `Gate`.

**States.** Running; Stopped-but-open (non-interactive audition `Stop`); Closing (audio draining); Close-sent (window close issued after `status.done`).

**Representation.** `closing`, `stopping`, `close_sent`, `input_enabled`, `focused`, `pending_input: Option<PendingInput{admitted}>`, with `Qa` and `qa_step` for tests.

**Transitions.** `begin_close` (sets closing, stopping, clears input), the Stop widget (sets `stopping` only when not interactive), `ui()` recomputes `input_enabled` every frame from `status.ready && !done && !stopping && input_ready`, `apply_pending_input` re-applies it around a batch.

**Invalid combos.** `closing && !stopping` is impossible via `begin_close`. `stopping && !closing` is a valid mode (non-interactive stop). `close_sent && !closing && qa.is_none()` impossible. `input_enabled` is recomputed in two places (`ui` at :2115 and `apply_pending_input` at :356/358); they use different formulas (the batch version uses `enabled && !stopping && !closing`; `ui()` uses status.input_ready).

**Bugs.** [suspected, low] input admitted in `retain_input` (`admitted: self.input_enabled`) is the PREVIOUS frame's value; a note-on queued in the same raw batch as the loading->ready transition is dropped or applied depending on frame order. Not data-losing.

**Duplicated ownership.** Closing is owned four times: this window (`closing`), the session (`draining`/`emergency`), persistence (`closing`), and the shell gate (`src-tauri/src/closing.rs`). They are sequenced by hand (`handle.close()` -> emergency=1 -> `draining` -> `Persistence::flush` -> `status.done` -> `Viewport Close`).

**Risk.** Medium-low.

**Fix.** `enum Phase { Running, Stopped, Closing, Closed }` in `App`, computed once per frame; `input_enabled` becomes a pure function of `(phase, status)`.

---

## 10. Session control thread: draining, emergency latch, save waiters (MEDIUM-LOW)

**Location.** `rust/native-window/src/session.rs`: `Handle.emergency: AtomicU8` :449 (values 0 none, 1 close, 2 queue overflow, 3 visual-consumer fault, raised with `fetch_max`), `release_requested`, `midi_paused`; `run()` locals `draining: Option<f64>`, `error: Option<String>`, `saves: Vec<reply>`, `pending_preferences`, `played`, `stop_while_playing`, `last_*` change detectors (:880-1560).

**States.** Waiting for `OpenDevice`; Running; Draining (a stop or close in progress); Closing-storage (post-`device.finish`, waiting for persistence to flush); Done.

**Bugs / observations.**
- [confirmed] Magic numbers 1/2/3 compared ad hoc (:1025-1033). The latch is monotone and permanent: a command-queue overflow (more than 128 queued commands before the 2 ms loop drains them, `enqueue` :667-672) escalates to "stopping safely", ending the whole session; there is no way back.
- [confirmed] `Command::Save{closing:true}` runs `prepare_close` (resets MIDI, prepares the document) but does not set `draining`; notes can still be played after a "closing" save and are not reflected in the file already written. The window blocks input via its own `closing` flag, a second owner.
- [confirmed] `saves` replies are answered when `!storage_status.pending` regardless of which save they were requested for; a Save issued while an older write is in flight is answered when that older write finishes if the new change has not yet been observed. `Persistence::save` calls `observe` first, which narrows this.
- `pending_preferences` is a one-slot buffer: a second `InitializePreferences` while loading overwrites the first.

**Risk.** Medium-low.

**Fix.** `enum SessionPhase { Booting, Running, Draining{since}, FlushingStorage }` plus `enum Emergency { None, Close, QueueOverflow, VisualFault }`.

---

## 11. Keyboard `sounding` mirror (LOW-MEDIUM)

**Location.** `rust/native-window/src/keyboard_input.rs` `NativeKeyboard{keys: ComputerKeys, surface: KeyboardSurface, sounding:[bool;128], base}` and `reconcile` :~140; `keyboard_surface.rs` `captures: BTreeSet<u32>` and `bounds`.

**Representation.** Note ownership lives in two core models (computer keys, pointer keys) and is flattened into a third copy, `sounding`, by hand in `reconcile`. Edges are the diff between `sounding` and the union of both models.

**Bugs.**
- [confirmed] `reset()` (:~180) zeroes all three without sending note-offs, relying on the caller's earlier `ReleasePlayer`. Any caller that forgets leaves stuck voices; `focus_lost` always sends `ReleasePlayer` (good). The Stop widget in non-interactive mode and `begin_close` both reset after `Command::Stop`/`close`.
- [suspected] `shift_octave` re-lays out pointer keys while a pointer is held (`surface.rebase`); a held touch/mouse is re-hit-tested against new geometry on the next move, producing a glissando to a different pitch rather than a stable press.
- `captures` duplicates the model's own capture bookkeeping; `Up` on `Command::Reset` removes it only by the loop in `reset()`.

**Risk.** Low-medium.

**Fix.** Expose a single `held_union()` from the core pair and delete `sounding`, diffing against the last emitted set kept in one place.

---

## 12. Panel-open booleans (LOW)

**Location.** `rust/native-window/src/app/instrument.rs:24-35,360-410`: `sound_open`, `play_open`, `mixer_open`, `tracks_open`, `sound_opener`.

**Representation.** Three mutually exclusive panels as three booleans; each toggle handler clears the others by hand (:368, :376, :394).

**Bug.** [confirmed] `tracks.rs:814` sets `sound_open = true` on "Change Track N instrument" without clearing `play_open` or `mixer_open`; the layout code (:295) even branches on `sound_open||mixer_open`, so both panels can draw. `instrument.rs:353` picks `Part::Sound` over `Part::Tempo` so the display and the drawn panel disagree.

**Risk.** Low.

**Fix.** `enum Panel { None, Sound, Tempo, Mixer }`.

---

## 13. Engine admission partial failure (LOW, suspected)

**Location.** `rust/dsp/src/lib.rs:2492-2660` `admit`. For an Organ cabinet voice, `organ_destinations.activate(destination, frame)` (:~2613) runs before the later `state.retain(piano_bank)?` and slot copy; an early `?` after activation leaves the destination active with no voice, and the rhodes `delays[index].reset()` and `scopes[bus]` creation also happen before success.

**Risk.** Low (cabinet tail and unused scope), suspected: requires a retain failure after activate for a combined case I could not construct (organ + piano are different families, so the piano retain arm and the cabinet arm never both apply).

**Fix.** Order the fallible steps before the side effects, or make `activate` idempotent and counted.

---

## 14. Mixer drain sub-phases inside `Phase::Running` (LOW)

**Location.** `rust/dsp/src/mixer.rs:408-560` `Drain{phase, left, elapsed, fade, bypass}` and `run_drains`.

**States.** Free; Crossfading (`left>0`); Ringing (`left==0`, `elapsed < tail`); Evicting (`fade>0`); Done. The explicit `Phase` has three values; the other three states are counter combinations inside `Running`.

**Observations.** [confirmed] `Done` slots are reclaimed as a fallback in `start_drain` (:1135-1136) and handed out by `take_drained` :1203; if the host never calls `take_drained` the next swap recycles the `Done` slot and (depending on code at :1136) drops the chain on the audio thread. I did not trace the drop site.

**Risk.** Low. **Fix.** `Phase::{Crossfading, Ringing, Evicting}`.

---

## 15. Instrument selection (LOW)

**Location.** `rust/native-audio/src/control/instrument_host.rs:60-130,285-365`: the selected choice is stored as two fields (`selected: Instrument`, `custom: Option<String>`), `Choice` is derived by `selected_choice()`; `follow_queued: bool` defers "the instrument follows the armed track" until the next pump or note entry point (`flush_instrument_follow`: control.rs:1115,1370,1430,1473; loop_host.rs:317; midi_host.rs:47).

**Observations.** [confirmed] `snapshot()` (`&self`) can report the stale selection until the next flush point (one pump), so the UI can show the old instrument for up to a frame or two after arming another track. `selected` is meaningless while `custom` is Some (representable invalid combination, not a bug today).

**Held notes across a switch.** Not stolen: each voice carries its own plan/generation and the `Release` finds it by id, so held notes finish on the old instrument; new notes use the new choice. The `MidiPlayer` model is reset by `synchronize` (see #3).

**Risk.** Low. **Fix.** Store `Choice` directly.

---

## 16. Loop-load control and loader (LOW)

**Location.** `rust/native-window/src/loop_load.rs:55-190`.

**States.** Idle; Preparing (piano warm-up, 30 s timeout); Replacing; Replied.

**Observations.** [confirmed] `Control.cancelled` is a 128-entry FIFO; after 128 cancellations an old request id can be admitted again (admit only rejects ids still in the ring). `begin` cancels the previous active load before admitting (supersede), and `poll` takes `Pending` then calls `host.cancel_piano_preparation(...)?` after the document is replaced, so a failure there returns an error after a successful replace.

**Risk.** Low.

---

## 17. Note command pending + editor (LOW)

**Location.** `rust/native-window/src/app/instrument/tracks.rs:10,139-195`; `export_job: Option<Job>` in `instrument.rs:41`.

**Observations.** [confirmed] `PendingCommand{receiver, result}` waits for `view.revision >= result.revision` before settling (:~164-170). If the engine revision never reaches the reply's revision (a failed publish, a reset), the command stays pending and `notes_dragging()` (`note_command.is_some()`) stays true, blocking other editors.

**Export.** `export::Job` is a clean Option-of-handle with a revision check in the engine (`export::prepare`), 3 s ack timeout, atomic publish: fine, no invalid combos.

**Risk.** Low.

---

## 18. Piano sample state and click voices (LOW)

- `dsp/src/piano.rs` `State{ready, retained}`: Pending -> Ready -> Retained -> Released. `attach` rejects an already-ready state; `retain` rejects `!ready || retained`; `release` is a no-op unless `retained`. Sound, but three booleans for four states; `Action.key_up: Option<f64>` is the damper phase.
- `dsp/src/click.rs:143` `Click{started, gain_initialized, gain_pruned, phase_initialized, completion: Option}`: a lifecycle encoded as flags (pre-start, started, completed); mirrors Web Audio parity behavior, explicit routing state lives in `click_route::RenderStatus`.

---

## Cross-area duplications noticed

1. **Open-song "in progress"**: Rust `Index.opening` (this area) vs TS `busy` (`src/desktop/songs.ts`); recording vetoes in three places (TS `passing()` including countIn and waiting, Tauri `desktop_songs` only Recording and Overdubbing, engine looper truth).
2. **Closing**: `App.closing/stopping` (window) vs `Handle.emergency`/`draining` (session) vs `Persistence.closing` vs `src-tauri/src/closing.rs` `Gate`: four hand-sequenced owners.
3. **Sustain / pedal**: model `sustain` bool in `rust/src/midi_input.rs`, the physical pedal on the device, the `MidiPlayer` wrapper that sometimes keeps and sometimes rebuilds the model, and any web MIDI path in `src/` (not read).
4. **Instrument selection**: `Host.instruments.{selected, custom}` vs the looper's per-track instrument ids vs TS settings; the follow-armed-track rule is deferred through `follow_queued`.
5. **Custom instrument versions**: `InstrumentSet` generation (shared above the session), renderer `Plans`, host `status[]`/`refused[]`/`last_bound[]`, and the library's own plan acks.
6. **Storage status**: `StorageStatus` (Rust) -> `Status` -> TS `snapshot.storage`; plus `saves` waiters and the `SessionPatch.loading/input_ready` flags that gate UI input.
7. **Voice lifecycle**: `VoiceControl` (logical) vs `ModalVoice` (rendered) vs `bus` held-voice bookkeeping (`bus.held_voices()`) vs the MIDI model's `held`/`pedalled`.
