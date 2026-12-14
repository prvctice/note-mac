# The song's control rules (`note_core::song_control`)

The browser version is to get the timeline: transport, tempo, metronome,
tracks, editing. Its control side runs the shared looper (`note_core::looper`)
in the page, so every rule the desktop applies between "a message from the
page" and "a `looper::Command`" has to exist once, in platform-free code,
used by both hosts. Some of those rules lived in desktop-only places: the
desktop host (`rust/native-audio`, `impl Host`, which cannot compile to
WebAssembly) and the Tauri shell (`src-tauri/src/main.rs`). This step moves
them into `note-core` as plain functions. It is the same method as the sound
core (`SOUND-CORE.md`, stage 3): moves, not rewrites; the call sites stay and
call the shared code; the desktop's behaviour and sound are proven unchanged.

No web-side work is in this step: `rust/web-session`, `src/web` and `src/`
are untouched.

## What moved

New module `rust/src/song_control.rs` (tests in `song_control_tests.rs`).
No threads, clocks, files or host state; builds for `wasm32-unknown-unknown`.
Line numbers are at 1d6df5ee, before the move.

| Rule | Was in | Now |
|---|---|---|
| The app's looper configuration (tracks, the transport's lookahead, lead and interval, the click, each song its own number of tracks; audio tracks a parameter) | `loop_host.rs` 137–148, `LoopHost::new` | `looper_config(audio: bool) -> looper::Config` |
| The `loop` message (`record`, `play`, `finish`, `stop`, `undo`, `redo`, `clear`, `addTrack`, `removeTrack`, `arm`, `mute`, `solo`, `clearTrack`, `quantize`, `targets`, `loop`, `length`, `locate`) as a looper command, with its refusals | `src-tauri/src/main.rs` 294–356, `translate` | `loop_command(action: &str, track: Option<u8>, value: Option<f64>) -> Result<looper::Command, &'static str>` |
| `renameTrack` | `main.rs` 357–365 | `rename_track(track: u8, name: Option<String>) -> Option<looper::Command>` |
| `tempo`, `countIn` bounds | `main.rs` 257–260 | `admits_tempo(bpm: f64) -> bool`, `admits_count_in(bars: u8) -> bool` |
| `click` as a click-controller command | `main.rs` 261–273 | `click_command(action: Option<&str>, enabled: Option<bool>) -> Result<click_controller::Command, &'static str>` |
| Why an edit is refused | `loop_host.rs` 184–194, `EditRefusal` | `EditRefusal` (re-exported from `loop_host`, so `note_native_audio::control::EditRefusal` is unchanged) |
| Timeline-edit admission: by mode, revision and edit kind | `loop_host.rs` 423–450, `Host::apply_note_action` | `admit_note_action(mode: Mode, current: u64, revision: u64, action: &NoteAction) -> Option<EditRefusal>` |
| Timeline edit → looper command(s) | `loop_host.rs` 465–635, `Host::apply_note_action` | `note_plan(action: &NoteAction) -> NotePlan` (`One(Command)` or `Place(Vec<Command>)`) |
| The looper's answer → what the page is told (accepted, selection, region, clipboard) | the same arms | `note_outcome(action: &NoteAction, response: Response) -> NoteOutcome`; `placed(ids: Vec<f64>) -> NoteOutcome` |
| A finished gesture's commit admission | `loop_host.rs` 649–662, `Host::edit_loop` | `gestures_open(mode: Mode) -> bool`, `admit_commit(open: Option<u64>, commit: &Commit) -> bool` |
| When the player heard a moment (output clock + monitor latency → renderer seconds) | `loop_host.rs` 108–127, `heard_at` | `heard_at(clock: OutputClock, mono_ns: u64, monitor_latency: u64) -> Option<f64>`, with `OutputClock { frame, playback_ns, callback_ns, mono_ns, rate }` |
| A heard moment too old to be a played note's | `loop_host.rs` 81 and 1012–1018, `MAX_STRIKE_AGE`, `strike_at` | `MAX_STRIKE_AGE`, `strike_moment(at: f64, now: f64) -> Option<f64>` |

The call sites now:

