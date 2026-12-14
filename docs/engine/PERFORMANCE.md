# How fast the engine is, in a musician's terms

## How to run

```text
npm run bench:engine -- --build --quick        # build the measuring tools, then a short run (about ten minutes)
npm run bench:engine                           # the full baseline (about two and a half hours; leave the Mac alone)
npm run bench:engine -- --only=browser --out=<the full run's folder>   # add the real-browser figures (starts the test Chrome once)
npm run bench:engine -- --compare --a-bin=<callback_cost> --b-bin=<callback_cost> --a-wasm=<engine.wasm> --b-wasm=<engine.wasm>
npm run bench:engine -- --compare --a-rev=70927e99 --b-rev=HEAD   # builds each commit's engine first, then compares
npm run bench:engine -- --report=<out dir>     # print a finished run's report again
```

- One script, `scripts/bench-engine.mjs`, drives the existing tools: the desktop engine's paced callback runs
  (`rust/native-audio/examples/callback_cost.rs`), the web engine in Node (`tests/web/engine-speed.mjs`), the default
  output device's own figures (`rust/native-audio/examples/device_latency.rs`: read-only property queries, no stream
  opened) and, only with `--only=browser` or `--browser`, the web engine in a real AudioWorklet
  (`tests/web/engine-stress.mjs`: the headless, muted test Chrome).
- Nothing plays and no window opens. `callback_cost` renders into memory (`Renderer::new`, no device); the web runs
  are Node; the browser run is headless and muted.
- `--build` builds `callback_cost`, `device_latency`, the interface core and the web engine into `CARGO_TARGET_DIR`
  (default `$NOTE_SCRATCH/note-rust/perf` when that volume is mounted; never a target on the T7). Without
  `--build` it uses what is there.
- Every figure is three runs (one for the 512 and 1024 buffers, which nothing comes near) and the report gives the
  median. The 1-minute load average is recorded around each run; a run that ends over 4 is flagged, taken again after
  waiting, and stays flagged if still loaded (`--max-load=`). Songs, keys, seeds and durations are fixed in the tools.
  `--quick`: Piano and Electric piano only, 128 and 256 frames, one run each, the web at full speed only.
- Output: `report.md` and `baseline.json` in `--out` (default `$NOTE_SCRATCH/tmp-perf/bench-<time>`). `--only=`
  into an existing folder adds to its `baseline.json`.
- `--compare`: two builds alternated, unpaced and back to back (steadier than paced runs for telling two builds
  apart: docs/engine/BUDGET.md), three rounds each (`--rounds=`), the median of the rounds: the desktop's mean ms per
  callback on five songs, the web's median ms per quantum on four cases. It prints a side-by-side table with the change
  and writes `compare.json`. `--a-rev`/`--b-rev` export each commit's `rust/` with `git archive` into
  `$NOTE_SCRATCH/tmp-perf/rev-<sha>` and build there (target `$NOTE_SCRATCH/note-rust/perf-rev`); a commit
  older than 70927e99 has only `callback_cost`'s old songs, which the comparison uses. The web comparison runs this
  checkout's page code with both engines, so it holds only while the session protocol between them is unchanged.
  Unpaced tells you which build is cheaper; only the paced full run tells you whether anything crackles.

## The baseline: 24 November 2026, commit 70927e99 (engine code identical to 06a804d6), Apple M4 Pro

Raw figures: `$NOTE_SCRATCH/tmp-perf/baseline/` (`baseline.json`, `report.md`, the run's log
`$NOTE_SCRATCH/tmp-perf/baseline.log`). Load average 0.8-4.1 during the runs: one run ended at 4.1 and was taken
again; none stayed flagged.

"Buffer" is the app's Settings → Audio choice: 128, 256 (the default), 512 or 1024 frames at 48 kHz, which is 2.7,
5.3, 10.7 and 21.3 ms. The engine has to finish each buffer's sound in that time; if it does not, you hear a crackle
(a "late callback"). 64 (1.3 ms) is not offered by the app; it was measured to show where the floor is.

### In one table

