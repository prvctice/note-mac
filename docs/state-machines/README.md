# Implicit state machines in NOTE

Audit of the `recording/main` worktree, 2026-11-06. Read-only: nothing was run. Five area audits sit next to this file:

- [ts-ui.md](ts-ui.md): the TypeScript UI (`src/`);
- [rust-recording.md](rust-recording.md): the Rust looper, recorder, timeline editing and transport (`rust/src`);
- [rust-core.md](rust-core.md): the rest of the Rust core (scenes, settings, input, visuals);
- [native-audio.md](native-audio.md): native audio, the control thread and the Tauri shell;
- [native-window-dsp.md](native-window-dsp.md): the native window, songs, MIDI and synthesis.

## Summary

An implicit state machine is a feature that moves through distinct phases (idle, counting in, recording, stopping) without one named value that says which phase it is in, so the phase has to be guessed from several flags. The audits found 90: 19 in the TypeScript UI, 17 in the looper and recording code, 16 in the rest of the Rust core, 20 in native audio and the shell, and 18 in the native window and synthesis. Between them they report 168 bugs: 100 confirmed by reading the code and 68 suspected (plausible, but the trigger was not shown). Nothing was run, so "confirmed" means the code path was traced, not reproduced. Five of the confirmed bugs were also checked against the code by hand; they are marked "confirmed (verified)". Counts are per audit file, so a bug described in two files, such as the song-open lock after a reload, is counted in each.

Most of the findings come from a handful of habits, listed next. Fixing the habits, one seam at a time, closes most of the bugs together.

## The root patterns

### 1. One fact, several owners, kept in step by hand

The same value is stored in two to six places. Each writer updates some of the copies. Any copy that a writer forgets goes stale.

