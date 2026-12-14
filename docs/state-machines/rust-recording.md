# Implicit state machines: rust/src recording and transport area

Scope read: looper.rs (6.5k lines, line numbers approximate because another agent is editing it), recorder.rs,
click_controller.rs, midi_input.rs, note_bus.rs, layers.rs, backing.rs, take_shelf.rs, take_log.rs, timeline_view.rs,
timeline_edit.rs, timeline_notes.rs + timeline_notes/{regions,ranges,marquee}.rs, mixer.rs, session.rs, take.rs,
loop_format.rs. Read-only. Everything marked "confirmed" is confirmed by reading the code, not by running it.
Where I looked outside the area to check a consumer (native-window tracks.rs, native-audio loop_host.rs,
src/ui/transport-ui.ts) it is said so.

Two things to know about the whole area:

1. Almost every module here is a port of TS controller logic into a "Command -> async Worker -> yields Effect, host
   replies" coroutine (looper, recorder, backing, midi_input, layers, take_shelf, mixer, take_log, click_controller,
   note_bus). The coroutine/effect protocol is itself a state machine, but it is shared and explicit (Advance /
   Effect / Reply, with `complete`, `disposed`, `late_timer` flags). The *domain* state those workers mutate is where
   the implicit machines are. Domain state is almost always "a few bools/Options on a State struct, with the mode
   derived by predicate functions".
2. No Rust borrow is held across a host effect, so a host callback can re-enter and start another operation on the
   same State. The native host drives each operation to completion synchronously (loop_host.rs:730 `drive_loop`), so
   interleaving only happens through re-entrant host callbacks. The code defends against that in places
   (`late_timer`, re-reading indexes after awaits) but the phases it must tolerate are not written down.

---

## Ranked list

| # | Machine | Where | Risk |
|---|---|---|---|
| 1 | Looper transport / recording phase | looper.rs State 795-861, record 2566, finish 2874, stop 2942, commit 2764, cut 2719 | HIGH |
| 2 | Recorder (take recording) phase from 3 bools | recorder.rs State 197, snapshot 282, begin 560/ended 640 | HIGH |
| 3 | Note-edit gesture machine (drag/marquee/pending/region/range) | timeline_notes.rs 55-128, regions.rs 158-260, ranges.rs, marquee.rs | HIGH |
| 4 | Looper record targets (armed / with_audio / rec_audio / kinds) | looper.rs 813,820, 985-1004, 3161-3252 | MEDIUM-HIGH |
| 5 | Looper published phase decoded by UI (state x waiting x count_in) | looper.rs Publication 239, publish 1940; TS transport-ui.ts 735-910 | MEDIUM-HIGH |
| 6 | Looper note scheduler (held counts, queued, ahead, host_notes, click cursors) | looper.rs 2027-2300 | MEDIUM |
| 7 | Looper batch / undo transaction (depth, stepped, dirty, rec_stepped) | looper.rs 1338-1352, 3341-3370 | MEDIUM |
| 8 | MIDI input connection + permission + key/pedal | midi_input.rs State 464, 855-1130, 1236-1320 | MEDIUM |
| 9 | Click / tempo controller (derived ClickState, tap history, tempo fan-out) | click_controller.rs 33, 380-990 | MEDIUM |
| 10 | Take shelf per-take flags (saving/persistent/saveError/deleting/downloaded) | take_shelf.rs 414-520 | MEDIUM |
| 11 | Looper take-group "recording marker" (`runs`, `rec_merge`, pass_cycle, rec_cycled) | looper.rs 774-777, 826-836, 1010-1032, 2637 | MEDIUM |
| 12 | Timeline viewport follow / pause / pin / ease | timeline_view.rs State 35, advance 170-216 | MEDIUM-LOW |
| 13 | Layers (overlay) stack mirror of host open-state | layers.rs State 86, sync 366-418 | MEDIUM-LOW |
| 14 | NoteBus voice / light / pulse lifecycle | note_bus.rs 261-290, 373-380, 500-830 | MEDIUM-LOW |
| 15 | Backing selection / imported / player string state | backing.rs State 155, 560-760 | LOW-MEDIUM |
| 16 | Looper timer + dispose lifecycle | looper.rs 846, 2430-2453, 5208 | LOW-MEDIUM |
| 17 | Take-log Journal open/closed + bend/note-owner state | take_log.rs 690-720, 804-830 | LOW |

Explicit machines (done right or close to it, not analysed): see the end of this file.

---

## 1. Looper transport / recording phase  (HIGH)

**Location:** looper.rs `struct State` (about 795-861), driven by `Worker::record` (2566), `finish` (2874), `stop`
(2942), `play` (2927), `commit` (2764), `cut` (2719), `undo` (3016), `wipe/empty` (3110/3133), `restore` (2984),
`load` (3813), `arm` (3190), `set_loop` (3757), `capture` (2505), `advance/tick` (2290-2387).

**States (the real ones, in plain words):**
Empty (nothing); Armed-waiting-for-first-note (first take, no count-in); Counting-in before a first take; Recording
the first take (running); Paused (has layers, stopped); Playing; Counting-in before an overdub; Overdubbing in a
looped cycle; Overdubbing as "tape" (looping off, linear, the song grows); plus the sub-phases "a pass boundary was
crossed" (`cut`) and "audio take open/not open".

**Representation:** one real enum, `Mode { Empty, Recording, Playing, Overdubbing, Paused }` (25), plus nine sidecar
fields whose combinations make the user-visible phase:
- `waiting: bool` (first take waits for the first note),
- `count_to: Option<f64>` + `timer: Option<u32>` + `beat` (count-in is *derived* by `counting()` 1039: count_to set
  and timer set and not waiting and recording and beat < at),
