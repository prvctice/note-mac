# The web host (stages 5 to 10)

The current browser player shares [twelve stock instruments](../../rust/instrument/suite/)
with NOTE for Mac, including [Star Saw](../instruments/star-saw.md). It supports six tracks
plus drums, [song files](WEB-SAVE.md), and [MIDI export](WEB-EXPORT.md). The notes below
describe earlier stages of development. Protocol versions, track limits, and play-only
restrictions reflect those stages.

## Initial design

The website is to be the app's own interface in a browser, play-only, on
the desktop engine. The desktop interface talks to its native side through
one seam, `invoke(command, args)` (`src/desktop/client.ts`, the shapes in
`src/platform/protocol.generated.ts`, bridge version 39). The web host is
an in-page implementation of the part of that seam a play-only page uses,
backed by the desktop engine's web session (`rust/web-session`, compiled to
WebAssembly by `rust/browser-audio --features desktop`) running in an
AudioWorklet. The interface code is the app's, unchanged except where a
capability decides what is shown.

```text
index.html?engine=web   (the play build: by default, <meta name="note-engine" content="web">)
  src/web/host-hook.js     classic script: window.__NOTE_WEB_HOST__ = {capabilities, core.invoke}
  src/web/host-data.js     what the host lists (the suite's order and definitions, the characters, the axis words),
                           read from the Rust sources: by the dev page as it runs, by the play build at build time
  src/desktop/client.ts    platform = __TAURI__ ?? __NOTE_WEB_HOST__   (desktop = "has a native side")
  src/desktop/capabilities.ts   desktopCapabilities = the app's, with the host's own in place
  src/web/host.js          the host: lanes, commands, events  -> port messages
  src/web/engine-processor.js   AudioWorklet: one WebSession, messages at quanta, state back
  src/web/engine-session.js     the one message -> engine-call mapping (also the Node reference's)
```

## The protocol calls a play-only page makes