- `LoopHost::new`: `looper::Looper::new(song_control::looper_config(true))`.
- `Host::apply_note_action`: reads its snapshot, calls `admit_note_action`,
  logs and returns a refusal as before; otherwise runs `note_plan`'s
  commands through `run_loop` (a `Place` bracketed by `BatchBegin` /
  `BatchEnd`, each `AddNote`'s id kept, then the refresh, in the order it had)
  and fills `NoteActionResult` from `note_outcome` / `placed`.
- `Host::edit_loop`: `gestures_open` picks the revision, `admit_commit`
  decides; it logs and runs `EditNotes` as before.
- `loop_host::heard_at` keeps its signature (the timing tests call it): it
  copies the `OutputAnchor` into an `OutputClock` and calls the shared one.
  `strike_at` calls `strike_moment`.
- `src-tauri` `translate`: `Message::Loop` → `loop_command(...)?`,
  `Message::RenameTrack` → `rename_track(...)` (None is the same
  "Invalid desktop command" the fall-through gave), `Message::Tempo` /
  `CountIn` guards → `admits_tempo` / `admits_count_in`, `Message::Click` →
  `click_command(...)?`. The refusal texts are the same strings.

## What stayed in the host, and why

- **Running the commands**: `run_loop` (the looper operation, its host
  effects, the moment stamped by `struck`, the audio-take flush),
  `refresh_loop`, the events log (`loop-note-command`, `loop-edit`). This is
  the host's port and its I/O; the shared code returns the commands and
  reads the answers.
- **`NoteActionResult`** (revision + outcome): the revision is the host's
  snapshot counter, read after the refresh.
- **The view (`refresh_loop`, `loop_host.rs` 1232–1365)**: not moved. It is
  a sequence of looper queries (instruments, document, note view, takes,
  sound, pass, regions, position, undo/redo, quantize) woven into host state:
  the dirty flags that decide which queries run, the host's own revision
  counter (bumped when the document is re-read), the regions cache keyed by
  the looper's region revision, each track's instrument resolved to the
  native renderer's built-ins (`Choice::from_id`, `FALLBACK`), the editor's
  audition switched off during a pass (`audition_off`), and
  `sync_audio_tracks` after. `LoopSnapshot` itself is the native snapshot
  (`Arc`s for the GUI thread). A pure "view builder" would take all of that
  as inputs and return the same struct, which is the host's own state
  machine moved rather than a shared rule; the shapes the page reads
  (`LoopData`, `TransportState`) are then built in `src-tauri` from the
  snapshot. Left as it is; the web host's view can be built from the same
  looper queries.
- **The `drum` message** (`Message::Drum`, `Host::drum_edit`): its rules
  need the drum-kit library (`note_instrument::kit`) and the session's
  loading status, so they stay. `DrumHit`'s and `DrumFill`'s checks in
  `translate` are pad and velocity bounds for host commands, not looper
  commands.
- **The wire validation of a timeline edit** (`src-tauri/src/edits.rs`,
  `TimelineAction` → `NoteAction`, and `EditReceipt`): it is pure, but its
  types are `note-desktop-protocol`'s, which depends on `note-core`; it
  would move into that crate, not this one. Not part of this step.
- **Admission by the session around `translate`** (`require_live_input_ready`,
  `songs.admit` while a song opens): the desktop's lifecycle and its songs.

`looper_config` sets `variable_tracks: true` as the desktop does. The
looper's own `Config` comment still describes the earlier website as running
without it; the web host should pass through `looper_config(false)` (no audio
tracks) and so get the desktop's track rules.

## Proof: the desktop did not change

Measured 2026-11-18 on `web/engine`, before the change (1d6df5ee) and after
it, with the commands `SOUND-CORE.md` used. Output in
`$NOTE_SCRATCH/tmp-ui-build/song-control-lift/{before,after}/`
(`render_hashes.txt`, `test-*.txt`, `counts.txt`, `results.txt`: every test
and its result, sorted).

| Check | Before | After |
|---|---|---|
| `render_hashes` (`cargo run --release --example render_hashes`, `rust/instrument-lab`) | 152 lines, sha256 `7ff891bb…57a3fe` | **152 of 152 identical** (same sha256) |
| `cargo test --release --no-fail-fast`, `rust/` (note-core) | 479 pass | 493 pass (479 identical + 14 new `song_control` tests) |
| the same, `rust/audio-control` | 31 pass | 31 pass, identical |
| the same, `rust/native-audio` (with the bounce pins and `web_session_parity`) | 463 pass, 1 fail, 11 ignored | identical |
| the same, `src-tauri` | 102 pass | 102 pass, identical |
| `cargo check --locked --release --lib --target wasm32-unknown-unknown`, `rust/` | builds | builds |

The one failure before and after is
`bounce::tests::every_stock_kit_groove_sits_with_the_stock_piano` (the
pending owner decision `SOUND-CORE.md` records). `diff before/results.txt
after/results.txt` shows only the 14 new tests. `note-mcp` was not run: it
does not use any of the moved code (its native-audio dependency is a
dev-dependency for library-folder seams). `rust/native-window`'s tests
(`app/instrument/tracks_tests.rs` exercises `apply_note_action`) were not
run: it is the window crate; it builds as part of `src-tauri`.

`cargo fmt --check`: `song_control.rs` and its tests are clean; the touched
host files have the same pre-existing formatting differences as before (none
in the changed lines). `SOUND-CORE.md`'s procedure has no clippy step.

## For the web host

Its control side calls, in this order for a page message:

```rust
use note_core::song_control::*;
let looper = looper::Looper::new(looper_config(false));
// transport / tracks
let command = loop_command(&action, track, value)?;           // "loop"
let command = rename_track(track, name).ok_or("Invalid desktop command")?;
if admits_tempo(bpm) { /* set the tempo */ }
if admits_count_in(bars) { /* set the count-in */ }
let click = click_command(action.as_deref(), enabled)?;       // "click"
// a timeline edit (after the wire validation, edits.rs)
if let Some(why) = admit_note_action(mode, current, revision, &action) { /* refuse */ }
match note_plan(&action) {
    NotePlan::One(c) => note_outcome(&action, run(c)?),
    NotePlan::Place(cs) => { /* BatchBegin, each (AddNote → id), BatchEnd */ placed(ids) }
}
// a finished gesture
admit_commit(gestures_open(mode).then_some(current), &commit);
// a key's moment, from the AudioContext's output timestamp
heard_at(OutputClock { .. }, mono_ns, monitor_latency).and_then(|at| strike_moment(at, now));
```

The tables in `song_control_tests.rs` (every `loop` action and its
refusals, the click actions, every edit kind in every mode, every edit's
command and its outcome for each answer) are what the web host is held to.
