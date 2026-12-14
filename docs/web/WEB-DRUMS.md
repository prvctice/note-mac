# Drums on the web

The web build plays the drum machine as the desktop app does: the Drums key
on the rail, the Drums panel (patterns, steps and their locks, the kit,
Fill, the pads, recording pads into a pass, undo), the four stock kits
(`rust/instrument/kits/note-kit-{basement,boom,tight,dust}.json`,
synthesized, no audio files), the groove in time with the song's
transport, tempo and metronome, and the Drums lane in the Tracks band.
What only the app can do (your own drum sounds, saved kits, files dropped
on a row) stays where the app shows it and leads to "NOTE on the web".
Branch `web/engine`, after 07177ac9.

## How it runs

The desktop's topology (WEB-TIMELINE.md): control on the page's thread,
rendering in the AudioWorklet.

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
                                  0.12 s light owned by `drums` (the scene), as the desktop host's drum_due
```

The page's lanes: `drums` (`DrumState`: the loop revision and the song's
machine, shaped by `WebControl::drums_lane` as `src-tauri` delivery does)
and `drumKits` (the engine's stock kits, id and name, from
`note_sound_core::drums::kits`, never `user`). The playhead's drum view is
the looper's publication (`transport.state.drums`), already in the
transport lane.

The engine installs the default kit (Basement) with the suite, as the
desktop app's device session does (`ready_drum_pads`): the first pad
sounds. A song naming another kit installs it and removes the old one
(its ringing hits finish on its plan).

## What moved to shared code (one copy, both hosts)

Stage (a), commit 5c0dbe08: moves, not rewrites; the desktop calls them.

| Rule | Was | Now |
|---|---|---|
| The stock kits (id, name), `kit_for`, which kit a song wants (its own, else the default with live pads) | `drum_host.rs` `kits`, `kit_for`, `wanted_drum_kit` | `note_sound_core::drums::{kits, kit_for, is_kit, wanted_kit}` |
| A hit's sound as pad offsets, its voice parameters (one-shot) | `drum_host.rs` `adjust`, the `GlassParams` in `start_drum_voice` | `drums::{adjust, hit_params}` |
| The drum voices' cap (half the pool, counted by onset; choked voices cleaned once silent; withdrawn hits) | `DrumHost::admit`, `Held`, `clean_choked_drums`, `drum_withdrawn` | `drums::{voice_cap, DrumVoices, Held}`, now in storage made ahead (it allocated a fresh list per admission and per cleanup) |
| The drums' strip: what to send, when | `sync_drum_fader` | `drums::{Fader, fader_to_send}` |
| Installing the wanted kit (the old kit giving its place when every slot is full; a failed install retried) | `sync_drum_kit` | `drums::sync_kit` over a `KitHost` (the host's put, remove, set) |
| A live pad's sound (the voice's controls, no locks) | `pad_sound` | `note_core::drum_machine::pad_sound` |
| When a pass records pads; the pass's one undo gesture | `loop_records_drums`, `record_gesture`, `drums_follow` | `song_control::{records_drums, PadGestures, PAD_GESTURE_BASE}` |
| A drum message's admission: a live pad is not an edit; a kit the host has not got; a pad, velocity and strength; the strength recorded | `src-tauri` `translate` and `drum_edit` / `drum_hit` | `song_control::{admits_drum_edit, drum_kit_refusal, admits_drum_hit, drum_hit_strength}` |

`DrumVoices` is proven against the list it replaced
(`drums::tests::the_cap_made_ahead_answers_as_the_hosts_list_did`: the old
code kept as the oracle, 4,000 random steps at caps 3, 8 and 48, every
admission, choked list and count equal).

Stayed in the hosts, and why: building the voice (reserve, `prepare_pad`,
commit, initialize, release, leaving the release-tail list) is each host's
own voice glue, the same shape as its notes' (`start_note` /
`build_voice_with`); the desktop's lights, visual events and the event log;
user samples (`drum_samples.rs`); MIDI channel 10 (`midi_host.rs`).

## What the web shows (stage c, d)

| Capability (web host) | Was | Now | Shows |
|---|---|---|---|
| `drumKits` | false | **true** | the rail's Drums key (`#drums-toggle`), the Drums panel, the Tracks band's Drums lane |

The panel uses the desktop's own client (`desktop-drum-client.ts`). On the
web host (`desktopApp` false) it has no sampler: `samples`, `sample`,
`pickSound`, `onFileDrag`, `dropTarget` are absent and `getApp` is there
(`drum-client.ts`). So:

- **Choosing a kit**: the kit picker sends `setKit` (the panel's path
  without a sampler); the four stock kits are listed under Built in.
