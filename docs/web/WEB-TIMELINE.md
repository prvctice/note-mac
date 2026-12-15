# Transport, tempo, click, and tracks on the web

These notes cover the first browser timeline. Recording, editing, drums, and the
[Mixer](WEB-MIXER.md) are now available. See [song files](WEB-SAVE.md) for saving and reopening work.

The web host (`WEB-HOST.md`) was play-only. This stage gives it the
control side of the song: the transport, the tempo (BPM, tap tempo), the
count-in, the metronome and the Tracks band, working as on the desktop.
Recording, a song's notes played back, the timeline's editing, drums and
the Mixer are the next stages; their controls stay off (below).

## How it runs

The desktop's topology: control on the page's main thread, rendering in
the AudioWorklet.

```text
page message (invoke 'desktop_command')
  src/web/host.js        -> controlMessage(message)       the song's messages
                            pump()  when the control's next timer is due (each answer's `next`; none: no pump),
                                    by a page timer or the engine state message (about 23 a second) that finds it due
                                    (docs/web/WEB-SPEED.md section 5)
  src/web/control.js     -> note_web_control_* (the interface core, assets/wasm/note_core.wasm, its own instance)
  rust/src/web_control.rs   WebControl: the shared looper + click controller, the desktop host's loop_host.rs and
                            click_host.rs effects, on the renderer's clock; the lanes in the desktop's wire shapes
       answer {handled, result, error, ops, selection, armed, instruments, tempo, next}
  desktop_state          -> src/web/state-lane.js over control.lanesSince: only the lanes' parts that changed
  host.js                -> port.postMessage({type: 'batch', call, ops})     one batch per call
  src/web/engine-processor.js / engine-session.js
                            applies the batch at the next quantum, before the render: note_suite_click /
                            note_suite_cancel_clicks
  rust/web-session          WebSession::click / cancel_clicks: the renderer's own click lane (Port.click), leases,
                            pending clicks and sequence as the desktop host's ClickHost, in fixed storage
```

- **Every rule from `song_control`**: `loop` (`loop_command`, its
  refusals; a ticket is answered whether the request ran or was refused),
  `renameTrack` (`rename_track`), `tempo` (`admits_tempo`, then the
  looper's own range as `set_loop_tempo`), `countIn` (`admits_count_in`,
  `valid_count_in`), `click` (`click_command`). The looper is
  `looper_config(false)` (no audio tracks), emptied at the start as the
  desktop host empties it (`Clear`), at the desktop's starting tempo (100).
- **The clock**: the renderer's (`AudioContext.currentTime`, the
  worklet's frame clock). The looper's tick and the metronome's run on the
  desktop's timer queue, now `note_core::timers` (moved from
  `note_audio_control::timers`, which re-exports it). A song plays on that
  clock: the transport lane's position follows the renderer's frames.
