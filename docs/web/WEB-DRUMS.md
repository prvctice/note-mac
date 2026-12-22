# Drums on the web

The web player runs the drum machine as the Mac app does: the Drums key on the rail, the Drums panel (patterns, steps and their locks, the kit, Fill, the pads, recording pads into a pass, undo), the four stock kits (`rust/instrument/kits/note-kit-{basement,boom,tight,dust}.json`, synthesized, no audio files), the groove in time with the song's transport, tempo and metronome, and the Drums lane in the Tracks band. What needs the app (your own drum sounds, saved kits, files dropped on a row) stays where the app shows it and opens "NOTE on the web".

## How it runs

Control runs on the page's thread and rendering in the AudioWorklet, as for [the timeline](WEB-TIMELINE.md).

```text
the Drums panel / the lane       desktop-drum-client.ts (the desktop's own client): drum {edit, gesture}, drumFill, drumHit
  src/web/host.js                 controlMessage (a drumHit carries `heard`, as a key does)
  rust/src/web_control.rs         WebControl: the shared looper's Command::Drum / DrumFill; a live pad as the desktop
                                  host's drum_hit (RecordHit while a pass records, under the pass's undo gesture);
                                  the looper's Effect::Hit; the song's drums after every loop command
       ops: Hit {voice, pad, velocity, when, step, sound}   a pattern's hit, sent ahead (the looper's lookahead)
            PadHit {voice, pad, velocity, step, sound}      a live pad, now
            Drums {kit, level, pan}                         the song's kit and the drums' strip, when they change
            CancelNotes {now}                               the looper's Cancel: the notes, then the pattern's hits
  src/web/engine-session.js       note_suite_hit / _pad_hit / _drums
  rust/web-session                WebSession::hit / pad_hit / set_drums: the desktop host's loop_hit, drum_hit's sound,
                                  sync_drum_kit, sync_drum_fader; hits queued in the shared TransportQueue under the
                                  desktop's owners ("drums" for the pattern, "pads"), seen at their moment
  engine-processor.js             {type:'hits', hits} after each quantum that saw some
  host.js                         each hit: an event `hit` {pad, voice, velocity, step} (the pads, the steps) and a

The page's lanes are `drums` (`DrumState`: the loop revision and the song's machine) and `drumKits` (the engine's stock kits, id and name, from `note_sound_core::drums::kits`). The playhead's drum view is the looper's publication, already in the transport lane.

The engine installs the default kit (Basement) with the suite, as the Mac app's device session does, so the first pad sounds. A song naming another kit installs it and removes the old one (its ringing hits finish on its plan).

## Rules shared by both hosts

| Rule | Where |
|---|---|
| The stock kits (id, name), `kit_for`, which kit a song wants (its own, else the default with live pads) | `note_sound_core::drums::{kits, kit_for, is_kit, wanted_kit}` |
| A hit's sound as pad offsets, its voice parameters (one-shot) | `drums::{adjust, hit_params}` |
| The drum voices' cap (half the pool, counted by onset; choked voices cleaned once silent; withdrawn hits), in storage made ahead | `drums::{voice_cap, DrumVoices, Held}` |
| The drums' strip: what to send, when | `drums::{Fader, fader_to_send}` |
| Installing the wanted kit (the old kit giving its place when every slot is full; a failed install retried) | `drums::sync_kit` over a `KitHost` |
| A live pad's sound (the voice's controls, no locks) | `note_core::drum_machine::pad_sound` |
| When a pass records pads; the pass's one undo gesture | `song_control::{records_drums, PadGestures, PAD_GESTURE_BASE}` |
| A drum message's admission: a live pad is not an edit; a kit the host does not have; a pad, velocity and strength; the strength recorded | `song_control::{admits_drum_edit, drum_kit_refusal, admits_drum_hit, drum_hit_strength}` |

Building the voice (reserve, prepare, commit, release) is each host's own voice glue, the same shape as for its notes. User samples and MIDI channel 10 pads are the desktop's.

## What the web shows

The web host's `drumKits` capability is on. The panel uses the desktop's own client (`src/drums/desktop-drum-client.ts`), without a sampler on the web:

- **Choosing a kit** sends `setKit`; the four stock kits are listed under Built in.
- **Load a sound…** (a row's menu) and **Save kit as…** (the kit menu) open "NOTE on the web" (`src/ui/get-app.ts`). Commands that need a sample or a kit of your own never show.
- **A file dropped on the grid** is not opened by the browser; the same plate opens.

## Proof

`rust/native-audio/tests/web_session_parity.rs` runs both hosts with live pads and seeded host noise (a kit install draws it), comparing the lanes after every message and the audio sample for sample. All are bit-identical:

| Test | What |
|---|---|
| `every_stock_kit_plays_a_song_with_drums_as_the_desktop_host_plays_it` | each stock kit: a four-track song and a groove (a choke group, a ratcheted hat, velocities), the click and cycle, tempo changes while playing, stops in mid-bar, live pads, Fill held, a recorded pass, undo |
| `a_drums_only_groove_with_the_metronome_and_kit_changes_plays_as_on_the_desktop` | the groove alone, the kit changed while it plays and while stopped |
| `dense_ratchets_refuse_the_same_hits_as_on_the_desktop` | every voice on every step with eight ratchets at 220 bpm: 2,760 of 2,976 hits refused by the cap, the same ones on both |

`drums::tests::the_cap_made_ahead_answers_as_the_hosts_list_did` checks `DrumVoices` against a straightforward list over 4,000 random steps at caps 3, 8 and 48.

### Nothing allocated on the audio thread

`rust/web-session/tests/allocations.rs` `drum_hits_pads_and_their_cancels_allocate_nothing` runs 9,000 quanta of pattern hits past the cap, live pads, song notes and cancels with **0 allocations**.

A **kit change does allocate**: it compiles the kit and makes its plan (6,560 and 9,250 allocations; 0.95 and 1.2 ms natively). On the web this runs on the audio thread, the engine's only thread, as an instrument change does. In a browser expect about 2–3 ms, so one quantum may run over (a click) at the moment of the change. Installing all four kits up front would avoid that, but would run four idle kit buses every quantum and would no longer match the desktop bit for bit.

## Speed

`tests/web/engine-speed.mjs` in Node 22 on an Apple silicon Mac, load 1.9–2.9. Budget 2.67 ms per 128-frame quantum. These readings were taken in the [start-up window](WEB-SPEED.md#idle-instruments-sleep), so steady-state figures are lower; "before" is the engine without drums.

| case | engine | voices | mean | median | p99 | over budget |
|---|---|---|---|---|---|---|
| nothing playing | before | 0 | 0.62 | 0.61 | 1.01 | 0 % |
| nothing playing | after (the default kit installed) | 0 | 0.69 | 0.63 | 1.10 | 0 % |
| the groove alone | after | 9 | 0.79 | 0.80 | 1.16 | 0 % |
| light mix | before | 19 | 1.38 | 1.41 | 1.68 | 0 % |
| light mix | after | 19 | 1.45 | 1.46 | 1.78 | 0 % |
| light mix + drums | after | 27 | 1.57 | 1.59 | 1.87 | 0 % |
| dense mix | before | 50 | 2.27 | 2.28 | 2.64 | 0.6 % |
| dense mix | after | 50 | 2.35 | 2.39 | 2.76 | 5.3 % |
| dense mix + drums | after | 59 | 2.47 | 2.48 | 2.84 | 13.3 % |
| dense Electric piano | before | 59 | 2.82 | 2.84 | 3.38 | 64.4 % |
| dense Electric piano | after | 59 | 2.88 | 2.91 | 3.47 | 66.2 % |
| dense Electric piano + drums | after | 67 | 2.98 | 3.03 | 3.53 | 80.4 % |

The default kit's bus costs about **0.05–0.07 ms a quantum** idle, and a busy groove about **0.1 ms** more (8–9 drum voices; a drum voice is cheap and short). Light songs with drums keep up with room to spare. A dense four-track song is already at the edge and drums push it over more often.

With relief on (`--relief`, as the worklet runs it):

| case | voices | median | p99 | over budget | relief engaged, voices stopped, deepest level |
|---|---|---|---|---|---|
| dense mix | 50 | 2.14 | 2.50 | 0.0 % | 3, 87, 3 |
| dense mix + drums | 59 | 2.18 | 2.55 | 0.2 % | 5, 123, 3 |
| dense mix + drums + the player's chord | 59 | 2.20 | 2.59 | 0.2 % | 6, 173, 3 |
| dense Electric piano | 50 | 2.18 | 2.68 | 1.1 % | 10, 234, 3 |
| dense Electric piano + drums | 57 | 2.17 | 2.72 | 1.6 % | 10, 251, 3 |
| dense Electric piano + drums + chord | 58 | 2.17 | 2.65 | 0.7 % | 10, 275, 3 |

### Drum hits and overload relief

**Relief never stops a drum hit.** A drum voice is released at its onset (one-shot) and taken off the release-tail list, and it is neither a song note nor the player's, so none of relief's levels can pick it (`tests/session.rs` `overload_relief_never_cuts_the_drums`). A hit is short (most end within 0.1–0.5 s, and the cap keeps at most 48), cutting the beat is worse than cutting a tail, and shedding them would gain little.

## Differences from the desktop

- **No sampler**: no own sounds on pads and no saved kits. A song file opened on the web that carries custom drum sounds or a kit the web does not have plays the stock pads, says so, and keeps the originals in the file.
- **MIDI channel 10** keeps its pad velocities but plays as keys, not as drum pads.
- **A kit change allocates on the audio thread** (above).
- **Hits are seen a message later**: the engine posts them to the page after the quantum they were due in, so the pads and steps light 3–6 ms after they would on the desktop.