Instances:
- tempo: native loop tempo, `settings.bpm`, a closure cache, the Display readout, the Tempo panel text and its aria value ([ts-ui](ts-ui.md) #1, [rust-recording](rust-recording.md) #9, [native-audio](native-audio.md) cross-area 1, which notes tempo is sent twice on the wire);
- count-in: TS setting vs native click state, which is published but never read back ([ts-ui](ts-ui.md) #14);
- metronome on: native click, `settings`, session store and the button's `aria-pressed`, which the Display then reads ([ts-ui](ts-ui.md) #15, [rust-recording](rust-recording.md) #9, [native-audio](native-audio.md) #20);
- loop on/off: local storage written by the band's Loop button but never read on desktop ([ts-ui](ts-ui.md) #3);
- armed track and "audio alongside": looper, `AudioTracks.armed`, and three UI surfaces with different formulas ([ts-ui](ts-ui.md) #5, [rust-recording](rust-recording.md) #4, [native-audio](native-audio.md) #1);
- mute and monitor: about six copies across threads and the page ([ts-ui](ts-ui.md) #11, [native-audio](native-audio.md) #5);
- held notes: at least ten sets of "which keys are down" (input maps, looper, note bus, MIDI model, voices, visuals) ([rust-core](rust-core.md) #8 and cross-area 1, [rust-recording](rust-recording.md) #6 and #14, [native-window-dsp](native-window-dsp.md) #3, #7 and #11);
- selected instrument: settings, per-track assignment, engine voice, `follow_queued` ([rust-core](rust-core.md) #4, [native-audio](native-audio.md) #15, [native-window-dsp](native-window-dsp.md) #15);
- active scene: settings, `Entry.on`, the rendering world, the TS registry ([rust-core](rust-core.md) #1 and #2);
- readiness and closing: see pattern 7;
- timeline selection: TS selection kind vs Rust note and region ids ([ts-ui](ts-ui.md) #7).

What you see: two readouts disagree (the Tempo panel stuck at 100), a button shows the wrong state, or a setting changed in one place never reaches another.

Shared fix: the engine owns each value and publishes it once, with a revision. The page keeps no second copy. It renders every readout of that value from the snapshot, through one render function per value. Writes from the UI are requests to the engine (see pattern 2), not assignments to a local copy.

### 2. Requests sent with no "requested" phase

The UI sends a command and then decides what the next click means from the polled snapshot, which lags 25 to 125 ms. Until the snapshot catches up, the UI cannot tell that it already asked.

Instances:
- Record, Play and Loop buttons ([ts-ui](ts-ui.md) #3);
- selecting a track and then recording at once ([ts-ui](ts-ui.md) #3, #5);
- mute toggle ([ts-ui](ts-ui.md) #11);
- sound square, pad and sound fields ([ts-ui](ts-ui.md) #12);
- preferences moved before the first projection are dropped ([ts-ui](ts-ui.md) #14);
- instrument follow reported one pump late ([native-window-dsp](native-window-dsp.md) #15);
- a newer instrument choice does not cancel an older one ([rust-core](rust-core.md) #4).

What you see: a quick double press records twice or is lost, a toggle flicks back for a moment, a slider move is lost, a take goes to the wrong track with no message.

Shared fix: each control holds a small "requested" overlay with a token, cleared when the snapshot's revision shows the engine's answer, or after a timeout. One shared helper ("latest wins": send, remember the newest value, re-send until settled) replaces the three hand-written ones.

### 3. A phase spread across flags, with no enum

The real phase is a combination of booleans and optional fields, read through predicate functions. Combinations that should be impossible can be written. The list of fields to reset when a phase ends is repeated in several places, and the copies disagree.

Instances:
- looper transport: `Mode` plus `waiting`, `count_to`, `looping`, `rec_audio` and more, with resets spread over `record`, `arm`, `wipe`, `load` ([rust-recording](rust-recording.md) #1, #4, #11, #16);
- take recorder: three booleans for four phases ([rust-recording](rust-recording.md) #2);
- audio input and takes: eight loose fields ([native-audio](native-audio.md) #1, #3, #4);
- output device Live vs Offline ([native-audio](native-audio.md) #5);
- scene entries: eleven fields ([rust-core](rust-core.md) #1);
- MIDI connection, twice ([rust-recording](rust-recording.md) #8, [native-window-dsp](native-window-dsp.md) #6);
- voices and the Rhodes voice ([native-window-dsp](native-window-dsp.md) #7, [rust-core](rust-core.md) #13);
- loop persistence, twice ([native-window-dsp](native-window-dsp.md) #4, [rust-core](rust-core.md) #7);
- panels as separate booleans ([native-window-dsp](native-window-dsp.md) #12, [ts-ui](ts-ui.md) #10).

What you see: things that "cannot happen" do. For example, the transport runs and counts while nothing is captured, or two panels draw at once.

Shared fix: one enum per owner, with one transition function that is the only writer. Data that belongs to a phase lives inside that variant (an open audio take lives inside "recording"), so it cannot outlive the phase.

### 4. The UI works out the engine's phase again, with its own formulas

The engine does not publish the phase as one value. The UI rebuilds it from raw fields in several places, and the formulas differ.

Instances:
- transport phase rebuilt five ways from `state`, `waiting`, `countIn` and "preparing" ([rust-recording](rust-recording.md) #5, [ts-ui](ts-ui.md) #3, #4);
- "a pass is in progress" exists four times in TS, once in Tauri with a narrower rule, and once in the engine ([ts-ui](ts-ui.md) cross-area 3, [native-window-dsp](native-window-dsp.md) #1);
- desktop readiness: `desktopReady()` vs `desktopAcceptingInput()` ([ts-ui](ts-ui.md) #2);
- the "opening input" phase exists only in the UI, so an engine phase such as "audio failed to start" cannot be shown ([rust-recording](rust-recording.md) #5).

What you see: the sound toggle says on while notes are refused, the narration line and the record button disagree, and some engine states have no display at all.

Shared fix: the engine publishes `phase` as an enum (Idle, Paused, Playing, Opening, CountIn, WaitingFirstNote, Recording, Overdubbing). The UI deletes its derivations and maps the enum to words and colours.

### 5. Multi-step async operations that are not atomic

An operation runs as many awaited steps. Another operation, a reload or a failure can arrive between any two, and leave the state half applied.

Instances:
- opening a song: journal, file move, load, save, finish, with success inferred from which files exist ([native-window-dsp](native-window-dsp.md) #1, [native-audio](native-audio.md) #7, [ts-ui](ts-ui.md) #6);
- song-level undo consumed before it runs ([native-window-dsp](native-window-dsp.md) #2);
- scene switch, about fifteen steps ([rust-core](rust-core.md) #2);
- setup restore, about twenty host calls with no exclusion ([rust-core](rust-core.md) #5);
- instrument selection, about twenty steps ([rust-core](rust-core.md) #4);
- scene reset ([rust-core](rust-core.md) #1);
- note bus on/off with host yields between steps ([rust-recording](rust-recording.md) #14);
- the closing save while the audio take is still a partial file ([native-audio](native-audio.md) #6);
- the storage thread and the songs module both writing `current-loop.json` ([native-window-dsp](native-window-dsp.md) #4).

What you see: the most serious findings. A song can end up holding another song's music, or a scene can be shown with the wrong settings.

Shared fix: each such operation is a transaction inside its owner. It gets a named, persisted phase and a generation token, and it refuses or queues a second one. Success is reported explicitly with a receipt, and never inferred from side effects such as file presence or a revision number.

### 6. A flag set before a step that can fail, with no rollback

Code sets "I am doing X" and then runs a step with `?` or an await that can fail. The failure path does not clear the flag, so the feature stays locked.

Instances:
- `begin_open` sets `opening` and then `save()?` (confirmed (verified), [native-window-dsp](native-window-dsp.md) #1 B1);
- `Host::stop` sets `stopped` and then returns early on `?`, skipping library and piano close (confirmed (verified), [native-audio](native-audio.md) #2, #8);
- the take recorder's `ended()` has no catch, so it stays in Stopping ([rust-recording](rust-recording.md) #2);
- the looper batch `depth` flag ([rust-recording](rust-recording.md) #7);
- the looper `timer` cleared only after a successful `ClearTimer` ([rust-recording](rust-recording.md) #16);
- `scheduled` in the settings store and in the layer stack ([rust-core](rust-core.md) #3, [rust-recording](rust-recording.md) #13);
- `follow_pending` ([rust-core](rust-core.md) #4), the Rhodes `released` flag ([rust-core](rust-core.md) #13), the canvas scene claim ([rust-core](rust-core.md) #8);
- a take marked saved before the download step ([rust-recording](rust-recording.md) #10);
- `armed` set before the input opens ([native-audio](native-audio.md) #1);
- MIDI `lost` set before the port opens ([native-window-dsp](native-window-dsp.md) #6);
- a held key stored even when it maps to no note, then never removed (confirmed (verified), [rust-core](rust-core.md) #8).

What you see: a feature locks until restart ("Another song is still opening", a stuck Stopping button, a dead on-screen key), or quitting takes the full timeout.

Shared fix: set the phase only after the step succeeds, or use a guard that rolls back on every exit. Teardown runs every step, collects the errors, and returns the first one at the end.

### 7. One-way latches and pending phases with no timeout or reconcile

Some states can be entered but never left except by a restart. Others wait for a reply that may never come. After a page reload, the page does not ask the engine which phase it is in.

Instances:
- the session `emergency` byte: a full 128-slot command queue ends the whole session ([native-audio](native-audio.md) #6, [native-window-dsp](native-window-dsp.md) #10);
- "closing" owned in about ten places with no shared phase ([native-audio](native-audio.md) #2, [native-window-dsp](native-window-dsp.md) #9, #10, [ts-ui](ts-ui.md) #2);
- the close dialog dead end ([native-audio](native-audio.md) #2);
- a song open left behind by a reload ([native-audio](native-audio.md) #7, [native-window-dsp](native-window-dsp.md) #1 B3);
- note edits waiting for a revision that never comes ([rust-recording](rust-recording.md) #3, [native-window-dsp](native-window-dsp.md) #17);
- the backing player's `loadError` latch ([ts-ui](ts-ui.md) #9);
- the scene context-loss budget, never reset ([rust-core](rust-core.md) #1);
- MIDI permission `connecting` with no timeout ([rust-recording](rust-recording.md) #8);
- output selection with no watchdog ([native-audio](native-audio.md), handshake table).

What you see: NOTE stops responding to one feature, or as a whole, and only a restart helps. Nothing on screen explains why.

Shared fix: every pending phase carries a ticket, gets a reply (success, refusal or error) and has a timeout. On connect, the page reads the engine's phases (song open, closing, recording) and reconciles: it resumes or aborts. Latches become enums with a defined way back.

### 8. One message slot, last writer wins

Status and notice text has several writers and one slot. The kind of message is told apart by comparing strings.

Instances:
- five status lines in the page, each with its own timer ([ts-ui](ts-ui.md) #18);
- the narration line, which is never re-said if overwritten ([ts-ui](ts-ui.md) #4);
- the audio notice slot, with ten writers and a string sentinel ([native-audio](native-audio.md) #10);
- the instrument-capture line ([native-audio](native-audio.md) #18);
- the MIDI status string as the only record of why ([native-window-dsp](native-window-dsp.md) #6).

What you see: a message disappears while it still applies ("Waiting for your first note" goes blank), or an old error stays after the cause is gone.

Shared fix: a small message queue keyed by owner, with `hold(owner, text)` and `release(owner)`, and an enum for notice kinds with a clear rule for each.

## What Tim might actually hit

Ranked by user impact. Data loss and wedges come first. "Confirmed" means traced in the code; "suspected" means the code allows it but the trigger was not shown. Paths are relative to the worktree root; `NW` is `rust/native-window/src`, `NA` is `rust/native-audio/src`.

| # | What happens | Where | Status | Risk | Fix |
|---|---|---|---|---|---|
| 1 | Opening a song when the save to disk fails after the load: the song you left is overwritten with the new song's music on the next autosave. | `NW/songs.rs:604-611`, `src/desktop/songs.ts:121` | suspected | high | The page reports "loaded" with a receipt; Rust stops inferring success from which files exist. |
| 2 | Something changes the loop while a song opens (a take commits, an undo): the load is refused but the open finishes anyway, so the opened song holds the previous song's music. | `src/desktop/songs.ts:116-118`, `NW/songs.rs:595-629` | suspected | high | Abort on a refused load; never treat a revision change as success. |
| 3 | Playing or recording before the saved loop has loaded at start-up: the saved song is silently not loaded, and the next autosave overwrites it. | `NW/persistence.rs` ~330 (`Ok(Some(_)) => {}`) | confirmed | high | Refuse record until the read lands; report an ignored read in status. |
| 4 | An audio-only first take whose input fails to start: the clock and count-in run, nothing is recorded, nothing says so. | `rust/src/looper.rs` 2652, 2698 (`begin_audio`) | confirmed | high | Fail the record, or enter a visible "input not open" phase. |
| 5 | A looper error after an audio take started: the take keeps recording, the input cannot be changed or disarmed, disk fills about 11 MB a minute. | `NA/control/audio_tracks.rs:654-736`, `NA/control/loop_host.rs:872-898` | suspected | high | Reconcile in `follow()`: stop any take the looper no longer records. |
| 6 | A song open whose first journal save fails: every later open says "Another song is still opening" and export is refused until restart. | `NW/songs.rs:566-571` | confirmed (verified) | high | Roll back `opening` when `save()` fails. |
| 7 | Reloading the page (or a dev reload) in the middle of opening a song: same lock until restart. | `src-tauri/src/main.rs:832-839`, `NW/songs.rs:554-556` | confirmed | medium | Return `opening` in the song list; the page aborts or resumes it on start-up. |
| 8 | A full command ring at shutdown: library and piano are never closed, quit waits until "resource drain exceeded". | `NA/control.rs:1398-1414` (`Host::stop`) | confirmed (verified) | medium | Run every teardown step and collect errors; no `?` after `stopped = true`. |
| 9 | A save fails while the session is already in trouble, then you choose Discard: the window can no longer close or quit; only force quit works. | `src-tauri/src/closing.rs:250-276` | confirmed (needs two faults) | medium | When the send fails, show the dialog again or fall back to a hard close. |
| 10 | A burst of input while the control thread is blocked (microphone prompt, device open, take start): more than 128 queued commands ends the whole session for good. | `NW/session.rs:667-672`, `1025-1035` | confirmed mechanism, suspected trigger | high | Drop low-value messages (drags, mixer) on overflow instead of ending the session; never block the control thread. |
| 11 | A note drag that ends up changing nothing: note editing freezes until some other edit happens. | `NW/app/instrument/tracks.rs:319-320`, `rust/src/timeline_notes.rs:160` | confirmed (no settle call), suspected trigger | high | Every commit returns a ticket the host settles; expire a pending edit. In progress. |
| 12 | The take recorder hits a host error while stopping: it stays on "Stopping" and will not record again until reload. | `rust/src/recorder.rs:640-760` (`ended`) | confirmed | high | Wrap `ended` in the same catch and cleanup as `begin`. |
| 13 | On desktop the Tempo panel shows 100 whatever the tempo is; tap, drag and song open leave it stale. | `src/desktop/click.ts:7-35` | confirmed (verified) | high | One tempo value; every readout renders from it. In progress. |
| 14 | With a MIDI track armed and an audio track recording alongside, Devices → Connect is disabled and asks you to select an audio track. | `src/desktop/devices.ts:41-59` (target at :50) | confirmed (verified) | medium | Use the same target rule as the track header (`withAudio ?? armed`). |
| 15 | A key (computer or on-screen) that maps to no note is held forever; the on-screen key stays dead until reload. | `rust/src/keyboard_input.rs:392-403` (`up`), `rust/src/key_activation.rs:236` | confirmed (verified) | medium | Delete the held entry whether or not it has a note. |
| 16 | A quick second press of Record sends record twice; a second press of Loop is lost; Stop while Play is starting starts another play. | `src/ui/transport-ui.ts:621-647` | confirmed | high | A "requested" overlay on the transport, cleared by the engine's reply. |
| 17 | Selecting a track and pressing Record straight away: the take is dropped with no message. | `src/ui/transport-ui.ts:158`, `src/ui/audio-track-ui.ts:457-487` | confirmed | medium | Record reads the requested target, not the stale snapshot; say why when a take is dropped. |
| 18 | Arming another track during the first-take count-in: the audio take lands on the old track and the UI says no audio target. | `rust/src/looper.rs:3199-3233` (`arm`) | suspected | medium | Keep the open audio take inside the recording phase; refuse or move it explicitly. |
| 19 | A burst of MIDI that overflows the packet queue: NOTE forgets the sustain pedal is down; notes stop on key-up until you press the pedal again. | `NW/midi.rs` ~300, `NA/control/midi_host.rs:109` | confirmed | medium | Keep the physical pedal state on release, as `reset` already does. |
| 20 | Saving a new version of a custom instrument: the instrument is silent until it installs, up to tens of seconds if voices are still ringing. | `NA/control/custom_host.rs`, `NA/control.rs` ~840 | confirmed | medium | Keep playing the bound version while the new one waits. |
| 21 | Any output route change, such as plugging in headphones, mutes NOTE until you turn sound back on. | `NA/device.rs:160-162`, `NA/device/output_worker.rs:306-310` | confirmed | medium | Mute only on a real device loss, not on a route change that the default output followed. |
| 22 | Switching output fails late: no sound at all, although the old device still worked. | `NA/device/output_worker.rs:661-676` | confirmed | medium | Attach to the new stream first; close the old one last. |
| 23 | Keys pressed while a timeline edit is being saved (Delete, arrows, ⌘C, ⌘V) do nothing and are swallowed. | `src/ui/note-timeline.ts:889`, `963`, `1089` | confirmed | medium | Queue the key and run it when the commit settles. |
| 24 | "Waiting for your first note" goes blank if another message overwrites it, and is not shown again. | `src/ui/transport-ui.ts:782` | confirmed | medium | A per-owner message queue for the scene line. |
| 25 | A quick tap on a Piano key before its samples are loaded never sounds. | `rust/dsp/src/lib.rs` ~2245 | confirmed (by design) | low | Hold the tap's release until the samples attach, within a short limit. |

## Already in progress

The arrangement pass (`docs/recording/ARRANGE-PLAN.md`) covers region selection and gestures, and the Tempo panel.

Addressed:
- Tempo panel stuck at 100: row 13, [ts-ui](ts-ui.md) #1 first bug. Plan step E paints `#bpm-num` and `aria-valuenow` from the dashboard's tempo source.
- Note edits that never settle: row 11, [rust-recording](rust-recording.md) #3 bug 1, [native-window-dsp](native-window-dsp.md) #17. Plan step B: "each edit is one Looper call and one undo" and "the native host reports the engine's accepted flag".
- Native region commands that ignore the engine's refusal (`loop_host.rs:465-479`): plan root cause 4, related to [native-audio](native-audio.md) handshake table ("Edit with revision").

Partly addressed:
- [ts-ui](ts-ui.md) #1, the rest: the panel gets painted, but the six copies of tempo remain, and the native-to-settings projection still does not save. Pass 4 below removes the copies.
- [ts-ui](ts-ui.md) #7 and [rust-recording](rust-recording.md) #3: region selection by layer touches the TS/Rust selection split. The swallowed keys (row 23), the second, unguarded edit path in `desktop/tracks.ts`, and the seven `Option` gesture slots are not in the plan.

Not addressed, though in the same code:
- edits allowed while overdubbing: `set_cycle` and `set_length` misalign an open audio take ([rust-recording](rust-recording.md) #1 bug 2); cycle and length drags enabled during overdub ([ts-ui](ts-ui.md) #7); inconsistent admission of `Cycle`/`Length`/`Locate` vs `edit_loop` ([native-audio](native-audio.md) handshake table);
- region ops during overdub leaving a dead recording group ([rust-recording](rust-recording.md) #11).

These are worth a line in the arrangement pass, since it is already changing region and span code.

## Suggested order of work

Each pass is organised around one seam. Passes 1 and 2 protect data and stop wedges. Pass 3 depends on nothing else and makes passes 4 and 6 simpler.

### Pass 1: songs and storage as explicit transactions

Seam: Rust `Songs` and `Persistence` own a persisted phase for each song operation. The page reads it on connect and never infers success.
- `enum OpenPhase { Journaled, Moved, Loaded }`, persisted at each step; roll back on any failed save.
- The page reports "load done" with the receipt revision; abort on any refusal.
- `opening` is returned in the song list, and the page resumes or aborts it at start-up.
- One writer, or one lock, for `current-loop.json`.
- A read that cannot be restored is reported, and record is refused until the read lands.
- Song undo is consumed only after it succeeds.

Closes rows 1, 2, 3, 6 and 7, plus [native-window-dsp](native-window-dsp.md) #1 (B1 to B5, B8), #2 and #4; [native-audio](native-audio.md) #7; [ts-ui](ts-ui.md) #6.

### Pass 2: one lifecycle for session, shutdown and output

Seam: the Tauri shell owns `enum Lifecycle { Open, Preparing, Saving, Decision, Allowed, Draining, Closed }`, mirrored into `Handle` as one atomic. Restart, panic and window destroy go through the same transitions. The page exposes it as `desktopPhase()`.
- `Host::stop` becomes a teardown that runs every step.
- `emergency` becomes an enum with a recoverable overflow level, and the control thread stops blocking for long.
- Commands skipped while draining get a real error.
- `decide` cannot strand the gate.
- Output gets `enum OutputState { Live, Offline, Preparing, Closing }`, committing only after attach.

Closes rows 8, 9, 10, 21 and 22, plus [native-audio](native-audio.md) #2, #5, #6, #8 and #14; [native-window-dsp](native-window-dsp.md) #9 and #10; [ts-ui](ts-ui.md) #2 and #13.

### Pass 3: one transport and recording phase, owned by the engine and published

Seam: the looper owns `enum Transport { Empty, Paused, Playing, Recording(RecPhase), Overdubbing(RecPhase) }`. Record targets and the open audio take live inside the recording variant, and one `end_recording()` owns the reset list. `AudioTracks` derives its `InputPhase` from it and reconciles orphan takes. The recorder stores its `Phase`. The published `phase` enum replaces the five UI formulas. The UI adds a "requested" overlay for record, play, stop and arm, and the narration line reads the phase.

Closes rows 4, 5, 12, 16, 17, 18 and 24, plus [rust-recording](rust-recording.md) #1, #2, #4, #5, #11 and #16; [native-audio](native-audio.md) #1, #3, #4 and #10; [ts-ui](ts-ui.md) #3, #4 and #5.

### Pass 4: one owner per setting

Seam: for tempo, count-in, metronome, loop on/off, mute and monitor, armed track and instrument, the engine is the truth and publishes the value once. TS `settings` becomes a cache. Every UI writer sends a request through the shared "latest wins" helper. Each readout has one render function.

Closes row 14 and the rest of row 13, plus [ts-ui](ts-ui.md) #1, #11, #12, #14, #15 and #16; [rust-recording](rust-recording.md) #9; [rust-core](rust-core.md) #3 and #4; [native-audio](native-audio.md) #15 and #20; [native-window-dsp](native-window-dsp.md) #15.

### Pass 5: held notes, pedal and voices

Seam: one held-note registry per input layer, with release by ticket or generation. Pedal state is input state, kept apart from note state, and every reset says which it clears. One voice allocator with an explicit steal order. A new custom-instrument version waits without silencing the bound one.

Closes rows 15, 19, 20 and 25, plus [rust-core](rust-core.md) #8, #9 and #13; [rust-recording](rust-recording.md) #6, #8 and #14; [native-window-dsp](native-window-dsp.md) #3, #5, #6, #7, #8 and #11; [ts-ui](ts-ui.md) #8.

### Pass 6: timeline editing and UI surfaces

Do this after the arrangement pass lands.
- One `editState` (idle, gesture, committing) owned by Rust; the host forwards pointer events.
- All edits go through one commit path, and keys pressed while committing are queued.
- The layer controller owns open state, with an enum for panels.
- The per-owner message queue for status lines.
- Scene entry and scene switch as enums and one transaction.

Closes row 23, plus [ts-ui](ts-ui.md) #7, #10 and #18; [rust-recording](rust-recording.md) #3, #12 and #13; [native-window-dsp](native-window-dsp.md) #12 and #17; [rust-core](rust-core.md) #1, #2, #5 and #10.

## Explicit machines already done right

- Looper `Mode` (incomplete; see [rust-recording](rust-recording.md) #1), recorder `Phase` and `ClickState` (both derived, not stored), and `demo::State` (scattered transitions).
- TS `RecordingState` (web recorder), `DragKind` union, songs `Pending.kind`, command-lane FIFO, welcome tour handle.
- Rust layer stack, click controller, timeline viewport, notes, regions and ranges, and input held-key machines, as seen from TS.
- The shared Command/Effect/Reply/Advance coroutine protocol, and per-operation `Step` enums (take log, note bus, readout, Rhodes, quality `Stage`, `timeline_edit::Operation`, voice control).
- `settings::Step` migration table; `transport::TransportQueue`; loop-persistence write tickets.
- MIDI input permission `generation` guard (the right stale-reply pattern, used once).
- `instrument::live::Bus { Free, Bound, Draining }`; mixer drain `Phase`; prepared-event `DeliveryPhase` and `ReservationPhase`; glass `Intent`; click route `RenderStatus`.
- `closing::Gate` (a state machine in all but the enum, with token checks).
- Recorder thread `RecorderCommand`/`RecorderEvent`; renderer and input lease handoffs; `loop_load::Control` and `Loader`; `export::Busy` guard.
- `StateDelivery` revision protocol; custom and library instrument slot and generation acks (`PlanOutcome`, `CustomNote`).
- `TakeState`, `SessionMode`, `RecordKind` and the other exhaustively matched enums in native audio.

## Full index

C = bugs confirmed by reading; S = suspected. Counts follow each area file.

| Area | Machine | Location | Risk | C | S |
|---|---|---|---|---|---|
| [ts-ui](ts-ui.md) | 1 Tempo ownership | `src/desktop/click.ts:7-35`, `ui/sound-controls.ts:266-291` | high | 2 | 2 |
| [ts-ui](ts-ui.md) | 2 Desktop session lifecycle | `src/desktop/client.ts:16-30, 111-117, 227-322` | high | 2 | 1 |
| [ts-ui](ts-ui.md) | 3 Transport intents | `src/ui/transport-ui.ts:621-751`, `desktop/tracks.ts:45-127` | high | 5 | 1 |
| [ts-ui](ts-ui.md) | 4 Looper narration ("voice") | `src/ui/transport-ui.ts:759-823, 368-385` | high | 2 | 1 |
| [ts-ui](ts-ui.md) | 5 Audio input, arm, connect, prepare | `src/ui/audio-track-ui.ts:370-513`, `desktop/devices.ts:35-59` | high | 3 | 1 |
| [ts-ui](ts-ui.md) | 6 Songs open, delete, undo, export | `src/desktop/songs.ts:68-247`, `ui/session-ui.ts:182-233` | high | 3 | 1 |
| [ts-ui](ts-ui.md) | 7 Timeline gestures and selection | `src/ui/note-timeline.ts:224-1260` | medium | 4 | 1 |
| [ts-ui](ts-ui.md) | 8 Note bus mirror | `src/desktop/bus.ts:5-259` | medium | 1 | 1 |
| [ts-ui](ts-ui.md) | 9 Desktop backing player | `src/desktop/backing.ts:9-60` | medium | 1 | 0 |
| [ts-ui](ts-ui.md) | 10 Panels and layers | `src/ui/field-ui.ts:48-160`, `ui/layer.ts` | medium | 1 | 2 |
| [ts-ui](ts-ui.md) | 11 Mute, monitor, hard mute | `src/desktop/audio.ts:9-95` | medium | 2 | 0 |
| [ts-ui](ts-ui.md) | 12 Sound square, pad, fields | `src/desktop/square.ts:35-70`, `desktop/pad.ts:13-47` | medium | 2 | 1 |
| [ts-ui](ts-ui.md) | 13 Command lanes and resync | `src/desktop/client.ts:52-312` | medium | 2 | 1 |
| [ts-ui](ts-ui.md) | 14 Preferences projection, count-in | `src/desktop/client.ts:220-225`, `desktop/instruments.ts:20-45` | medium | 3 | 1 |
| [ts-ui](ts-ui.md) | 15 Metronome through the DOM | `src/desktop/click.ts:26-34`, `ui/transport-ui.ts:828` | medium | 1 | 0 |
| [ts-ui](ts-ui.md) | 16 Capability gating | `src/desktop/capabilities.ts:60-98` | low | 0 | 0 |
| [ts-ui](ts-ui.md) | 17 Startup recovery and ready flags | `src/core/startup.ts`, `core/main.ts:208-299` | low | 0 | 0 |
| [ts-ui](ts-ui.md) | 18 Status text surfaces | `src/desktop/client.ts:31-44`, `ui/scene-shell.ts` | low | 0 | 0 |
| [ts-ui](ts-ui.md) | 19 Request tokens and "seen" latches | `src/desktop/instruments.ts`, `desktop/midi.ts`, others | low | 0 | 0 |
| [rust-recording](rust-recording.md) | 1 Looper transport and recording phase | `rust/src/looper.rs` 795-861, 2566-2977 | high | 3 | 3 |
| [rust-recording](rust-recording.md) | 2 Take recorder phase | `rust/src/recorder.rs` 197-298, 497-760 | high | 2 | 1 |
| [rust-recording](rust-recording.md) | 3 Note-edit gestures and pending | `rust/src/timeline_notes.rs` 55-128, `regions.rs`, `ranges.rs` | high | 1 | 0 |
| [rust-recording](rust-recording.md) | 4 Looper record targets | `rust/src/looper.rs` 806-820, 985-1006, 3161-3252 | medium | 0 | 1 |
| [rust-recording](rust-recording.md) | 5 Published phase decoded by the UI | `rust/src/looper.rs` 239-256, 1940 | medium | 0 | 1 |
| [rust-recording](rust-recording.md) | 6 Note scheduler | `rust/src/looper.rs` 2027-2300 | medium | 0 | 1 |
| [rust-recording](rust-recording.md) | 7 Batch and undo transaction | `rust/src/looper.rs` 1338-1352, 3341-3370 | medium | 1 | 1 |
| [rust-recording](rust-recording.md) | 8 MIDI input connection, keys, pedal | `rust/src/midi_input.rs` 464-480, 855-1320 | medium | 0 | 2 |
| [rust-recording](rust-recording.md) | 9 Click and tempo controller | `rust/src/click_controller.rs` 33, 380-990 | medium | 1 | 1 |
| [rust-recording](rust-recording.md) | 10 Take shelf per-take flags | `rust/src/take_shelf.rs` 414-560 | medium | 1 | 0 |
| [rust-recording](rust-recording.md) | 11 Take-group recording marker | `rust/src/looper.rs` 774-836, 1010-1032 | medium | 0 | 1 |
| [rust-recording](rust-recording.md) | 12 Timeline viewport follow | `rust/src/timeline_view.rs` 35-290 | low | 0 | 1 |
| [rust-recording](rust-recording.md) | 13 Layers stack mirror | `rust/src/layers.rs` 86-418 | low | 1 | 1 |
| [rust-recording](rust-recording.md) | 14 Note bus voice and light lifecycle | `rust/src/note_bus.rs` 261-830 | low | 0 | 1 |
| [rust-recording](rust-recording.md) | 15 Backing selection and player state | `rust/src/backing.rs` 155-760 | low | 1 | 0 |
| [rust-recording](rust-recording.md) | 16 Looper timer and dispose | `rust/src/looper.rs` 846, 2430-2453, 5208 | low | 0 | 1 |
| [rust-recording](rust-recording.md) | 17 Take-log journal | `rust/src/take_log.rs` 690-830 | low | 0 | 0 |
| [rust-core](rust-core.md) | 1 Scene entry lifecycle | `rust/src/scene_registry.rs` 339-351, 600-1130 | high | 1 | 2 |
| [rust-core](rust-core.md) | 2 Scene switch and world swap | `rust/src/app_settings.rs` 315-382, `scene_catalog.rs` 326-515 | high | 1 | 1 |
| [rust-core](rust-core.md) | 3 Settings store batching | `rust/src/store.rs` 225-760 | medium | 2 | 1 |
| [rust-core](rust-core.md) | 4 Instrument selection and follow | `rust/src/instrument_selection.rs` 158-590 | medium | 0 | 2 |
| [rust-core](rust-core.md) | 5 Setup capture, apply, restore | `rust/src/setup.rs` 384-545 | medium | 0 | 2 |
| [rust-core](rust-core.md) | 6 Backing sequencer | `rust/src/demo.rs` 30-560 | medium | 0 | 2 |
| [rust-core](rust-core.md) | 7 Loop persistence | `rust/src/loop_persistence.rs` 29-110 | medium | 1 | 1 |
| [rust-core](rust-core.md) | 8 Pointer and key hold maps | `rust/src/keyboard_input.rs` 348-420, `key_activation.rs`, `canvas_input.rs`, `computer_keys.rs` | medium | 1 | 1 |
| [rust-core](rust-core.md) | 9 Constellation voice ring | `rust/src/constellation_voices.rs` 61-140 | medium | 1 | 0 |
| [rust-core](rust-core.md) | 10 Ink and Paper controllers | `rust/visuals/src/ink_controller.rs` 554-760, `paper.rs` | low | 0 | 0 |
| [rust-core](rust-core.md) | 11 Render quality governor | `rust/visuals/src/quality.rs` 143-470 | low | 0 | 0 |
| [rust-core](rust-core.md) | 12 Readout debounce | `rust/src/readout.rs` 89-400 | low | 0 | 1 |
| [rust-core](rust-core.md) | 13 Rhodes voice | `rust/src/rhodes_control.rs` 7-300 | low | 1 | 0 |
| [rust-core](rust-core.md) | 14 Mixer fader drag | `rust/src/mixer_controls.rs` 63-145 | low | 0 | 1 |
| [rust-core](rust-core.md) | 15 Metronome | `rust/src/metronome.rs` 23-85 | low | 0 | 0 |
| [rust-core](rust-core.md) | 16 Settings schema migrations | `rust/src/settings.rs` 14-420, `scene_catalog.rs` 330-515 | low | 0 | 1 |
| [native-audio](native-audio.md) | 1 Audio input and take lifecycle | `NA/control/audio_tracks.rs` 258-1823 | high | 4 | 1 |
| [native-audio](native-audio.md) | 2 Shutdown and close | `src-tauri/src/closing.rs`, `NW/session.rs` 446-1540, `NA/control.rs` 1381-1416 | high | 4 | 2 |
| [native-audio](native-audio.md) | 3 Take (clip) lifecycle | `NA/control/audio_tracks.rs` 72-77, 809-1573 | medium | 0 | 1 |
| [native-audio](native-audio.md) | 4 Recorder thread and partial files | `NA/audio_input/writer.rs` 70-720 | medium | 1 | 2 |
| [native-audio](native-audio.md) | 5 Output device lifecycle | `NA/device/output_worker.rs` 17-698, `NA/device.rs` | medium | 2 | 0 |
| [native-audio](native-audio.md) | 6 Control-thread phases, emergency byte | `NW/session.rs` 885-1614 | medium | 3 | 1 |
| [native-audio](native-audio.md) | 7 Song open protocol | `src-tauri/src/songs.rs` 80-150, `NW/songs.rs` 553-655 | medium | 1 | 0 |
| [native-audio](native-audio.md) | 8 Host teardown flags | `NA/control.rs` 378-380, 1381-1618 | medium | 0 | 0 |
| [native-audio](native-audio.md) | 9 Backing playback request | `NA/control/backing_host.rs` 15-137 | low | 1 | 1 |
| [native-audio](native-audio.md) | 10 Notice and error slots | `NA/control/audio_tracks.rs` 1326, 1494-1665 | low | 2 | 0 |
| [native-audio](native-audio.md) | 11 Sound fields write and adopt | `NA/control/sound.rs` 160-1027 | low | 0 | 1 |
| [native-audio](native-audio.md) | 12 Visual publisher | `NA/control.rs` 191-287 | low | 0 | 0 |
| [native-audio](native-audio.md) | 13 State delivery revisions | `src-tauri/src/delivery.rs` 282-466 | low | 0 | 0 |
| [native-audio](native-audio.md) | 14 `OutputControl` accepting and epoch | `NA/device/output_worker.rs` 17-64 | low | 0 | 0 |
| [native-audio](native-audio.md) | 15 Instrument selection flags | `NA/control/instrument_host.rs` 70-330 | low | 0 | 0 |
| [native-audio](native-audio.md) | 16 Piano host | `NA/control/piano_host.rs` 55-80, 420-428 | low | 0 | 0 |
| [native-audio](native-audio.md) | 17 Settings restore phase | `NA/control.rs` 397, `settings_host.rs` 65-140 | low | 0 | 0 |
| [native-audio](native-audio.md) | 18 Instrument-capture line | `src-tauri/src/make.rs` 56-170 | low | 0 | 1 |
| [native-audio](native-audio.md) | 19 Test tone | `NA/device/test_sound.rs` 11-143 | low | 1 | 0 |
| [native-audio](native-audio.md) | 20 Click host timer | `NA/control/click_host.rs` 28-239 | low | 0 | 0 |
| [native-window-dsp](native-window-dsp.md) | 1 Open-song cycle | `NW/songs.rs` 405-701, `src/desktop/songs.ts:113-127` | high | 5 | 3 |
| [native-window-dsp](native-window-dsp.md) | 2 Song-level undo | `src/desktop/songs.ts:134-270` | medium | 2 | 1 |
| [native-window-dsp](native-window-dsp.md) | 3 Sustain pedal and held notes | `rust/src/midi_input.rs:1035-1145`, `NA/control/midi_host.rs:109-125`, `NW/midi.rs:289-330` | medium | 2 | 2 |
| [native-window-dsp](native-window-dsp.md) | 4 Loop-file persistence | `NW/persistence.rs` 166-607 | medium | 2 | 1 |
| [native-window-dsp](native-window-dsp.md) | 5 Custom instrument install and swap | `NA/control/custom_host.rs`, `rust/instrument/src/live.rs` | medium | 3 | 1 |
| [native-window-dsp](native-window-dsp.md) | 6 MIDI keyboard connection | `NW/midi.rs:60-330` | medium | 2 | 1 |
| [native-window-dsp](native-window-dsp.md) | 7 Modal voice envelope and release | `rust/dsp/src/lib.rs:667-1100, 2195-2330` | medium | 1 | 1 |
| [native-window-dsp](native-window-dsp.md) | 8 Release stealing and capacity | `NA/control.rs:708-870` | medium | 2 | 0 |
| [native-window-dsp](native-window-dsp.md) | 9 App window close and input | `NW/app.rs:166-182, 351-380, 512-535, 2085-2115` | low | 0 | 1 |
| [native-window-dsp](native-window-dsp.md) | 10 Session draining, latch, save waiters | `NW/session.rs:640-692, 880-1560` | medium | 3 | 0 |
| [native-window-dsp](native-window-dsp.md) | 11 Keyboard `sounding` mirror | `NW/keyboard_input.rs`, `keyboard_surface.rs` | low | 1 | 1 |
| [native-window-dsp](native-window-dsp.md) | 12 Panel-open booleans | `NW/app/instrument.rs:24-410`, `instrument/tracks.rs:814` | low | 1 | 0 |
| [native-window-dsp](native-window-dsp.md) | 13 Engine admission partial failure | `rust/dsp/src/lib.rs:2492-2660` | low | 0 | 1 |
| [native-window-dsp](native-window-dsp.md) | 14 Mixer drain sub-phases | `rust/dsp/src/mixer.rs:408-560` | low | 1 | 0 |
| [native-window-dsp](native-window-dsp.md) | 15 Instrument selection | `NA/control/instrument_host.rs:60-365` | low | 1 | 0 |
| [native-window-dsp](native-window-dsp.md) | 16 Loop-load control and loader | `NW/loop_load.rs:55-190` | low | 1 | 0 |
| [native-window-dsp](native-window-dsp.md) | 17 Note command pending | `NW/app/instrument/tracks.rs:10, 139-195` | low | 1 | 0 |
| [native-window-dsp](native-window-dsp.md) | 18 Piano samples and click voices | `rust/dsp/src/piano.rs`, `dsp/src/click.rs` | low | 0 | 0 |

Risk in this index is rounded to three levels. Split levels in the area files (such as "medium-high") are rounded by judgement, mainly on whether a confirmed bug is visible to the user. The area file has the exact level. Some bugs appear in two area files; they are counted in each.
