# Implicit state machines: native-audio, audio-render, src-tauri

Area: `rust/native-audio/src`, `rust/audio-render/src`, `src-tauri/src`. I also read the parts of
`rust/native-window/src/session.rs`, `loop_load.rs` and `songs.rs` that the Tauri shell drives,
because the control thread lives there and the request/reply protocols cross into it. Worktree
`recording-main`, branch `recording/main`, read-only. Line numbers are against the tree as read.

"Confirmed" means I traced it in the code. "Suspected" means the code allows it but I could not
show a reachable path, or it depends on runtime behaviour (WebKit throttling, OS, timing).

Root `W` = ``.
`NA` = `rust/native-audio/src`, `NW` = `rust/native-window/src`, `ST` = `src-tauri/src`.

---------------------------------------------------------------------------------------------------

## Ranked list of implicit machines

| # | Machine | Risk |
|---|---------|------|
| 1 | Audio input and take lifecycle (`AudioTracks`) | high |
| 2 | Shutdown and close: `closing::Gate` + `Handle` atomics + `Host::stop` + `Worker::join` | high |
| 3 | Take (clip) lifecycle: `TakeState` plus `loading`/`blocked`/`handle` | medium |
| 4 | Recorder thread: `TakeWriter`, `Active`, the shared `recording` flag, `.partial` files | medium |
| 5 | Output device lifecycle (`output_worker::run`, `DeviceSession`) | medium |
| 6 | Control-thread session phases and the escalating `emergency` byte | medium |
| 7 | Song open protocol (JS `busy` + Rust `Songs.opening` + disk journal) | medium |
| 8 | Host teardown flags (`stopped`, `disposed`, `closing`, `core.dispose`) | medium |
| 9 | Backing playback: Sequencer + `request_id` + `pending_transpose` | low-medium |
| 10 | Notice/error slots in `AudioTracks` (`notice`, `error`, `refused`, SILENT sentinel) | low-medium |
| 11 | Sound fields: debounced document write and adopt | low-medium |
| 12 | Visual publisher (`reset_pending`, `undelivered`, `fault`) | low |
| 13 | State delivery revision protocol (`StateDelivery`) | low |
| 14 | `OutputControl` accepting + epoch parity | low |
| 15 | Instrument selection flags (`follow_queued`, `suite_*`, `saved_selection`) | low |
| 16 | Piano host: `Option` taken as a re-entrancy lock, `closing`, `warmed`, `preparation` | low |
| 17 | Settings restore phase (`settings_restored_at`) | low |
| 18 | Instrument-capture line (`Maker` shared status) | low |
| 19 | Test tone `Signal`/`Diagnostic` | low |
| 20 | Click host: `metro_timer` vs `metro.running` | low |

---------------------------------------------------------------------------------------------------

## 1. Audio input and take lifecycle (`AudioTracks`)  -- HIGH

**Location.** `NA/control/audio_tracks.rs`. Struct 258-337. Transitions: `arm` 1027-1044,
`open` 1090-1130, `close` 1304-1330, `settle` 566-575, `wanted` 561, `follow` 885-907,
`select_device` 990-1007, `begin_take` 654-736, `wait_started` 740-756, `stop` 757-770,
`finished` 1527-1588, `pump` 1592-1709, `finish_takes` 1801-1823, `shutdown` 1825. Driven from
`NA/control/loop_host.rs` `Effect::AudioRecord`/`AudioStop` (872-898), `audio_record_ready`
(637-654), `refresh_loop` -> `sync_audio_tracks` (`audio_tracks.rs` 1999-2042).

