# The song's control rules (`note_core::song_control`)

The Mac app and the web player both run the shared looper (`note_core::looper`). Every rule between "a message from the page" and "a `looper::Command`" lives once, in platform-free code that both hosts call: `rust/src/song_control.rs` (tests in `song_control_tests.rs`). It has no threads, clocks, files or host state, and builds for `wasm32-unknown-unknown`. The desktop host (`rust/native-audio`) cannot compile to WebAssembly, which is why the rules are not in it. The web side is `rust/src/web_control.rs`; see [the timeline on the web](WEB-TIMELINE.md).

## What is shared

| Rule | Function |
|---|---|
| The app's looper configuration (tracks, the transport's lookahead, lead and interval, the click, each song its own number of tracks; audio tracks a parameter) | `looper_config(audio: bool) -> looper::Config` |
| The `loop` message (`record`, `play`, `finish`, `stop`, `undo`, `redo`, `clear`, `addTrack`, `removeTrack`, `arm`, `mute`, `solo`, `clearTrack`, `quantize`, `targets`, `loop`, `length`, `locate`) as a looper command, with its refusals | `loop_command(action: &str, track: Option<u8>, value: Option<f64>) -> Result<looper::Command, &'static str>` |
| `renameTrack` | `rename_track(track: u8, name: Option<String>) -> Option<looper::Command>` |
| `tempo`, `countIn` bounds | `admits_tempo(bpm: f64) -> bool`, `admits_count_in(bars: u8) -> bool` |
| `click` as a click-controller command | `click_command(action: Option<&str>, enabled: Option<bool>) -> Result<click_controller::Command, &'static str>` |
| Why an edit is refused | `EditRefusal` |
| Timeline-edit admission: by mode, revision and edit kind | `admit_note_action(mode: Mode, current: u64, revision: u64, action: &NoteAction) -> Option<EditRefusal>` |
| Timeline edit → looper command(s) | `note_plan(action: &NoteAction) -> NotePlan` (`One(Command)` or `Place(Vec<Command>)`) |
| The looper's answer → what the page is told (accepted, selection, region, clipboard) | `note_outcome(action: &NoteAction, response: Response) -> NoteOutcome`; `placed(ids: Vec<f64>) -> NoteOutcome` |
| A finished gesture's commit admission | `gestures_open(mode: Mode) -> bool`, `admit_commit(open: Option<u64>, commit: &Commit) -> bool` |
| When the player heard a moment (output clock + monitor latency → renderer seconds) | `heard_at(clock: OutputClock, mono_ns: u64, monitor_latency: u64) -> Option<f64>`, with `OutputClock { frame, playback_ns, callback_ns, mono_ns, rate }` |
| A heard moment too old to be a played note's | `MAX_STRIKE_AGE`, `strike_moment(at: f64, now: f64) -> Option<f64>` |

The drum machine's and the Mixer's messages follow the same pattern; see [drums](WEB-DRUMS.md) and [the Mixer](WEB-MIXER.md).

## What stays in each host

- **Running the commands**: the looper operation, its host effects, the moment it is stamped with, the audio-take flush, the view refresh and the event log. This is the host's port and its I/O; the shared code returns the commands and reads the answers.
- **Undo of what a hand sets** (tempo, instrument, sound, Mixer strips, the Master, Mute, Solo): the looper keeps the one history. A host records each change in it (`Command::RememberSettings`: before, after, the drag it belongs to), and after an Undo or Redo takes what comes back (`Command::TakeSettings`) and applies it as a hand would: `control/settings_undo.rs` on the desktop, `web_control/settings_undo.rs` on the web.
- **`NoteActionResult`** (revision + outcome): the revision is the host's snapshot counter, read after the refresh.
- **The view**: a sequence of looper queries woven into host state (dirty flags, revision counter, regions cache, each track's instrument resolved to the native renderer, audition switching, audio-track sync). A pure "view builder" would take all of that as inputs and return the same struct, which moves the host's own state machine rather than sharing a rule. Each host builds its view from the same looper queries.
- **The wire validation of a timeline edit** lives in `note_core::timeline_notes::wire`, shared by both.
- **Admission by the desktop session** (input readiness, song loading): the desktop's lifecycle and its songs.

`looper_config(true)` is the Mac app's. The web passes `looper_config(false)` (no audio tracks), which gives the same track rules.

## How a host uses it

```rust
use note_core::song_control::*;
let looper = looper::Looper::new(looper_config(false));
// transport / tracks
let command = loop_command(&action, track, value)?;           // "loop"
let command = rename_track(track, name).ok_or("Invalid desktop command")?;
if admits_tempo(bpm) { /* set the tempo */ }
if admits_count_in(bars) { /* set the count-in */ }
let click = click_command(action.as_deref(), enabled)?;       // "click"
// a timeline edit (after the wire validation, timeline_notes::wire)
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

The tables in `song_control_tests.rs` (every `loop` action and its refusals, the click actions, every edit kind in every mode, every edit's command and its outcome for each answer) are what both hosts are held to. `web_session_parity.rs` in `rust/native-audio/tests/` compares the two hosts directly.