- `looping: bool` (loop vs "tape"; `linear()` 970 = !looping && length>0 && Overdubbing),
- `rec_audio: Option<RecAudio>`, `with_audio: Option<usize>`, `armed: usize` (what is recording, see #4),
- `rec_stepped`, `rec_cycled`, `pass_cycle`, `pass_start`, `rec_merge`, `runs[]` (what this recording has done so far, see #11),
- `punch: Option<[f64;2]>` (only in force while `mode == Overdubbing`, `punch_window` 1562),
- `ahead`, `click_next`, `click_last`, `last_published` (scheduling cursors, see #6).
Derived predicates scattered through the file: `running()` 965, `linear()` 970, `recording()` 980, `counting()` 1039,
`records_audio()` 998, `punch_window()` 1562, `steps_per_pass()` 1036.

**Transitions (event -> where):**
- Empty -> Recording (first take): `record` 2628-2663. Sets mode, length=0, cycle=None, and *either* count-in
  (waiting=false, count_to=Some(0), beat=-pre) *or* waiting=true (no audio) *or* running immediately (audio).
- Recording -> Playing: `finish` 2900-2920 (release, `restart(0,0)`, mode=Playing, waiting=false).
- Recording -> Empty/Paused: `stop` 2942-2977 (commit, `count_to=None`, `waiting=false`, cancel timer, mode=Empty|Paused).
- Recording -> Overdubbing (arm another track mid first-pass): `arm` first_pass branch 3203-3218.
- Paused -> Overdubbing: `record` 2608-2619. Playing -> Overdubbing: `record` 2620-2622.
- Overdubbing -> Playing: `finish` 2900-2920; `undo` 3041.
- Playing <-> Paused: `play` 2927 / `stop` 2942. Playing -> Paused automatically at end when !looping: `advance` 2329-2338.
- any -> Empty: `wipe` 3110 via `empty` 3133 / `clear` 3147. any -> Paused: `load` 3813-3865, `restore` 3003.
- Pass boundary inside Overdubbing: `advance` 2319-2328 calls `cut` 2719 (sets `rec_cycled`, `pass_cycle`, merges draft).
- Interruption: `advance` 2302 stops the transport when dt > TIMING[4] or negative ("Loop paused after an interruption.").

**Invalid / impossible combinations that are representable:**
- `waiting == true` with `mode != Recording`. Every writer I found clears it, so I could not reach it, but nothing
  enforces it; `clicks`, `live_beat`, `position`, `capture` and `advance` each re-test `waiting`.
- `count_to == Some(_)` after the count-in finished. `count_to` is never cleared when the count-in simply elapses; it
  is cleared only by `restart(.., pre=0)`, `jump`, `stop`, `wipe`, `load`. So during
  normal Overdubbing/Playing it stays stale. `counting()` hides this via `beat < at`. Consumers that read `count_to`
  directly do not apply that guard: `capture` 2538 (`max(count_to.unwrap_or(0), beat-late)`), `clicks` 2072
  (`count = count_to.is_some_and(|at| b < at)` is safe), `position` 1926 (guarded by counting()). Reachable, so
  `capture` clamps a late-stamped note up to a stale count_to. In practice beat is monotonic so the clamp is a no-op,
  but a `locate`/`jump` that does not clear count_to would make it bite. Suspected, low.
- `mode == Recording` with `rec_audio == None` while the armed track is an audio track. Reachable when the host
  replies 0 to `Effect::AudioRecord` (begin_audio 2698: "the recording carries on without audio"). For a MIDI+audio
  two-target recording that is deliberate. For an *audio-only* target (first take, `waiting=false` because `audio`
  was true at 2652) the transport keeps running (click, count-in, advancing beat) with nothing capturing and no
  `waiting` state to show it. Only Stop recovers. **Confirmed by reading.**
- `mode == Overdubbing && !looping && length == 0`: `linear()` requires length>0 so first takes are never linear.
  Fine.
- `timer == None` while `mode` is Playing/Recording/Overdubbing. `stop()` clears the timer *after* an awaited
  effect (cancel_timer 2446-2453, `timer = None` only after the `ClearTimer` reply). In between, mode is still
  Playing and a re-entrant `Tick` would schedule notes. The `late_timer` hack in `Operation::advance` (644) only
  covers the dispose case. Suspected, low, depends on host re-entrancy.

**Duplicated ownership:**
- The *UI* decodes this machine from `Publication {state, waiting, count_in, with_audio, armed, loop}` and also
  tracks its own `preparing()` phase for the audio input. See #5.
- `looping` and `cycle` are mirrored in native-window (`LoopSnapshot.state.r#loop`), and in the TS `note-looper`.
- Tempo / meter are *not* owned here (the looper asks the host every time: `Effect::Tempo`, `Effect::Meter`),
  which is good.

**Bugs:**
1. Dead audio-only recording after a failed `AudioRecord` start (above). Confirmed by reading. Medium.
2. `set_cycle` (3701) and `set_length` (3633) are allowed in `Overdubbing`. They change `loop_lo()/loop_len()` and
   call `jump()`, which recomputes `pass_cycle` (2479) but does *not* recompute `pass_start`, and does not touch the
   open `rec_audio.beat`. `add_audio_layer` (1525-1545) later maps the take with
   `rec.beat + loop_lo() - cycle*loop_len()` using the *new* cycle geometry, so the audio take lands misaligned.
   Draft notes captured before the edit keep unwrapped beats from the old geometry too. Suspected (not run).
3. `load` (3813) while recording: it ends audio, cancels the timer, clears `draft/input/count_to`, sets
   `mode=Paused`, but does not reset `rec_stepped`, `rec_cycled`, `rec_merge`, `punch`, `with_audio`, `pass_*`,
   `ahead`, `queued`. Most are reset on the next `record()` (2584-2589) so it is harmless today, but the reset list
   lives in three different places (`record`, `arm`, `wipe`) and they already disagree: `wipe` resets
   `waiting, mode, clear_runs, cycle, count_to` but not `rec_stepped/rec_cycled/rec_merge`; `load` resets
   `count_to, waiting` but not `punch`. Confirmed by reading.
4. `wipe` (3110) resets `muted`/`soloed` as part of "undo of a first take" (`undo` in Recording -> `empty`), so
   undoing a take silently clears the user's mute/solo choices. Confirmed by reading, low.
5. `undo` in Overdubbing sets `mode = Playing` (3041) without going through the same teardown as `finish` (no
   `rec_*` reset, no `with_audio` reset). Next `record()` resets, so low.

**Risk:** HIGH. This is the heart of recording; every action (arm, set_loop, set_cycle, load, undo) has to know the
legal phases, and each re-derives them from different subsets of the flags.

**Fix:** replace `Mode + waiting + count_to + looping + rec_audio` with one `enum Transport { Empty, Paused, Playing,
Recording(RecPhase), Overdubbing(RecPhase) }` and `enum RecPhase { WaitingFirstNote, CountIn{until}, Running }`, with
`looping` kept as a separate *setting* but `Tape` modelled as a variant of Overdub. Put every transition in one
`fn transition(&mut self, ev)` and have `wipe/load/undo/stop/finish` call a single `end_recording()` that owns the
reset list.

---

## 2. Recorder (video/audio take recording)  (HIGH)

**Location:** recorder.rs `struct State` (197-214), `Recorder::snapshot` (282), `Worker::{begin, begin_inner, stop,
ended, cleanup}` (about 497-690).

**States:** Idle, Starting, Recording, Stopping.

**Representation:** three independent bools `encoder`, `starting`, `stopping`, mapped to a `Phase` in `snapshot`
(282-298) by priority: stopping > starting > encoder > idle. `Phase`/`Snapshot` is *derived and published*, not stored.
Plus `mode: Option<Mode>`, `pcm: bool`, `pcm_start: Option<f64>`, `last_frame: Option<u32>`, `notice: String`.

**Transitions:**
- Idle -> Starting: `begin` 528-545 (`starting = true`).
- Starting: `encoder = true` is set inside `begin_inner` (about 582) *before* `starting = false` (about 596), so there is a window where `encoder && starting`.
- Starting -> Recording: `begin_inner` end (`starting = false`, publish).
- Recording -> Stopping: `stop` (505-527) sets `stopping = true` only if the encoder is still active, *or* `ended` (645) sets it unconditionally when the encoder stops by itself.
- Stopping -> Idle: `cleanup` (about 466-484) resets all three.
- Failure while starting: `begin` 552-570 catches, flushes, aborts the journal, `cleanup`.

**Invalid combinations:**
- `stopping && !encoder`, `starting && stopping`: representable. `ended` can produce `stopping` while `starting` if the
  encoder raises `EncoderStopped` during the start window.
- `encoder && !starting && !stopping` is the only legit "recording"; nothing else checks it.

**Bugs:**
1. **Stuck in Stopping forever.** `ended()` (640-760) has no error handling. `begin` catches failures and runs
   `cleanup`; `ended` does not. If any effect between the first line (`stopping = true`) and `cleanup`
   (`MediaBlob`, `EndJournal`, `FlushPcm`, `FinishEvents`, `MakeTake`, `InsertTake`) returns a host error, the state
   stays `encoder=true, stopping=true`. `begin` then returns early forever (`busy = encoder || starting`) and the UI
   shows Stopping. Only a reload recovers. **Confirmed by reading.**
2. **Stop is silently dropped while Starting.** `stop` (505) requires `encoder && !stopping && !starting`. A Stop,
   Background (tab hidden), SourceChanged, GraphicsLost, EncoderError or budget-limit during the start window (while
   `begin_inner` is awaiting `EnsureAudio/ResumeAudio/AwaitReady`, which are long async host waits) is ignored,
   including the notice, and then recording starts anyway. `begin_inner` only checks `Hidden` once, before
   `AudioContext`. **Confirmed by reading.**
3. `Command::PcmReady/PcmReleased/PcmStarted` write `pcm`/`pcm_start` with no phase check, so a late PCM callback
   after cleanup re-sets `pcm = true`, and the next `begin` failure path then calls `flush` (557-560) on a
   non-existent worker. Suspected.

**Duplicated ownership:** `Phase` is published to the UI via `PublishRecording`/`EmitRecording` (two separate
effects, 440-455) and the TS transport also keeps `take.active / take.starting` (transport-ui.ts 739, 830).

**Risk:** HIGH. Unrecoverable stuck state on a user-visible record button; two real bugs by reading.

**Fix:** store `enum Phase { Idle, Starting, Recording, Stopping }` as the only field, make `stop` while Starting set
`stop_requested` that `begin_inner` honours after each await, and wrap `ended` in the same catch -> `cleanup` as `begin`.

---

## 3. Note-edit gesture machine  (HIGH)

**Location:** timeline_notes.rs `NoteEditor` (68-80) with `Drag` (55-66), `Marquee` (marquee.rs 21-26), `Regions`
(regions.rs 158-165), `Ranges` (ranges.rs `Drag`, `Ranges { drag, pending }`). Consumer: native-window
app/instrument/tracks.rs 140-340, 1320-1335.

**States:** Idle; NoteDrag(move | resize | velocity, moved or not); Marquee(moved or not); NotePending (submitted,
awaiting document revision); RegionDrag(move | loop | trimStart | trimEnd); RegionPending; RangeDrag(new | body |
start | end | length); RangePending.

**Representation:** eight independent `Option` fields: `drag`, `marquee`, `pending`, `regions.drag`, `regions.pending`,
`ranges.drag`, `ranges.pending` (7 options), plus `selected/order` and `seen_revision`. Mutual exclusion is by hand:
`press`/`begin_marquee`/region begin each begin with `if self.pending.is_some() || self.region_pending() ||
self.range_pending() { return false }` then `self.cancel()` (which clears all of the *drag* slots but not pending).
`velocity: bool` inside `Drag` flips to a move on sideways travel (`motion` about 255).

**Transitions:** press/begin (drag set) -> motion (`moved` set, `changes` rebuilt) -> `finish()` (drag taken, copied into
`pending` if it moved, returns `Commit`) -> `settle()` (8, clears pending) *or* `synchronize()` with a different
revision (clears pending/drag/marquee) -> Idle. `cancel()` clears every drag slot but not any pending.

**Invalid combinations:** two drags at once is prevented by guards, not by the type. `pending && drag` is allowed
(a new gesture cannot start while pending, but `synchronize` can clear `drag` independently).

**Bugs:**
1. **Note-drag `pending` is cleared only by a revision change on the native path.** For region and range edits the
   native host goes through `submit_editor_action` and `settle_note_command`, which calls `note_editor.settle()`
   (tracks.rs 159, 193). For a *note* drag the host sends `Command::EditLoop(commit)` (tracks.rs 319-320) and never
   calls `settle()`. So `pending` clears only when `synchronize` sees a different revision. If the Looper does not
   bump the revision for that commit (e.g. `edit_notes` reports `Ok(false)` for every note because an id vanished or
   clamped to the same values: looper.rs 3415-3436, `edit_note` returns false), `pending` stays set. Then
   `press`, `begin_marquee`, region and range begin all return false (guards at timeline_notes.rs 160, marquee.rs 41),
   and `preview()` keeps drawing the dragged notes at the dragged position. Notes cannot be edited until some other
   change bumps the revision. **Confirmed by reading that no settle is called; the trigger (no-op commit) is suspected.**
2. `cancel()` leaves `pending` alone, so Escape during a pending commit does nothing. Intended, but means a stuck
   pending (bug 1) cannot be cancelled.
3. `synchronize` is only called from `press`, `begin_marquee` and host `observe_view`. A gesture whose revision went
   stale is cancelled only at the next call, so `interacting()` can report true for a gesture the next frame drops.

**Duplicated ownership:** the same machine exists in TS (`src/ui/note-timeline.ts`, `rust-timeline-notes.ts`: `state.dragging`,
`state.marquee`, `regions.dragging`, `ranges.dragging`) via the ABI at timeline_notes/abi.rs; the native window
tracks `instrument.note_command: Option<PendingCommand>` as a second pending phase (Submitted -> ResultReceived ->
AwaitingRevision -> settled, tracks.rs 135-195). Also `note_message`, `note_clipboard` live elsewhere.

**Risk:** HIGH. Pointer gestures with a two-level pending protocol across two crates; bug 1 freezes editing.

**Fix:** `enum Gesture { Idle, NoteDrag(Drag), Marquee(Marquee), RegionDrag(..), RangeDrag(..), Pending(PendingKind, Drag) }`
owned by NoteEditor with `begin/motion/finish/cancel/settle` methods; make *every* commit path (note edits included)
return a ticket that the host must `settle(ticket)`, and expire a Pending after N frames.

---

## 4. Looper record targets (armed / with_audio / rec_audio / kinds)  (MEDIUM-HIGH)

**Location:** looper.rs State `armed` (806), `with_audio` (820), `rec_audio` (813), `kinds` (811); `midi_target`
(985), `audio_target` (990), `records_audio` (998), `with_audio_target` (1002), `targets` (1006),
`record_targets` (3161), `arm` (3190), `begin_audio` (2669), `set_kind` (4086).

**States:** target is MIDI only; audio only; MIDI + audio together ("sing while playing"); audio take open/closed.

**Representation:** `armed` always points at a track; its `kinds[armed]` decides whether it is MIDI or audio at
every call. `with_audio: Option<usize>` names a second track and is *validated at read time* (`audio_target` filters
`t != armed && kinds[t].is_audio()`), so stale values are tolerated, not prevented.

**Transitions:** `record_targets` sets both (refused while recording); `arm` sets `armed` and clears `with_audio`;
`record` starts the take (`begin_audio`); `commit`/`undo`/`wipe`/`load` end it (`end_audio`); `set_kind` flips a
track's kind (refused only if recording and it is a target).

**Invalid combinations:**
- `with_audio = Some(t)` where `t` later becomes MIDI (set_kind while idle), or `armed` flips to audio via set_kind:
  `audio_target` ignores `with_audio`, then if the kind flips back it resurfaces. Reachable. Harmless today.
- **`arm()` during the first-take count-in changes `armed` and clears `with_audio` while `rec_audio` is already open
  on the old audio track.** In `arm` the `first_pass` branch is skipped when `counting()` or `waiting`
  (3199-3202) and `flip` needs Overdubbing, so only `armed`/`with_audio` change (3229-3233). `records_audio()` can
  turn false while `rec_audio` is Some; `add_audio_layer` still uses `rec.track`, so the take lands on the old
  track, and `with_audio_target()` published to the UI (1958) now says no audio target. Suspected, medium.

**Duplicated ownership:** the UI tracks which tracks are record targets (`transport-ui.ts` `targetWords(s.armed, s.withAudio)`),
and the audio engine owns the actual take file (`audio_tracks.rs`), with only the id in `RecAudio`.

**Risk:** MEDIUM-HIGH.

**Fix:** a `Targets { midi: Option<usize>, audio: Option<usize> }` value set only by `record_targets/arm`, and
`rec_audio` stored *inside* the recording phase of #1 so it cannot outlive or disagree with the targets.

---

## 5. Looper phase decoded by the UI from three fields  (MEDIUM-HIGH, cross-area)

**Location:** `Publication` looper.rs 239-256 (`state: Mode`, `waiting`, `count_in`, `armed`, `with_audio`, `r#loop`),
built in `publish` 1940. Consumers: src/ui/transport-ui.ts 735, 739, 741, 806 (`Phase = opening|count|waiting|recording|idle`),
830, 844, 910; native-window equivalents.

**States as the UI sees them:** opening input, counting in, waiting for the first note, recording, idle.

**Representation:** *not published as one value.* The UI computes
`audioUi?.preparing() ? 'opening' : s.countIn ? 'count' : s.waiting ? 'waiting' : recording ? 'recording' : 'idle'`
(transport-ui.ts:806) and separately `trackRecording()` (735), `starting` (739), `first` (844), `head.dataset.state` (910),
each with a slightly different formula over `{state, waiting, countIn, preparing}`.

**Bugs:** the five formulas are not equal. Example: transport-ui.ts:741 treats "recording" as
`active && !starting && !last.countIn`, while :806 checks `countIn` before `waiting`, and :910 checks
`!s.waiting && !s.countIn`. They agree today, but the `opening` phase exists only in the UI, so a phase added in
Rust (e.g. the failed-audio-start of #1) cannot be shown. Suspected.

**Risk:** MEDIUM-HIGH (display drift across two hosts).

**Fix:** publish `phase: Phase { Idle, Paused, Playing, Opening, CountIn, WaitingFirstNote, Recording, Overdubbing }`
from the machine in #1 and delete the UI derivations.

---

## 6. Looper note scheduler  (MEDIUM)

**Location:** looper.rs State `held: Rc<RefCell<Ordered<f64>>>`, `host_notes`, `queued: Vec<Pending>`, `ahead`,
`click_next`, `click_last`, `clips`, `clip_until`, `events`, `last_published`; functions `emit` 2142, `rewind` 1976,
`release` 2027, `sync_held` 2181, `consume` 2256, `clicks` 2042, `sync_clips` 2118, `restart` 2388, `jump` 2472,
`catch_up` 2454.

**States per sounding key:** not sounding; sounding with refcount n; scheduled-on with rollback info (`prev`); host
lease (a NoteOn yielded by a suspended resync). Globally: scheduler cursor `ahead` (how far notes have been
queued), click cursor.

**Representation:** refcounts in `held` (shared `Rc`, *replaced* wholesale in `sync_held` 2243), a separate
`queued` list of future scheduled events with `prev` for undo-on-rewind, and a `host_notes` lease set that is
declared "conservative". Three structures describe one fact: "is key K currently on at the host".

**Transitions:** `consume` (emit lookahead events) -> `rewind` (cancel queued, restore `prev` counts) -> `sync_held`
(diff desired vs held, issue ons/offs, replace `held`, set `ahead`) -> `release` (offs for all held).

**Invalid combinations:** `queued` non-empty with `timer == None`; `ahead > beat + lookahead` after a `jump`
(`jump` resets `click_next` but not `ahead`; `sync_held` resets `ahead`, and `jump` only calls it when `running()`
holds, 2486). So after `jump` while Paused, `ahead` is stale until the next `play`, which calls `restart` ->
`sync_held` and fixes it. Safe today by call order only. Suspected, low.

**Duplicated ownership:** the engine side (native-audio loop_host.rs) and `note_bus.rs` each hold their own
sounding-note tables (`NoteBus.held`), plus the TS note-looper. Consistency is by `Cancel(now)` effects.

**Risk:** MEDIUM. It works because every entry point calls `rewind`/`catch_up` first; that ordering is the state machine and is unwritten.

**Fix:** make "scheduler" a struct with `enum Sched { Stopped, Primed{ahead}, Running{ahead} }` and the `held/queued/host_notes` trio behind it with one `reschedule(at)` method.

---

## 7. Looper batch / undo transaction  (MEDIUM)

**Location:** looper.rs `depth: bool`, `stepped: bool`, `dirty: bool` (840-842), `rec_stepped: bool` (821);
`remember` 1338, `step_once` 1350, `batch_begin/end` 3341-3370, `changed` 3325, `empty` 3133, `edit_notes` 3415,
`delete_notes` 3460, `undos/redos/History.kind`.

**States:** Not in a batch; in a batch (changes deferred, one undo step reserved); batch dirty. Plus recording
"already took its single undo step" (`rec_stepped`).

**Representation:** three bools forming a 2-level machine: `depth` (in batch), `stepped` (the batch already pushed
its undo entry), `dirty` (needs rebuild/publish on end). `depth` is a *flag, not a counter*: nested `BatchBegin`
returns `false` and the caller must remember not to call `BatchEnd`.

**Transitions:** `BatchBegin` sets depth, clears stepped/dirty -> any edit calls `remember` (pushes only the first
time, 1339-1344) and `changed` (defers when depth) -> `BatchEnd` clears depth, rebuilds if dirty.

**Invalid combinations / bugs:**
1. **A batch that is not ended wedges the looper.** If the host's operation between Begin and End fails or is
   dropped, `depth` stays true: every later edit is deferred (`changed` 3328-3331 sets `dirty` and returns, no
   rebuild/publish/sync), and `remember` pushes no undo steps (`stepped` never cleared). Nothing resets `depth`
   except the next `BatchBegin`/`BatchEnd`. The native host protects this with a closure + unconditional End
   (loop_host.rs 524-545) and `edit_notes` handles its own errors (3431-3435), but `batch_end().await?` can itself fail,
   and `Command::BatchBegin` is exposed to JS/WASM hosts that have no such guard. **Confirmed by reading (no
   cleanup path); only host mistakes trigger it.**
2. `BatchEnd` from a non-owner nested caller (whose Begin returned false) clears `depth` early. Protocol only.
3. `empty()` inside a batch sets `dirty` and returns *before* publishing (3139-3142), which is correct only if End
   publishes; it does (`batch_end` dirty branch), so fine.
4. `restore` ignores `depth`; an undo inside a batch is not deferred. Suspected, low.

**Risk:** MEDIUM.

**Fix:** `batch_begin` returns a guard/token; `depth` becomes a counter or `Option<BatchId>`; `BatchEnd(id)` ignored if id does not match; add a watchdog in `tick` that logs/ends a batch left open across a tick.

---

## 8. MIDI input connection, permission, key and pedal  (MEDIUM)

**Location:** midi_input.rs `struct State` (464-480), `Command::Connect/Permission*/Disconnect/Select/Refresh` (1236-1320,
855-990), message handling `st==144/128/176/224` (1050-1135).

**Connection states:** no access; requesting permission (`connecting`, `generation`); access granted, no input;
connected (`input`); lost (`lost`, device unplugged, waiting for return); disconnected-by-user.

**Representation:** `access: FieldValue`, `input: FieldValue`, `chosen: FieldValue`, `connecting: bool`, `lost: bool`,
`generation: u64`. `generation` is an async guard: Connect increments it, PermissionGranted/Failed/Finished compare
(1268, 1286, 1294) and ignore stale replies; `Disconnect` also increments (1303). This is the correct pattern
but is the only protection.

**Key/pedal states per note:** up; down (`held`); down-then-released-under-pedal (`pedalled`); sounding via `releasing` token set.
`sustain: bool` is the pedal state; `wheel` the bend.

**Bugs / invalid:**
1. `Connect` returns silently when `request` (the host hook) is falsy (1239-1241): no status text, no state change;
   the user sees nothing. Suspected, low.
2. `connecting` is cleared only by `PermissionFinished` (current generation) or `Disconnect`. If the host never
   sends Finished (permission prompt dismissed without settling the promise) the Connect button stays disabled
   forever; there is no timeout. Suspected, low.
3. `lost` is a separate bool from `input == Null`; it is cleared in four places (870, 1319, select path, Disconnect).
   Reachable inconsistent state: `lost == true` with `input != Null` between a failed refresh and the next select. Handled by `refresh`, but not enforced.
4. Pedal CC121 ("reset all controllers") path returns early (1118) when `!sustain` *after* resetting the wheel, but
   skips the `BusMethod::Pedal` notification; consistent with the TS original, noted only.

**Duplicated ownership:** `held/pedalled/sustain` are mirrored by the host (`SetHeld`, `DeleteHeld`, `AddPedalled`,
`DeletePedalled` effects, 1054-1090) and by `NoteBus.held`; native keeps its own `NativeState { held, pedalled, sustain }` (midi_input.rs 75-88).

**Risk:** MEDIUM.

**Fix:** `enum Link { NoAccess, Requesting{gen}, Granted, Connected(port), Lost{chosen} }` as the only connection field; `enum KeyState { Up, Down, Sustained }` map instead of two Ordered sets plus a bool.

---

## 9. Click / tempo controller  (MEDIUM)

**Location:** click_controller.rs `ClickState {Off, Armed, Sounding}` (33), `State { backing_start, taps, timers,
next_timer, disposed }` (222), command programs for `State` (546-570), `Tap` (639-670), `Set` (631-638),
`TapTempo` (~795-860), `SetTempo`, `ShowTempo` (~680-780), `FollowBacking` (~862-935).

**States:** click Off (setting disabled); Armed (setting enabled but nothing running); Sounding (enabled and the
loop or the metronome is running). Free-running metronome ("tap while stopped"); following a backing track.

**Representation:** `ClickState` is an explicit enum but **never stored**; it is recomputed per query from three
independently-owned facts: `Settings.enabled` (persisted), `TracksRunning` (the looper's `timer/running`), and
`MetroField::Running` (the metronome object). Plus a separate **tap-tempo history** (`taps`, capped at 5, reset after
`TAP_RESET_MS`) and `backing_start: Option<f64>` (are we following a backing?).

**Transitions:** `Set(on)` writes the setting then starts/quiets the metro and calls `Sync` (DOM toggle `aria-pressed`
and rail). `Tap` (the click button) reads `State`; if Sounding it turns the click *off*, otherwise turns it *on*,
persists it (`Save`), and starts a free metronome if the loop isn't running (`MetroStart{free:true}`).
`FollowBacking` stops the metro when the backing start changes, copies backing bpm into Settings, calls `ShowTempo`.

**Duplicated ownership: tempo (the known example).** Tempo lives in `Settings.bpm`, the backing grid `GridBpm`,
the `BpmNumber` input text, the `BpmDisplay` element (via `DisplayValue` capture), the `ShowBpm` hook, the toggle's
beat-length style (`BeatStyle`, 60/bpm), and the looper (`Effect::Tempo`, asked every tick). `ShowTempo` is a
13-step fan-out program that pushes Settings.bpm to those places (about 680-780). `SetTempo` and `TapTempo` both write
Settings then call `ShowTempo`; `FollowBacking` copies a different source. Any host that doesn't run `ShowTempo`
(the desktop path) leaves the others stale. This is the "Tempo panel stuck at 100" bug's mechanism.
Click-enabled has the same shape: `Settings.enabled`, DOM toggle (`Toggle`), `Rail`, `Pressed`, plus
`metro.running` (`Sync` program 580-620 keeps them aligned by hand).

**Bugs:**
1. `Tap` (the click button) has a side effect on persisted settings: tapping while not Sounding sets
   `enabled = true` and **saves it** (`SetEnabled`+`Save`, 648-650) even when the user only wanted to tap tempo/preview. Confirmed by reading; behaviour may be intended.
2. `State` is queried in `Tap` before `Set`; between the query and the writes the loop can start/stop (async host
   effects), so Sounding vs Armed can flip mid-command. Suspected, low.
3. `taps` is cleared on `dispose` and on timeout only; `Set(false)` doesn't clear it, so a pause longer than
   2.5 s before the next tap is the only reset. As designed.

**Risk:** MEDIUM (tempo/click duplication is the real cost).

**Fix:** one `Tempo` owner (value + `subscribe`/changed notification) and one `Click { enabled }` owner; the DOM and
desktop panels render from it. Make `ClickState` derive from stored `{enabled, running}` in one place.

---

## 10. Take shelf per-take flags  (MEDIUM)

**Location:** take_shelf.rs `persist` (414-460), `delete` (463-515), `item` (521-560), `Field::{Saving, SaveError,
Persistent, Downloaded, Deleting, Media, Pcm, WavBlob, ...}`. State lives on the *host take object*, not in Rust.

**States of a take:** Unsaved (blobs in memory); Saving; Saved (persistent, blobs released); SaveFailed (retry available);
Downloaded; Deleting; Removed.

**Representation:** booleans/nullables on a host object: `saving`, `saveError`, `persistent`, `downloaded`,
`deleting`, plus `media/pcm/wavBlob/shareFile` nullable as "content is resident". No single status.

**Transitions:** `persist` sets `saving=true, saveError=false`, then on success `persistent=true`, optional
`downloaded()`, then nulls the blobs; on host error `saveError=true`; always `saving=false`. `delete` refuses if any
`saving`, sets `deleting=true` for all, on host error resets it to false, else removes from the shelf and `Release`s blobs.

**Invalid combinations (representable):**
- `persistent=true && saveError=true`: reachable. `persist` sets `persistent=true` (439) *before* calling
  `downloaded()` (440-444) and before nulling the blobs. If `downloaded()` throws a Host error, the failure branch
  sets `saveError=true` while `persistent=true` and the blobs are still resident. UI then shows "save failed" for a
  take that is stored. **Confirmed by reading.**
- `deleting=true` left set when `delete` fails with a non-Host `Failure` (`Disposed`) after `SetDeleting(true)`:
  the reset to false only runs for `Failure::Host` while not disposed (493-499). Low, only at teardown.
- `persist` has no guard for `persistent && !saveError` (re-save of an already saved take) and `content` (529)
  returns early only if media and pcm are resident.

**Duplicated ownership:** TS `take-shelf` UI and recorder.rs (`InsertTake`, `PersistTake`, `RenderShelf`) both mutate
the same take; the library/IndexedDB is the third copy of `persistent`.

**Risk:** MEDIUM (user data status can lie).

**Fix:** `enum Stored { InMemory, Saving, Saved, SaveFailed }` plus `deleting` as part of `enum TakeState` on the Rust side, with `persist` ordering "mark Saved only after downloaded() succeeds".

---

## 11. Looper take-group recording marker  (MEDIUM)

**Location:** looper.rs `runs: Vec<Run{group, takes}>` (774-777, 817), `next_group` (828), `rec_merge` (826),
`pass_cycle` (827), `pass_start` (836), `rec_cycled` (835); `run_take` 1010, `recording_group` 1020, `run_groups` 1023,
`clear_runs` 1030, `settle` 1637, `rebuild` uses `tidy_except(.., run_groups())` 1356.

**States:** a take group is "being recorded" (all its takes inactive and exempt from `tidy`) or "settled" (newest take
active, others dormant).

**Representation:** membership of `layers[i].group` in `runs[track].group != 0`; the machine is encoded by whether a
non-zero group id appears in `runs`. `active` flags on layers are rewritten at `settle` (1637-1660).

**Bugs / invalid:**
- A recording-group layer deleted or moved by `region_*`/`delete_take` ops while Overdubbing (they gate only on
  `Recording`, e.g. 4496) leaves `runs[track].group` naming a group with no layers; `settle` then produces
  `settled=false` and `tidy` isn't run. Harmless but the run is dead. Suspected, low.
- `run_take` uses `next_group` which `load` recomputes (3855) but `restore` (undo) does not; after undo of a
  pass that created group N, `next_group` stays above N (no reuse), fine.
- `settle` is called by `commit` (2867) and `undo` (3030), not by `stop` directly (it goes through `commit`), nor by `arm` first_pass (3208 calls `commit`, ok).

**Risk:** MEDIUM-LOW.

**Fix:** store `Recording { groups: BTreeMap<track, Run>, merge, pass_cycle, cycled }` inside the recording phase of #1; the idle machine has no such fields.

---

## 12. Timeline viewport follow / pause / pin / ease  (MEDIUM-LOW)

**Location:** timeline_view.rs `State { follow, paused, pinned, was_running, last_play, easing, scroll, zoom, ... }`
(35-50), `advance` (170-216), `zoom_from_scale` (230), `fit` (251), `pan` (261), `set_follow` (269), `activate` (290).

**States:** FollowOff; Following-idle (playhead in view); Following-ease (scrolling toward the playhead);
Following-pinned (locked to the playhead while running); UserPaused (after zoom/pan/fit until the next transport
start); Dragging (suppresses pin).

**Representation:** `follow`, `paused`, `pinned`, `was_running`, `easing` booleans + `last_play: Option<f64>`.
`advance` re-derives the mode every frame; `paused` is cleared only on a running *edge* (`running && !was_running`)
or by toggling `follow`.

**Bugs / invalid:**
- `paused` (user scrolled) persists until the next transport start; if the transport is already running when the user
  pans, follow never resumes without Stop/Play or toggling Follow. As designed (tests `pan_pauses_until_a_new_running_edge`).
- `activate()` resets only `last_play`, not `was_running`/`paused`. After tab re-activation while running there is no
  running edge, so a stale `paused` survives. Suspected, low.
- `pinned=true` with `follow=false` can't persist (advance clears it), good.

**Duplicated ownership:** native-window and TS each hold a `TimelineViewport` (the ABI at the bottom of the file)
and the host passes `Advance { dragging, running, reduced_motion }` every frame, so "dragging" is owned by the
gesture machine in #3.

**Risk:** MEDIUM-LOW. Tested well.

**Fix:** `enum Camera { Manual, Follow{ Idle | Easing | Pinned } , Paused }`.

---

## 13. Layers (overlay) stack mirror  (MEDIUM-LOW)

**Location:** layers.rs `State { all, stack, pending, scheduled, panel }` (86-94), `changed` 233, `sync_one` 249, `sync` 366,
`publish` 296.

**Concept:** the host (DOM) owns whether a layer is open (`Effect::Open`); this module keeps `stack` (open order), a
`pending` queue of layers to re-check, a `scheduled` flag (a microtask sync is queued) and the published `panel`.

**States per layer:** registered-closed; open-pending-sync; open-in-stack; closed-pending-removal.

**Representation:** `stack` and `pending` Vecs and `scheduled: bool`; truth is the host's `isOpen`.

**Bugs:**
- `sync` (385-398) removes a layer on `!open` using `position(..).or_else(|| stack.len()-1)`: documented as an
  intentional port of JS `splice(indexOf(-1),1)` which removes the **last** open layer when a re-entrant callback has
  already removed this one. A real bug by design, preserved for compatibility. **Confirmed by the comment.**
- `scheduled` is set before `Effect::Schedule` and cleared at the start of `sync`; if `Schedule` fails (host error,
  252-259) `scheduled` stays true and `changed` never schedules again, so layer changes are never synced. Suspected, low.

**Duplicated ownership:** every layer's open state is held in the DOM and mirrored here; `panel` is mirrored into session state.

**Risk:** MEDIUM-LOW.

**Fix:** reset `scheduled` on a failed `Schedule`; define `LayerState` per layer rather than stack + pending + flag.

---

## 14. NoteBus voice / light / pulse lifecycle  (MEDIUM-LOW)

**Location:** note_bus.rs `NoteBus { held: Vec<Lit>, pulses, destinations, ... }`, `Light`, `Group { voices }`, `Voice`
(261-290, 373-380); ops `On` (Gate -> Press -> PrepareOn -> Cap -> Build -> Attach -> FinishOn -> Position -> Light),
`Off` (ReleaseStart -> ReleaseLookup -> ReleaseNext -> Unlight), `Pulse`.

**States of a note (per midi key, per owner):** requested; gated (host `Ready`); pressed; voice built; attached;
lit; releasing; unlit. A key can have several voices (one per owner: Player/Demo/Loop(track)).

**Representation:** the sequence is an explicit `Step` queue per operation (good), but the *shared* state is the
`held: Vec<Rc<RefCell<Light>>>` + `Group.voices`, mutated at different steps with host yields in between.

**Bugs / invalid:**
- Between `PrepareOn` (captures `op.group`/`op.previous`) and `Light` there are host yields (`BuildVoice`,
  `VoiceAdded`, `Position`). A re-entrant `Off` for the same key can run `Unlight` in that window; `Light` then
  re-adds a Light pointing to the old `Group` (code handles "Map.set replaces in place if a reentrant callback
  inserted this pitch", 633-640) but the removed-light's `LightOff` event may have already been delivered, so
  observers see LightOff then LightOn without a VoiceOn for the same voice. Suspected, low.
- `Cap` (eviction at `max_voices`) force-releases with `Owner::Player` semantic regardless of whose voice (`force=true`) and may evict a Loop-owned voice. By design.
- `pulses` keyed by `id = 48.5 + band*4.0` (float id as map key); `Expire(id)` removes by float equality. Only works because both come from the same expression. Low.

**Duplicated ownership:** audio engine voice table (native-audio) + `Looper.held/host_notes` + `midi_input.held` +
TS keyboard held keys all describe "which notes are down".

**Risk:** MEDIUM-LOW.

**Fix:** `enum Key { Idle, Voicing{..}, Lit{group}, Releasing }` per midi inside one table, with the Owner voices as a field.

---

## 15. Backing selection / imported / player string state  (LOW-MEDIUM)

**Location:** backing.rs `State { selected: FieldValue, imported, transpose, scores, changes, states }` (155-163),
commands `Choose/Load/ImportFile/Restore/Toggle/Playing/Current` (483-735).

**States:** built-in piece selected; imported MIDI selected; playing; loading; stopped.

**Representation:** `selected` is a *string* ("rain", a piece id, or "imported") compared ad hoc via
`is_text(selected, "imported") && imported.truthy()` in `offset` (330), `Current` (667), `Describe`, etc. The player state
is another string owned by the host player (`PlayerState` effect: "playing" / "loading" / other), compared as
`is_text(.., "playing")` in `Toggle`, `Playing`, `Current`, `Describe`.

**Invalid combos:** `selected == "imported"` with `imported == Null`. Every reader guards it, and `Restore`
(687-712) resets to "rain" when the id is unknown, but ImportFile/Restore both assign the pair non-atomically across awaits. Reachable only by a re-entrant callback between lines. Low.

**Bugs:** `Toggle` treats `"loading"` as stoppable (718-723) while `Playing`/`Current`/`Describe` report `playing=false`
during `"loading"`, so the UI's play button shows "stopped" while Toggle will stop. Confirmed by reading; minor.

**Duplicated ownership:** player state is owned by the player; selection is mirrored in settings/session and in the song.

**Risk:** LOW-MEDIUM.

**Fix:** `enum Source { Piece(Id), Imported }` and `enum PlayerPhase { Stopped, Loading, Playing }` returned by the host as an enum.

---

## 16. Looper timer and dispose lifecycle  (LOW-MEDIUM)

**Location:** looper.rs State `timer: Option<u32>` (846), `disposed` (860); `start_timer` 2430, `cancel_timer` 2446,
`Operation { complete, cleanup, late_timer }` 628-674, `dispose` 5208.

**States:** timer not allocated; allocated (running ticks); disposed; operation complete; late-timer reclaim.

**Representation:** `timer` is `Some` iff the host timer is live; `running()` and `live_beat` condition on it;
`Operation.late_timer` handles a timer handle returned after dispose. `timer = None` is written only after the
`ClearTimer` reply (2451), so a failed `ClearTimer` effect leaves `timer = Some(stale)` and every later
`start_timer` skips creating a new one (`timer.is_none().then_some(..)` 2435). **Suspected:** after a failed clear
the transport can never tick again until dispose. Low (needs a host failure).

**Risk:** LOW-MEDIUM.

**Fix:** clear `timer` before awaiting, restore on error; model `TimerState { None, Active(tok), Cancelling(tok) }`.

---

## 17. take_log Journal  (LOW)

**Location:** take_log.rs `Journal { events: Option<Vec<..>>, bpm, session: Option<..>, open_notes, bend_now }` (690-720),
`begin_operation` 715-800, `host_failed` 804, per-op `enum Step` (596-650, explicit).

**States:** closed (`events == None`); open; open-without-session (capture failed).

**Representation:** `events.is_some()` is the "recording open" bit; `session` is an independent Option. `Command::Begin`
unconditionally resets (`events = Some(vec![])`, 826-830) so a second Begin without End/Abort silently drops the
earlier journal. `host_failed` (804) clears `session` and `op.catching` only inside the capture scope.
Bug: nothing prevents notes being journalled when `events == None`? `Step::Push` uses `events` via `if let Some`; I did not trace it further, so I leave this as an assumption.

**Risk:** LOW. Per-op Step enum is explicit; the Journal-level open/closed bit is the only implicit piece.

---

## Stateless or already fine (skim only)

- **mixer.rs**: `MixerState` is a plain store plus `Controller{disposed}`; commands compute values. No machine.
- **session.rs**, **take.rs**, **loop_format.rs**: pure encoders/validators, no mutable machines.
- **timeline_edit.rs**: stateless planners (grid, snap, clamp) plus `Operation` programs; gesture *state* is in #3.
- **take_log.rs `Step`**, **note_bus.rs `Step`**, **click_controller.rs `Frame{pc}`**: per-operation explicit step
  machines (a program counter or enum per call). Explicit and fine.

## Explicit state machines found (one line each)

- `looper::Mode {Empty, Recording, Playing, Overdubbing, Paused}` (looper.rs:25): a real enum, but incomplete (see #1).
- `recorder::Phase {Idle, Starting, Recording, Stopping}` (recorder.rs:24): real enum, but *derived* from 3 bools (see #2).
- `click_controller::ClickState {Off, Armed, Sounding}` (click_controller.rs:33): real enum, derived on query (see #9).
- Coroutine envelopes `Advance {Effect, Complete, Failed, Waiting}` and wire `status` 1..4 (looper.rs 622, 5683): explicit request/reply protocol.
- `take_log::Step` (take_log.rs:596), `note_bus::Step` (note_bus.rs:318), `click_controller::Frame.pc`, `timeline_edit::Operation`: per-call step machines.
- `HostError`, `Failure` enums with `Disposed`: explicit disposal state in each controller.
- `ranges::RangeKind {New, Body, Start, End, Length}` and `regions::RegionGesture {Move, Loop, TrimStart, TrimEnd}`: explicit *gesture kinds*, but the lifecycle around them is #3.
- `midi_input` generation counter on permission: explicit stale-reply guard (the right pattern, used by only this one controller).

## Cross-area duplications noticed

1. **Transport phase:** looper `Mode+waiting+count_in` (here) decoded in `src/ui/transport-ui.ts` 735-910 (5 formulas), plus `audioUi.preparing()`; native-window re-derives from `LoopSnapshot`.
2. **Tempo:** click_controller `ShowTempo` fan-out (Settings.bpm, GridBpm, BpmNumber, BpmDisplay, BeatStyle) vs the looper asking `Effect::Tempo` each tick vs desktop Tempo panel (the known stuck-at-100 bug).
3. **Click enabled:** `Settings.enabled`, DOM toggle `aria-pressed`, rail, metronome `running`, `TracksRunning` (click_controller `State`/`Sync`).
4. **Pending-edit phase:** `NoteEditor.pending` (rust/src) + native-window `instrument.note_command: Option<PendingCommand>` + TS `rust-timeline-notes.ts`; note-drag commits settle by revision only (#3 bug 1).
5. **Held notes:** `Looper.held/host_notes`, `NoteBus.held`, `midi_input.held/pedalled/sustain`, native-audio voice table.
6. **Recording state:** `recorder::Phase` (take video/audio) vs looper `Mode` (track recording) vs TS `take.active/starting`; they are three separate "recording" machines that the transport UI ORs together (`trackRecording()` transport-ui.ts:735).
7. **Overlay open-state:** `layers.rs` mirror of DOM open state; any desktop equivalent is separate.
8. **Take persistence flags:** `take_shelf` Saving/Persistent/SaveError/Downloaded on the host take vs library storage vs `recorder` `InsertTake/PersistTake`.
9. **Looper session mirror:** native-audio/control/loop_host.rs holds `looping.snapshot` (revision-tagged view) and note commands carry `observed_revision`; a revision protocol across threads that implies a phase (accepted-but-awaiting-revision).