| Call | When | Web host |
|---|---|---|
| `desktop_events` | polled every 25 ms | **real**: the bus edges for the player's notes (`voiceOn`, `lightOn`, `voiceOff`, `lightOff`, owner `player`), health, the audio clock (`AudioContext.currentTime`), receipts |
| `desktop_state {afterRevision}` | polled every 100 ms | **real**: full state first, deltas after (as the fake desktop and the native delivery do): `health`, `configuration` (4 tracks, master strip 4), `storage` (label "Play"), `music` (instrument, preferences), `soundFields` (shipped characters, poles, track 0's fields and controls, `instrumentFields` for the selected instrument), `library` (the ten stock instruments with their controls); `loop`, `transport`, `audioTracks` null |
| `desktop_meters` | polled every 50 ms | **real**: the engine's master peak and rms, every strip's (from the processor's state, about 23 times a second) |
| `desktop_command` `initialize` | boot | **real**: preferences kept; a saved stock instrument is chosen |
| `desktop_command` `on {midi, velocity, x, y}` / `off {midi}` | a key (computer keys, the on-screen keys, the scene) | **real**: `WebSession::play` / `release` (the desktop's live lead and note-bus rules), and the edges |
| `desktop_command` `release` | panic, focus lost | **real**: `release_all` |
| `desktop_command` `instrument {id}` | the Sound panel's list | **real**: `select`, as the desktop host's selection: the track's notes let go, the instrument at its own sound (chosen for the first time, its starting sound from the one playing now), the room send to the mixer when it changes; the track keeps its Sound square's fields, rebuilt for the new instrument on the next `service` (as the desktop host's pump does). The Sound panel itself gives the fields back first when another instrument is chosen there (`sound-controls.ts`: the square's `release`, then the choice), as on the desktop |
| `desktop_command` `soundFields {kind: 'controls', track, values}` | the pad and knobs | **real**: one `control` message per value; answered with the track's `SoundDescription` |
| `desktop_command` `soundFields {kind: 'own' / 'choose' / 'axes'}` | the Sound square (`square.ts`) | **real**: the choices kept for the state; once both fields are chosen each `axes` sends the engine's square (attitude x across, environment x up); both fields given back (`choose` null) sends `squareReset`. The engine itself chooses own fields or Worn cassette / Small wood room, as the desktop host does |
| `desktop_command` `sound {volume, attack, release, brightness, reverb}` | the volume; an instrument without a pad (the Phase 77) shows Release and Tone | **real**: `volume`, and `sound` (attack, release, Tone for the instrument playing: `WebSession::set_sound`, as the desktop host's `set_sound`); the reverb is ignored (each instrument's own room) |
| `desktop_command` `monitor {enabled}` | the Sound key, `?mute=1` | **real**: a gain after the tap (0 or 1) |
| `desktop_command` `midiConfigure {configuration}` | boot (`src/desktop/midi.ts` attach) and every key change (`settingsChanged`) | **real**: the root, the scale and In key for Web MIDI notes (below) |
| `desktop_command` `midiReset` | the interface's every-note release (an instrument or key change) | **real**: the MIDI keys held are forgotten (their key-ups end nothing), as the desktop's MIDI policy reset; the voices go by the same release's `release` |
| `desktop_command` `ensure`, `metering`, `spectrum`, `scene`, `mixer`, `organ`, `backingVolume`, `bend`, `drag`, `loop`, `click` | boot and incidental (the Mixer, the loop and the click are hidden on the web) | fixed: `null` (nothing to do) |
| `desktop_release` | blur, pagehide | **real**: every key lets go |
| `desktop_save` | pagehide | fixed: `null` (nothing is kept) |
| `desktop_restart` | the startup error box | reloads the page |
| `desktop_alert` | a notice that wants the native alert | fixed: `null` (a confirm: `false`) |
| `desktop_songs` | `tracks.ts` lists songs without asking a capability | fixed: `{current: null, songs: []}` |
| `plugin:window\|is_fullscreen` | only with `?strip=1` | fixed: `false` |
| every other command (none is reached from the web page: `tests/web/web-host.mjs` drives every control and shortcut and asserts the host's `refused` list stays empty) (`desktop_export*`, `desktop_film_*`, `desktop_settings`, `desktop_make`, `desktop_song_file_*`, `desktop_midi_import`, `desktop_instrument_file_*`, `desktop_kit_*`, `desktop_chain_*`, `desktop_character_*`, `desktop_library_file_import`, `desktop_track_save_instrument`, `desktop_drop_target`, `desktop_pick_drum_sound`, `desktop_cancel_loop_load`, `desktop_menu`, `desktop_panel`, `desktop_diagnostic`) and every other `desktop_command` message (`edit`, `captureLoop`, `captureMusic`, `loadLoop`, `trackInstrument`, `renameTrack`, `tempo`, `countIn`, `trackKind`, `audio*`, `drum*`, `rack`, `backing*`, `audition*`, outputs, `library`, `midi*`) | features the page hides | **not available**: rejected with "Not available on the web." |

## Capabilities

`desktopCapabilities` is now the host's: the app's set (every flag below
true), with the web host's own values in place (`host-hook.js`). The
interface reads flags, never which host it runs on.

| Flag | Web host | What it hides |
|---|---|---|
| `recording` | false | the Display's record key (`#display-record`), the record menu |
| `tracks` | false | the Display's time code, tempo (bpm), click, play and loop (`NoteDisplay.create` `parts`: the Display lays out the parts there are), the Tracks door, the rail metronome, Play's Tempo zone and Backing page, the transport's keys (Space, Return, Home, ⌘R, ⌘Z, ⇧⌘Z…), the first-run guide's "Record a loop" step |
| `files` (and `songs`, `songFiles`) | false | the Library panel and door, songs, song files, the Home plate's song keys |
| `exportAudio`, `filmRecording` | false | exports (they hang off songs, which are off) |
| `audioSettings` | false | the Settings panel, output and input choice |
| `assistant` | false | Sound's "Set up…" |
| `drumKits` | false | the Drums panel, its door and the Tracks band's drum lane |
| `userLibrary` (the hook's `library`) | false | Sound's Custom and Builder folders and "New instrument…" (a plain list of the ten) |
| `popOut` | false | panels in their own windows, the bridges they use |
| `home` | false | the Home plate (⇧⌘H); the first-run guide's finish names the Visual door instead of Home |
| `mixer` | false | the Mixer key and panel (the web host plays one instrument on one track and answers `mixer` with nothing: a Mixer there would be dead); the keys take its place at the rail's right (`html[data-host-lacks~=mixer]`) |
| `audioTracks` | false | audio tracks |
| `midiHardware` | false | (the native MIDI settings; Web MIDI is the host's own, below) |
| `desktopApp` | false | the app's About: the NOTE mark opens "NOTE on the web" instead (below), and a first visit says that sound starts on the first key or click |

Where: `src/desktop/capabilities.ts` (`hiddenFor`: a style rule per missing
capability for entry points other code makes; `data-host-lacks` on the
root element for layout rules), `src/app.ts` (panels, drums, Home,
pop-out, the Mixer, output and input choice), `src/ui/panels/sound-panel.ts`
(folders, New instrument…, Set up…), `src/ui/transport-ui.ts` (the
Display's parts, the transport's keys), `src/ui/panels/play-panel.ts`
(Tempo, Backing), `src/ui/first-run-guide.ts`. Everything is true in the
app, so the app is unchanged: the desktop's and the website's Display
were compared before and after (fake desktop host at 1440×868 and
960×640, the website at 1440 and 700, one color deal): the canvas bytes
and every rail button's box are identical.

### What a person can see and use on the web (the audit, stage 7)

Driven in the test Chrome at 1440×868 (`tests/web/web-host.mjs` checks
it): every visible control and what it does.

| Control | Does on the web |
|---|---|
| The Display: NOTE mark (`#about-toggle`) | opens "NOTE on the web" (`src/ui/web-about.ts`: what the page is, what the desktop app adds, what to expect, Get the app); the app's About is not used |
| The Display: visual (`#scene-browse`) | opens the Visual panel: every scene (the play build: all but Signal), its looks and subject |
| The Display: sound (`#audio-toggle`) | opens Sound: the twelve instruments, each one's pad and knobs (Level is the volume); the Phase 77 (no pad) shows the Sound square, its Reset, Release and Tone; Mute in the head |
| The Display: key (`#hud`; prints "note" and the sounding note or chord while one plays) | opens Play, now only Key: Free / In key, the root on the octave, the scale (the interface's own: "In key" snaps the computer keys and the on-screen keys) |
| The Display: sound key (`#sound-toggle`) | sound on / off (the host's monitor gain); off, the sound part says so in red |
| Hide keys / Show keys (`#kb-collapse`, `#kb-restore`) | hides and shows the on-screen keys |
| Octave ‹ › (`#oct-down`, `#oct-up`) and the on-screen keys | the keys' octave; the keys play |
| Computer keys (A–K row and the rest), Web MIDI | play; `[` `]` and the other keys are the instrument's own |
| The scene (pointer, touch) | plays and moves the scene as on the desktop |
| Shortcuts | the transport's (Space, Return, Home, ⌘R, ⌘Z, ⇧⌘Z) do nothing (no tracks); ⌘B (drums), ⌘, (Settings), ⇧⌘H (Home) find no panel; tested: none reaches the host |
| Context menus | none: the desktop interface suppresses the browser's (`client.ts`), and stock rows have no menu |
| First-run guide | four lamps, three steps here: Play a note, Choose a sound, then the finish naming the Visual door (no Record step: no tracks) |
| Title strip | not drawn (`titleStrip` false) |

Hidden on the web: the Mixer key, Tracks, Drums, Library, the
metronome, record, play, loop, Home, Settings, pop-out, Play's Tempo
and Backing, Sound's Custom and Builder folders, New instrument… and
Set up….

## Playing

- **Audio start**: the host builds the AudioContext, compiles the engine
  (fetched from `?wasm=` or `assets/wasm/note_engine.wasm`) and creates the
  processor at load; the context is resumed on the first `pointerdown`,
  `keydown` or `touchstart` (browsers keep it suspended until a gesture). A
  key pressed before the instruments bind waits in the processor's queue
  (instead of being refused).
- **Computer keys and on-screen keys**: the interface's own (`bus.ts` sends
  `on` / `off`); nothing new.
- **MIDI**: Web MIDI where the browser has it (`navigator.requestMIDIAccess`,
  asked on the first gesture; `?midi=0` skips it): note on/off (velocity
  `v/127`), the sustain pedal (CC 64), all notes off (CC 120/123), as the
  desktop's MIDI policy (`rust/src/midi_input.rs`): a note sounds where
  `note_quantize` (`rust/src/pitch.rs`) puts it, moved to the key's root
  and, with In key, bent into the scale (the configuration the interface
  sends as `midiConfigure`); its key-up releases the pitch it sounded; a
  `midiReset` forgets the keys held. The notes raise the same edges as the
  keys. `tests/web/web-host.mjs` plays twelve MIDI notes free and with In key
  in Major (chosen in the scale's Menu).

## The processor (stage 5)

`src/web/engine-processor.js`, registered as `note-engine`. No
SharedArrayBuffer, no cross-origin isolation: the compiled
`WebAssembly.Module` arrives in `processorOptions` (structured clone) and
the processor instantiates it; messages arrive on the port; state goes back
on it.

- In: the session's messages (`engine-session.js`: `select`, `on`, `off`,
  `releaseAll`, `pedal`, `control`, `square`, `squareReset`, `volume`), each
  optionally stamped `at` (a context frame: applied at the first quantum
  starting at or after it); `report` (state now).
- Out: `ready {instruments, block, frame}`; `state {state, refused, pending}`
  every 16 quanta (about 23 Hz at 48 kHz); `error`.
- The session joins the context clock at `currentFrame`; host noise seeded
  from a random 32-bit seed the page picks.

### The Display on the web

`NoteDisplay.create(..., {parts})`: a host without tracks has no time
code, bpm, click, play or loop, and without recording no record key.
The Display then lays out only what is true there, left to right:
the NOTE mark, **visual** (the scene's name), **sound** (the
instrument; "off · Piano" in red while sound is off), **key** (the
song key at rest, "note" and the sounding note or chord while
playing), and the sound key. The window hugs those parts (no holes
where the others were), the dot dividers fall between them, and the
key part is its own door to Play's Key. Screenshots:
`$NOTE_SCRATCH/tmp-ui-build/web-host/web-host-1-boot.png` (rest),
`-3-sound-square.png` (playing, Sound open on the Phase 77's square),
`-4-playing.png` (a chord).

### The audio thread

Everything runs on the worklet's one thread. Measured natively
(`rust/web-session/tests/allocations.rs`, 1,500 quanta of 128 frames per
instrument, a note every 12 quanta, a control every 7, the square every 50):

| Call | Allocates | Worst time (native) |
|---|---|---|
| `pull` | **never** (asserted) | 1–4 ms for 128 frames under the test's load (the render itself) |
| `service` | only when a voice ends (1 small allocation) and once after a Sound square choice (about 170) | 6–250 µs |
| `play` / `release` | about one allocation per note | under 12 µs |
| a pad or knob move | about 200 allocations (the plan chain's batches, the held notes' live fields) | under 25 µs |
| the Sound square's **first** move (choosing the fields) | 2,000–53,000 allocations (building and preparing the track's chain: rooms, tape, plates) | **0.6–7.3 ms** |

`service` used to run the plan-chain sync on every block (about 171
allocations a block); it now runs when something changed it (a plan bound,
a track took or gave back its square), which renders the same bits (the
desktop parity tests still pass).

In Chrome's WebAssembly (`tests/web/engine-worklet.html`'s `engineCost`,
on the page's thread, timer resolution 0.1 ms): a 128-frame quantum of the
test phrase costs a median 1.0–1.2 ms and at worst 1.2–1.9 ms of the 2.67 ms
budget; notes, controls, the pedal and the volume 0–0.6 ms.

### The Sound square's first touch (stage 7)

Before: the square's first move built and prepared the track's chain
inside the quantum that applied it: **1.0–11.3 ms** in Chrome (Organ 10.7,
Piano 9.2, Waves 8.9, Clav 6.6, Bells 6.1, the Phase 77 3.2) and its reset
up to 5.3 ms, so the first touch dropped one to four quanta.

Measured natively, most of that is compiling the fields
(`track_chain`: parsing the definition's sections and the characters and
compiling them, 1–3.4 ms per publication natively), not preparing the
chain (0.25–0.6 ms). The web session now does both ahead, and uses what it
made only when the publication's inputs are exactly those it was made
for, so what is published is the same chain at the same values:

- **Compiled chains are kept** (`chain_parts`, keyed by what decides
  `track_chain`'s result: the instrument, each field as nothing / the
  instrument's own section / a named character, and the body). At
  `install_suite` (the processor's constructor, before any audio runs)
  every stock instrument's square choices are compiled: the first move's
  two steps, the reset's middle step, and what a track keeps from another
  instrument.
- **The first move is prepared** (`prepare_square`: both publications
  built and their chains prepared at the track's current controls). Done
  at install for the starting instrument, then again after an instrument
  change, a reset or a pad or knob move: in `service` once nothing sounds
  and the output is under -60 dBFS, or sooner from the processor, one
  publication per quantum, in a quantum where its measured load is under
  40 % (`prepare_step`). A pad or knob move after it was prepared makes it
  stale (not used; rebuilt from the compiled chain at the move: about
  0.5–1 ms natively).

After (same measurement, the same script: its controls move before the
square, so for the instruments with a pad the prepared move is stale and
the fall-back runs): the first move **0.1 ms for the Phase 77** (the one
instrument the web shows the square for: it has no pad), **0.9–2.4 ms**
for the others (the fall-back, from the compiled chain), the reset
**0.0–0.7 ms**. In the real-time worklet (`tests/web/engine-stress.mjs
--square`, the Phase 77 playing a 3-note chord every second): the quanta
holding the first move, a move, the reset and the first move again cost
1.59, 1.30, 1.99 and 1.23 ms (render included), none over the budget.
Natively (`rust/web-session/tests/allocations.rs`): the square's worst
call went from 0.6–7.3 ms to 5 µs (Phase 77, prepared) and 0.5–1.0 ms
(stale, the others). `pull` still never allocates.

Proof that it changes nothing heard: `rust/web-session/tests/session.rs`
`fields_made_ahead_sound_as_fields_built_when_chosen` (every stock
instrument: first move, moves, reset, first move again after the tails
end, an instrument change and back; bit-identical to a session that builds
every chain when chosen), and the desktop parity tests below, which now run
on the prepared path.

## Performance in the browser (stage 8)

### How it is measured

`tests/web/engine-stress.mjs` (a measurement, not a pass/fail test): the
production processor in a **real-time** `AudioContext` in the private test
Chrome, headless and muted (the engine plays into a gain of 0, Chrome runs
with `--mute-audio`). An AudioWorklet scope has no clock, so for measuring
the page is cross-origin isolated (the runner's server sends COOP/COEP) and
a worker keeps `performance.now()` in a `SharedArrayBuffer` the processor
reads before and after each quantum (`processorOptions.clock`; the
production page passes none and measures nothing this way). Heavy playing,
every instrument, 20 s: a 10-note chord every 0.4 s (keys C2–C7, up again
0.3 s later), the pedal down and lifted for 0.1 s every 5 s, so held keys
and release tails both reach their caps (32 + 32). The first 2 s are left
out. At the default latency (`interactive`: 5.3 ms base latency here, two
quanta per device callback) and with `latencyHint: 'playback'` (21.3 ms,
eight quanta per callback). This Mac (Apple silicon) is a fast machine: a
machine half as fast takes every cost twice ("half speed").

### Heavy playing, before relief (`--relief=off`): ms per 128-frame quantum, budget 2.67

| Instrument | voices | median | p99 | worst | quanta over | real time | half speed p99 |
|---|---|---|---|---|---|---|---|
| Piano | 56 | 1.30 | 1.90 | 2.27 | 0 % | 1.00 | 3.80 |
| Electric piano | 56 | 2.50 | 3.15 | 3.37 | 30 % | 1.00 | 6.31 |
| Organ | 32 | 1.70 | 2.43 | 2.51 | 0 % | 1.00 | 4.85 |
| Clav | 42 | 2.37 | 3.36 | 3.47 | 37 % | 1.00 | 6.71 |
| Bells | 42 | 2.06 | 2.70 | 2.76 | 6 % | 1.00 | 5.40 |
| Waves | 74 | 3.61 | 4.40 | 4.47 | 93 % | **0.77** | 8.80 |
| Bass | 52 | 1.18 | 1.75 | 1.78 | 0 % | 1.00 | 3.50 |
| Analog synth | 42 | 1.69 | 2.24 | 2.44 | 0 % | 1.00 | 4.49 |
| Strings | 52 | 1.92 | 2.55 | 2.59 | 0 % | 1.00 | 5.10 |
| Phase 77 | 45 | 2.18 | 2.95 | 3.06 | 10 % | 1.00 | 5.91 |

(`interactive`; `playback` is within 0.05 ms of it per quantum: the hint
changes the device buffer, not the work. "real time": audio rendered per
wall second; under 1 the output has gaps. With `playback` the Electric
piano and the Clav also fell under (0.98) while `interactive` held 1.00:
a quantum over its time is absorbed when its callback's other quanta are
cheap.) So on this Mac heavy playing is fine for six instruments; the
Electric piano, Clav, Bells and Phase 77 run at the edge, and the Waves
cannot keep up. On a machine half as fast every instrument's heavy playing
is over budget (and the Electric piano, Clav and Waves would be so even at
their median).

### Light playing (a 3-note chord every second; `--square`)

Every instrument: median 0.96–1.20 ms, p99 1.09–1.44, worst 1.52–2.33,
**no quantum over**; half speed p99 2.18–2.89 (just over for the Electric
piano and Waves at their p99, not at their median). Overload relief never
engaged. The Sound square's moments (first move, a move, reset, first move
again) cost 1.0–2.3 ms per quantum, render included.

### What was tried, in order

1. **Waste in the web path.** The processor allocated a `Float32Array`
   view of the output every quantum (garbage on the audio thread): now
   made once and remade only when the memory grows. The state is posted
   23 times a second (a 16-number copy); the rest of the per-quantum
   JavaScript is the 128-frame copy. Measured in Node the render is all but
   the whole cost: nothing else worth taking out.
2. **Build flags.** The engine is built `opt-level=3`, `lto`,
   `codegen-units=1`, `panic=abort`, `+simd128` (confirmed). Adding every
   feature the major browsers all support (`bulk-memory`,
   `nontrapping-fptoint`, `sign-ext`, `mutable-globals`, `multivalue`,
   `reference-types`, `extended-const`): Electric piano dense load 1.189 /
   1.202 of real time against 1.190 / 1.196 (Node, two runs each): no
   change, so not adopted. `wasm-opt` is not installed here (not tried).
3. **A larger internal block.** The engine is no cheaper per frame at 256
   frames than at 128 (Electric piano dense: 1.161 vs 1.164 of real time,
   1.191 vs 1.179): its cost is per voice-frame. Not adopted (it would only
   add 2.7 ms of latency).
4. **Overload relief (web only).** Needed: below.

### Overload relief (the web's only)

`src/web/engine-processor.js`: the processor keeps a running mean (1/32
per quantum) of its own render time, read with `Date.now()` around each
quantum (whole milliseconds, but the difference of two readings is an
unbiased estimate, and the mean is good to a few hundredths of a
millisecond). While the mean is over **90 %** of the quantum's time it
stops the **oldest release tail** every 8th quantum
(`WebSession::shed_tails`: the shared short fade, as past `MAX_RELEASING`)
until the mean is back under **75 %**. Held keys, and keys the pedal holds,
are never touched (`overload_relief_stops_the_oldest_tails_and_never_a_held_key`).
The desktop never calls it; it changes nothing the parity tests play
(offline renders pass `relief: false`). Each state message carries
`relief: {on, engaged, shed, load}`.

When it engages: only in heavy playing, and only on the instruments at
the edge. In the run above with relief on, `interactive`:

| Instrument | engaged (first after) | tails stopped in 20 s | quanta over | real time |
|---|---|---|---|---|
| Electric piano | 7× (2.1 s) | 159 | 1.3 % | 1.00 |
| Clav | 4× (1.0 s) | 295 | 34 % | 1.00 |
| Bells | 2× (1.4 s) | 175 | 1.9 % | 1.00 |
| Waves | 10× (1.0 s) | 453 | 15 % | **1.00** (was 0.77) |
| Strings | 3× (2.9 s) | 70 | 0 % | 1.00 |
| Phase 77 | 3× (2.1 s) | 95 | 2.1 % | 1.00 |
| Piano, Organ, Bass, Analog synth | never | 0 | 0 % | 1.00 |

(`playback` alike; the Organ engaged once there.) The Clav's cost is in
its 32 held keys, which relief leaves alone: it stays at the edge. In
light playing it never engaged on any instrument.

### Why the Clav costs more here (stage 10)

The same heavy pattern rendered at 128-frame quanta through the same
session, natively (release build) and in WebAssembly (Node, the play
build's engine), mean ms per quantum:

| | Piano | Electric piano | Organ | Clav | Bells | Waves | Bass | Analog synth | Strings | Phase 77 |
|---|---|---|---|---|---|---|---|---|---|---|
| native | 0.97 | 1.91 | 1.36 | 1.42 | 1.30 | 2.33 | 0.88 | 1.46 | 1.42 | 1.67 |
| WebAssembly | 1.66 | 3.22 | 2.19 | 2.85 | 2.44 | 3.45 | 1.63 | 2.13 | 2.23 | 2.99 |
| ratio | 1.71 | 1.68 | 1.61 | **2.01** | 1.88 | 1.48 | 1.84 | 1.46 | 1.57 | 1.78 |

Natively the Clav is mid-pack; in WebAssembly it is twice its native
cost, the most of any. A profile of its WebAssembly render (Node
`--cpu-prof`): 22 % `ModalVoice::sample`, **18 % `pow`, 11 % `rem_pio2` and
9.5 % `sin`** (the Rust `libm` in `compiler_builtins`), 10 % the voice
chain's blocks. The Clav is a modal voice: eleven sine modes a key, each
mode's sample a `sin` of its phase and its decay a `powf` of the time
(`rust/dsp/src/lib.rs` `ModalVoice::sample`, `Mode::amplitude`), so 32 held
keys make about 700 `sin` and 700 `pow` calls a frame. Natively those are
Apple's libm; in WebAssembly they are the portable software routines, about
40 % of the Clav's time (the Bells, also modal, is next at 1.88). No waste
was found in the web path: making them cheaper means other math (a sine
table, a running decay multiplier), which changes the Clav's sound on the
desktop too (or, web only, breaks the bit-identity with it). Left as it is.

## The play build (stage 9)

`node scripts/build-release.mjs --play [--out=<folder>] [--download=<url>]` (default: the
temp folder; never inside the repository, never uploaded) writes a
self-contained static folder, `<out>/site`, plus `manifest.json` (every
file, its raw and brotli size and hash, the totals per class) and
`headers.json` (the CSP and the rest, as the release's, with
`'wasm-unsafe-eval'` and without the analytics hosts). It reuses the
release build: its runtime build (protocol check, the Rust core, the
TypeScript), its seed files and reference scanner, its cache-busting
(every `?v=` rewritten to the build's content hash: scripts, styles, both
WebAssembly modules; `host-data.json` takes the same version from its
module's URL) and its service worker stamping. Different:

- **The web engine is the page's own**: `index.html` gets
  `<meta name="note-engine" content="web">` (no `?engine=web` needed;
  `?engine=` still overrides).
- **The engine is built** here (`rust/browser-audio`, feature `desktop`,
  profile `web`, `+simd128`) into `assets/wasm/note_engine.wasm`; no other
  script did.
- **No Rust sources on the site.** The dev page's host read
  `rust/instrument/src/suite.rs` (the stock instruments' order: the ids its
  `include_str!` lines name) and `rust/instrument/src/chain.rs` (the
  shipped characters' list and the square's axis words, `AXIS_NAMES`), and
  each definition and character's JSON. `src/web/host-data.js` does that
  reading; the build runs it and ships the result as
  `src/web/host-data.json` (81 KB).
- **Left out**: Signal (its 777 MB of footage; `index.html` gets
  `<meta name="note-scenes-omit" content="signal">`, which the scene
  catalog reads, so Signal is not listed), the website's piano recordings
  (FLAC), the backing demos (Backing is hidden), the pop-out panel page,
  the website's help. MCP is native and never was in the web files.
- Every URL in it is relative: it runs at any base path with no `<base>`
  (the test serves it under `/play/`).

Sizes (build `0304f20fca190dac`, brotli quality 11):

| Class | Files | Raw | Brotli |
|---|---|---|---|
| images (scene textures, posters, icons) | 25 | 14.97 MiB | 14.37 MiB |
| models (the walk and trek scenes' casts) | 7 | 13.99 MiB | 8.07 MiB |
| WebAssembly (the engine 8.42 MiB → 1.70; the interface's core 2.60 → 0.61) | 2 | 11.02 MiB | 2.31 MiB |
| scripts | 286 | 5.10 MiB | 1.11 MiB |
| data (meshes, the Aquarium's anatomy, host-data.json, the manifest) | 6 | 4.58 MiB | 0.68 MiB |
| styles | 19 | 0.23 MiB | 0.05 MiB |
| other, the page | 6 | 0.03 MiB | 0.01 MiB |
| **total** | **351** | **49.92 MiB** | **26.61 MiB** |

The scenes' images and models are most of it and load only when their
scene is shown; the page, every script and style and both WebAssembly
modules come to 3.47 MiB brotli (not all scripts load on a first visit).

Serve it on this computer only:

```text
node scripts/serve-play.mjs $NOTE_SCRATCH/tmp-ui-build/play-build/site
```

then open `http://127.0.0.1:8080/play/` (`--port=`, `--base=` to change).

## Proof

| Test | What | Result |
|---|---|---|
| `tests/web/engine-worklet.mjs` (in `scripts/test-browser-audio.mjs`) | every stock instrument plays a scripted phrase of page messages (keys, the pedal, pad and knobs, the square, its reset, the volume, release all) through the production processor in an `OfflineAudioContext` in the private test Chrome, against Node rendering the same messages through the same session code at 128-frame quanta | **10 of 10 byte-identical** (the Phase 77 refuses its 3 control moves in both) |
| `tests/web/web-host.mjs` (in `scripts/test-browser-audio.mjs`) | the page boots on the web host, all twelve instruments bind; nothing the web lacks is shown (15 ids) and only the controls in the audit table are; the Display's parts are mark, visual, sound, key and the sound key, and its label says no tempo or time; the transport's, undo, drums, Settings and Home shortcuts reach nothing; a key plays the Piano; the Electric piano chosen in Sound plays and its pad changes it; the Phase 77's Sound square chooses its fields, moves to the top right and changes its sound (centroid, level and tail together), another instrument and back gives the fields back as on the desktop; its Release knob reaches the engine; Play shows only Key; MIDI notes free and In key (Major) as the desktop's policy, every key-up released; the NOTE mark opens "NOTE on the web" (not the app's About) with its words, the key inert without an address, the plate whole at 1440 × 868 and at 960 × 640, Escape puts it away; the first-visit line shown at boot and gone at the first key, and again at 960 × 640 on a first visit; the host's "not available" list stays empty; no console error and no failed load | pass |
| the same, `--play=<play build>/site --download=https://example.invalid/note.dmg` (in `scripts/test-browser-audio.mjs`, after `build-release.mjs --play --download=…`) | the play build served by a throwaway loopback server under `/play/`, the web engine by default, the bundled data; Signal not listed; Get the app a link to the address, in a new tab | pass |
| `rust/native-audio/tests/web_session_parity.rs` | the session against the desktop host (SOUND-CORE.md), now on the prepared-fields path; plus the Sound panel's attack, release and Tone on every instrument; plus an instrument change in mid-phrase (each instrument to the next and back: a release tail ringing, plain and with the square moved before, during and after it); plus an instrument chosen while keys are down and the pedal holds others | the three earlier tests 30 of 30 bit-identical; the panel's sound **10 of 10**; the instrument change **10 of 10 pairs plain and 10 of 10 with the square, bit-identical**; chosen while notes sound **10 of 10 bit-identical** |
| `rust/web-session/tests/session.rs` | fields made ahead sound as fields built when chosen (every instrument); a track keeps its fields across an instrument change; the panel's release and Tone change only the instrument playing; relief stops the oldest tails, never a held key | pass (12 tests; `allocations.rs` 1) |

Audio is measured at the host's tap (an AnalyserNode before the monitor
gain); the page runs muted and the test Chrome with `--mute-audio`.

## An instrument change, as on the desktop (stage 10)

The parity test had found that changing instrument in mid-phrase differed
from the desktop host for four of ten pairs (Piano→Electric piano -25 dBFS,
Electric piano→Organ -16, Strings→Phase 77 -31, Phase 77→Piano -22). Three
causes, found by comparing the desktop's selection
(`rust/src/instrument_selection.rs` `select_steps`, its effects in
`rust/native-audio/src/control/instrument_host.rs`) with `WebSession::select`
and by bisecting the script:

1. **The test's desktop host parked instruments** (the larger part, and not
   the session's): the desktop keeps at most eight custom instruments loaded
   (`residency.rs`, `LOADED_TARGET` = 12 plan slots less 4 spare) and parks
   the ones used longest ago; with the ten stock instruments put, two were
   parked, and the one chosen was loaded again on use, drawing its host
   noise anew: another rendition of the same instrument (the desktop's own
   switched note differed from its fresh one by the same -25 dBFS). The web
   session keeps all ten loaded. The test now pins the ten on the desktop
   host before putting them (`pin_instrument`, as an audition pins one), so
   both play the same loaded instruments.
2. **An instrument without sound defaults** (the Phase 77) starts on the
   desktop from the sound playing now (`starting_sound(current, …)`: the
   outgoing instrument's attack, release and room send); the session gave
   it a fixed start. The session now does as the desktop the first time an
   instrument is chosen (afterward each keeps the sound it was left at, as
   the desktop's stash).
3. **The room send**: the session sent it to the mixer on every change; the
   desktop writes it only when it changes, and a resend restarts the mixer's
   glide (-110 to -123 dBFS, with the square). Now only on a change.

And the desktop's selection lets the player's notes go first
(`ReleasePlayer`); the session now does too (the page already released
every key before it selects, so nothing the page plays changed). Nothing
in the desktop changed; the only desktop-side file touched is the test.

## NOTE on the web (stage 10)

On the web the NOTE mark opens a plate that says how close the page is to
the app, and how to get the app (`src/ui/web-about.ts`; the app's About is
unchanged and still opens on the desktop: `tests/desktop-ui/side-panel.mjs`).
It is the Home plate's build: the kit casing floating centered over the scene
(over the scene alone when it fits above the rail, else the page), its head
the title and the close key, the NOTE mark alive on its own screen, the rest
of what it says on dot-matrix screens in the deal's inks (the labels' tint,
lamps in the Display's value inks, the start line in the selection ink),
two faced keys with drawn glyphs under them. Two sizes, as Home: at pitch 2.5
(738 × 642 at 1440 × 868) and at pitch 2 (600 × 544 at 960 × 640), the
whole plate on screen without scrolling. It closes on its close key, Keep
playing, Escape, a press outside it and a note played. Its words
(`WEB_ABOUT`, also read out by a hidden copy for a screen reader):

- Title: **NOTE on the web**
- *in your browser*: this is NOTE, with / the same instruments / and the
  same sound engine / as the desktop app
- *the desktop app adds*: recording and tracks · drum kits · the mixer and
  effects · saving your songs · export: audio, stems, video · your own
  instruments · MIDI and audio settings · the assistant connection
- *what to expect here*: best in Chrome or Edge, on a computer · a fast
  computer helps with big chords on the richest instruments · press any key
  or click to start sound
- Keys: **Get the app** (or, without an address, **Mac app: coming soon**,
  inert) and **Keep playing**

The address comes from one place, `<meta name="note-download"
content="…">`, which the play build writes from
`build-release.mjs --play --download=<url>` (http or https). With it the key
is a link opening the address in a new tab; without it, a disabled key.

**The first-visit line**: browsers keep a page silent until the first click
or key, so a first visit shows one small kit screen at the top of the scene,
"sound starts when you press a key or click", gone at the first click, key
or touch and remembered (`note.web.sound-hint.v1`). The first-run guide does
not say this (its first step is "Play a note."), so it is not a repeat.

Pictures: `$NOTE_SCRATCH/tmp-ui-build/web-host/web-about-1440.png`,
`web-about-960.png`, `web-sound-hint-960.png`, `web-host-1-boot.png` (the
line at 1440).

The flag is `desktopApp` (true in the app, false from the web host's hook):
the interface still reads what the host can do, not which host it is.

## Not done

- The Sound square on an instrument with a pad (not shown on the web):
  after a pad or knob move its first move is built at once from the
  compiled chain (0.9–2.4 ms in Chrome).
- Overload relief cannot help an instrument whose held keys alone are over
  budget (the Clav, heavy, with the pedal down: its modes' `sin` and `pow`
  in WebAssembly's software math, above). A machine half as fast would be
  over budget in heavy playing on every instrument.
- Not checked: Safari and Firefox (their AudioWorklet and `Date.now()`
  timing), a real speaker, real MIDI hardware, touch, a phone.
- `wasm-opt` (not installed here; checked again at stage 10) and a smaller
  engine (the Piano's tables as a fetched file) are untried.
- There is no signed desktop build to download yet: the play build has no
  address unless given one (`--download=`), and the key reads "Mac app:
  coming soon".
- "NOTE on the web" is not seen on a phone or in Safari or Firefox.

## Decisions to revisit

- The Play build installs both WASM modules and the versioned instrument catalog
  with its offline shell. The audio engine has a 16 MiB precache budget.
- Overload relief's thresholds (90 % on, 75 % off, one tail per 8 quanta)
  are chosen from this Mac's measurements.
