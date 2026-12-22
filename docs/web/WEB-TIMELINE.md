# Transport, tracks, recording and editing on the web

The web player has the Tracks band as the Mac app does: the transport, tempo (typed or tapped), count-in, metronome, recording MIDI tracks, and timeline editing. See also [drums](WEB-DRUMS.md), [the Mixer](WEB-MIXER.md) and [song files](WEB-SAVE.md).

## How it runs

Control runs on the page's main thread and rendering in the AudioWorklet, the desktop's topology.

page message (invoke 'desktop_command')
  src/web/host.js        -> controlMessage(message)       the song's messages
                            pump()  when the control's next timer is due (each answer's `next`; none: no pump),
                                    by a page timer or the engine state message (about 23 a second) that finds it due
                                    (docs/web/WEB-SPEED.md)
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

- **Every rule comes from [`song_control`](SONG-CONTROL.md)**: `loop` (a ticket is answered whether the request ran or was refused), `renameTrack`, `tempo`, `countIn`, `click`, `edit`. The looper is `looper_config(false)` (no audio tracks), emptied at the start as the desktop host empties it.
- **The clock** is the renderer's (`AudioContext.currentTime`, the worklet's frame clock). The looper's tick and the metronome's run on `note_core::timers`, and the control is pumped when its next timer is due ([web speed](WEB-SPEED.md#the-pages-own-work)).
- **Clicks** are sent ahead as `Op::Click {at, accent, scope}`; a stop or a locate cancels them. A click that reaches the engine after its moment (the page's thread was held up) is skipped and counted, never sent, because the renderer treats a missed click deadline as a fault.
- **Instruments** follow the shared selection rules: the Sound panel's choice is the selection and the armed track's instrument; every other track keeps the instrument it was playing; a track's header sets that track's; arming a track whose song names an instrument chooses it. The player's keys, the pedal and the panel's sound play the armed track. `select` on the armed track is the player's choice (instrument, sound, room send); on another track it only routes.
- **The lanes** `loop`, `transport` and `click` are shaped in Rust from the looper's queries, in the desktop's wire shapes.

## A song's notes

The looper's `NoteOn`, `NoteOff` and `Cancel` effects are scheduled by the web session as the desktop host schedules them: the same `note_core::note_bus::NoteBus` (cap 32) for the player's keys and the song's notes, the same `TransportQueue`, `transport::prebuilt_start` and `transport::note_owner`. A pitch struck again by the same owner releases its earlier voice, the 32-voice cap counts every owner, and a key-up releases only its owner's voice. A song note builds its voice on its track's instrument at that track's controls; a mono instrument's held voice on the track is taken over (legato). Mute, solo, the cycle's wrap, locate and stop are the looper's own. A note is refused when every renderer voice is leased, or its envelope or sample zones refuse the key.

## Recording

● and ⌘R record MIDI tracks. Count-in, the first take waiting for its first note, overdubs, passes across the cycle's wrap, takes, stop and undo are the shared looper's. There are no audio (microphone) tracks on the web.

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

The engine reports the presses and releases, rather than the page recording its own keys, because the desktop records the bus's `Press` and `Release` events, and the bus (with the pedal hold, the retrigger and the cap) runs in the engine on the web. A key let go under the pedal records its release when the pedal lifts.

### When a key was heard

The desktop maps an input's time through its output anchor (`song_control::heard_at`). The web uses the same function (`web_control::heard_from_output`), with `performance.now()` standing for both the device clock and the monotonic clock:

- `AudioContext.getOutputTimestamp()` gives the context time that reaches the speaker at a `performance.now()` time. That is the anchor.
- The input's time is a MIDI message's own `timeStamp`; for keys, pointer and the scene, the moment of the event, using the key's age so that a busy main thread does not record it late.
- The monitor latency is the renderer's `monitor_latency`, reported by the processor.
- `strike_moment` then applies: a moment more than a second old records at the current beat.
- Without `getOutputTimestamp`, or before the context runs, the context's time is taken as reaching the speaker after `outputLatency + baseLatency`. Before the song control exists, or while the context is not running, the input records at the current beat.

One difference remains: the capture reaches the song control a message round trip after the key, so a key in the last few milliseconds before a phase change (the count-in ending, a pass finishing) is judged by the phase at arrival.

## Timeline editing

The editor draws, moves, resizes and deletes notes; moves, splits, trims, loops, duplicates, copies and pastes parts; draws the cycle on the ruler; and auditions a note while it is pressed or dragged.

- The wire validation (`note_core::timeline_notes::wire`: `TimelineAction`, `EditNote`, `note_action`) is shared with the desktop; the desktop protocol and `src-tauri` re-export it.
- The web control runs an edit as the desktop host does: `admit_note_action` (the pass, the revision, the kind), `note_plan`, `note_outcome`, the refresh. The answer is the desktop's `EditReceipt` shape (`revision`, `accepted`, `refusal`, `selection`, `region`, `clipboard`).
- **The audition** (`auditionOn {track, midi, velocity}`, admitted by `song_control::admits_audition`): the earlier one ends, nothing sounds in a pass, one at a time, and a pass beginning or the player's release ends it.

## Proof

`rust/native-audio/tests/web_session_parity.rs` runs a desktop `Host` offline against `WebControl` driven as `host.js` drives it, feeding `WebSession`, and compares the lanes as JSON after every message and block, and the audio sample for sample.

| Test | What | Result |
|---|---|---|
| `the_web_control_shows_the_song_as_the_desktop_delivers_it` | page messages, then a song played with a tempo change, click, locate, stop, length and undo | lanes identical at every step |
| `the_metronome_clicks_as_the_desktop_hosts_does` | 60, 100, 137 and 200 bpm, tempo changes, off in mid-bar, armed and silent | bit-identical |
| `the_click_with_a_playing_song_sounds_as_the_desktop_hosts_does` | the click with a song at 72, 120 and 176 bpm | bit-identical |
| `a_songs_four_tracks_play_as_the_desktop_host_plays_them` | four tracks, overlapping and repeated notes, a cycle, tempo changes, mute, solo, locate, player keys on top | bit-identical |
| `the_player_on_another_armed_track_and_instrument_changes_mid_song_play_as_on_the_desktop` | arming, pedal keys, instrument changes while notes sound | bit-identical |
| `a_recorded_pass_overdub_and_cycle_make_the_desktops_song_and_sound` | a simulated output clock on both hosts, a count-in, keys and pedal, an overdub across the wrap, undo, play | lanes equal after every step, audio bit-identical |
| `every_timeline_edit_makes_the_desktops_song_and_receipt` | every edit kind, the refusals, the audition | receipts (including error texts) and lanes equal, audio bit-identical |

`rust/src/web_control_tests.rs` covers the control's rules and the WebAssembly boundary, `rust/web-session/tests/allocations.rs` the allocation-free scheduling, and `tests/web/web-control.mjs` (Node: `node tests/web/web-control.mjs <note_core.wasm> <note_browser_audio.wasm>`) the page code over the built modules.

## Differences from the desktop

- No audio (microphone) tracks and no backing player, so the metronome is always four to the bar.
- No song library: songs are [song files](WEB-SAVE.md).
- The capture round trip above.