| Question | Desktop app, 128 buffer (2.7 ms) | Desktop app, 256 buffer (5.3 ms, the default) | Website (Chrome) |
|---|---|---|---|
| How many voices one instrument holds before it crackles | All 96 the engine allows, for 8 of the 10 instruments. Clav: about 88. Waves: about 80 (at every buffer) | The same | Strings 88, Piano and Analog synth 72, Organ 56, Electric piano 48, Bells, Waves and Phase 77 40, Clav 28; Bass all 96 |
| The same on an older, half-as-fast computer (simulated) | not measured (no such simulation on the desktop) | | 12 to 40 voices: Clav 12, most 20-28, Bass and Strings 40 |
| Four busy tracks of one instrument | All keep up except Waves, which crackles about 1,200 times a minute | All keep up except Waves (about 650 a minute) | All keep up at full speed except Waves (84 % of quanta late), Clav (6 %) and Phase 77 (4 %) |
| An ordinary song (four tracks and drums, a phaser and tape glue) | Uses 38 % of the time, 46 % at its busiest moments: **54 % left over**. You can still hold 32 more Electric piano keys on top (84 voices) and it keeps up | The same | Uses 53 %, at its busiest 69 %: about 30 % left over. On a half-as-fast computer it does not keep up (64 % of quanta late) |
| The worst case (four dense Pianos, drums, every effects rack full, an eight-key pedal chord) | 51 % typical, **85 % at its busiest: about 15 % left**. 32 more Piano keys on top still keep up, but at 96 % in the busiest moments: that is the edge | 50 % typical, 82 % busiest: about 18 % left; 32 more keys at 92 % | 47 % typical, 92 % busiest (no effects racks on the web) |
| Crackles per minute (a minute of each song) | ordinary 0, worst 0 | ordinary 0, worst 0 | ordinary 0, worst 0 (Node); in the real browser no device callback was late in any heavy run |
| Nothing playing | 12 % just after start-up, 4 % half a minute later | 17 %, then 4 % | 0.37 ms a quantum (14 %), then 0.09 ms (3 %) |
| Key to sound (Piano, the Mac's own speakers) | **about 46 ms** | **about 50 ms** | about 50 ms |

### Key to sound, stage by stage (desktop, 256 buffer, the Piano, the MacBook Pro's speakers)

| Stage | Time | How we know |
|---|---|---|
| Your key in the app's window reaches the engine's control thread (web view, Tauri's message) | about 1 ms? | **unknown**: not timed (needs the app running). The JavaScript side sends at once; a second note waits for the first one's reply |
| The control thread picks it up (it wakes every 2 ms) | 0-2 ms | computed from the code (`native-window/src/session.rs`: a 2 ms sleep per turn) |
| The engine's deliberate lead (so a late control thread never makes a note late) | 12 ms | code (`control::start_lead`: 12 ms at 64-256, 17.3 ms at 512, 28 ms at 1024) |
| The mixer's look-ahead and the instrument's own chain and attack | 11-18 ms (Piano 11, Organ, Clav, Bass, Synth 15, Electric piano 17) | **measured** (`callback_cost keys`): key to first sample in the engine's output is 22.9 ms for the Piano, 23.4-29.3 for the others, lead included. Strings and Waves start as soon but swell: -40 dBFS after 70-80 ms, by design |
| Waiting for that sound's buffer to reach the speaker | 5.3-10.7 ms (1 to 2 buffers; 2.7-5.3 at 128) | computed: the engine renders a buffer ahead of what is playing; a key lands somewhere in the current one |
| The Mac's output: safety offset, device latency, stream latency | 1.0 + 1.25 + 14.4 = 16.6 ms | **reported by the device** (`device_latency`, built-in speakers; the 14.4 ms is the speakers' own processing). Headphones, USB or Bluetooth report other figures: not read |
| **Total** | **about 46-53 ms, typically 50 ms** (46 ms at 128) | Of it, 12 ms is the deliberate lead and 14 ms the speakers' own processing |

A MIDI keyboard skips the window: CoreMIDI hands the bytes to the control thread, which reads them after the window's
commands in the same 2 ms turn. Inside the engine the MIDI path measured exactly the same as a computer key (every
instrument, every key). The keyboard's own scan and CoreMIDI's delivery are not measured.

On the website (Chrome): the key goes from the page to the audio thread as a message and is played at the start of
the next 128-frame block the browser asks for; Chrome asks in pairs (256 frames, 5.3 ms) so that is 0-5.3 ms. Then a
2 ms lead (`WEB_LIVE_LEAD_SECONDS`) and the same look-ahead and attack: 16.8 ms measured for the Piano to its first
sample. Then Chrome's own figures: base latency 5.3 ms and output latency 24.0 ms (reported by the headless test
Chrome on this Mac). About 1 + 2.7 + 17 + 5.3 + 24 = **50 ms**. The web's lead is 10 ms shorter, but the browser's
output path is about that much longer.

### What the numbers mean when you play

- **On this Mac the engine almost never runs out of time before it runs out of voices.** Most instruments can sound
  all 96 voices the engine allows (the oldest notes are cut after that) with a third or more of the time to spare. The
  exceptions are the Clav (crackles past about 88 voices at 128-512) and Waves (past about 80 voices at every buffer:
  at that point Waves needs more than the whole computer core, so a bigger buffer does not help).
- **Four busy Waves tracks crackle at every buffer** (dense chords on four tracks: 86-88 % of the time typical, over
  100 % in the busy moments). Every other instrument, four tracks deep, keeps up at 128 and above. Four busy Piano tracks
  crackle only at 64, which the app does not offer.
- **The ordinary song has about half the time spare.** The worst case has about a sixth spare at its busiest moments,
  and adding 32 more Piano keys on top brings it to the edge (92-96 %; a single late callback in two of the six runs,
  never two in a row).
- **A buffer bigger than 128 buys almost nothing on this Mac** except for the Waves case; the default 256 is safe for
  everything else. 128 is safe too; 64 is not (the worst case and four busy Pianos crackle).
