# How fast the engine is, in a musician's terms

How many voices NOTE holds before it crackles, how long a key takes to sound, how to measure both, and how the desktop engine spreads its work over several cores. All figures are from one Apple M4 Pro at 48 kHz.

## How to run

```text
npm run bench:engine -- --build --quick        # build the measuring tools, then a short run (about ten minutes)
npm run bench:engine                           # the full run (about two and a half hours; leave the Mac alone)
npm run bench:engine -- --only=browser --out=<the full run's folder>   # add the real-browser figures (starts the test Chrome once)
npm run bench:engine -- --compare --a-bin=<callback_cost> --b-bin=<callback_cost> --a-wasm=<engine.wasm> --b-wasm=<engine.wasm>
npm run bench:engine -- --compare --a-rev=<git rev> --b-rev=HEAD   # builds each commit's engine first, then compares
npm run bench:engine -- --report=<out dir>     # print a finished run's report again
```

- One script, `scripts/bench-engine.mjs`, drives the desktop engine's paced callback runs (`rust/native-audio/examples/callback_cost.rs`), the web engine in Node (`tests/web/engine-speed.mjs`), the default output device's own figures (`rust/native-audio/examples/device_latency.rs`: read-only property queries, no stream opened) and, only with `--only=browser` or `--browser`, the web engine in a real AudioWorklet (`tests/web/engine-stress.mjs`: headless, muted test Chrome).
- Nothing plays and no window opens. `callback_cost` renders into memory (`Renderer::new`, no device); the web runs are Node; the browser run is headless and muted.
- `--build` builds `callback_cost`, `device_latency`, the interface core and the web engine into `CARGO_TARGET_DIR`. Without it the script uses what is there.
- Every figure is three runs (one for the 512 and 1024 buffers, which nothing comes near) and the report gives the median. The 1-minute load average is recorded around each run; a run that ends over 4 is flagged, taken again after waiting, and stays flagged if still loaded (`--max-load=`). Songs, keys, seeds and durations are fixed in the tools. `--quick`: Piano and Electric piano only, 128 and 256 frames, one run each, the web at full speed only.
- Output: `report.md` and `baseline.json` in `--out` (by default a folder under `artifacts/bench/`). `--only=` into an existing folder adds to its `baseline.json`.
- `--compare`: two builds alternated, unpaced and back to back (steadier than paced runs for telling two builds apart), three rounds each (`--rounds=`), the median of the rounds: the desktop's mean ms per callback and the web's median ms per quantum. It prints a side-by-side table and writes `compare.json`. `--a-rev`/`--b-rev` export each commit's `rust/` with `git archive` and build it. The web comparison runs this checkout's page code with both engines, so it holds only while the session protocol between them is unchanged. Unpaced tells which build is cheaper; only the paced full run tells whether anything crackles.

## The figures