**States, in plain words.**
1. Closed, disarmed. Nothing wanted.
2. Armed, input closed (open failed: no device, permission, bad format). Error shown.
3. Open for arm only (armed, monitoring and metering, no take).
4. Open for a Looper pass (`looping`, target is audio), take not started yet or start refused.
5. Recording (a take is being written, not stopped).
6. Stop sent, draining (`stopped == true`, waiting for the recorder's `Finished`).
7. Two takes alive at once (`recording` + `closing`): record right after stop, or Arm moving the take.
8. Disconnected (stream dropped by the error callback, take may still be draining).
9. Shutting down (`finish_takes` then `shutdown`).

**Representation.** Eight loose fields instead of one enum:
`stream: Option<Stream>` (Device / Virtual / External), `processor: Option` + `returned: Option`
(the input lease is "home" or "lent"), `armed: bool`, `looping: bool`, `target: usize`,
`kinds[target]`, `recording: Option<Recording{stopped}>`, `closing: Vec<Recording>`,
`held: VecDeque<RecorderEvent>`, `silent_since: Option<u64>`, `error`, `notice`, `refused`.
Mode is derived: `busy()` = `recording.is_some() || !closing.is_empty()`;
`wanted()` = `busy() || (target_is_audio() && (armed || looping))`. On the other side of the
boundary the atomics in `InputShared` (`audio_input/capture.rs` 81-124): `recording`, `monitoring`,
`disconnected`, `first_channel`, `switch_first`.

**Transitions.**
- `arm(true)` sets `armed = true` first, then `open()` (1040-1041). Open failure leaves `armed` true.
- `arm(false)` refused while `busy()` (1029-1031), else `armed = false; settle()`.
- `follow()` (885) copies kinds, target and `looping` from the Looper every refresh, then `settle()`.
- `settle()` (566): if not busy and armed and target no longer audio, `armed = false`; if the stream
  is open and not `wanted()`, `close()`.
- `begin_take` (654) is called from the Looper effect; it calls `ready_for` -> `open()`, then moves
  the previous `recording` into `closing`, sets `input.recording = true`, sends `Begin`, waits up to
  500 ms (`START_WAIT`) for `Started`, and only then inserts the `Take` and `recording`.
- `stop(when)` sends `StopAt`, sets `recording.stopped = true`.
- Recorder events processed in `pump` (1607-1637): `Finished` -> `finished()` -> `written()` ->
  `settle()`; `Failed` -> take `Missing`, `written()`, `settle()`.
- Device lost: `pump` 1647-1653 `close(); armed = false`.

**Invalid or surprising combinations.**
- `armed && stream.is_none() && error.is_some()`: reachable on purpose (arm with no input), but the
  rules differ per exit path. Open failure keeps `armed`; a device disconnect clears `armed`
  (1649); `settle` clears it only when the target stops being audio. Three different meanings of
  "armed after trouble". Confirmed.
- `looping && stream.is_none()`: reachable after a mid-pass disconnect (stream closed 1648, nothing
  reopens until the next `begin_take`). The pass continues without audio; no UI state says so except
  a one-shot notice. Confirmed.
- `recording.is_some()` while the Looper is not recording (orphan take): the two machines are only
  kept in step by effects (`AudioRecord`/`AudioStop`). If the Looper operation fails after
  `AudioRecord` returned a take number, nothing ever sends `StopAt`. The take records forever, `busy()`
  stays true (input cannot be changed or disarmed: "Finish recording..."), disk fills at about 11 MB
  per minute mono. Cleared only by session stop (`finish_takes` gives up after 1.5 s, then the
  recorder's `Drop` finalises it). Suspected: needs a Looper error after the effect succeeded;
  `drive_loop` (loop_host.rs 740-770) does convert later effect errors into an aborted operation, so
  it is representable.
- `select_device` (990-1007): sets `self.device = id`, closes the stream, calls `open()?` which
  swallows the failure. The previously working input is lost and the new id may not open; `armed`
  stays true. Confirmed.
- `refused` (a bool) says "the current notice is a refused control". `finished()` clears the notice
  when `refused` is set (1539-1542), but `finished` can be the finish of an older take, so a fresh
  refusal shown during take N+1 is wiped by the late `Finished` of take N. Confirmed by reading.

**Duplicated ownership.**
- Recording mode lives in the Looper (`Mode::Recording | Overdubbing`, `with_audio`) and here
  (`looping`, `recording`). Kept in step by effects, not reconciled.
- "Armed" is two things with one name: the Looper's armed track (`view.state.armed`) and this
  input arm (`armed`). The UI has a third copy (`AudioState.input.armed` -> TS).
- `stopped` on the control side mirrors `Active.stopping_since` on the recorder thread (see #4).
- `input.recording` is written by the control thread (706) and by the recorder thread
  (`writer.rs` 491, 522) (see #4).
- Take bookkeeping is also in the Looper document (layers referencing take ids) and in the TS view
  (`wire::AudioTake.state`).

**Bugs.**
1. Orphan recording (above). Suspected, medium impact.
2. `select_device` failure drops a working input (above). Confirmed, low impact.
3. Late `Finished` wipes an unrelated refusal notice (above). Confirmed, low impact.
4. `record()` (642-653) turns a failed take start into a notice and returns 0; the Looper then
   "records on without it". Correct by design, but the Looper's `with_audio`/target still says audio
   recording while no take exists, so the UI shows a recording audio track with no waveform and
   `recording: None`. Confirmed, cosmetic.
5. `pump` disconnect branch closes the stream while a take may still be `busy()`. The recorder
   finishes the take itself (`tick` interrupts when `disconnected`), so the data is kept; but the
   input stays unopened for the rest of the pass (see invalid combinations). Confirmed.

**Risk: high.** It is the busiest hand-rolled machine in the area, it crosses two threads and the
audio callback, and it decides whether a performance is recorded.

**Fix.** `enum InputPhase { Closed, ArmedClosed{error}, Open, Recording{take}, Draining{takes}, Lost }`
owned by `AudioTracks`, with one `fn apply(&mut self, Event) ` (events: Arm, Disarm, Target(kind,
looping), TakeBegin, TakeStop, RecorderFinished/Failed, DeviceLost, Select). Derive `wanted()` and
the snapshot from it. Add a reconcile in `follow()`: if `!looping && recording.is_some_and(!stopped)`
send `StopAt` now.

---------------------------------------------------------------------------------------------------

## 2. Shutdown and close  -- HIGH

**Location.**
- `ST/closing.rs` (whole file 16-284): `Gate`, `request`, `ready`, `finish`, `failed`, `decide`.
- `ST/main.rs`: window events 934-968, `desktop_restart` 585-591, `desktop_panic` 575-578,
  `desktop_close_ready` 527-530, `desktop_events` 512-526, run loop `Exit` 972-1013,
  `on_page_load` 832-839.
- `NW/session.rs`: `Handle` 446-698 (`emergency: AtomicU8`, `midi_paused`, `release_requested`,
  `output_control`), `run` emergency block 1025-1049, drain 1457-1470, post-loop 1473-1540,
  `Worker::join` 829-876.
- `NA/control.rs` `Host::stop` 1381-1416; `NA/device.rs` `DeviceSession::finish` 392-473, `Drop` 475.
- `NA/device/output_worker.rs` `Worker::close` 502-509, `run` exit 691-697.

**States.** Open -> (Preparing: waiting for the page to drain its commands) -> Saving -> (Decision:
save failed, ask the user) -> Allowed -> session stopping/draining (`draining: Option<f64>`) ->
device finish -> storage closing loop -> process exit. Also a "keep open" return to Open.

**Representation.**
- `Gate.phase: u8` with consts OPEN/SAVING/DECISION/ALLOWED/PREPARING plus `quit: bool`,
  `generation: u32` under a mutex + condvar. This one is close to a real state machine; it only lacks
  the enum. Token (generation) checks make late callbacks harmless (tests at 289-352 cover it).
- `Handle.emergency: AtomicU8` with `fetch_max` levels 1 (closing), 2 (command queue full), 3 (visual
  consumer fault). Monotonic, never reset.
- `Handle.midi_paused: AtomicBool` and `OutputControl.accepting` (+ epoch parity), toggled together by
  `pause_midi`/`resume_midi` (session.rs 679-687) but separately by `close()` (688-691).
- `draining: Option<f64>`, `error: Option<String>`, `Host.stopped` and `Host.reason` inside the
  control thread.
- TS: `closeRequest` token (`src/desktop/client.ts` 27, 249-267).

**Invalid or surprising combinations.**
- `emergency != 0 && accepting == true`: `resume_midi()` (the "Keep open" decision) re-enables output
  admission even after `close()` has fired (for instance `desktop_panic` or the window `Destroyed`
  event racing the dialog). `Handle` guards still reject new commands (they check `emergency`), so the
  damage is limited to `OutputControl::admit`. Confirmed by reading; low reach.
- Gate stuck in DECISION with no dialog: `decide("discard")` (closing.rs 269-276) moves the gate to
  SAVING, then `try_send(DiscardSaving)` fails, so it calls `failed(token, SAVING)` back to DECISION
  and returns `Err`. The caller is the dialog callback (250-259), which discards the error
  (`let _ = decide(...)`). No new dialog opens. `begin()` returns `None` unless `phase == OPEN`, so
  window close and Cmd-Q are swallowed (`CloseRequested` prevented, `ExitRequested` prevented). The
  only way out is force quit. `Handle::try_send` fails when `emergency != 0` (session.rs 645-650) or
  when the 128-slot queue is full. Reachable when a save fails while the session is already in
  emergency 2 or 3. Confirmed by reading; needs two faults.
- `Gate` bypassed: `desktop_restart` (585) and `desktop_panic` (575) call `handle.close()` directly;
  `WindowEvent::Destroyed` does too (962-965). `Gate.phase` stays OPEN. Unsaved changes then rely on
  the control thread's own final flush, which runs inside the 8 s `Worker::join` window. If that
  flush fails, the thread waits in its closing loop (session.rs 1491-1540) for a `RetrySave` or
  `DiscardSaving` that can never arrive (`try_send` refuses when `emergency != 0`; no dialog exists
  after `RunEvent::Exit`). `join` gives up at 8 s ("ownership is unconfirmed") and the process exits.
  Confirmed by reading.
- Timeouts that do not nest: Gate waits 5 s for the page (closing.rs 173) then 10 s for the save
  (197); `Host::stop` may spend 1.5 s in `finish_takes` first; drain budget is 6 s
  (`DRAIN_SECONDS`, audio-render lib.rs 48); `piano_after_device_drop` waits up to 2 s; then
  `Worker::join` allows only 8 s total. 1.5 + 6 + 2 = 9.5 s > 8 s in the worst case, so `join` can
  return "not joined" while the thread still holds the device and writes. Suspected (needs a
  pathological drain).
- `Host::stop` (control.rs 1381-1416) sets `stopped = true` (1398) and then runs several steps with
  `?`: `sequence(Shutdown)`, `cancel`, `bus_command(ReleaseAll)`, per-voice `voice_command(Stop)`.
  A "Control queue full" error on any of them returns early and skips `close_library()` and
  `close_piano()`. A second `stop()` is a no-op (`if self.stopped return Ok`), so that cleanup never
  runs; `drained()` needs `piano.closing`, so the session sits until `overdue` and fails with
  "resource drain exceeded". Confirmed by reading; the trigger is a saturated command ring at shutdown.
- Hidden window: the close request is delivered to the page by polling `desktop_events` every 25 ms
  with `setTimeout` (client.ts 329). The real app keeps WebKit's default background suspension
  (main.rs 767-770 comment). A hidden or minimised window may not poll, so Cmd-Q waits 5 s and shows
  "The interface did not finish its pending actions" although nothing is wrong. Suspected; needs a
  hidden-window test.

**Duplicated ownership.** The idea "the app is closing" exists as: `Gate.phase`, `Gate.quit`,
`Handle.emergency`, `Handle.midi_paused`, `OutputControl.accepting`/epoch, `Handle.release_requested`,
control-thread `draining`, `Host.stopped`, `OutputWorker.closing`, TS `closeRequest`, `Status.ready`
(with `&= closing.open()` patched in at two places: `desktop_state` 534 and `desktop_events` 523).

**Risk: high.** It protects user data and it is where a stuck window or a lost take would come from.

**Fix.** One `enum Lifecycle { Open, Preparing(tok), Saving(tok), Decision(tok), Allowed, Draining, Closed }`
owned by the Tauri shell and mirrored into `Handle` as a single atomic u8 (no separate
`midi_paused`/`accepting`). `restart`/`panic`/`Destroyed` must go through the same transition
function (`request`/`finish`). `decide` must re-show the dialog or fall back to a hard close when the
send fails. Make `Host::stop` run every teardown step and collect errors (no `?` after
`stopped = true`). Give `Worker::join` a budget derived from the sum of the stage budgets.

---------------------------------------------------------------------------------------------------

## 3. Take (clip) lifecycle  -- MEDIUM

**Location.** `NA/control/audio_tracks.rs`: `TakeState` 72-77, `Take` 175-210, `start_clip` 809-857,
`request_load` 1334-1360, `follow_document` 1367-1407, `make_room` 1417-1458, `install` 1461-1523,
`finished` 1565-1573, Failed handling 1626-1635, `release` 1409.

**States.** Recording; Loading (load queued on the loader thread); Ready and loaded; Ready and
unloaded (an alternative that was evicted to make room, or never loaded); Ready and blocked (refused
for memory); Missing. Plus the playing sub-state "waiting for load" in `waiting: Vec<Waiting>`.

**Representation.** An explicit `TakeState {Recording, Loading, Ready, Missing}` plus three more
fields that change the meaning of `Ready`: `loading: bool`, `blocked: bool`, `handle: Option<ClipHandle>`.
Four real states hide behind `Ready`. `no_room` in `TakeView` is `blocked`.

**Invalid combinations.**
- `state == Ready && handle.is_none() && !loading && !blocked`: legitimate "unloaded alternative",
  but it is not a named state, so each consumer re-derives it (`follow_document` 1392-1400,
  `start_clip` 819-826, `make_room` 1436-1442).
- `state == Missing && loading == true`: `finished()` can set `Loading` after `Failed` set `Missing`
  for the same id, and an in-flight load result for the earlier request can arrive after.
  `install()` handles it with `old = take.handle.take()` but sets `loading = false` while a second
  request is still queued. Safe, but `loading` is a counter pretending to be a flag.
- A clip waiting on a take that is still `Recording`: `start_clip` (819-826) sees `handle.is_none()`
  and `!loading` and calls `request_load`, which reads `take-N.wav`. That file does not exist until
  the recorder renames the `.partial`. The load fails, `install()` sets `Missing` (1467-1470) and
  then drops the waiting clip at 1515 (`handle.is_none() -> continue`). `finished()` later reloads the
  take, but nobody restarts the dropped clip, so that play-through is silent. Reaching it needs a
  `Clip` effect for a take that has not finished (a very short cycle, or Stop then Play inside the
  output latency). Suspected, low frequency. The e2e test (audio_tracks_e2e.rs 214-300) waits for
  `take_ready`, so it does not cover this.

**Duplicated ownership.** Take set is owned here, by the Looper document (layers/ids) and by the TS
take list. `follow_document` forgets takes the document stops naming (files stay on disk, so Undo
works). An orphan take (see #1) is forgotten and its file is left unreferenced.

**Bugs.** The silent-first-pass case above (suspected); `no_room` notice (`NO_ROOM`) sticks until the
next take begins (see #10).

**Risk: medium.** Self-healing in most cases, and the explicit enum helps, but four meanings of
`Ready` are easy to break.

**Fix.** Split `Ready` into `Ready{loaded: Option<ClipHandle>, blocked}` or add explicit
`Unloaded` and `Blocked` variants; replace `loading: bool` with an in-flight request count or
generation; do not request a load for `Recording` takes (park the clip as `waiting` until `Finished`).

---------------------------------------------------------------------------------------------------

## 4. Recorder thread, take writer and `.partial` files  -- MEDIUM

**Location.** `NA/audio_input/writer.rs`: `TakeWriter` 70-282, `Recorder` worker 455-720
(`begin` 495, `salvage` 535, `abort` 568, `finish` 583, `command` 613, `drain` 638, `tick` 663,
`flush` 707), `recover_partials` 292-363, preflight 394-410. `NA/audio_input/wav.rs`: `WavWriter`
18-176 (header patched about once per second, `salvage` 148-163, `finish` 167-176), `recover` 227-.
`NA/audio_input/capture.rs`: `InputShared.recording`/`disconnected` 83, 102, `attach` 287-297,
`process_at` 341, 406. Recovery in `NA/control/audio_tracks_recovery.rs`: `recover_from` 72-103,
`recover_late` 105-116, `place_recovered_takes` 187-257.

**States (per take, on the recorder thread).** Created (partial file open, nothing anchored) ->
waiting for the take start (`stream` set, `origin` None, blocks entirely before the start are
skipped) -> writing -> stopping (`end_ns` set, waiting to reach `end_frames`) -> done -> finished
(header patched, fsync, rename to `take-N.wav`) or salvaged (write error: cut to whole frames, keep if
> 0 frames) or failed. A take can also end by device interrupt (`interrupt()`), stream change
(`push` 186-192) or the 1 s `STOP_GRACE` stall (687-691).

**Representation.** `TakeWriter`: `stream: Option<u32>`, `origin: Option<i128>`, `end_ns`,
`end_frames`, `truncate`, `interrupted`, `done`. `Active`: `stopping_since: Option<Instant>`.
`Worker.active: Vec<Active>`, oldest first; every block goes to each active take.

**Invalid or surprising combinations.**
- `done && !interrupted && end_frames.is_none()`: not reachable, fine.
- `shared.recording` has two writers. The control thread stores `true` before sending `Begin`
  (audio_tracks.rs 706); the recorder thread stores `false` from `release()` when its last take
  finishes (writer.rs 489-493) and `true` again in `begin()` (522). If the previous take finishes
  between the control thread's store and the recorder's handling of `Begin`, the callback sees
  `recording == false` for up to one tick (3 ms plus a block) and discards blocks. They land as
  `gap_frames` zeros in the new take only if the take had already started. Normally the take starts
  later than that (the start is `bus_latency` ahead), so the practical effect is none. Suspected.
- A live take's own `.partial` is not excluded by the late recovery pass. `recover_from` (72) skips
  the live id only for `.start.json` files (88, 96), not for partials. `recover_partials` protects
  with a 3 s mtime quiet window (writer.rs 285, 309). A live take whose file has not been written for
  3 s (input stalled, device paused) at the moment the +4 s late pass runs (`LATE_RECOVERY`) would be
  truncated to its last header patch and renamed from under the writer. Window is tiny (only
  one pass, 4 s after the folder is set). Suspected.
- A finished take of the same name leaves a stale `.partial` forever: `recover_partials` skips when
  `target.exists()` (writer.rs 320), nothing deletes it, and `begin_take` refuses that id
  (`wav.partial` exists, 679). Slow disk leak, next-launch noise. Confirmed.
- `begin()` rejects "already recording" for a duplicate id without releasing; harmless.
- Control side `Recording.stopped` can be true while the recorder ignored the `StopAt` (the take had
  already finished itself on disconnect or salvage). The `Finished`/`Failed` event still arrives, so
  `written()` cleans it. Fine.
- A take that stalls after stop (no blocks for more than 1 s) is finished short, with fewer frames
  than the layer span. The file is valid and shorter. Confirmed, by design.

**Duplicated ownership.** `stopped` (control) vs `stopping_since` (recorder). `input.recording`
(both threads). Take file existence vs `TakeState`.

**Risk: medium.** Data survives crashes and write errors (salvage, partial recovery, header patching
are well designed and tested), but the control/recorder pair share state by convention.

**Fix.** Make `recording` a count owned by one thread (the recorder publishes "takes active", the
control thread publishes "begin pending" as a separate atomic and the callback ORs them). Pass the
live ids to `recover_from` and skip their partials. Delete a partial when its finished sibling
exists and is larger.

---------------------------------------------------------------------------------------------------

## 5. Output device lifecycle  -- MEDIUM

**Location.** `NA/device/output_worker.rs`: `Worker` 318-515, `run` 527-698, `Prepared` 84-123,
`Callback` 239-274, `OutputControl` 17-64, `State` 66-76. `NA/device.rs`: `DeviceSession` 117-128,
`open_mode` 275-345, `pump` 368-391, `set_monitor` 356-364, `StreamNotices` 129-184, `finish` 392-473.
`NA/device/renderer_owner.rs` (lease handoff, 8-63). Admission checks at `ST/main.rs` 363-389,
`NW/session.rs` 1060-1092.

**States.**
Initial open (blocks the control thread, 15 s timeout) -> Live (stream with renderer lease) ->
Preparing a new output (`busy`, the old stream keeps playing) -> commit (close old, attach renderer to
new) -> Live; or Live -> Offline (stream failed or unplugged; the worker drives the same renderer to
memory at wall rate so the clock keeps going) -> Preparing -> Live; or any -> Closing.

**Representation.** `current: Prepared` (with `stream: Option`), `offline: Option<Renderer>`,
`State.available/selected/error/error_kind/changing`, `busy: AtomicBool`, `closing: AtomicBool`,
`notices.active/fatal_kind/route_changes`, `shared.monitor_enabled`. "Live" = `offline.is_none() &&
current.stream.is_some()`; "Offline" = `offline.is_some()`; there is no field that says which.
`DeviceSession.output_available` is a copy refreshed by `pump()` (381), and the control-thread run
loop and `desktop_command` each read it again for admission.

**Transitions.**
- stream error callback (device.rs 154-184, output_worker.rs 300-312): `DeviceChanged` bumps
  `route_changes` and clears `monitor_enabled`; `RealtimeDenied` counts a warning; any other kind
  latches `fatal_kind` (first writer wins).
- worker loop: `fatal_kind != 0 && offline.is_none()` -> `monitor_enabled = false`,
  `offline = current.close()`, state `available = false` (592-602). Offline drains one block per
  `block_time` (603-610).
- `Select` (616-689): early return if already the selected and available; prepare; epoch commit;
  `offline.take()` or `current.close()`; `attach`; on attach failure -> back to Offline (667-676).
- `DeviceSession::pump` sees `output_available && !output.available` and stops the player, loop,
  backing and click (373-380). Reconnect never restarts them; monitor stays off by design (test
  `unplug_pauses_recording...` asserts it).

**Invalid or surprising combinations.**
- Late failure leaves no output although the old device was healthy: in `Select` the old stream is
  closed (661-666) before `attach` (667); if attach fails because the new stream's callback already
  died, the worker is Offline with the message "Choose an output to reconnect" while the old device
  would still have worked. The text promises "unchanged" only for failures before commit. Confirmed
  by reading.
- `DeviceChanged` while `selected == None` (system default) clears `monitor_enabled` even when the
  stream followed the default correctly: every route change mutes the app until the user re-enables
  it (device.rs 160-162 and output_worker.rs 306-310). Intended per the "sound stays off" comment,
  but it applies to benign changes too. Confirmed.
- The session sample rate is fixed at the first device open (`open_mode` 291). A device that does not
  support that rate is refused (`prepare` 162-168), so a default-device change to a different-rate
  device cannot be adopted without restarting the app. Design limit, not a bug.
- `monitor_enabled` has four writers on three threads (`set_monitor`, the error callback, the worker,
  initial open), plus `DeviceSession.audible` which is sticky (`|=`, 358).

**Duplicated ownership.** Availability: worker `State.available` -> `DeviceSession.output_available`
-> `Status.output` -> TS `snapshot.output.available`; checked again in `require_live_input_ready`
(main.rs 327-342) and in the control loop (session.rs 1060-1075). Monitor/mute: atomic in `Shared`,
`DeviceSession.hard_muted` and `audible`, `Signal.hard_muted`, `Status.monitor_enabled/monitor_locked`,
`Health.monitor/hard_muted`.

**Bugs.** The two above (late attach failure, over-eager mute). Neither loses data.

**Risk: medium.** The renderer lease handoff (`renderer_owner`) and the epoch/commit design are
careful and tested (output_worker.rs 856-998); the implicit part is the Live/Offline split.

**Fix.** `enum OutputState { Live{current}, Offline{renderer, why}, Preparing{.., fallback}, Closing }`
inside `run`, with `available`/`changing` derived from it. On attach failure, re-attach to the old
stream if it is still open (commit only after `attach` succeeds, close the old one last).

---------------------------------------------------------------------------------------------------

### Second pass (2026-11-22): the stream's condition and the renderer's health

The output stream's condition has one decision and one transition (`device::notice`,
`StreamNotices::record`): `Notice::{Overload, RouteChange, RealtimeDenied, Lost(kind)}`. Only `Lost` closes the
stream (device gone, stream invalidated, or a kind cpal never reports on a running macOS stream, treated as lost
so the person is told). An overload used to be stored as the stream's fatal kind, so one CoreAudio overload
closed the output and stopped the loop and the take. The worker reads `StreamNotices::condition()`
(`Playing | Lost(kind)`), counts overloads across streams (`OutputStatus.overloads`) and publishes the longest
callback of the last second as a share of its period (`OutputStatus.callback_share`, one `fetch_max` per
callback). The input stream already followed the same rule.

The renderer's health is `note_audio_render::Fault`, holding only faults it cannot recover from (protocol
rejection, a full return queue, a malformed device buffer, a click route that lost an accepted command, input
buses that do not cover the callback). A late start is played from its chunk and counted (`late_starts`), a
missed click is skipped and counted with them, and a full capture ring drops the block and counts it
(`capture_dropped`). `DeviceSession::audio_pressure` gathers the counts; they reach the page as
`Health.audioPressure` (protocol 40) and the end-of-session report. The live-note lead is
`control::start_lead` (12 ms plus what the callback in use can still render before it takes the start), and
`note-control` runs user-interactive (`thread_class.rs`). Status and the fault table: STATUS.md, "Second pass,
2026-11-22: native audio".

## 6. Control-thread session phases and the escalating `emergency` byte  -- MEDIUM

**Location.** `NW/session.rs` `run` 885-1614; `Handle` 446-698; `COMMAND_CAPACITY` 28 (128);
`Handle::enqueue` 651-661; pre-open loop 896-911; command loop 1050-1334; emergency 1025-1049.

**States.** Waiting for `OpenDevice` (all other commands silently dropped, 30 s then the session
errors) -> running -> draining (`draining: Option<f64>`, further commands skipped) -> post-loop device
finish -> closed-device storage loop -> done.

**Representation.** The phase is `draining.is_some()`, a local `error: Option<String>`, the
`emergency` atomic, and `Status.ready/done/error`. `emergency` has levels set by `fetch_max`: 1 close,
2 command queue overflow, 3 visual lane fault.

**Surprising combinations / bugs.**
- A momentary full queue is fatal: `enqueue` sets `emergency = 2` and the run loop turns that into
  `error = "UI command queue overflow"` and ends the whole session (1031-1035). The queue holds 128
  commands and every UI gesture (key down/up, drag at display rate, mixer drag) uses it. The control
  thread blocks on slow work inline: `AudioTracks::begin_take` -> `wait_started` up to 500 ms (740),
  `AudioTracks::close/open` -> `reclaim` up to 500 ms each (`renderer_owner.rs` 49-62,
  `capture.rs` ~470), `open_device` (device open), `finish_takes` 1.5 s, library installs, piano
  shutdown 2 s. A burst of gestures during one of those can fill 128 slots. The level never decreases;
  only an app restart recovers. Suspected (needs a measured stall; `open_device` blocking during the
  macOS microphone prompt is the likeliest).
- The pre-open loop drops every non-`OpenDevice` command silently (902-903), so `Initialize{settings}`
  or `MidiConnect` sent before `Ensure` vanish without an error; the page must send `Ensure` first.
  The 30 s limit ends the session permanently. The page currently calls `ensure()` at start-up
  (`src/desktop/audio.ts` 96), so this is latent. Confirmed by reading.
- Commands that carry a reply sender are dropped without an answer when the loop `continue`s
  (`draining.is_some()` 1163, or `!device.output_available()` 1060-1075 for play/record). The caller's
  `recv` returns an error at once (sender dropped), so the UI gets a generic "not acknowledged"
  instead of the real reason. `NoteAction`, `Sound`, `AudioPeaks` take this path. Confirmed, low impact.
- `Command::Save{closing:true}` (1106-1127) runs `midi.reset` + `prepare_close` (Looper `Stop`,
  which sends `AudioStop`) and then saves the document immediately, while the audio take is still a
  `.wav.partial` until the recorder's `Finished` arrives. The saved document names a take whose file
  does not exist yet. The later `host.stop` -> `finish_takes` (1.5 s) finalises it before exit, and
  recovery covers a crash in between (`recover_partials` + `place_recovered_takes`). Confirmed; this is
  why the recovery path exists, but the ordering is implicit.

**Risk: medium.** The queue-overflow escalation is a hard cliff for a music app.

**Fix.** Make `emergency` an enum with an explicit "recoverable overflow" level that drops low-value
messages (continuous drags, mixer) instead of ending the session; never block the control thread for
more than a block; reply with a real error for commands skipped while draining.

---------------------------------------------------------------------------------------------------

## 7. Song open protocol  -- MEDIUM

**Location.** `ST/songs.rs` 80-150 (`Action::BeginOpen/FinishOpen/AbortOpen`, 120-150 guards);
`NW/songs.rs` `begin_open` 553-593, `finish_open` 595-629, `abort_open` 630-655, `opening()` 460,
`index.opening` persisted (134, 143, 165); TS `src/desktop/songs.ts` `openSong` 113-127, `exclusive`
128-134. Export reads `songs.opening()` (`ST/songs.rs` 53-56, `ST/export.rs`).

**States.** Idle -> (page saved) -> journaled (`opening = Some`, current-loop file moved) -> target
document loaded into the session (`LoadLoop`, revision guard) -> finished or aborted. Recovered at next
start by `Songs::open` (an interrupted open is completed or rolled back, NW/songs.rs ~410-440).

**Representation.** Rust: `Songs.index.opening: Option<Opening{from,to,from_empty}>` on disk. TS: a
module `busy` flag and `pending`. No shared state tells the page that Rust is mid-open.

**Bug.** The page's `busy` is memory-only and is reset by a reload. `on_page_load(Started)` in
`ST/main.rs` (832-839) releases the player, cancels the loop load and stops backing, but does not
touch `Songs`. If the page reloads between `beginOpen` and `finishOpen`/`abortOpen`, Rust stays
`opening`; `list()` does not report it (`ST/songs.rs` 82-88), so the new page cannot know. Every later
`beginOpen` returns "Another song is still opening." (NW/songs.rs 554-556), exports return "a song is
still opening", and only an app restart (journal recovery) clears it. Confirmed by reading; the
trigger is a reload or a dead page mid-open.

**Duplicated ownership.** JS `busy` + Rust `opening` + the files on disk (current-loop vs the `from`
song's file). The finish step compares file contents (`same_song`) to decide if the target ever reached
the loop file (NW/songs.rs 603-612), which is a heuristic standing in for a state.

**Risk: medium.** Rare trigger, but the user loses the whole Library until restart, and nothing in the
UI explains why.

**Fix.** Return `opening` in the song list and have the page call `abortOpen` (or resume) at start-up
if it is set; or make `on_page_load(Started)` abort an open that has not finished.

---------------------------------------------------------------------------------------------------

## 8. Host teardown flags  -- MEDIUM

**Location.** `NA/control.rs` `Host.stopped` (378), `reason` (380), `stop` 1381-1416, `drained` 1567,
`drained_but_tails` 1573, `after_device_drop` 1594-1618; `loop_host.rs` `disposed` (47),
`close_loop` 1059; `piano_host.rs` `closing` (74), `close` ~ 160; `instruments.core.dispose()`;
`bus.unsubscribe(1)`; `close_library`; `click_command` checks `stopped` (98-105).

**States.** Running -> stopping (steps run in a fixed order) -> stopped (`stopped = true`, but
the loop is already disposed, the input already closed) -> drained (computed) -> device dropped
(`after_device_drop`, `forced` counts if not drained).

**Representation.** A boolean per sub-host plus the computed `drained()`: ten conditions ANDed
(1574-1590). There is no single "phase" value.

**Bug.** The partial-teardown case in #2 (an early `?` after `stopped = true` skips
`close_library`/`close_piano` and a second `stop` is ignored). Confirmed by reading.
Also `stop()` sets `stopped` before the voices are faded, so `player_on` after stop returns `Ok`
silently (1419-1421), `click_command` returns `Err("Native click is closed.")`, and
`set_count_in` returns `Err`: three different answers to "the session is closed".

**Risk: medium.** Related to #2; mostly an error-path hazard.

**Fix.** `enum HostPhase { Running, Stopping, Stopped }` and one `teardown()` that always runs every
step and returns the first error after the last step.

---------------------------------------------------------------------------------------------------

## 9. Backing playback request  -- LOW-MEDIUM

**Location.** `NA/control/backing_host.rs` 15-37, 85-102, 125-137; `ST/main.rs` `translate`
83-97; `ST/delivery.rs` 13-32; `NW/session.rs` 1220-1230; `ST/main.rs` `on_page_load` 838.

**States.** The sequencer is explicit (`demo::State` Idle/Loading/Playing/Finished, via
`Sequencer::begin/advance`). Around it: `request_id: Option<String>`, `transpose`,
`pending_transpose: Option<f64>` (set and cleared inside one call, consumed by `Action::Update`),
`publication` (copy of the last published state).

**Bugs.**
- `request_id` is not cleared on stop or finish (only replaced by the next play). The page matches
  its request against `BackingState.request_id`; after Stop the state is `Idle` with the old id, which
  looks like "my request is idle", not "nothing is playing". Suspected (depends on TS matching).
- `play_backing_request` sets `request_id`, `transpose` and replaces `self.sequencer` before
  `self.start(score)`; if `start` fails (visual fault, queue full) the host reports `Idle` with a
  `request_id` that never played. Confirmed by reading.
- A page reload sends `BackingStop(false)` (main.rs 838) so a reload ends the backing track while the
  song keeps going; intended, but it is a lifecycle coupling hidden in a page-load hook.

**Risk: low-medium.** **Fix.** Put `request_id` inside the sequencer state (`Playing{request}`),
clear it on every transition to Idle/Finished.

---------------------------------------------------------------------------------------------------

## 10. Notice / error slots in `AudioTracks`  -- LOW-MEDIUM

`notice: Option<String>`, `error: Option<String>`, `refused: bool`, and a sentinel compare
`self.notice.as_deref() == Some(SILENT)` (audio_tracks.rs 1326, 1660). The notice kind is encoded by
string equality; ten places write `notice`, one slot. Examples: an overflow notice (1617) replaces a
"refused" notice; `NO_ROOM` (1498) and "could not load" (1494) are never cleared except by the next
take start (`begin_take` 732); `SILENT` is said only if `notice.is_none()` (1665) so any older notice
hides it forever (comment says "said once"). `error` (the input's error) is cleared only by a
successful `open()` (1119) or `arm_external`, so an old error persists after the device selection
changes to "None" until the next open. Confirmed by reading. **Fix:** `enum Notice { Silent, Refused(..), Overflow(..), NoRoom, ..}`
in a small stack with clear rules per kind.

---------------------------------------------------------------------------------------------------

## 11. Sound fields: debounced document write and adopt  -- LOW-MEDIUM

`NA/control/sound.rs`: `SoundHost` 160-185 (`song`, `written`, `document_due: Option<f64>`,
`installed`, `revision`, `layouts`), `sound_document_later/now` 898-935, `sync_sound` 935-985,
`adopt_sound` 1025-. A drag changes `song` at once, writes the document after `DOCUMENT_DELAY`
(0.15 s); a document whose sound differs from `written` (Undo, reopen) is adopted, which replaces
`song` and `written` but does not clear `document_due` (1025-1027). The pending write then compares
equal and does nothing, so an in-flight drag is dropped; for Undo that is the right result, for a
load racing a drag it is silent. Two revisions guard parameter writes: `revision` (any change) and
per-track `layouts` (parameter list changed). Suspected only; no wrong result found. **Fix:**
`enum SoundSync { Clean, Dirty{due}, Adopting }` and clear the pending write on adopt.

---------------------------------------------------------------------------------------------------

## 12. Visual publisher  -- LOW

`NA/control.rs` `VisualPublisher` 191-287: `reset_pending`, `undelivered: Option<VisualEvent>`
(written 224, only read in the cleanup report 1630), `fault`, `dropped`. Modes: Normal -> Dropping
(queue full: `reset_pending`) -> Resync (a `Reset` event, then replay of current voices/lights) ->
Normal; or Faulted (sequence exhausted, permanent). `undelivered` is stored but never re-sent: after
a full queue the event is lost and replaced by the Reset+replay, as designed. `after_device_drop`
clears `reset_pending` (1614) without clearing `undelivered`/`dropped`. Low risk.

---------------------------------------------------------------------------------------------------

## 13. State delivery revision protocol  -- LOW

`ST/delivery.rs` `StateDelivery` 282-466. `revision`, `previous_revision`, `last_changes`, per-key
`small_values` for change detection, `loop_source` + `loop_seen` for the large document. Client sends
`after`; server answers delta if `after` is the current or the previous revision, else full. I
simulated lost replies, overlapping polls and gaps: all converge (a lost reply is covered by
`previous_revision`; two missed revisions force a full snapshot). The keys are the explicit
`StateChange` variants, so it is closer to explicit than implicit. Limit: only the single latest
change set is replayable. Not a bug. `health.ready` is patched with `&= closing.open()` in main.rs
(534) before it reaches `read`, so delivery depends on a Gate it does not own.

---------------------------------------------------------------------------------------------------

## 14. `OutputControl` accepting + epoch parity  -- LOW

`output_worker.rs` 17-64. `accepting: bool` under a mutex and `epoch: u64` where odd means "not
accepting" and is mirrored into an atomic (`self.1`). `render_epoch()` returns `Some(epoch)` only when
even. Two representations of one bit; `saturating_add` at the top of the range. Used to cancel an
in-flight output change and the test tone when closing and then keeping open
(`keep_open_cannot_revive...`, tests 973-997). Correct today. **Fix:** one `AtomicU64` epoch, accepting
= even.

---------------------------------------------------------------------------------------------------

## 15. Instrument selection flags  -- LOW

`NA/control/instrument_host.rs` 70-120: `core: Selection` (explicit effect machine), `selected`,
`custom: Option<String>` (exactly one of built-in / custom, kept by `SelectSetting`, 479-486),
`follow_queued: bool` (deferred work, `flush_instrument_follow` 247), `suite_adopted`,
`suite_adoption`, `saved_selection` (a three-flag adoption sub-machine, transitions in
`instrument_command` 270-330 and `settings_host.rs` 106-120), per-instrument sound stashes
`sounds[]`/`custom_sounds` swapped through the `Stash`/`StoredSound`/`WriteSound` effects with a
transient `incoming: Option<SoundSettings>`. Selected id lives in `core`, in `selected`+`custom`, and
in `music_settings().instrument`. Low risk; the core is explicit and tested.

---------------------------------------------------------------------------------------------------

## 16. Piano host  -- LOW

`NA/control/piano_host.rs` 55-80: `closing`, `warmed`, `preparation: Option<Preparation>` +
`preparation_id` (a stale caller cannot cancel a newer preparation: good), worker pool with
`Worker.active: Option<Active>`. `Host.piano: Option<PianoHost>` is `take()`n during `collect_piano`
(420-428) and restored afterwards, so `None` doubles as "busy, re-entrant"; `warm_piano` returns Ok
silently and `request_piano_plan` returns "Piano loader is busy" in that window. Not reachable today
because `service_piano` does not call back into those paths; an unguarded invariant. **Fix:** pass the
host pieces by `&mut` instead of take/restore.

---------------------------------------------------------------------------------------------------

## 17. Settings restore phase  -- LOW

`settings_restored_at: Option<u64>` (control.rs 397), set by `restore_settings` (settings_host.rs
105) or `initialize_music_settings` (126-140). `None` = Unrestored, `Some` = Restored.
`require_live_input_ready` (main.rs 327-342) and TS `initialized` gate input on it; `restore_settings`
is refused once any voice/loop/playback exists (65-79). A refused restore in the control thread
becomes a session error (`session.rs` 1016-1019: `error = Some(e); break`), which ends the session.
Reachable only if musical input slips in before restore; MIDI is gated (`pump_midi_input(.. restoring)`).
Low risk.

---------------------------------------------------------------------------------------------------

## 18. Instrument capture line (`Maker`)  -- LOW

`ST/make.rs` 56-70, 73-170. State is `InstrumentCapture{working, line, instrument, revision}` under a
mutex; phase (hint, working, done, failed, "drop again") is encoded in `line` text. `hovering`/`left`
call `set(false, line, None)` which sets `instrument = None`. A hover that arrives between a finished
capture and the page's next poll erases the new instrument id before the page can select it. Window is
the state-poll interval (100 ms). Suspected, cosmetic. **Fix:** keep `done: Option<Result>` separate
from the hint line.

---------------------------------------------------------------------------------------------------

## 19. Test tone  -- LOW

`NA/device/test_sound.rs` 11-143. `Signal` (sequence/route/gate/until_frame atomics) and `Diagnostic`
(`seen`, `active`, `frame`, `route`, `gate`): Idle -> Playing (0.42 s) -> Idle, cancelled by route
change (`cancel`), close (gate epoch) or fault. `request()` returns `Ok(())` while a tone is still
inside its window (44-46) even if the tone was just cancelled, so a Test pressed within 0.42 s after a
route change is accepted and silent. Confirmed by reading; harmless.

---------------------------------------------------------------------------------------------------

## 20. Click host  -- LOW

`NA/control/click_host.rs` 28-42, 194-239. `metro_timer: Option<u32>` and `metro.running()` are two
copies of "the metronome is running", kept by `metro_start`/`metro_stop`. `after_device_drop` clears
timers (control.rs 1608) without clearing either. Cached `state` and `beat` are recomputed by
`refresh_click` and forced to `Off`/`None` after stop. Low risk.

---------------------------------------------------------------------------------------------------

## Explicit state machines (already done right)

- `note_core::demo::Sequencer` / `demo::State` {Idle, Loading, Playing, Finished}: `begin/advance` effect loop (control.rs 1036-1113).
- `note_core::looper::Looper` `Mode` {Empty, Recording, Overdubbing, Playing, Paused} via `begin/advance` (loop_host.rs 722-770). Note `Publication.waiting`/`count_in` are extra booleans on top.
- `note_core::click_controller` `ClickState` {Off, Armed, Sounding} and `Controller` effects (click_host.rs).
- `note_core::instrument_selection::Selection` effect machine (instrument_host.rs).
- `note_core::note_bus::NoteBus` (control.rs `bus_command` 824-973).
- `audio_input::RecorderCommand` / `RecorderEvent` enums (writer.rs 412-441): the message protocol between control and recorder threads.
- `TakeState`, `Stream`, `CustomNote`, `PlanOutcome`, `LibraryOutcome`, `PutError`, `Status` (library entries), `Presence` (background.rs), `Format` (bounce): enums with exhaustive matches.
- `renderer_owner::lend/Returned` and `audio_input::lend/InputReturned`: ownership handoff by ring buffer, single-use, tested.
- `loop_load::Control` + `Loader` (NW/loop_load.rs 55-190): admission by sequence number and request id, a cancelled-id list for cancel-before-reserve, a lock shared by cancel and commit. Sound; states are `Option`s but the invariants are tight.
- `export::Busy` RAII guard (export.rs 14-30).

---------------------------------------------------------------------------------------------------

## Request/reply handshakes reviewed

| Protocol | Where | Verdict |
|----------|-------|---------|
| Edit with revision | `desktop_command` `Edit` (main.rs 427-446) -> `request_note_action` -> `apply_note_action` (loop_host.rs 338-559); reply carries new `revision`, `accepted`, `selection`, `region` | Optimistic concurrency, sound. Gaps: the 5 s `recv_timeout` can expire while the edit is still applied later (the page is told "not acknowledged"); `Cycle/Length/Locate` are accepted in `Overdubbing`, `edit_loop` only in Paused/Playing (inconsistent admission). |
| Loop load | `reserve_loop_load` -> prepare -> `request_loop_load` (35 s wait) -> `Loader` | Sound. Control 30 s timeout is shorter than the 35 s wait. |
| Close | Gate token <-> TS `closeRequest` <-> `desktop_close_ready(token)` | Sound except the DECISION dead end and the hidden-window case (#2). |
| State lane | `desktop_state(after_revision)` | Sound (#13). |
| Output select / test | `request_output_select` (blocks without timeout in `spawn_blocking`, main.rs 380-381) | If `prepare` never returns, the page's promise never settles and `busy` stays true; no watchdog. Suspected, requires a hung driver. |
| Audio peaks, sound fields | 5 s `recv_timeout` | Fine; reply dropped while draining gives an immediate generic error. |
| Custom/library instruments | slot + generation acks (`custom_host.rs` 78-150, `library_host.rs`) | Derived state (`CustomNote`, `PlanOutcome`) is computed from `status[slot]` vs the set's generation each time; no stored phase to drift. Good. |
| MIDI release | `MidiPlayer.release_revision` vs `host.player_release_revision` (midi_host.rs 7-15, 48-55) | Lazy invalidation counter; fine. |
| Metering | `meters_requested` + `meter_start` frame (mixer_host.rs 6-24) | Fine. |

---------------------------------------------------------------------------------------------------

## Cross-area duplications (state in my area that also lives elsewhere)

1. Tempo: `LoopHost.tempo` -> `LoopSnapshot.tempo` is delivered twice on the wire: as
   `StateChange::Transport.tempo` (delivery.rs 434-441) and inside `StateChange::Music.preferences.bpm`
   (`music_settings()`, settings_host.rs 39-60). The session store readout carries a third copy
   (`ReadoutPatch.bpm`, session.rs 1409-1414). The known dashboard/Tempo-panel mismatch is the TS
   side choosing different fields.
2. Closing: Gate (ST), `Handle` atomics + `OutputControl` (NW/NA), control-thread `draining`,
   `Host.stopped`, TS `closeRequest`.
3. Song open: TS `busy`, Rust `Songs.opening`, files on disk.
4. Arm: Looper armed track vs `AudioTracks.armed` vs TS audio-arm UI state.
5. Recording: Looper mode vs `AudioTracks.recording` vs recorder `Active` vs `InputShared.recording`.
6. Monitor/mute: `Shared.monitor_enabled`, `DeviceSession.audible/hard_muted`, `Signal.hard_muted`,
   `Status.monitor_enabled/monitor_locked`, `Health`, TS preference.
7. Output availability: worker -> `DeviceSession` copy -> `Status.output` -> TS; three admission checks.
8. Backing: Sequencer state + `request_id` vs the TS backing loader's own request state.
9. Take state: `AudioTracks.takes` vs Looper layers vs TS take list (`peaks_revision`, `loaded`, `no_room`).

---------------------------------------------------------------------------------------------------

## Not read in depth

`audio-render/src` (DSP and voice rendering: the stateful parts are audio-thread voice slots with
generation tokens, `Shared.fault` first-failure latch via compare_exchange, `alive`), `bounce.rs`,
`library/load.rs`, `audio_input/clips.rs`, `resample.rs`, `virtual_input.rs`, `midi_host.rs` beyond
its revision counter, `mixer_host.rs`, `player_controls.rs`, `src-tauri` `sound.rs`, `edits.rs`,
`capture.rs`, `qa_*.rs`, `assets.rs`, `library.rs`.