- **The website is the tight one.** In Chrome on this Mac it carries ordinary songs, but a big chord struck at once
  (24 keys of Electric piano, 16 of Clav) makes the moment of the strike late; the browser's two-block callbacks absorbed
  every one of those in the real-browser run (no late device callback). On a computer half as fast the website cannot
  play the ordinary song without cutting notes (its overload relief, `src/web/relief.js`, then shortens tails; it was
  off for these figures to show the engine's own limit).
- **Key to sound is about 50 ms** on the Mac's own speakers. That is noticeable when playing fast. The largest parts are
  the engine's deliberate 12 ms lead, the speakers' own 14 ms, the mixer's look-ahead and the buffer.

## The detail

### Desktop: how many voices before it crackles

`callback_cost chords <instrument>` (paced as the app runs: a real-time thread in an audio workgroup with the
callback's deadline, as docs/engine/BUDGET.md): one instrument on one track; every 2 s the song lets go of its chord
and strikes a bigger one (4, 8, 12, 16, 24, 32, 40, 48, 56, 64 keys, spread over the keyboard), each held; the last
chord's release tails ring under the next, as when you change chords. "Voices" counts every sound the engine is
making, tails included. A step "crackles" when 2 or more of its callbacks miss their deadline (one stray is
forgiven); the run stops after two crackling steps. Song notes, not the player's keys: one player can hold at most 32
keys (the player's note bus, `NoteBus::new(32)`); the engine sounds at most 96 voices in all (`VOICES`).

The figure is the biggest chord that kept up, and how many voices were sounding then; "all 96" means it never
crackled; the percentage is the busiest 0.1 % of callbacks with all 96 voices sounding.

| Instrument | 64 (1.3 ms) | 128 (2.7 ms) | 256 (5.3 ms) | 512 (10.7 ms) | 1024 (21.3 ms) |
|---|---|---|---|---|---|
| Piano | 48 keys, 96 voices (crackles at 56) | all 96, 89 % | all 96, 98 % | all 96 | all 96 |
| Electric piano | all 96, 84 % | all 96, 84 % | all 96, 83 % | all 96 | all 96 |
| Organ | all 96, 86 % | all 96, 83 % | all 96, 83 % | all 96 | all 96 |
| Clav | 40 keys, 80 voices | 48 keys, 88 voices | 48 keys, 88 voices | 48 keys, 88 voices | all 96 (one run) |
| Bells | all 96, 76 % | all 96, 78 % | all 96, 84 % | all 96 | all 96 |
| Waves | 32-40 keys, 72-80 voices | 40 keys, 80 voices | 40 keys, 80 voices | 40 keys, 80 voices | 40 keys, 80 voices |
| Bass | all 96, 47 % | all 96, 47 % | all 96, 53 % | all 96 | all 96 |
| Analog synth | all 96, 86 % | all 96, 85 % | all 96, 86 % | all 96 | all 96 |
| Strings | all 96, 67 % | all 96, 67 % | all 96, 66 % | all 96 | all 96 |
| Phase 77 | all 96, 91 % | all 96, 90 % | all 96, 91 % | all 96 | all 96 |
| Drums (all 12 of the kit's sounds on every sixteenth at 120 bpm, 96 hits a second) | 30 voices, 19 % | 29 voices, 16 % | 24 voices, 23 % | 40 % | 40 % |

The Piano at 256 reaches 98 % in its busiest moments with 96 voices (the strike of a 56-key chord): it did not crackle
in three runs, but it has nothing to spare there.

### Desktop: four busy tracks of each instrument

`callback_cost pianos 4 <instrument>` with `PATTERN=dense`: four tracks of one instrument, six-note chords on every
beat at 100 bpm, each held almost to the next, every track in its own register (48-80 voices). Share of the deadline:
typical / busiest 0.1 % / worst; then late callbacks a minute.

| Four tracks of | 64 (1.3 ms) | 128 (2.7 ms) | 256 (5.3 ms) | 512 (10.7 ms) | 1024 (21.3 ms) |
|---|---|---|---|---|---|
| Piano | 35 / 98 / 103 %, 27 | 36 / 72 / 76 %, 0 | 35 / 65 / 71 %, 0 | 32 / 64 / 68 %, 0 | 31 / 59 / 59 %, 0 |
| Electric piano | 61 / 72 / 74 %, 0 | 61 / 72 / 76 %, 0 | 61 / 70 / 71 %, 0 | 61 / 69 / 69 %, 0 | 61 / 68 / 74 %, 0 |
| Organ | 40 / 59 / 60 %, 0 | 38 / 56 / 57 %, 0 | 38 / 56 / 56 %, 0 | 36 / 56 / 56 %, 0 | 36 / 55 / 56 %, 0 |
| Clav | 39 / 66 / 69 %, 0 | 38 / 64 / 65 %, 0 | 38 / 65 / 66 %, 0 | 35 / 62 / 62 %, 0 | 36 / 63 / 63 %, 0 |
| Bells | 38 / 57 / 60 %, 0 | 38 / 55 / 56 %, 0 | 37 / 56 / 57 %, 0 | 33 / 53 / 53 %, 0 | 33 / 53 / 53 %, 0 |
| **Waves** | 87 / 116 / 124 %, **2,378** | 86 / 106 / 107 %, **1,156** | 88 / 107 / 107 %, **654** | 86 / 106 / 106 %, **283** | 87 / 105 / 105 %, **125** |
| Bass | 36 / 45 / 49 %, 0 | 37 / 46 / 47 %, 0 | 37 / 46 / 47 %, 0 | 37 / 46 / 46 %, 0 | 37 / 47 / 47 %, 0 |
| Analog synth | 52 / 66 / 76 %, 0 | 51 / 56 / 63 %, 0 | 51 / 55 / 60 %, 0 | 50 / 55 / 66 %, 0 | 50 / 54 / 54 %, 0 |
| Strings | 46 / 59 / 61 %, 0 | 43 / 57 / 58 %, 0 | 43 / 56 / 57 %, 0 | 43 / 56 / 56 %, 0 | 43 / 55 / 56 %, 0 |
| Phase 77 | 58 / 69 / 73 %, 0 | 57 / 69 / 71 %, 0 | 57 / 68 / 68 %, 0 | 56 / 67 / 68 %, 0 | 57 / 67 / 67 %, 0 |
| Drums alone (kick, hat, snare) | 9 / 13 / 16 %, 0 | 8 / 11 / 13 %, 0 | 10 / 15 / 16 %, 0 | 27 / 37 / 40 %, 0 | 31 / 39 / 39 %, 0 |

**Why a light load reads higher at 512 and 1024** (the drums: 10 % at 256, 31 % at 1024): with an audio workgroup the
Mac runs the core only as fast as the deadline needs, so with plenty of time it slows the core down and the same work
takes a bigger share. A share at a light load is therefore not "how much more fits"; the chord ramps above are the
honest test of that, and they show more fits than the shares suggest.

### Desktop: songs

Typical / busiest 0.1 % / worst share of the deadline; late callbacks a minute. Each 15 s, three runs (one at 512 and
1024).

| Song | 64 | 128 | 256 | 512 | 1024 |
|---|---|---|---|---|---|
| Ordinary: `band` with `RACKS=typical` (Electric piano chords, Strings, a Bass line, an Analog synth line, the kit at 100 bpm; a phaser on track 1, tape glue on the master; about 40 voices) | 37 / 47 / 50 %, 0 | 38 / 46 / 47 %, 0 | 38 / 46 / 47 %, 0 | 37 / 47 / 47 %, 0 | 36 / 46 / 47 %, 0 |
| Worst: `pianos 4 stock` dense, `DRUMS=1 RACKS=max CHORD=1` (four dense Piano tracks, the drums, every rack filled with the dearest units, the player's eight-key pedal chord C3 E3 G3 B3 D4 E4 G4 B4 struck again every 2 s; about 87 voices) | 52 / 96 / 107 %, 26 | 51 / 85 / 86 %, 0 | 50 / 82 / 86 %, 0 | 52 / 83 / 85 %, 0 | 52 / 72 / 72 %, 0 |
| Ordinary, after 30 s (`SKIP=30`) | | 37 / 45 / 50 %, 0 | 38 / 45 / 46 %, 0 | | |
| Worst, after 30 s | | 50 / 84 / 85 %, 0 | 51 / 83 / 86 %, 0 | | |
| BUDGET.md's four Pianos, repeated chords | | 44 / 84 / 85 %, 0 | 44 / 81 / 82 %, 0 | | |
| BUDGET.md's band, every rack full | | 47 / 58 / 61 %, 0 | 47 / 56 / 59 %, 0 | | |

A minute of each (61 s runs) at 128 and at 256: **0 late callbacks** in all four. The ordinary song: 38 % typical, 46 %
busiest at both; the worst case: 51 % typical, 86-87 % busiest.

Headroom in voices (`RAMP=4,...,32` on top of the song: the player's chords on the armed track, growing every 2 s, up
to 32 keys, the most one player holds):

| Song | 128 | 256 |
|---|---|---|
| Ordinary + Electric piano chords | keeps up with all 32 more keys (84 voices sounding), busiest 88 % | the same, 88 % |
| Worst + Piano chords | keeps up with all 32 more keys (90 voices), busiest 96 %; a single late callback at 24 keys in two runs of three | keeps up, busiest 92 % |

So: the ordinary song has room for more than one player's worth of extra keys (at least 40 more voices of the Electric
piano); the worst case has room for the player's 32 keys, at the edge.

### Desktop: nothing playing, start-up, memory

`callback_cost idle`: the ten stock instruments installed, the Piano chosen, nothing playing.

| | 128 | 256 |
|---|---|---|
| Just started (the first 8 s) | 12 % typical, 15 % worst | 17 % typical, 20 % worst |
| After 35 s | 4 % typical, 6 % worst | 4 % typical, 5 % worst |

The start-up window (every fresh bus chain settles before it may rest: docs/web/WEB-SPEED.md section 4) costs about
8-12 % of the deadline for its first few seconds. Songs measured after 30 s read the same as from the start (the table
above), so it does not change the song figures.

Peak memory of the engine process in the worst case: 99 MB (`/usr/bin/time -l`). Allocation on the audio thread is
not measured here: the quick check's audio-thread tests already prove there is none.

### Desktop: what makes up the in-engine key time

`callback_cost keys`: each instrument alone, keys 48, 60 and 72, each after 0.25 s of its silence, through the computer
key path (`Host::positioned_on`) and the MIDI path (`MidiPlayer`, note-on bytes); ms from the key reaching the engine
to the first sample above the silence before it / to -40 dBFS. With the app's lead at each buffer (the test has no
device, so its lead was 12 ms; 512 and 1024 add 5.3 and 16 ms, `control::start_lead`). Key 48 is the only one struck
after true silence; the first-sound column uses it.

| Instrument | 64-256 | 512 | 1024 | web |
|---|---|---|---|---|
| Piano | 22.9 / 23.9 | 28.0 / 29.2 | 38.7 / 39.9 | 16.8 / 17.9 |
| Electric piano | 29.3 / 30.4 | 34.6 / 35.7 | 45.3 / 46.4 | 19.5 / 20.4 |
| Organ | 27.4 / 27.6 | 32.8 / 32.9 | 43.4 / 43.6 | 17.5 / 17.6 |
| Clav | 26.9 / 27.6 | 32.3 / 32.9 | 42.8 / 43.6 | 16.8 / 17.6 |
| Bells | 23.4 / 24.8 | 28.7 / 30.1 | 39.4 / 41.1 | 17.4 / 18.8 |
| Waves | 23.9 / 67-73 | 29.2 / 74.6 | 39.9 / 82.9 | 17.9 / 61.0 |
| Bass | 26.9 / 27.6 | 32.2 / 32.9 | 42.9 / 43.6 | 16.9 / 17.6 |
| Analog synth | 27.5 / 28.4 | 32.9 / 33.8 | 43.5 / 44.4 | 17.5 / 18.4 |
| Strings | 24.9 / 73-78 | 30.2 / 78.6 | 40.9 / 90.8 | 18.8 / 71.2 |
| Phase 77 | 26.1 / 29.6 | 31.5 / 35.0 | 42.2 / 45.6 | 20.1 / 23.6 |

The MIDI path gave the same figures to the sample. The web's are the production session in Node (`engine-speed.mjs
--keys`), timed from the block the key was applied in; its lead is 2 ms.

The output device (`device_latency`, read-only): MacBook Pro Speakers (built-in), 48 kHz, its I/O buffer at the time
512 frames (left by whatever last used it; the app sets its own), allowed 15-4096; device latency 60 frames (1.25 ms),
safety offset 48 frames (1.0 ms), stream latency 690 frames (14.4 ms).

### Web (the engine WebAssembly in Node)

`tests/web/engine-speed.mjs`, the play build's engine (feature desktop, profile web, simd128), the production session
code, 128-frame quanta (2.67 ms each). Measured after 30 s (past the start-up window) unless said. Relief off: the
engine's own limit. "Half speed": every cost doubled, a simulation of a computer half as fast (an older laptop), not a
real one.

Voices before it crackles (the same chord ramp as the desktop's, the notes sent 0.1 s ahead as the song control sends
them; crackles = 2 or more quanta late in a step):

| Instrument | Full speed | Half speed | Four busy tracks, full speed: typical ms, quanta late | Half speed |
|---|---|---|---|---|
| Piano | 40 keys, 72 voices | 16 keys, 28 voices | 1.01 ms, 0 % | 2.03 ms, 8 % |
| Electric piano | 24 keys, 48 voices | 12 keys, 24 voices | 2.29 ms, 0.3 % | 4.60 ms, 100 % |
| Organ | 32 keys, 56 voices | 12 keys, 20 voices | 1.21 ms, 0 % | 2.42 ms, 6 % |
| Clav | 16 keys, 28 voices | 8 keys, 12 voices | 1.69 ms, 6 % | 3.36 ms, 100 % |
| Bells | 24 keys, 40 voices | 12 keys, 20 voices | 1.38 ms, 0 % | 2.75 ms, 72 % |
| Waves | 24 keys, 40 voices | 12 keys, 20 voices | 3.00 ms, 84 % | 5.98 ms, 100 % |
| Bass | all 96 | 24 keys, 40 voices | 1.08 ms, 0 % | 2.17 ms, 3 % |
| Analog synth | 40 keys, 72 voices | 16 keys, 28 voices | 1.56 ms, 0 % | 3.13 ms, 60 % |
| Strings | 56 keys, 88 voices | 24 keys, 40 voices | 1.49 ms, 0 % | 2.99 ms, 96 % |
| Phase 77 | 24 keys, 40 voices | 12 keys, 20 voices | 2.34 ms, 4 % | 4.67 ms, 100 % |

What breaks first on the web is usually the moment a big chord is struck (every voice built in one quantum), not the
held chord: the typical quantum in the failing step is well under budget (the Electric piano's 1.1 ms against 2.67).

| Case (ms per quantum) | Full speed: typical / busiest 0.1 %, quanta late a minute | Half speed |
|---|---|---|
| Nothing playing, the first 2 s | 0.37 / 0.57, 0 | 0.74 / 1.16, 0 |
| Nothing playing, after 30 s | 0.09 / 0.14, 0 | 0.18 / 0.27, 0 |
| Ordinary song (the desktop's `band`, no effects racks), from the start | 1.49 / 2.01, 0 | 2.99 / 3.97, about 18,000 (80 % of quanta) |
| Ordinary song after 30 s | 1.41 / 1.84, 0 | 2.83 / 3.70, about 14,000 (64 %) |
| Worst case (four dense Pianos, drums, the pedal chord; no racks) | 1.25 / 2.46, 0 | 2.49 / 4.95, about 6,900 (31 %) |
| Drums alone | 0.21 / 0.27, 0 | 0.42 / 0.54, 0 |

### Web in a real browser

`tests/web/engine-stress.mjs` (headless, muted test Chrome on this Mac, `latencyHint: 'interactive'`, 15 s per
instrument: ten-note pedal chords piling up to the caps, relief on as the website runs). Chrome asked for 256 frames
per device callback (two quanta), at 48 kHz; base latency 5.3 ms, output latency 24.0 ms.

| Instrument | Voices | Quantum: typical / 99 % / worst ms | Quanta late | Device callbacks late | Half speed: device callbacks late |
|---|---|---|---|---|---|
| Piano | 56 | 1.17 / 1.59 / 1.90 | 0 | 0 | 11 % |
| Electric piano | 55 | 2.16 / 2.71 / 2.89 | 1.5 % | 0 | 100 % |
| Organ | 32 | 1.63 / 2.13 / 2.33 | 0 | 0 | 91 % |
| Clav | 39 | 2.30 / 3.05 / 3.33 | 16 % | 0 | 99 % |
| Bells | 42 | 1.96 / 2.50 / 4.47 | 0.04 % | 0 | 97 % |
| Waves | 45 | 2.25 / 2.78 / 2.94 | 3 % | 0 | 100 % |
| Bass | 52 | 1.14 / 1.40 / 1.46 | 0 | 0 | 11 % |
| Analog synth | 42 | 1.68 / 2.06 / 2.25 | 0 | 0 | 95 % |
| Strings | 52 | 1.81 / 2.18 / 2.25 | 0 | 0 | 98 % |
| Phase 77 | 43 | 2.05 / 2.52 / 2.70 | 0.07 % | 0 | 100 % |

Chrome's real figures follow Node's: a quantum over 2.67 ms happens, but its partner in the same device callback is
cheap enough that the callback is on time. On a half-speed machine nearly every callback is late under this heavy
playing except on the Piano and Bass.

## Against the earlier documents

- BUDGET.md's four Pianos, repeated: then 87.0 % worst at 128 and 81.5 % at 256; now 85 % and 82 %. The same.
- BUDGET.md's band with every rack full: then 72.4 % worst at 128 and 65.2 % at 256; now 61 % and 59 %. Cheaper since
  (the resting chains and later passes).
- BUDGET.md measured each instrument on one track; nobody had measured four busy tracks of Waves. They do not keep up at
  any buffer on this Mac.
- WEB-SPEED.md section 4 estimated about 55 voices of the Electric piano on the web before relief; the ramp breaks at
  48 voices, at the strike of a 24-key chord. Its half-speed estimate (about 25 voices of the expensive instruments)
  matches (20-24).
- The desktop's in-engine key time is 10 ms longer than the web's for most instruments (the 12 ms lead against 2 ms),
  but only 6 ms longer for the Piano and Bells: on the desktop those two reach the output about 4 ms sooner than the
  rest, on the web they do not. Not explained here (no engine change in this pass).

## What we could not measure

- **The real time from a key to your ear.** That needs a microphone (or a cable from the output back into an input)
  hearing the key and the sound together. Nothing here records or plays, so the 50 ms is the engine's measured part
  plus the code's and the device's stated parts, not a stopwatch reading.
- **The trip from the app's window to the engine.** It goes through the web view and Tauri's messaging; timing it
  needs the app running, which this pass must not do. The JavaScript side's own wait is tested elsewhere
  (`tests/desktop-note-latency.mjs`); the 1 ms here is a guess.
- **A real MIDI keyboard.** Its scan time and CoreMIDI's delivery are hardware's. The MIDI bytes went into the same code
  the native MIDI input calls (`MidiPlayer`), not through a cable.
- **Headphones and interfaces.** Only the current default output (the built-in speakers) was read. Wired headphones,
  USB and Thunderbolt interfaces, AirPlay and HDMI report their own latency; Bluetooth headphones typically add
  100-250 ms, more than everything else together.
- **CoreAudio's own I/O thread.** The desktop figures run on a thread set up as CoreAudio's (the real-time policy and
  an audio workgroup with the callback's deadline), not on CoreAudio's thread inside the app, which also carries the
  input and the meters.
- **Other machines.** Every number is this M4 Pro. No older Mac (Intel, or an early M1 on battery) was available;
  "half speed" on the web doubles every measured cost, a simulation, and the desktop has no such simulation.
- **Safari and Firefox.** The real-browser run is Chrome's. Safari runs WebAssembly and audio worklets differently and is
  what many Mac users would open the website in.
- **Long sessions and heat.** Runs are 2-61 s. A laptop that has worked hard for an hour may slow its cores; that was
  not tested.
- **The picture.** The scenes draw on the same computer and were not running; on a slow machine the picture and the
  sound compete (WEB-SPEED.md section 8).
- **Another session measured at the same time.** From about 03:20 another session ran its own `callback_cost` builds
  in `$NOTE_SCRATCH/tmp-perf/prove`; it overlapped the second half of the web runs and the browser run (the
  desktop runs were finished). The web's three runs agree to within 0.03 ms before and after it started, so it did not
  move them.

## Before and after (2026-11-24)

Branch `perf/prove` against the baseline above (70927e99). Every change keeps every sample the same: the 152 shipped
sounds (`node scripts/sound-hashes.mjs`) and 26 `callback_cost HASH=1` songs (every stock instrument alone, the band
at 97, 128, 256 and 512 frames, racks max, full and typical, meters and spectrum on, four Pianos in three patterns,
library pianos, the drums, the worst case with a live chord) are identical. Only live keys sound earlier.

In plain words:

- **Four busy Waves tracks no longer crackle at 256 or 1024.** At the default 256 buffer they went from about 650
  crackles a minute to none (88 % of the time typical, 107 % at the busiest moments → 79 % and 97 %); at 1024 from
  about 136 a minute to none; at 128 from about 1,200 a minute to about 5. Waves holds about 80 voices before it
  crackles instead of 72 in tonight's runs (one run each; the baseline's own runs read 80 before, so call it the same
  or slightly better). The cause was a `pow` the swept filter recomputed every sample for a value that never changes.
- **Key to sound is about 6 ms shorter at 256 and about 8 ms shorter at 128.** A live key used to wait a fixed 12 ms
  before it sounded; it now waits one buffer plus 2 ms (7.3 ms at 256, 4.7 ms at 128; 512 and 1024 unchanged), and
  the control thread wakes the moment a key arrives instead of finishing a 2 ms nap first (about 1 ms on average).
  The Piano's first sample inside the engine: 23.6 → 19.0 ms at 256, 23.6 → 16.3 ms at 128. With the parts the
  baseline adds on top, key to the Mac's speakers is about **44 ms at 256 (was 50) and 38 ms at 128 (was 46)**.
- **Notes still never start late:** no late start in any stress run with the shorter lead (the worst-case song plus
  the player's chords ramping to 32 keys, at 128 and 256, and a minute at 128).
- **Everything else costs what it did.** The ordinary song, the worst case, four Pianos and the Electric piano are
  within ±1 % (the benchmark's compare below). The website's Waves is 3 % cheaper and still too heavy at four busy
  tracks.

### What changed (kept, one commit each)

| Change | Commit | Gain | Proof it sounds the same |
|---|---|---|---|
| A swept lowpass remembers its Q term (`10^(q/20)`) instead of `libm::pow` every frame | fa0e2785 | Four dense Waves tracks, unpaced mean per callback 4.64-4.70 → 4.22-4.26 ms (-9 %, eight alternations, spread ±0.5 %); paced table below | `a_remembered_lowpass_q_is_the_lowpass_bit_for_bit`, hashes |
| Drift settle: the pitch walk at note-on jumps its xorshift seed by table, eleven sources as independent lanes | c52e3991 | Per note-on: Waves 34.8 → 15.8 µs, Analog synth 22.7 → 10.7 µs, a 0.01 Hz library drift 308 → 150 µs. Not visible in any callback figure (it is not why Waves is heavy) | `the_drift_settle_is_the_walk_bit_for_bit`, hashes |
| Control thread wakes on a command or MIDI packet; full snapshot built only when published (60 Hz) | 3aae5d34 | A command's wait for its turn: mean 1.12 → 0.06 ms, worst 3.07 → 0.08 ms (turn work 50 µs); a turn's snapshot 30 µs (worst 0.2-0.7 ms) → 0.2 µs | control thread only; native-window tests |
| Live keys, pads and auditions keep `live_lead`: one callback + (callback - 256 frames) + 2 ms, never more than before | 46e3e237 | Lead 12 → 4.67 ms at 128, 12 → 7.33 ms at 256; 512 and 1024 unchanged | offline renders and `callback_cost` keep 12 ms (no callback size), hashes identical; late starts 0 |

The live lead's hold-up: from the clock read to the start queued, measured in the worst-case song (four dense Pianos,
drums, every rack full, an eight-key pedal chord, the player's chords ramping to 32 keys): 28-35 µs on average, 129 µs
at worst over 216-240 keys a run. `LIVE_HOLD_SECONDS` is 2 ms, about 15 times that. The one whole callback covers the
race the lead exists for: the clock read just before a callback takes its commands and the start queued just after.
Song notes built ahead, the metronome and offline renders keep the 12 ms (`start_lead`). `callback_cost` takes
`LIVE_LEAD=1` to publish the callback size as the device does, and now reports late starts.

### Detail

Paced, real-time thread, audio workgroup (typical / busiest 0.1 % / worst share of the deadline; crackles a minute):

| Four dense Waves tracks | 70927e99 | perf/prove |
|---|---|---|
| 128 frames | 88 / 108 / 108 %, 1,200 | 79 / 97 / 100 %, 5.5 |
| 256 frames | 88 / 107 / 107 %, 654 | 79 / 97 / 97 %, 0 |
| 1024 frames | 88 / 107 / 107 %, 136 | 79 / 95 / 95 %, 0 |
| Waves chords ramp, voices before it crackles (128 and 256; one run each) | 72 (the baseline's runs: 80) | 80 |

The benchmark's compare (`npm run bench:engine -- --compare`, unpaced, three alternations, median; lower is faster):

| engine | case | 70927e99 | perf/prove | change |
|---|---|---|---|---|
| desktop | band, 256 (ms per callback) | 1.732 | 1.738 | +0.4 % |
| desktop | band racks max, 256 | 2.558 | 2.566 | +0.3 % |
| desktop | four Pianos repeated, 128 | 1.258 | 1.261 | +0.3 % |
| desktop | four Pianos dense, 256 | 1.703 | 1.699 | -0.3 % |
| desktop | Electric piano dense, 256 | 1.150 | 1.140 | -0.9 % |
| desktop | four dense Waves, 256 (by hand, same method) | 4.64-4.69 | 4.22 | -9 % |
| web (Node) | dense:mix (ms per quantum) | 1.837 | 1.841 | +0.2 % |
| web (Node) | idle:mix | 0.094 | 0.094 | -0.5 % |
| web (Node) | held32:electric-piano | 1.162 | 1.164 | +0.2 % |
| web (Node) | held16:piano | 0.281 | 0.282 | +0.6 % |
| web (Node) | four dense Waves (`pianos4:waves`, by hand) | 2.97-2.99 (84 % of quanta over) | 2.88 (84 % over) | -3 % |

Noise: alternated runs of one build agree within about ±0.5 %, but unpaced band runs fall into two groups (near 1.72
and near 1.79 ms) in either build, so a band difference under 4 % is not a result.

Key to first sample inside the engine (median of keys 48, 60, 72, computer keys; the run's 12 ms lead replaced by the
app's lead at that buffer, as the benchmark does):

| Instrument | 128 before → after | 256 before → after | 512 | 1024 |
|---|---|---|---|---|
| Piano | 23.6 → 16.3 ms | 23.6 → 19.0 ms | 29.0 (same) | 39.6 (same) |
| Organ | 27.4 → 20.1 ms | 27.4 → 22.8 ms | 32.8 (same) | 43.4 (same) |
| Electric piano | 30.2 → 22.9 ms | 30.2 → 25.6 ms | 35.6 (same) | 46.2 (same) |

### Tried and dropped

- **Whole-program optimisation (LTO) for the desktop build.** Bit-identical (all 26 hash songs), but not faster:
  `lto = "fat"`, `codegen-units = 1`: four Pianos -1.6 to -2.1 %, the Electric piano +2.8 %, band and band racks max
  ±0.4 % (three alternations each, quiet machine); `lto = "thin"`: -0.0 to -0.7 % everywhere; `codegen-units = 1`
  without LTO: the same as thin. The web build's LTO is not why it was quick. Build cost: the fat build of
  `callback_cost` with all its dependencies 1 min 31 s (thin 27 s, codegen-units = 1 65 s). Left as it was.
- **Filling an oscillator's phase lanes lazily** (a pitch that moves every frame starts a new 128-frame phase block
  every frame and reads only one of its four lanes): bit-identical, but four dense Waves tracks +2.7 % slower (five
  alternations, both orders). Reverted.
- **Batching a chord's notes into one IPC call** (audit 4): not made. The gain is the web view's round trip, which can
  only be measured in the running app, and this pass may not open it. The design if wanted: a `desktop_notes` Tauri
  command taking the note lane's queued `on`/`off`/`drumHit` messages in order, applying `desktop_command`'s checks
  to each and answering one result per note; the page uses it only on the app's host (the web host has no such
  command), so the protocol's message types do not change.
- **The scope scan over the connected voices only** (audit 8: every frame walks all 96 voice slots): bit-identical
  (hashes), Electric piano dense -0.9 to -1.4 % (five alternations), but nothing playing +0.5 to +1.5 % where the
  scan does not even run: a code-layout shift of the same size as the gain. Not a result; reverted.
- **Silent strips resting (audit 9) and the web's 2 ms lead (audit 12):** not attempted tonight (Waves came first).

### Why Waves is still the heaviest, and what would change it

Profile of four dense Waves tracks after the change (`sample`, the callback thread's own time): the oscillators' phase
step 31 % (`Oscillator::next_with_increment`), the per-mode loop 25 % (`ModalVoice::sample`), the band-limited table
lookup 16 % (`WaveTable::sample`, its `log2f` band choice included), the voice's filter and chain 9 %, the detune
`exp2f` 6.5 %. A Waves voice is nine table oscillators whose pitch moves every sample (the drift glides every frame),
so every sample each one recomputes its detune (`exp2f`), its band (`log2f`), a new phase block and two
interpolated lookups. That is the sound's own arithmetic: nothing more can be removed bit for bit. Options that change
samples (for the owner's ears):

1. Move the drift's pitch at a control rate (every 16 frames, 0.33 ms, instead of every frame): the detune, band choice
   and phase block are then computed once in 16 frames. Estimated 25-35 % off Waves' voices. The pitch steps by a
   small fraction of a cent.
2. Leave out modes that are far below the others at their settings (the Glow sawtooth at 0.12·pad_x³ is about 0.002
   at the default Glow, 37 dB under the main saws): about 11 % per mode left out, a different sound when Glow is up.
3. The filter sweep's `powf` per frame from a remembered logarithm: about 2 %, differences at the last bit.

## Initial multicore renderer on the M4 Pro, November 24, 2026

Four Waves tracks each play a six-note chord every beat at 100 BPM, including the release tails of previous chords. The same note data drives both executables at 48 kHz. The serial reference is commit `dee5df44` and the multicore candidate is `99eb0b86`. Mac live playback renders independent voices in groups by track. With two or more eligible tracks the pool starts at eight eligible voices. A single track can share its own work once it reaches 32 eligible voices. Shared acoustic models, track effects, the mixer and final summation continue on the callback. Offline bounce and the browser retain their existing rendering paths. In the benchmark three helpers and the main callback joined the same macOS audio workgroup.

### Four Waves tracks

Each row lists median callback time and the 99.9th percentile as percentages of the real-time budget, followed by the number of missed deadlines. The first second is excluded. The executables ran one at a time for a minute per buffer, after builds and other tests finished. The order was multicore then reference at 128 frames and reference then multicore at 256 frames. These are paced, in-memory callback measurements on one Mac.

| Buffer / budget | Reference median / p99.9 / misses | Multicore median / p99.9 / misses | Measured callbacks per run |
| --- | --- | --- | --- |
| 128 frames / 2.67 ms | 80.1% / 98.7% / 11 | 36.9% / 42.4% / 0 | 22,125 |
| 256 frames / 5.33 ms | 80.8% / 102.6% / 58 | 36.2% / 41.1% / 0 | 11,063 |

### One Waves track

The song plays successively larger chords, changing every two seconds, with the previous notes still releasing. A step breaks up after two missed callbacks. The benchmark stops early after two such steps in a row, so the reference and multicore ramps can differ in duration.

- At 128 frames the reference ramp missed 68 of 7,126 callbacks and peaked at 96 simultaneous voices. The multicore ramp reached 96 and missed 0 of 7,875 callbacks. At its 99.9th percentile it used 42.0% of the callback budget.
- At 256 frames the reference ramp missed 36 of 3,564 callbacks and peaked at 96 simultaneous voices. The multicore ramp reached 96 and missed 0 of 3,938 callbacks. At its 99.9th percentile it used 45.2% of the callback budget.

The four-track band with drums, phaser and tape missed 0 of 2,063 callbacks at 256 frames. A single Electric piano on the 128-frame control missed 0 of 4,125 and issued 0 helper jobs.

Every tested seeded output hash matched the reference. The ten cases include a single Waves track reaching 96 voices, four Waves tracks, a band with drums and effects, and the one-track Electric piano and drums controls. The four-track Waves song matched across two complete loop cycles. The mixed band also matched with irregular 191- and 511-frame device pulls.

### Reproduce the measurements

Build the example with `cargo build --release --locked --manifest-path rust/native-audio/Cargo.toml --example callback_cost`. Run the following with the release example on your path. The JSON records missed deadlines and the jobs completed on helper threads. The paced run prints how many helpers joined the callback workgroup.

```sh
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-waves 60
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 SEGMENT=2 callback_cost chords note-waves 60
FRAMES=128 HASH=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-waves 5
```

For a seeded single-track sound comparison use `FRAMES=128 HASH=1 JSON=1 RAMP=48,64 SEGMENT=1.5 callback_cost chords note-waves 5`. Repeat at `FRAMES=256`. Set `TRACK_WORKERS=0` to retain serial rendering in the same binary. The two-buffer four-Waves workload is also part of `npm run bench:engine -- --compare`.

## Dynamic scheduling for instruments and mixer buses on macOS

The live renderer plans each block from the voices currently sounding, their estimated work, their shared state and the available audio workers. The same decision applies to built-in and user-installed definitions. Light passages can finish directly on the callback. The worker pool can split an expensive solo instrument and combine voices from different tracks. Shared clocks, drum choke events and piano restrikes keep their frame order. Voices sum in their original order. The mixer runs independent buses concurrently and observes sidechain dependencies. Native mix, stem and film-audio exports use the same scheduling logic, with ordinary-priority workers from a bounded offline pool. The browser currently renders serially.

The native regression enumerates the Sound menu from the instrument registry. For every entry it plays chords on two tracks of the same instrument, then dense repeated 40-note chords on a single track. It compares every stereo sample with the serial device callback and checks that helpers actually rendered voices on multicore hardware. Mixer jobs have separate counters. Other cases cover a player's custom instrument replaced while notes sound, a drum-only passage, and a four-track band with all 12 drum voices, two compressors keyed from the same track and a rack replaced during playback. It varies device pulls from 37 to 511 frames. The allocation check counts both allocations and frees while the callback or any of its helpers is rendering.

The release-mode callback matched the previous build’s serial PCM hashes in 23 workloads. These included each stock instrument on four tracks and under a dense solo chord, four user-library Pianos, a mixed song and the drum machine. All 23 used voice helpers and reported zero refused starts. A separate replay of the project’s November 7 piano performance reproduced its saved pad and knob positions over five loops. Both versions admitted all 260 notes and produced the same 54-second output hash, `921c60a62db95567`. The dynamic build used voice helpers even though this performance peaked at 11 sounding voices.

Packaged Mac build `5bc138006082efb9` rendered a song with Piano, Bells, Organ, Electric piano and the Basement drum kit through the MacBook Pro speaker device with monitoring muted. Seven helpers joined the audio device workgroup and executed 2,053 voice jobs and 2,725 mixer jobs. All 67 allocated voices retired. The device reported zero overruns, late starts and callback faults. The song reopened successfully.

The following command runs the native regression.

```sh
cargo test --locked --manifest-path rust/native-audio/Cargo.toml --test parallel_tracks -- --nocapture
```

The `callback_cost` release example reports voice work in `parallel_blocks` and `helper_track_jobs`. The corresponding mixer counters are `parallel_mix_blocks` and `helper_mix_jobs`. To compare deterministic renders, run the same command with and without `TRACK_WORKERS=0` and compare the printed output hash. An external reference executable can be used the same way.

```sh
FRAMES=128 HASH=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-bells 3
FRAMES=128 HASH=1 JSON=1 RAMP=48,48 SEGMENT=1.5 callback_cost chords note-piano 4.5
FRAMES=128 HASH=1 JSON=1 RAMP_DRUMS=1 RAMP=8,12 SEGMENT=1.5 callback_cost drums 4.5
```

### Matched Mac playback measurements

On the M4 Pro, the native callback harness compared the previous Mac engine (`99eb0b86`) and the dynamic engine (`af3fa5cd`). The same release-mode harness drove the same notes and recorded voice admission for both versions. Each run lasted 20 seconds at 48 kHz, with one second excluded from timing. The binaries ran one at a time and alternated order between workloads. The callback and workers joined a macOS audio workgroup. Percentages show the median and 99.9th percentile of the time available to fill one buffer.

| Song | Buffer | Previous median / p99.9 | Dynamic median / p99.9 | Missed buffers, previous / dynamic | Buffers per run |
| --- | ---: | ---: | ---: | ---: | ---: |
| Repeated Pianos and held pedal chord | 128 | 48.4% / 94.2% | 20.6% / 51.7% | 2 / 0 | 7,125 |
| Mixed band, drums and effects | 128 | 36.5% / 42.5% | 17.3% / 22.4% | 0 / 0 | 7,125 |
| Four Waves tracks | 128 | 37.5% / 41.3% | 28.4% / 33.1% | 1 / 0 | 7,125 |
| Repeated Pianos and held pedal chord | 256 | 45.6% / 87.1% | 26.1% / 54.1% | 1 / 0 | 3,563 |
| Mixed band, drums and effects | 256 | 37.6% / 44.8% | 20.8% / 27.4% | 0 / 0 | 3,563 |
| Four Waves tracks | 256 | 36.6% / 41.3% | 32.6% / 41.6% | 0 / 0 | 3,563 |

The Piano arrangement repeats six-note chords in eighths on all four tracks at 140 BPM, with a live eight-note chord and the sustain pedal on top. The band plays Electric piano chords, bowed Strings, a Bass line, an Analog synth line and the kit, with a phaser on track one and tape on the master. The Waves song plays a six-note chord on each of four tracks every beat at 100 BPM.

Across the six runs, each engine admitted 7,140 voices with zero late or refused starts. The dynamic renderer missed zero of 32,064 timed callbacks and the previous renderer missed four. Each 20-second Piano run admitted 2,336 voices, the band 418 and Waves 816. The existing 32-voice release-tail limit stopped the oldest 197 tails in each Piano run and 512 in each Waves run. These counts were the same on both builds at both buffer sizes. The band stayed within the release-tail limit.

The following commands reproduce the workloads at 128 frames. Repeat with `FRAMES=256` and run each benchmark executable in turn.

```sh
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 PATTERN=repeated CHORD=1 callback_cost pianos 4 stock 20
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 RACKS=typical callback_cost band 20
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-waves 20
```