- **Load a sound…** (a row's Menu) and **Save kit as…** (the kit Menu): stay
  where they are and open "NOTE on the web" (`src/ui/get-app.ts`, the same
  plate as the rail's Download key and Sound's Builder Download key).
  "Use the kit's sound", Save kit, rename, delete and Export kit… never
  show (no sample on a pad, no kit of yours). Import kit… is already only
  where library files are.
- **A file dropped on the grid**: the browser does not open it; the plate
  opens.
- "NOTE on the web": the desktop app adds "your own drum sounds" (was
  "drum kits").

## Proof

Output in `$NOTE_SCRATCH/tmp-ui-build/web-drums/` (`before/`,
`stage-a/`, `after/`: `render_hashes.txt`, `test-*.txt`, `results-*.txt`,
`counts.txt`; `speed/`).

| Check | Result |
|---|---|
| `render_hashes` (`rust/instrument-lab`) | **152 of 152 identical**, sha256 `7ff891bb…57a3fe`, before, after stage (a) and at the end |
| note-core | before 512 pass; after: the same 512 + 2 new (`drum_messages_are_admitted_…`, `the_drum_machine_is_edited_played_…`) |
| audio-control | 28 pass, the same set |
| native-audio (`--no-fail-fast`, with the parity tests) | before 471 pass, 1 fail, 12 ignored; after: the same + 3 new parity tests; the one failure is the known `bounce::tests::every_stock_kit_groove_sits_with_the_stock_piano` |
| src-tauri | 102 pass, the same set |
| sound-core | 3 new `drums` tests pass |
| web-session | `allocations` 4 pass, `session` 15 pass (1 new) |
| `cargo check --target wasm32-unknown-unknown` (note-core, sound-core) | builds |
| `npm run check` | pass |

### Web equals desktop (`rust/native-audio/tests/web_session_parity.rs`)

Both hosts with live pads (the desktop `Host` with `ready_drum_pads`, the
web session with the same), host noise seeded for the whole run (a kit
install draws it), the desktop through what `src-tauri` runs (the shell's
admission, `drum_edit`, `drum_fill`, `drum_hit` struck), the web through
`WebControl::message` and the ops applied to `WebSession` as the processor
applies a batch. The three lanes compared after every message.

| Test | What | Result |
|---|---|---|
| `every_stock_kit_plays_a_song_with_drums_as_the_desktop_host_plays_it` | for each stock kit: the four-track song (Piano, Electric piano, Organ, Bass) and a groove (kick, snare, closed and open hats in one choke group, a ratcheted hat, a crash, toms with velocities), the click on, the cycle looping, played, the tempo 120 → 138 while it plays, stopped in mid-bar, live pads while stopped, played again, live pads, Fill held, a pass recorded with pads and a key, stopped, undone, played, stopped; 1,900 blocks | **4 of 4 bit-identical** (peaks −0.8 to −1.6 dBFS; 105+ hits each) |
| `a_drums_only_groove_with_the_metronome_and_kit_changes_plays_as_on_the_desktop` | the groove alone with the metronome, the kit changed three times while it plays and once while stopped, a tempo change, a stop in mid-bar, pads (strength 0.5) | **bit-identical** |
| `dense_ratchets_refuse_the_same_hits_as_on_the_desktop` | every voice on every step with eight ratchets at 220 bpm: 2,760 of 2,976 hits refused by the cap, choked voices cleaned | **bit-identical** (peak −2.5 dBFS, drums alone) |
| the 14 earlier tests | unchanged | pass, bit-identical |

### Nothing allocated on the audio thread

`rust/web-session/tests/allocations.rs`
`drum_hits_pads_and_their_cancels_allocate_nothing`: 9,000 quanta; every
pad's hit ahead every 6 quanta and a burst of 24 hats every 60 (past the
cap: up to 48 drum voices, 12,843 refused), a live pad every 37, song notes
on two tracks, a cancel every 500, the page taking the hits every quantum.
**0 allocations** in 19,800 pattern hits, 244 live pads, 18 cancels, 4,500
song note calls, 9,000 pulls, 9,000 services, 9,000 hit takes.

A **kit change does allocate**: it compiles the kit and makes its plan
(6,560 and 9,250 allocations; 0.95 and 1.2 ms natively). On the web this
runs in the batch message, before that quantum's render, on the audio
thread (the worklet is the engine's only thread: a plan cannot cross
WebAssembly instances), as an instrument change already does. In a
browser expect about 2–3 ms: one quantum may run over (a click) at the
moment the kit is changed. Installing all four kits up front would avoid
it but would run four idle kit buses every quantum (about 0.07 ms each)
and would no longer match the desktop bit for bit; not done.

## Speed