- **Clicks**: the metronome's (`MetroStart`/`metro_tick`, sent up to
  0.12 s ahead, the first 0.05 s after the tap) and the song's (the
  looper's `Click` effect through the click controller's `LoopClick`) are
  `Op::Click {at, accent, scope}`; a stop or a locate cancels
  (`Op::CancelClicks`, the desktop's `cancel_clicks`). The batch's `call`
  is the frame the control decided at (the desktop's `call_frame`). A
  click that reaches the engine after its moment (the page's thread was
  held up) is skipped and counted (`note_suite_clicks(h, 1)`), never sent:
  the renderer treats a missed click deadline as a fault.
- **Instruments** (the shared selection's rules, `instrument_selection`):
  the Sound panel's choice is the selection and the armed track's own
  instrument; every other track without one keeps the instrument it was
  playing (`keep`); a track's header sets that track's (on the armed
  track it is the player's choice); arming a track whose song names an
  instrument chooses it (`FollowNow`); a track added starts on the stock
  Piano. The web control runs these in Rust (`WebControl::select`,
  `set_track`, `follow`), not through the selection's controller (whose
  other effects, sound stashes and sample loading, the web engine does its
  own way). The host then routes the engine as the desktop does: the
  player's keys, the pedal and the Sound panel's sound play the armed
  track (its keys let go when another is armed); the armed track plays the
  selection and every other its own instrument (else the selection), one
  `select` per change (`WebSession`'s four tracks). The pad, the knobs and
  the Sound square work on any track (`soundFields` with its `track`).
- **The lanes**: `loop` (`LoopData`), `transport` (`TransportState`) and
  `click` (`ClickState`) are shaped in Rust from the looper's queries, as
  the desktop's `refresh_loop` reads them and `src-tauri` `delivery.rs`
  shapes them; the song document through `song_control::public_document`
  (moved from the desktop's file writer, which calls it). `null` until
  the looper has published, as there.

## What changed in the interface

| Capability (web host) | Was | Now | Shows |
|---|---|---|---|
| `tracks` | false | **true** | the Display's time code, tempo, click, play and loop; the Tracks door and band; the rail's metronome; Play's Tempo zone (Tap, Click, the tempo window); the transport's keys (Space, Return, Home, ⌘Z, ⇧⌘Z) |
| `trackEditing` (new to the hook; the app has it true) | (true) | **false** | the timeline editor has no edits: `src/desktop/tracks.ts` leaves the looper host without `editNotes`/`batch`, so `note-timeline.ts` `editable()` is false: no note drawn, moved or deleted, no part edited, no cycle drawn, no note audition |
| `backing` (new to the hook) | (true) | **false** | Play's Backing page (the accompaniment) is not offered (`play-panel.ts`: `accompanied`) |
| `recording` | false | false | no ●, no record menu; ⌘R does nothing (`transport-ui.ts` COMMANDS.record checks `recording`); the host refuses `loop` `record`, `finish`, `targets` |

Gated controls, and why:

- **Timeline editing** (draw, move, resize, delete notes; part move,
  split, trim, loop, duplicate, paste; the cycle drawn on the ruler; the
  note audition while dragging): `edit` is not wired on the web yet (its
  wire validation is `src-tauri/src/edits.rs`, desktop-only), and a song's
  notes do not play yet, so an edited song could not be heard.
- **Backing** (Play's second page): the accompaniment player is not on
  the web.
- **Record** (●, ⌘R): the next stage.
- Already off and unchanged: the track menu's Audio choice (no
  `audioTracks`), Export and Save song as file (no `songs`), Save sound as
  instrument (desktop files), the drum lane (no `drumKits`), the Mixer.

Not gated, and working as on the desktop: Play and Stop (an empty song
stays put, as the desktop's: the looper's `play` needs something to
play), Loop (↻), Home (to the start), the length, locate, undo and redo,
add, remove, arm, mute, solo, clear, rename and quantize a track, each
track's instrument, the tempo (window, typed, Tap), the count-in setting,
the metronome (the Display's click part, the rail key, Play's Click).

The first-run guide (`first-run-guide.ts`): its steps are Play a note,
Choose a sound, then the finish; the Record step needs `recording` too,
so no step appears that cannot be completed. "NOTE on the web"
(`web-about.ts`): the desktop app adds "recording" (was "recording and
tracks").

## Proof

| Test | What | Result |
|---|---|---|
| `rust/src/web_control_tests.rs` (`cargo test --release`, `rust/`) | the start; tracks added, armed, renamed, muted, soloed, removed, undone, redone, refused; a ticket answered when refused; the selection rules; tempo and count-in bounds; the metronome's clicks ahead on the clock, accents, cancel; tap tempo; a song played, located, its length; the WebAssembly boundary | 9 pass (note-core 505 pass) |
| `rust/native-audio/tests/web_session_parity.rs` `the_web_control_shows_the_song_as_the_desktop_delivers_it` | 19 page messages, then a song loaded, played 300 blocks with a tempo change, the click tapped, located, stopped, its length set, undone: the desktop host offline (its messages as `src-tauri` translates them) against the web control at the same renderer time; the three lanes as JSON (`note-desktop-protocol`'s types for the desktop) after every message and every block | identical at every step |
| the same, `the_metronome_clicks_as_the_desktop_hosts_does` | the click key at 60, 100, 137 and 200 bpm, the tempo changed while it runs (to 75, 137, 90, 220), off in mid-bar, switched on with nothing playing (armed, silent), off, on again; clicks alone and with held notes | **8 of 8 bit-identical** to the desktop host |
| the same, `the_click_with_a_playing_song_sounds_as_the_desktop_hosts_does` | the click on and a song played (its track muted: the web does not play a song's notes yet) at 72, 120 and 176 bpm, the tempo changed, the click tapped off and on, a locate, a stop | **3 of 3 bit-identical** |
| the earlier parity tests | unchanged | 9 of 9 pass |
| `rust/web-session/tests/allocations.rs` `clicks_and_their_batches_allocate_nothing` | 3,000 quanta, two clicks every 9th, cancels, a late click | sending 0/335 calls allocate, canceling 0/16, pull 0/3000, service 0/3000; the late click skipped; every lease free after |
| `tests/web/web-control.mjs` (pure Node: `node tests/web/web-control.mjs <note_core.wasm> <note_browser_audio.wasm>`) | `src/web/control.js` and `engine-session.js` driven as `host.js` drives them, 128-frame quanta, a pump every 4 | the lanes; tempo 120 taken, 300 refused; count-in; 9 clicks in 4 s at 120 bpm, each sent 50–119 ms ahead, each sounding at its frame (775–779 frames later: the output stage's delay, every bus alike), none late; off in mid-bar, silent after; tap tempo 120; tracks added, armed (the player follows), renamed, muted, removed, undone, redone; a song's playhead moved 3.28 beats in 2 s of frames (3.33 at 100 bpm: the looper's 25 ms tick), rendered in 0.4 s of wall time; nothing refused |
| `render_hashes` (`rust/instrument-lab`) | the desktop unchanged | **152 of 152 identical** to `song-control-lift/after` (sha256 `7ff891bb…57a3fe`) |
| `npm run check` | the interface | pass |

Not run (they open a browser): `tests/web/web-host.mjs` (its expectations
are updated for what is now shown: the absent list and the plate's words;
its Display-parts and Play-page assertions still describe the play-only
page and need re-baselining in a browser run), `tests/web/engine-worklet.mjs`.

## Not done (the next stages)

- ~~A song's notes played back; recording; timeline editing~~: done in
  stages A, B and C below. Drums: WEB-DRUMS.md. The Mixer: WEB-MIXER.md.
  Still to come: the backing.
- The metronome's meter is four to the bar on both hosts without a
  backing's grid; the web has no backing, so no other meter is reachable.
- Not seen in a browser by this stage's builder (no browser was opened):
  the checklist in the stage's report.

# A song's notes played (stage A of the timeline's next steps)

The looper's `NoteOn` / `NoteOff` / `Cancel` effects now sound on the web,
scheduled by the web session exactly as the desktop host schedules them.

```text
rust/src/web_control.rs   Effect::NoteOn {midi, velocity, when, track}  -> Op::NoteOn   (was dropped)
                          Effect::NoteOff {midi, when, track}           -> Op::NoteOff
                          Effect::Cancel(now)                           -> Op::CancelNotes {now}, then Op::CancelClicks
src/web/host.js           the call's ops as one batch (as the clicks); follow(): {type:'arm'} when the armed track
                          changes, then a `select` per engine track whose instrument changes (and on the newly armed
                          track: the player's choice there)
src/web/engine-session.js noteOn / noteOff / cancelNotes / arm -> note_suite_song_on / _song_off / _song_cancel / _arm
rust/web-session          WebSession::song_on / song_off / song_cancel: the desktop host's loop_effect, schedule, due,
                          cancel_source, on note-core's TransportQueue and NoteBus
```

- **One copy of the rules.** The web session's note bookkeeping is now the
  shared note bus (`note_core::note_bus::NoteBus::new(32)`, as the desktop
  host's), for the player's keys *and* the song's notes: a pitch struck
  again by the same owner lets its earlier voice go (retrigger), the
  32-voice cap counts every owner and lets the oldest pitch go, a key-up
  releases only its owner's voice. The player's own bookkeeping
  (`Track::keys`, the cap loop, the retrigger) is gone; what is left of it
  is the MIDI policy's pedal hold (`held`), as before. The song's notes
  wait in note-core's `TransportQueue` under `loop:<track>` with a pending
  map, popped by `due` after each block's answers (the desktop pump's
  order) and at each schedule; `Cancel(now)` runs `due(now)` then cancels
  every `loop` owner, stopping a voice built ahead (the shared short fade).
- **Lifted into note-core and called by the desktop**:
  `transport::prebuilt_start(when, now)` (the desktop host's
  `prebuilt_start`), `transport::note_owner(bus::Owner)` (the owner naming in
  `schedule`, `loop:<track>`), `transport::DRUM_PATTERN` (`drum_host::PATTERN`
  is it). The velocity mapping is the shared `pitch::note_velocity(7, v)`,
  already in note-core. The desktop's `Cancel` now names its owner through
  `note_owner(Loop(None))` ("loop", as before).
- **Each track on its own instrument and strip**: a song note builds its
  voice on the session track's instrument at that track's controls,
  destination the track (the desktop's `instrument_for(Loop(track))`,
  `voice_destination`); a mono instrument's held voice on the track is
  taken over (legato) at build time, as there. Mute, solo, the cycle's
  wrap, locate and stop are the looper's own (`rewind`, `Cancel`, key-ups
  now), so they behave as on the desktop.
- **The player's choice and the song's routing are no longer the same
  call.** `WebSession::select` on the armed track (`arm`) is the player's
  choice (the instrument chosen, its sound kept, the room send); on
  another track it only routes. An instrument never chosen plays at its
  starting sound from the player's sound *now* (`sound_of`, the desktop's
  `default_custom_sound`), where it used to keep the sound it had at
  install. Before this, routing a track changed the app's room send and
  marked the instrument chosen, which the desktop does not.
- **The bus's gate** (the desktop's `Ready`): a note is refused when every
  renderer voice is leased, or its envelope or (the Piano) its sample
  zones refuse the key (the desktop's `custom_note_refusal`, without the
  library check: the stock Piano plays the bundled bank). Counted in the
  state's refused notes.

## D(3): the panel's sound on a first visit

`WebSession::set_sound` now marks the instrument chosen: the first
instrument plays as the suite's placeholder on a first visit (the page
never chooses what it already shows), so a Release or Tone set there was
dropped when another instrument was chosen and the first again (its
starting sound was recomputed). As the desktop keeps the selection's sound
in its stash, the instrument now keeps it. `tests/session.rs`
`the_panels_sound_set_on_a_first_visit_is_kept_when_another_is_chosen_and_back`
fails without the fix. The parity case
`the_panels_sound_on_a_first_visit_is_kept_across_an_instrument_change_as_on_the_desktop`
passes with and without it: the stock Piano's sound does not take the
panel's attack, release or Tone in what that script plays, so it cannot
show the difference; the state test is the proof.

## Proof (stage A)

| Test | What | Result |
|---|---|---|
| `web_session_parity.rs` `a_songs_four_tracks_play_as_the_desktop_host_plays_them` | a song of four tracks on the Piano, Electric piano, Organ and Bass (overlapping notes, a pitch repeated back to back and overlapping itself, a chord held across the cycle's start), the click on, cycle [2, 6] looping, play, the tempo 150 then 132 while it plays, track 1 muted, track 2 soloed, both undone, a locate, two player keys on the armed track on top, a stop with tails; 1,750 blocks; the desktop `Host` offline against `WebControl` driven as `host.js` drives it (batch, `follow`) feeding `WebSession` | **bit-identical** (peak -2.4 dBFS; every stretch -14 to -18 dBFS rms) |
| the same, `the_player_on_another_armed_track_and_instrument_changes_mid_song_play_as_on_the_desktop` | track 2 armed while it plays (the Organ becomes the player's), keys with the pedal there, the Sound panel's choice (Strings) on it, track 3's instrument changed (Bass to Analog synth) while its notes sound, a stop | **bit-identical** |
| the same, the earlier nine | with the player's keys now on the shared bus | 9 of 9 bit-identical, unchanged |
| `rust/web-session/tests/session.rs` | 13 (the new first-visit sound test) | pass |
| `rust/web-session/tests/allocations.rs` `a_songs_scheduled_notes_and_cancels` | 3,000 quanta, a song note and its key-up every 6th on four tracks, a cancel every 400 | pull **0/3000** allocate; scheduling does: note-on 5.3 allocations a call (the transport queue's entry, its owner name, the pending map, the bus's light and group, the voice), key-up 7.6, cancel 5.1; worst 30 µs; service 1.6 a call on average. The player's `play`/`release` now 5.7 a call (the bus), were about 1 |
| `rust/` `cargo test --release` (note-core) | + `transport::bus_notes_are_owned_by_their_track_under_the_song` | 506 pass |
| `render_hashes` | the desktop unchanged | **152 of 152 identical** to `song-control-lift/after` |
| `rust/native-audio` `cargo test --release --no-fail-fast` | the desktop unchanged | 469 pass, 1 fail, 11 ignored: the baseline's 463 pass + 6 new parity tests; the one failure the known `every_stock_kit_groove_sits_with_the_stock_piano` |

Realtime: the requirement that nothing added to the worklet's render path
allocate is **not met** by the scheduling: the shared `TransportQueue`
(an `Rc` per entry, a `BTreeMap` of weak handles) and `NoteBus` (an `Rc`
group and light per pitch) allocate by design, and a voice start always
did. Every call is bounded (no loop over more than the queue's due
entries or the bus's held pitches) and lock-free in WebAssembly; the pull
never allocates. Making them allocation-free means changing the shared
queue and bus for both hosts (fixed-capacity entries), which was not done.

### Speed reading (not tuning)

`rust/web-session/tests/speed.rs` (`cargo test --release --test speed --
--ignored --nocapture`): the processor's work per 128-frame quantum
(the batch applied, the pull, the service) natively, release build, a
song looping at 120 bpm driven by `WebControl`, the first 2 s left out;
the machine in use meanwhile (load about 3.5), so the tails are noisy:

| Song | voices at most | mean | median | p90 | p99 | worst | quanta over 2.67 ms |
|---|---|---|---|---|---|---|---|
| dense, four tracks (Piano, Electric piano, Organ, Bass: two notes a half beat, 1.5–2 beats long) | 50 | 2.71 ms | 2.62 | 3.01 | 4.64 | 7.98 | 623 of 1500 |
| dense, the Piano alone (the other three muted) | 17 | 1.05 | 0.90 | 1.59 | 1.64 | 2.24 | 0 |
| light, four tracks (a note a beat each) | 19 | 1.62 | 1.53 | 1.86 | 2.54 | 6.66 | 12 |
| light, the Piano alone | 7 | 0.84 | 0.68 | 1.37 | 1.64 | 3.34 | 2 |

WebAssembly in Chrome costs about 1.5–2× the native time (WEB-HOST.md,
stage 10), so in a browser even the light four-track song (mean 1.6 ms
natively, about 2.4–3.2 ms there) is at or over the 2.67 ms budget, and
the dense one well over it. The Electric piano and the Organ carry most of
it. Overload relief sheds release tails only; it cannot help held notes.

# Recording (stage B)

● and ⌘R record MIDI tracks on the web, as on the desktop: `recording` is
on in the web host's capabilities (`src/web/host-hook.js`), and the host
no longer refuses `loop` `record`, `finish` and `targets`; they run through
`song_control::loop_command` in `WebControl` like every other `loop`
action. Count-in, the first take waiting for its first note, overdubs,
passes across the cycle's wrap, takes, stop and undo are the shared
looper's own. No audio (microphone) tracks: `audioTracks` stays off and
the looper is `looper_config(false)`.

```text
a key (computer keys, on-screen keys, the scene, Web MIDI) in the page
  host.js        heard(eventMs): when the player was hearing the music then (below)
                 -> {type:'on'|'off'|'pedal'|'releaseAll', ..., heard}
  engine         WebSession::set_strike(heard); play / release / pedal / release_all through the shared NoteBus;
                 the bus's Press and Release of the player's notes (the desktop host's capture_loop points) are kept
                 with that moment in fixed storage (64) -> the processor posts {type:'captures', captures} at once
  host.js        each capture -> control.capture(...) (note_web_control_call kind 5)
  WebControl     capture(on, midi, velocity, heard): during a pass, Command::Capture {at: strike_moment(heard, now)},
                 run struck at that moment (begin_at), as the desktop host's capture_loop inside its struck
a transport message (loop, renameTrack)
  host.js        {...message, heard: heard()}: it happened when it reached the host, as the desktop session stamps them
  WebControl     message() runs struck(heard): every looper operation inside begins at strike_moment(heard, now)
```

Why the engine reports the presses and releases rather than the page
recording its own keys: the desktop records the bus's `Press` and
`Release` events, and the bus (with the MIDI policy's pedal hold, the
retrigger and the cap) runs in the engine on the web. A key let go under
the pedal records its release when the pedal lifts, stamped with the
pedal's moment, as the desktop's.

## When a key was heard (the page's output clock)

The desktop maps an input's monotonic time through its output anchor
(`song_control::heard_at(OutputClock, mono_ns, monitor_latency)`). The web
uses the same function (`web_control::heard_from_output`, exported as
`note_web_control_heard`), with the page's clock (`performance.now()`)
standing for both the device clock and the monotonic clock:

- `AudioContext.getOutputTimestamp()` gives `{contextTime,
  performanceTime}`: the context's time `contextTime` reaches the speaker
  at `performanceTime`. That is the anchor: `frame = round(contextTime ×
  rate)`, `playback_ns = callback_ns = mono_ns = performanceTime × 10⁶`.
- The input's time: a MIDI message's own `timeStamp` (the same clock);
  for keys, pointer and the scene, `performance.now()` when the page's
  `invoke` reaches the host ("when it reached the session", as the
  desktop session stamps them).
- The monitor latency: the renderer's `monitor_latency` (frames, the
  mixer's), reported by the processor in its `ready` and `state` messages.
- Then `strike_moment(at, now)`: a moment more than a second old records
  at the current beat, as on the desktop.
- Where the browser cannot supply it: without `getOutputTimestamp`, or
  before the context runs (a zero `performanceTime`), the context's time
  now is taken as reaching the speaker after `outputLatency +
  baseLatency` (0 where the browser does not report them). Before the
  song control exists, or while the context is not running, no stamp: the
  input records at the current beat (`at: None`), as a desktop input
  without a timestamp.

Differences from the desktop that remain: the capture reaches the song
control a message round trip after the key (the processor posts it at
once; the page handles it on its next task), where the desktop records it
inside the key's handling. With the moment stamped, the note records at
the same beat; only a key in the last few milliseconds before a phase
change (the count-in ending, a pass finishing) is judged by the phase at
arrival. A note the engine refuses (no voice free) is not captured, as on
the desktop.

## What changed in the interface (stage B)

| Capability (web host) | Was | Now | Shows |
|---|---|---|---|
| `recording` | false | **true** | ● on the Display (`#display-record`), ⌘R (`transport-ui.ts` COMMANDS.record), the record menu's element (`#record-menu`: the desktop's ● records tracks directly, `recordTracks`, so it is not opened); the first-run guide's "Record a loop." step |

- **D(2)**: the empty Tracks band's line "Record with ● to fill the
  tracks" is drawn only when the host has `recording`
  (`note-timeline.ts`), so it can never name a ● that is not there.
- The first-run guide's record step is completable on the web: it
  advances when the looper publishes `recording` and then `playing` with
  more layers than before (`first-run-guide.ts`); the recording parity
  case below shows the web control publishing those phases as the desktop.
  The page's ● during a take sends `stop` (the desktop looper host's
  `looper.stop()`): the take is kept and the transport pauses, and the
  guide then points at ▶ ("kept"), as on the desktop.
- "NOTE on the web" (`web-about.ts`): the desktop app adds "audio
  recording" (was "recording").

## D(4): Web MIDI pitch through Rust

`src/web/host.js` `midiPitch` now calls the interface core's own
`note_scale_len`, `note_scale_pc` and `note_quantize` (rust/src/pitch.rs,
the exports of the `note_core.wasm` instance the host already runs);
`SCALE_STEPS` and the JavaScript copy of the search are gone.

## D(1): the "unknown instrument" warning

`NOTE: unknown instrument "note-piano"; playing Rhodes instead.` is the
website catalog (`rust-instrument-catalog.ts`) resolving a host
instrument's id before anything told it the host's names: the names come
from `nameOthers`, which only the instrument selection
(`desktop/instruments.ts`) installed, and the engine's audio
(`desktop/audio.ts`) is built before it and resolves the saved instrument
in its first selection (`engine.selectInstrument` → `catalogResolve`), the
stock Piano on the web host. Whatever resolves it then gets the
fallback's record: its name (Rhodes), its color and sound rules where
the page reads them. The naming is now installed by the first native
adapter built (`library.ts` `nameHostInstruments`, called by
`createDesktopAudio` and again by `createDesktopInstruments`). Not seen
in a browser: the checklist has the step that confirms the console is
clean and the names right. If the warning remains, the resolver is
another early caller, and the console's stack names it.

## Proof (stage B)

| Test | What | Result |
|---|---|---|
| `web_session_parity.rs` `a_recorded_pass_overdub_and_cycle_make_the_desktops_song_and_sound` | both hosts on a simulated output clock (the desktop's anchor written every callback, 20 ms output latency, its monotonic clock 3.217 s behind; the page's `getOutputTimestamp` from the same clock): tempo 150, a bar's count-in, the click, ● stamped, 11 MIDI keys and the pedal each played 1–11 ms before they reach the hosts (a note held by the pedal, a key held through the finish), finish, ● again to overdub across the take's wrap (three notes), stop, undo, play, stop; 2,800 blocks | the three lanes (`loop` with the song document, `transport`, `click`) **equal after every step**; looked at: count-in, recording, playing (5 notes), overdubbing, paused (8 notes), undone (5); the audio **bit-identical** |
| `tests/web/web-control.mjs` (pure Node, `src/web/control.js` + `engine-session.js` over the built modules) | clear, ● stamped (no count-in: the take waits, then records), keys sent as `host.js` sends them with `heard` from a simulated output timestamp, the engine's captures handed to the control, ● (stop) keeps the take, ▶ plays it back | pass: three notes recorded; a key played 40 ms before another records 40.0 ms of beats earlier; played back, 3 note-ons scheduled into the engine, peak -11.0 dBFS; nothing scheduled after the stop |
| `rust/src/web_control_tests.rs` `a_keys_moment_comes_from_the_contexts_output_timestamp` | the mapping equals `heard_at` on the same clock; none without a timestamp or a rate; a capture outside a pass records nothing | pass (10 web control tests) |
| `npm run check` | | pass (289 files) |

# Timeline editing (stage C)

The timeline edits on the web as on the desktop: `trackEditing` is on in
the web host's capabilities, so `src/desktop/tracks.ts` keeps the looper
host's `editNotes` and `batch` and the editor draws, moves, resizes and
deletes notes, moves, splits, trims, loops, duplicates, copies and pastes
parts, draws the cycle on the ruler, and auditions a note while it is
pressed or dragged.

- **The wire validation moved into note-core**:
  `note_core::timeline_notes::wire` holds the page's `TimelineAction` and
  `EditNote` (moved from `note-desktop-protocol`, which re-exports them, so
  its API and the generated `src/platform/protocol.generated.ts` are
  unchanged: `export-typescript --check` passes) and `note_action` (moved
  from `src-tauri/src/edits.rs`, which now re-exports it as its `action`;
  its receipt shaping stays there). note-core, not the protocol crate,
  because the web control is in note-core and the protocol crate depends
  on it.
- **The web control runs an edit as the desktop host's
  `apply_note_action`**: `message({type:'edit', revision, action})` parses
  the wire shape, `note_action`, then `song_control::admit_note_action`
  (the pass, the revision, the kind), `note_plan` (a `Place` bracketed by
  `BatchBegin`/`BatchEnd`, each `AddNote`'s id kept), `note_outcome` /
  `placed`, the refresh; the answer is the desktop's `EditReceipt` shape
  (`revision`, `accepted`, `refusal`, `selection`, `region`, `clipboard`).
  `host.js` returns it as the command's reply, as the desktop's
  `CommandReply::Edit`.
- **The note audition**: `auditionOn {track, midi, velocity}` is checked by
  `song_control::admits_audition` (lifted from `src-tauri` `translate`,
  which calls it), then the control does what the desktop host's
  `audition_host.rs` does: the earlier one ends, nothing in a pass, one at
  a time, a pass beginning ends it (`refresh_loop`), the player's release
  ends it (`host.js` `release`, `desktop_release`). The control sends
  `Op::AuditionOn` / `Op::AuditionOff`; the engine plays it through the
  shared bus as the track's playback (`WebSession::audition_on` /
  `audition_off`, owner `Loop(track)`, the looper's velocity).

| Capability (web host) | Was | Now | Shows |
|---|---|---|---|
| `trackEditing` | false | **true** | the timeline editor's edits (notes and parts), the cycle drawn on the ruler, the note audition |

Still off on the web, and why (`drumKits` is on since WEB-DRUMS.md): `backing` (no accompaniment player),
`mixer` (the web host has no Mixer),
`audioTracks` (no microphone tracks, by the owner's direction), `files`,
`songs`, `songFiles`, `exportAudio`, `filmRecording` (nothing is saved on
the web), `audioSettings`, `assistant`, `userLibrary` (`library`),
`popOut`, `home`, `midiHardware`, `desktopApp`, `titleStrip`.

## Proof (stage C)

| Test | What | Result |
|---|---|---|
| `web_session_parity.rs` `every_timeline_edit_makes_the_desktops_song_and_receipt` | 23 edits of every `TimelineAction` kind (place with `initializeLength`, edit, delete, cycle, length, locate, regionCopy, regionDuplicate, regionLoop, regionSplit, regionMove to another track, regionTrim, regionDelete, regionPaste of the copied clip, chooseTake, deleteTake, clearTrack, a second place) and refusals (a stale revision, three by the wire validation, three by the engine), the desktop through the shared validation, `apply_note_action` and `src-tauri`'s receipt shape, the web through `WebControl::message`; then the audition (two notes, off), the edited song played, an edit and an audition during a count-in (refused: `pass`), a stop | **receipts equal** for every edit (including the error texts), the three lanes equal after every edit and four blocks later, the audio (audition, playback) **bit-identical** |
| `tests/web/web-control.mjs` | a note placed (selected), moved, a stale delete refused (`revision`), an invalid cycle refused by the wire validation, the audition | pass |
| `rust/src/timeline_notes/wire.rs` tests | the moved validation's test, and the wire JSON parsing in note-core | pass (note-core 508) |
| `src-tauri` `cargo test --release` | the desktop shell, with `edits.rs` calling the moved code and `translate` the lifted audition check | **102 pass**, the same 102 tests as `song-control-lift/after` |
| `cargo run --example export-typescript --features typescript -- --check` (`rust/desktop-protocol`) | the generated protocol unchanged by the move | pass |

## The final desktop proof (after A, B and C)

| Check | Result |
|---|---|
| `render_hashes` | **152 of 152 identical** to `song-control-lift/after` (sha256 `7ff891bb…57a3fe`) |
| `rust/native-audio` `cargo test --release --no-fail-fast` | 470 pass, 11 ignored, 2 failed: the known `every_stock_kit_groove_sits_with_the_stock_piano`, and `control::audio_tracks::e2e::keys_and_voice_land_on_the_beat_at_every_buffer_step` (one click of 16 not recorded at the 128-frame buffer step), which passed in the stage-A run with the same native-audio code and passes run alone; it runs real threads with sleeps and the machine's load reached 12 during the suite. The rest is the baseline's set plus the 8 web parity tests added since it |
| `src-tauri` | 102 pass, the baseline's set |
| note-core | 508 pass; `cargo check --target wasm32-unknown-unknown` builds |

Output in `$NOTE_SCRATCH/tmp-ui-build/web-song/` (`a/` after stage A,
`final/` after C: `render_hashes.txt`, `test-native-audio.txt`,
`results-native-audio.txt`; `test-src-tauri.txt`, `results-src-tauri.txt`).

## Not seen in a browser

No browser was opened in these stages. What to check, in order, on the
play build (`node scripts/serve-play.mjs <out>/site`, then
`http://127.0.0.1:8080/play/`); (sound) marks a step that plays sound:

1. Load the page: the console shows no `unknown instrument "note-piano"`
   warning (D(1)); the Tracks band's header and the Display's sound part
   name "Piano", not "Rhodes".
2. The Display shows ● (record) beside ▶ and ↻; the empty Tracks band reads
   "Record with ● to fill the tracks"; the first-run guide has four steps
   with "Record a loop." third.
3. Press ●, play a few keys (sound), press ● again: the take is kept, the
   band shows the notes where they were played (not late by the output
   latency); the guide shows "kept" and points at ▶.
4. Press ▶ (sound): the take plays back through the track's instrument;
   ↻ on, it loops; ⌘R records again as an overdub; ■ stops.
5. Add a track, choose another instrument for it in its header, arm it,
   record on it (sound): both tracks play together, each on its own
   instrument; mute and solo silence and isolate them while playing.
6. With the click on and a count-in of one bar, ● counts in (sound: clicks)
   before recording.
7. Edit in the timeline: draw a note, drag it (sound: the audition while
   dragging), resize, delete; move, split, loop, duplicate, copy and paste
   a part; draw a cycle on the ruler; ⌘Z and ⇧⌘Z undo and redo each.
8. Web MIDI (if a keyboard is at hand): notes record with the pedal held
   (the released note's end lands at the pedal's lift); In key still bends
   notes into the scale (D(4)).
9. "NOTE on the web" (the NOTE mark): "the desktop app adds" now begins
   "audio recording".
10. A four-track song playing: watch the processor's `relief` in the state
    messages (`window.__NOTE_WEB_HOST__` → `ready()` → `levels().relief`):
    the speed reading above says this may run over budget.