The tables from here to [multicore rendering](#multicore-rendering) were measured with ten stock instruments (there are now fifteen) and with the desktop rendering voices on one core. Desktop figures for busy tracks of one instrument are therefore higher than the current engine's. Load average was 0.8–4.1 during the runs.

"Buffer" is the app's Settings → Audio choice: 128, 256 (the default), 512 or 1024 frames at 48 kHz, which is 2.7, 5.3, 10.7 and 21.3 ms. The engine has to finish each buffer's sound in that time; if it does not, you hear a crackle (a "late callback"). 64 (1.3 ms) is not offered by the app; it was measured to show where the floor is.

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
| Key to sound (Piano, the Mac's own speakers), before [the shorter live lead](#what-made-waves-and-key-response-faster) | about 46 ms (now about 38) | about 50 ms (now about 44) | about 50 ms |

The Waves cells in this table are from before [the change that made Waves cheaper](#what-made-waves-and-key-response-faster).

### Key to sound

Desktop, 256 buffer, the Piano, the MacBook Pro's speakers, with the 12 ms lead every note then had:

| Stage | Time | How we know |
|---|---|---|
| Your key in the app's window reaches the engine's control thread (web view, Tauri's message) | about 1 ms? | **unknown**: not timed (needs the app running). The JavaScript side sends at once; a second note waits for the first one's reply |
| The control thread picks it up (it wakes every 2 ms) | 0-2 ms | computed from the code (`native-window/src/session.rs`: a 2 ms sleep per turn) |
| The engine's deliberate lead (so a late control thread never makes a note late) | 12 ms | code (`control::start_lead`: 12 ms at 64-256, 17.3 ms at 512, 28 ms at 1024) |
| The mixer's look-ahead and the instrument's own chain and attack | 11-18 ms (Piano 11, Organ, Clav, Bass, Synth 15, Electric piano 17) | **measured** (`callback_cost keys`): key to first sample in the engine's output is 22.9 ms for the Piano, 23.4-29.3 for the others, lead included. Strings and Waves start as soon but swell: -40 dBFS after 70-80 ms, by design |
| Waiting for that sound's buffer to reach the speaker | 5.3-10.7 ms (1 to 2 buffers; 2.7-5.3 at 128) | computed: the engine renders a buffer ahead of what is playing; a key lands somewhere in the current one |
| The Mac's output: safety offset, device latency, stream latency | 1.0 + 1.25 + 14.4 = 16.6 ms | **reported by the device** (`device_latency`, built-in speakers; the 14.4 ms is the speakers' own processing). Headphones, USB or Bluetooth report other figures: not read |
| **Total** | **about 46-53 ms, typically 50 ms** (46 ms at 128) | Of it, 12 ms is the deliberate lead and 14 ms the speakers' own processing |

A live key, pad or audition now waits one buffer plus 2 ms (7.3 ms at 256, 4.7 ms at 128; 512 and 1024 keep the 12 ms plus their margin), and the control thread wakes the moment a key arrives. That brings the total to about 44 ms at 256 and 38 ms at 128.

A MIDI keyboard skips the window: CoreMIDI hands the bytes to the control thread, which reads them after the window's commands in the same turn. Inside the engine the MIDI path measured exactly the same as a computer key (every instrument, every key). The keyboard's own scan and CoreMIDI's delivery are not measured.

On the website (Chrome) the key goes from the page to the audio thread as a message and is played at the start of the next 128-frame block the browser asks for; Chrome asks in pairs (256 frames, 5.3 ms), so that is 0–5.3 ms. Then a 2 ms lead (`WEB_LIVE_LEAD_SECONDS`) and the same look-ahead and attack: 16.8 ms measured for the Piano to its first sample. Then Chrome's own figures: base latency 5.3 ms and output latency 24.0 ms (reported by the headless test Chrome). About 1 + 2.7 + 17 + 5.3 + 24 = **50 ms**. The web's lead is shorter, but the browser's output path is about that much longer.

### What the numbers mean when you play

- **On this Mac the engine almost never runs out of time before it runs out of voices.** Most instruments can sound all 96 voices the engine allows (the oldest notes are cut after that) with a third or more of the time to spare. The exceptions are the Clav (crackles past about 88 voices at 128–512) and Waves (past about 80 voices at every buffer on one core).
- **The ordinary song has about half the time spare.** The worst case has about a sixth spare at its busiest moments, and adding 32 more Piano keys on top brings it to the edge (92–96 %; a single late callback in two of the six runs, never two in a row).
- **A buffer bigger than 128 buys almost nothing on this Mac**; the default 256 is safe. 64 is not (the worst case and four busy Pianos crackle).
- **The website is the tight one.** In Chrome on this Mac it carries ordinary songs, but a big chord struck at once (24 keys of Electric piano, 16 of Clav) makes the moment of the strike late; the browser's two-block callbacks absorbed every one of those in the real-browser run. On a computer half as fast the website cannot play the ordinary song without cutting notes (its overload relief, `src/web/relief.js`, then shortens tails; it was off for these figures to show the engine's own limit).

## The detail

### Desktop: how many voices before it crackles

`callback_cost chords <instrument>` (paced as the app runs: a real-time thread in an audio workgroup with the callback's deadline): one instrument on one track; every 2 s the song lets go of its chord and strikes a bigger one (4, 8, 12, 16, 24, 32, 40, 48, 56, 64 keys, spread over the keyboard), each held; the last chord's release tails ring under the next. "Voices" counts every sound the engine is making, tails included. A step "crackles" when 2 or more of its callbacks miss their deadline; the run stops after two crackling steps. These are song notes; when this was measured the player and the song held at most 32 notes together (now [80 on the desktop](#desktop-how-many-notes-are-held)), and the engine sounds at most 96 voices (`VOICES`).

The figure is the biggest chord that kept up, and how many voices were sounding then; "all 96" means it never crackled; the percentage is the busiest 0.1 % of callbacks with all 96 voices sounding.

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

The Piano at 256 reaches 98 % in its busiest moments with 96 voices (the strike of a 56-key chord): it did not crackle in three runs, but it has nothing to spare there.

### Desktop: how many notes are held

The player and the song together hold at most 80 notes (`control::HELD_VOICES`): the renderer's 96 voices less 16 kept free for what lands on top, which is all twelve drum pads and the chords' bass. A note's layers are inside its one voice; the Grand, the Organ and every library instrument count one voice a note, and a mono instrument's held keys share one. Release tails count against the same 80, oldest faded first: 32 of them, or as many as the biggest chord still ringing, so letting go of a big chord does not cut it. Past 80 a new note takes the place of one held note, which fades out (a doubled backing note first; never a key the player holds while the song has one to give). A voice that is fading keeps its slot for about a tenth of a second, so a chord of more than about 48 changed straight into another, or more than 16 new notes in a tenth of a second on a full house, leaves some of the new notes out. The website holds 32 (one core, 64 voices). Under 32 held notes nothing sounds different.

Cost, paced `callback_cost` at 256 frames (typical / busiest 0.1 % of the deadline, on a Mac in use, load average 5-7), 32 held before and 80 after:

| Song | 32 | 80 |
|---|---|---|
| `DRUMS=1 RACKS=max CHORD=1 pianos 4 stock` (32 notes held), three runs | 25-28 / 45-46 % | 21-29 / 36-48 % (the same within the runs' spread) |
| `RAMP=32,48,64,80 chords note-electric-piano`, the 80-key step | 17 / 30 % | 15 / 31 % |
| `RAMP=32,48,64,80 chords note-piano`, the 80-key step | 19 / 32 % | 16 / 36 % |

No callback was late in any of them. That ramp changes chord to bigger chord at once, past what 96 voices take: it left 16 new notes out before and 47-48 after, and faded 89-156 tails before and 32 after.

### Desktop: four busy tracks of each instrument

`callback_cost pianos 4 <instrument>` with `PATTERN=dense`: four tracks of one instrument, six-note chords on every beat at 100 bpm, each held almost to the next, every track in its own register (48–80 voices). Share of the deadline: typical / busiest 0.1 % / worst; then late callbacks a minute. One core; see [multicore rendering](#multicore-rendering) for the current Waves figures.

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

**Why a light load reads higher at 512 and 1024** (the drums: 10 % at 256, 31 % at 1024): with an audio workgroup the Mac runs the core only as fast as the deadline needs, so with plenty of time it slows the core down and the same work takes a bigger share. A share at a light load is therefore not "how much more fits"; the chord ramps above are the test of that, and they show more fits than the shares suggest.

### Desktop: songs

Typical / busiest 0.1 % / worst share of the deadline; late callbacks a minute. Each 15 s, three runs (one at 512 and 1024).

| Song | 64 | 128 | 256 | 512 | 1024 |
|---|---|---|---|---|---|
| Ordinary: `band` with `RACKS=typical` (Electric piano chords, Strings, a Bass line, an Analog synth line, the kit at 100 bpm; a phaser on track 1, tape glue on the master; about 40 voices) | 37 / 47 / 50 %, 0 | 38 / 46 / 47 %, 0 | 38 / 46 / 47 %, 0 | 37 / 47 / 47 %, 0 | 36 / 46 / 47 %, 0 |
| Worst: `pianos 4 stock` dense, `DRUMS=1 RACKS=max CHORD=1` (four dense Piano tracks, the drums, every rack filled with the dearest units, the player's eight-key pedal chord C3 E3 G3 B3 D4 E4 G4 B4 struck again every 2 s; about 87 voices) | 52 / 96 / 107 %, 26 | 51 / 85 / 86 %, 0 | 50 / 82 / 86 %, 0 | 52 / 83 / 85 %, 0 | 52 / 72 / 72 %, 0 |
| Ordinary, after 30 s (`SKIP=30`) | | 37 / 45 / 50 %, 0 | 38 / 45 / 46 %, 0 | | |
| Worst, after 30 s | | 50 / 84 / 85 %, 0 | 51 / 83 / 86 %, 0 | | |
| BUDGET.md's four Pianos, repeated chords | | 44 / 84 / 85 %, 0 | 44 / 81 / 82 %, 0 | | |
| BUDGET.md's band, every rack full | | 47 / 58 / 61 %, 0 | 47 / 56 / 59 %, 0 | | |

A minute of each (61 s runs) at 128 and at 256: **0 late callbacks** in all four. The ordinary song: 38 % typical, 46 % busiest at both; the worst case: 51 % typical, 86–87 % busiest.

Headroom in voices (`RAMP=4,...,32` on top of the song: the player's chords on the armed track, growing every 2 s, up to 32 keys, the most one player held when this was measured):

| Song | 128 | 256 |
|---|---|---|
| Ordinary + Electric piano chords | keeps up with all 32 more keys (84 voices sounding), busiest 88 % | the same, 88 % |
| Worst + Piano chords | keeps up with all 32 more keys (90 voices), busiest 96 %; a single late callback at 24 keys in two runs of three | keeps up, busiest 92 % |

The ordinary song has room for more than one player's worth of extra keys (at least 40 more voices of the Electric piano); the worst case has room for the player's 32 keys, at the edge.

### Desktop: nothing playing, start-up, memory

`callback_cost idle`: ten stock instruments installed, the Piano chosen, nothing playing.

| | 128 | 256 |
|---|---|---|
| Just started (the first 8 s) | 12 % typical, 15 % worst | 17 % typical, 20 % worst |
| After 35 s | 4 % typical, 6 % worst | 4 % typical, 5 % worst |

The [start-up window](../web/WEB-SPEED.md#idle-instruments-sleep) (every fresh bus chain settles before it may rest) costs about 8–12 % of the deadline for its first few seconds. Songs measured after 30 s read the same as from the start, so it does not change the song figures. Peak memory of the engine process in the worst case: 99 MB (`/usr/bin/time -l`).

### Desktop: what makes up the in-engine key time

`callback_cost keys`: each instrument alone, keys 48, 60 and 72, each after 0.25 s of its silence, through the computer key path (`Host::positioned_on`) and the MIDI path (`MidiPlayer`, note-on bytes); ms from the key reaching the engine to the first sample above the silence before it / to -40 dBFS. Key 48 is the only one struck after true silence; the first-sound column uses it. These use the 12 ms lead (512 and 1024 add 5.3 and 16 ms, `control::start_lead`); the live lead shortens the 128 and 256 figures.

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

The MIDI path gave the same figures to the sample. The web's are the production session in Node (`engine-speed.mjs --keys`), timed from the block the key was applied in; its lead is 2 ms.

The output device (`device_latency`): MacBook Pro Speakers (built-in), 48 kHz; device latency 60 frames (1.25 ms), safety offset 48 frames (1.0 ms), stream latency 690 frames (14.4 ms), buffer 15–4096 frames.

### Web (the engine WebAssembly in Node)

`tests/web/engine-speed.mjs`, the play build's engine (feature desktop, profile web, simd128), the production session code, 128-frame quanta (2.67 ms each). Measured after 30 s unless said. Relief off: the engine's own limit. "Half speed": every cost doubled, a simulation of a computer half as fast, not a real one.

Voices before it crackles (the same chord ramp as the desktop's, the notes sent 0.1 s ahead as the song control sends them; crackles = 2 or more quanta late in a step):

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

What breaks first on the web is usually the moment a big chord is struck (every voice built in one quantum), not the held chord: the typical quantum in the failing step is well under budget (the Electric piano's 1.1 ms against 2.67).

| Case (ms per quantum) | Full speed: typical / busiest 0.1 %, quanta late a minute | Half speed |
|---|---|---|
| Nothing playing, the first 2 s | 0.37 / 0.57, 0 | 0.74 / 1.16, 0 |
| Nothing playing, after 30 s | 0.09 / 0.14, 0 | 0.18 / 0.27, 0 |
| Ordinary song (the desktop's `band`, no effects racks), from the start | 1.49 / 2.01, 0 | 2.99 / 3.97, about 18,000 (80 % of quanta) |
| Ordinary song after 30 s | 1.41 / 1.84, 0 | 2.83 / 3.70, about 14,000 (64 %) |
| Worst case (four dense Pianos, drums, the pedal chord; no racks) | 1.25 / 2.46, 0 | 2.49 / 4.95, about 6,900 (31 %) |
| Drums alone | 0.21 / 0.27, 0 | 0.42 / 0.54, 0 |

### Web in a real browser

`tests/web/engine-stress.mjs` (headless, muted test Chrome, `latencyHint: 'interactive'`, 15 s per instrument: ten-note pedal chords piling up to the caps, relief on as the website runs). Chrome asked for 256 frames per device callback (two quanta), at 48 kHz; base latency 5.3 ms, output latency 24.0 ms.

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

Chrome's figures follow Node's: a quantum over 2.67 ms happens, but its partner in the same device callback is cheap enough that the callback is on time. On a half-speed machine nearly every callback is late under this heavy playing except on the Piano and Bass.

## What these measurements do not cover

- **The time from a key to your ear.** That needs a microphone or a loopback hearing the key and the sound together. The totals are the engine's measured part plus the code's and the device's stated parts.
- **The trip from the app's window to the engine.** Timing it needs the app running; `tests/desktop-note-latency.mjs` covers the JavaScript side's wait, and the 1 ms in the table is an estimate.
- **A MIDI keyboard's** scan time and CoreMIDI's delivery. The MIDI bytes went into the same code the native MIDI input calls (`MidiPlayer`).
- **Headphones and interfaces.** Only the built-in speakers were read. Wired headphones, USB and Thunderbolt interfaces, AirPlay and HDMI report their own latency; Bluetooth headphones typically add 100–250 ms, more than everything else together.
- **CoreAudio's own I/O thread.** The desktop figures run on a thread set up like it (the real-time policy and an audio workgroup with the callback's deadline), not on the thread inside the app, which also carries the input and the meters.
- **Other machines.** No older Mac was measured; "half speed" on the web is a simulation, and the desktop has none.
- **Safari and Firefox**, long sessions and heat, and the picture drawing at the same time (on a slow machine the picture and the sound compete: see [web speed](../web/WEB-SPEED.md#the-picture-governor)).

## What made Waves and key response faster

Every change here keeps every sample the same: the shipped sounds (`node scripts/sound-hashes.mjs`) and the `callback_cost HASH=1` songs are identical. Only live keys sound earlier.

- **A swept lowpass remembers its Q term** (`10^(q/20)`) instead of calling `libm::pow` every frame. Four dense Waves tracks, unpaced mean per callback: 4.64–4.70 → 4.22–4.26 ms (-9 %). Test `a_remembered_lowpass_q_is_the_lowpass_bit_for_bit`.
- **Drift settle**: the pitch walk at note-on jumps its xorshift seed by table, eleven sources as independent lanes. Per note-on: Waves 34.8 → 15.8 µs, Analog synth 22.7 → 10.7 µs. Test `the_drift_settle_is_the_walk_bit_for_bit`.
- **The control thread wakes on a command or MIDI packet**, and builds a full snapshot only when it is published (60 Hz). A command's wait for its turn: mean 1.12 → 0.06 ms, worst 3.07 → 0.08 ms.
- **Live keys, pads and auditions keep `live_lead`**: one callback, plus anything past 256 frames, plus 2 ms (`LIVE_HOLD_SECONDS`), never more than before. The control thread was measured to be held up 28–35 µs on average and 129 µs at worst between reading the clock and queueing a start in the worst-case song, so 2 ms is about 15 times that. The one whole callback covers a clock read just before a callback takes its commands and a start queued just after. Song notes built ahead, the metronome and offline renders keep the 12 ms (`start_lead`). No late start occurred in any stress run with the shorter lead. `callback_cost` takes `LIVE_LEAD=1` to publish the callback size as the device does.

Four dense Waves tracks, paced, single-core (typical / busiest 0.1 % / worst share of the deadline; crackles a minute):

| Buffer | Before | After |
|---|---|---|
| 128 frames | 88 / 108 / 108 %, 1,200 | 79 / 97 / 100 %, 5.5 |
| 256 frames | 88 / 107 / 107 %, 654 | 79 / 97 / 97 %, 0 |
| 1024 frames | 88 / 107 / 107 %, 136 | 79 / 95 / 95 %, 0 |

The desktop's other songs stayed within ±1 % (noise), and the website's Waves became 3 % cheaper, still too heavy at four busy tracks.

Key to first sample inside the engine (median of keys 48, 60, 72):

| Instrument | 128 before → after | 256 before → after | 512 | 1024 |
|---|---|---|---|---|
| Piano | 23.6 → 16.3 ms | 23.6 → 19.0 ms | 29.0 (same) | 39.6 (same) |
| Organ | 27.4 → 20.1 ms | 27.4 → 22.8 ms | 32.8 (same) | 43.4 (same) |
| Electric piano | 30.2 → 22.9 ms | 30.2 → 25.6 ms | 35.6 (same) | 46.2 (same) |

### Tried and rejected

- **Whole-program optimization (LTO) for the desktop build.** Bit-identical but not faster: `lto = "fat"`, `codegen-units = 1` gave four Pianos -1.6 to -2.1 % and the Electric piano +2.8 %; `lto = "thin"` -0.0 to -0.7 %; `codegen-units = 1` without LTO the same as thin. The build takes 1 min 31 s fat against 27 s thin.
- **Filling an oscillator's phase lanes lazily:** bit-identical, but four dense Waves tracks 2.7 % slower.
- **Scanning only the connected voices** (instead of all 96 slots every frame): bit-identical and Electric piano dense -0.9 to -1.4 %, but nothing playing +0.5 to +1.5 % where the scan does not even run: a code-layout shift the same size as the gain.
- **Batching a chord's notes into one IPC call:** the only gain would be the web view's round trip, which has not been measured.

### Why Waves is the heaviest

Profile of four dense Waves tracks (the callback thread's own time): the oscillators' phase step 31 % (`Oscillator::next_with_increment`), the per-mode loop 25 % (`ModalVoice::sample`), the band-limited table lookup 16 % (`WaveTable::sample`, its `log2f` band choice included), the voice's filter and chain 9 %, the detune `exp2f` 6.5 %. A Waves voice is nine table oscillators whose pitch moves every sample (the drift glides every frame), so every sample each one recomputes its detune, its band, a new phase block and two interpolated lookups. That is the sound's own arithmetic. These would cut it, but change samples, so none is in the engine:

1. Moving the drift's pitch every 16 frames (0.33 ms) instead of every frame: an estimated 25–35 % off Waves' voices; the pitch steps by a small fraction of a cent.
2. Leaving out modes far below the others (the Glow sawtooth sits about 37 dB under the main saws at the default Glow): about 11 % per mode, and a different sound when Glow is up.
3. A remembered logarithm for the filter sweep's `powf`: about 2 %, differences in the last bit.

## Multicore rendering

The Mac's live renderer plans each block from the voices sounding, their estimated work, their shared state and the available audio workers, the same way for built-in and user instruments. Light passages finish on the callback. The worker pool can split an expensive solo instrument and combine voices from different tracks. Shared clocks, drum choke events and piano restrikes keep their frame order, and voices sum in their original order. The mixer runs independent buses concurrently and observes sidechain dependencies. Native mix, stem and film-audio exports use the same scheduling, with ordinary-priority workers from a bounded offline pool. The browser renders on one core.

`rust/native-audio/tests/parallel_tracks.rs` plays every instrument in the Sound menu (chords on two tracks, then dense 40-note chords on one) and compares every stereo sample with the single-core callback, checking that helpers rendered voices. Other cases cover a custom instrument replaced while notes sound, drums alone, a four-track band with all 12 drum voices, two compressors keyed from one track and a rack replaced during playback, with device pulls from 37 to 511 frames. An allocation check counts allocations and frees while the callback or any helper is rendering.

```sh
cargo test --locked --manifest-path rust/native-audio/Cargo.toml --test parallel_tracks -- --nocapture
```

### Waves before and after multicore

Four Waves tracks each play a six-note chord every beat at 100 BPM, release tails included. Median and 99.9th percentile callback time as percentages of the budget, then missed deadlines; a minute per buffer, first second excluded, three helpers joined to the callback's workgroup.

| Buffer / budget | Reference median / p99.9 / misses | Multicore median / p99.9 / misses | Measured callbacks per run |
| --- | --- | --- | --- |
| 128 frames / 2.67 ms | 80.1% / 98.7% / 11 | 36.9% / 42.4% / 0 | 22,125 |
| 256 frames / 5.33 ms | 80.8% / 102.6% / 58 | 36.2% / 41.1% / 0 | 11,063 |

A single Waves track playing successively larger chords reached 96 voices with 0 missed callbacks at 128 and 256 frames (42.0 % and 45.2 % of the budget at the 99.9th percentile); on one core it missed 68 of 7,126 and 36 of 3,564. Every seeded output hash matched the single-core render.

### Playback of whole songs

One core against several, the same harness and notes, 20 s per run at 48 kHz, binaries run one at a time in alternating order. Percentages are median and 99.9th percentile of the buffer's time.

| Song | Buffer | Previous median / p99.9 | Dynamic median / p99.9 | Missed buffers, previous / dynamic | Buffers per run |
| --- | ---: | ---: | ---: | ---: | ---: |
| Repeated Pianos and held pedal chord | 128 | 48.4% / 94.2% | 20.6% / 51.7% | 2 / 0 | 7,125 |
| Mixed band, drums and effects | 128 | 36.5% / 42.5% | 17.3% / 22.4% | 0 / 0 | 7,125 |
| Four Waves tracks | 128 | 37.5% / 41.3% | 28.4% / 33.1% | 1 / 0 | 7,125 |
| Repeated Pianos and held pedal chord | 256 | 45.6% / 87.1% | 26.1% / 54.1% | 1 / 0 | 3,563 |
| Mixed band, drums and effects | 256 | 37.6% / 44.8% | 20.8% / 27.4% | 0 / 0 | 3,563 |
| Four Waves tracks | 256 | 36.6% / 41.3% | 32.6% / 41.6% | 0 / 0 | 3,563 |

The Piano arrangement repeats six-note chords in eighths on all four tracks at 140 BPM, with a live eight-note chord and the sustain pedal on top. The band plays Electric piano chords, bowed Strings, a Bass line, an Analog synth line and the kit, with a phaser on track one and tape on the master. The Waves song plays a six-note chord on each of four tracks every beat at 100 BPM. Both versions admitted the same 7,140 voices with no late or refused starts.

```sh
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 PATTERN=repeated CHORD=1 callback_cost pianos 4 stock 20
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 RACKS=typical callback_cost band 20
FRAMES=128 PACED=1 RT=1 WORKGROUP=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-waves 20
```

To compare deterministic renders, run with and without `TRACK_WORKERS=0` (single core) and compare the printed hash:

```sh
FRAMES=128 HASH=1 JSON=1 PATTERN=dense callback_cost pianos 4 solo:note-bells 3
FRAMES=128 HASH=1 JSON=1 RAMP=48,48 SEGMENT=1.5 callback_cost chords note-piano 4.5
FRAMES=128 HASH=1 JSON=1 RAMP_DRUMS=1 RAMP=8,12 SEGMENT=1.5 callback_cost drums 4.5
```

`callback_cost` reports voice work in `parallel_blocks` and `helper_track_jobs`, and mixer work in `parallel_mix_blocks` and `helper_mix_jobs`. Its JSON records missed deadlines.

## Stable voice routing

The native renderer checks each voice's destination once per block when all routes are stable, visiting voices in connection order and respecting the current command boundary. A changing route, cold slot or pending serial damper keeps the per-frame path. The piano bridge and organ cabinet still receive their inputs on the original frame clock. Track sidechain sums rest when no active chain reads them; routing history and ringing tails keep advancing. This work stays within each device pull: preparing the next pull in advance would need a way to invalidate or replay its state after live note, pedal, Stop, patch or automation changes.

`rust/native-audio/examples/mixed_headroom.rs` plays Overtone (Studio Piano), Pocket Bass, Reed 71 and Parlor Poly with drums, a track phaser and master tape; the six-track version adds Strings and Bells; live piano joins for the last two bars (four bars at 120 BPM, native render helpers, in-memory renderer only). Before and after the change, mean of two run medians and both 99th percentiles, as percentages of the callback budget (Apple M4 Pro, Rust 1.99.1):

| Tracks | Frames | Before, median | After, median | Before, p99 | After, p99 |
| --- | --- | --- | --- | --- | --- |
| 4 | 128 | 10.40% | 9.80% | 135.5% / 12.6% | 12.1% / 11.8% |
| 6 | 128 | 11.70% | 10.50% | 14.9% / 18.8% | 13.7% / 13.3% |
| 4 | 256 | 9.35% | 8.75% | 11.6% / 11.9% | 11.1% / 11.1% |
| 6 | 256 | 10.35% | 10.55% | 12.4% / 13.7% | 12.0% / 14.7% |

The 128-frame medians fell by 5.8 % for four tracks and 10.3 % for six; at 256 frames the four-track median fell by 6.4 % and the six-track result varied by run. Of 18,000 timed callbacks with helpers, 41 exceeded the budget before and 0 after. Output matched sample for sample, with no late starts, early releases or refused notes. These are short, unpaced measurements and cannot predict live dropout rates.

```sh
cargo run --offline --locked --release --manifest-path rust/native-audio/Cargo.toml --example mixed_headroom
```