`tests/web/engine-speed.mjs` (pure Node, Node 22's V8): new cases
`drums:<instrument>` (the groove alone) and `:drums` on a song (the groove
of the speed test: kick, snare, 14 sixteenth hats a bar, open hats, toms, a
crash, on Basement). Load 1.9–2.9 during the runs (this Mac). Budget
2.67 ms per 128-frame quantum.

| case | engine | voices | mean | median | p99 | over budget |
|---|---|---|---|---|---|---|
| nothing playing | before (07177ac9) | 0 | 0.62 | 0.61 | 1.01 | 0 % |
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

So: the default kit's bus costs about **0.05–0.07 ms a quantum** idle (the
kit's own chain, run every quantum like the suite's), and a busy groove
about **0.1 ms** more (8–9 drum voices; a drum voice is cheap and short).
Light songs with drums keep up with room to spare; a dense four-track song
was already at the edge and the drums push it over more often.

With relief on (`--relief`, as the worklet runs it):

| case | voices | median | p99 | over budget | relief engaged, voices stopped, deepest level |
|---|---|---|---|---|---|
| dense mix | 50 | 2.14 | 2.50 | 0.0 % | 3, 87, 3 |
| dense mix + drums | 59 | 2.18 | 2.55 | 0.2 % | 5, 123, 3 |
| dense mix + drums + the player's chord | 59 | 2.20 | 2.59 | 0.2 % | 6, 173, 3 |
| dense Electric piano | 50 | 2.18 | 2.68 | 1.1 % | 10, 234, 3 |
| dense Electric piano + drums | 57 | 2.17 | 2.72 | 1.6 % | 10, 251, 3 |
| dense Electric piano + drums + chord | 58 | 2.17 | 2.65 | 0.7 % | 10, 275, 3 |

### Where drum hits sit in relief's order

Nowhere: **relief never stops a drum hit.** The order stays the owner's
(the song's tails on other tracks, on the armed track, the song's held
notes on other tracks, the player's own tails; never what the player
holds). A drum voice is released at its onset (one-shot) and taken off the
release-tail list (as on the desktop), and it is neither a song note nor
the player's, so none of the four levels can pick it.
`tests/session.rs` `overload_relief_never_cuts_the_drums`: a crash, an
open hat and a ride ringing beside two song tails: relief stops the two
tails and nothing else; the three hits ring on. In the measurements the
drums add 17–36 more voices stopped in 12 s, all of them the song's tails
and held notes (none can be a drum hit). This matches the expectation: a hit is short (most end
within 0.1–0.5 s; the cap keeps at most 48), cutting the beat is worse
than cutting a tail, and shedding them would buy little.

## Differences from the desktop

- **No sampler**: no own sounds on pads, no saved kits (doors, above). A
  song can never carry samples on the web (it cannot be opened from a
  file), so every hit plays the kit's synthesized pad.
- **No MIDI channel 10 pads**: the desktop's MIDI policy plays channel 10
  as pads (`midi_host.rs`); the web host plays every MIDI channel as keys
  (unchanged). Lifting that policy into shared code is the next step if
  wanted.
- ~~No drums strip~~: the Mixer is on the web now, with the Drums strip
  (WEB-MIXER.md).
- **A kit change allocates on the audio thread** (above).
- **Hits are seen a message later**: the engine posts them to the page
  after the quantum they were due in; the desktop publishes them from its
  control thread. The pads and steps light within a quantum or two
  (3–6 ms) of the same moment.

## Not done / not seen

No browser was opened. What to check on the play build
(`$NOTE_SCRATCH/tmp-ui-build/play-build-next/site`, served on port
8081); (sound) marks a step that plays sound:

1. The rail shows the Drums key; it opens the Drums panel docked; the
   console has no error.
2. Tap a pad (sound): the Basement kit sounds at once; the pad lights; the
   scene pulses.
3. Paint a kick and a hat on the grid, press Play (sound): the groove plays
   in time with the transport; the steps light as they play; the Tracks
   band's Drums lane shows the pattern bar by bar.
4. With the click on (sound): the metronome sits on the kick; change the
   tempo while it plays: both follow.
5. Choose Tight, Boom, Dust in the kit picker while it plays (sound): the
   kit changes (one tiny glitch at the change is possible: above).
6. Hold Fill (sound): the fill plays while held.
7. ● record, then tap pads (sound): they are written where they were
   played; ⌘Z takes the pass's pads back in one step.
8. A row's Menu → Load a sound…, and the kit Menu → Save kit as…: each
   opens "NOTE on the web"; no error in the console. Drop a file on the
   grid: the plate opens, the browser does not navigate away.
9. A four-track song with drums: watch `levels().relief`; the drums never
   drop out even when relief engages.
