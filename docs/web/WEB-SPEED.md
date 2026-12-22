# The web engine's speed

The browser runs the whole engine on the AudioWorklet's one thread: the page's batches (the song's notes, key-ups, cancels, clicks), the player's keys and pedal, the pull and the service all happen inside `process()`, which has **2.67 ms** for a 128-frame quantum at 48 kHz. This page covers what that thread costs, how it is kept free of allocation, what happens when it cannot keep up, and the costs of the page and picture around it. Figures come from one Apple silicon Mac unless said otherwise.

## Nothing allocated on the audio thread

The note bus, the transport queue, the voice session and the web session keep their storage made ahead. The same types serve both hosts. Each capacity is a point past which storage grows, never a limit, so nothing is refused that would otherwise play.

| Where | How it stores | Made ahead | At capacity |
|---|---|---|---|
| `note_core::transport::TransportQueue` | lists of plain entries in a pool with holder counts, each entry identified by a serial | `QUEUE_CAPACITY` = 512 entries per list, 2 lists, 4 cancellations | a list grows (one allocation); a third list is made |
| `transport::Owner` | up to 22 UTF-16 units inline | every name the hosts make | a longer name allocates |
| `note_core::note_bus::NoteBus` | `operation()` + `begin_in()`: one operation's storage is reused; lights and groups are pooled cells | `max_voices + 8` lights, groups and held keys | a cell is made (one allocation) |
| `note_audio_control::session::Session` | live voices in id order in a `Vec`, cells reused | twice the renderer's 96 voices, plus spares | the `Vec` grows or a cell is made |
| `note_sound_core::MonoVoice`, `HeldNotes` | a stock instrument's id is borrowed | 96 mono voices | as before (one allocation) |
| `note_web_session::WebSession` | sounding voices and queued notes in id order, timer lists recycled | 192 sounding voices (4 timers each), 512 queued notes, 64 keys and held notes per track | one allocation |

Iteration orders that are observable are kept. Tests hold the new storage to the structures it replaced, kept as test oracles: `rust/src/transport.rs` `storage_made_ahead_answers_as_the_queue_it_replaced` (300 random runs of 200 operations) and `rust/src/note_bus.rs` `storage_made_ahead_answers_as_the_bus_it_replaced` (over 50,000 compared steps). `rust/web-session/tests/allocations.rs` runs 9,000 quanta of song notes on four tracks, cancels, player chords past the 32-voice cap and a mono track with **0 allocations** in note-ons, key-ups, cancels, player calls, pulls and services.

A pad or knob move, the Sound square's first choice, an instrument change and a kit change still allocate ([the web host](WEB-HOST.md#the-audio-thread)). The messages the page posts allocate on the JavaScript side.

## Songs that keep up

`tests/web/engine-speed.mjs` is a measurement, not a pass/fail test: pure Node (Node 22's V8, the engine Chromium runs), the play build's engine WebAssembly through the production session code, driven by the page's song control as `host.js` drives it. Each quantum is timed around the batch, the pull and the service. Songs are four tracks, 8 beats looped at 120 bpm: **light** is a note a beat per track, **dense** two notes every half beat per track, 1.5 and 2 beats long. **+ chord** adds an eight-key pedal chord on the armed track, struck every 2 s.

Light songs, with or without the chord, keep up on every instrument without relief. Dense four-track songs on the expensive instruments do not: the Electric piano and Waves run over budget in three quanta of four. With relief they run at a median of 2.1–2.2 ms with 0–6 % of quanta over (single quanta, which a device callback of two quanta absorbs when the other is cheap). The price is audible: tails are shortened, and on most dense songs notes on the other tracks end early.

The table below compares relief off and on (ms per quantum, budget 2.67). It was read in the first seconds after the engine starts, when idle instruments are still settling, so its absolute costs are 0.5–0.9 ms above [steady state](#idle-instruments-sleep). "voices" is the most sounding at once; "deepest level" is how far down relief's order it went.

| song | instrument | voices | median | p95 | p99 | over budget | relief on: voices | median | p95 | p99 | over budget | voices stopped in 10 s | deepest level |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| light | Mix (Piano, EP, Organ, Bass) | 19 | 1.47 | 1.62 | 1.67 | 0.1 % | 19 | 1.50 | 1.64 | 1.71 | 0.0 % | 0 | – |
| dense | Mix | 50 | 2.32 | 2.55 | 2.62 | 0.2 % | 50 | 2.14 | 2.39 | 2.52 | 0.0 % | 70 | 2 |
| light + chord | Mix | 30 | 1.68 | 1.84 | 1.92 | 0.1 % | 30 | 1.71 | 1.87 | 1.95 | 0.0 % | 0 | – |
| dense + chord | Mix | 59 | 2.53 | 2.76 | 2.90 | 16.9 % | 56 | 2.21 | 2.43 | 2.51 | 0.0 % | 95 | 3 |
| light | Electric piano | 25 | 1.66 | 1.97 | 2.02 | 0.0 % | 25 | 1.68 | 2.01 | 2.08 | 0.1 % | 0 | – |
| dense | Electric piano | 59 | 2.93 | 3.22 | 3.34 | 75.3 % | 50 | 2.17 | 2.51 | 2.67 | 1.0 % | 201 | 3 |
| light + chord | Electric piano | 40 | 2.22 | 2.41 | 2.54 | 0.1 % | 40 | 2.12 | 2.39 | 2.52 | 0.1 % | 13 | 1 |
| dense + chord | Electric piano | 68 | 3.30 | 3.62 | 3.75 | 97.8 % | 53 | 2.17 | 2.53 | 2.69 | 1.2 % | 243 | 3 |
| light | Clav | 8 | 1.22 | 1.45 | 1.52 | 0.0 % | 8 | 1.21 | 1.44 | 1.52 | 0.0 % | 0 | – |
| dense | Clav | 32 | 2.20 | 2.72 | 2.82 | 6.2 % | 32 | 2.01 | 2.51 | 2.66 | 0.9 % | 133 | 3 |
| light + chord | Clav | 24 | 1.72 | 2.04 | 2.31 | 0.0 % | 24 | 1.72 | 2.02 | 2.28 | 0.0 % | 0 | – |
| dense + chord | Clav | 44 | 2.71 | 3.26 | 3.40 | 54.7 % | 42 | 2.15 | 2.67 | 2.93 | 4.9 % | 234 | 4 |
| light | Waves | 16 | 1.56 | 1.79 | 1.86 | 0.0 % | 16 | 1.55 | 1.78 | 1.82 | 0.0 % | 0 | – |
| dense | Waves | 52 | 2.99 | 3.36 | 3.48 | 73.9 % | 49 | 2.15 | 2.60 | 2.67 | 1.1 % | 239 | 3 |
| light + chord | Waves | 32 | 2.02 | 2.48 | 2.55 | 0.2 % | 32 | 1.88 | 2.37 | 2.50 | 0.0 % | 30 | 4 |
| dense + chord | Waves | 68 | 3.55 | 4.02 | 4.20 | 97.7 % | 50 | 2.14 | 2.69 | 2.85 | 6.3 % | 269 | 4 |
| light | Phase 77 | 12 | 1.36 | 1.54 | 1.57 | 0.0 % | 12 | 1.36 | 1.56 | 1.62 | 0.1 % | 0 | – |
| dense | Phase 77 | 44 | 2.53 | 2.85 | 2.95 | 29.6 % | 40 | 2.13 | 2.51 | 2.70 | 1.3 % | 178 | 3 |
| light + chord | Phase 77 | 24 | 1.72 | 1.99 | 2.08 | 0.0 % | 24 | 1.74 | 2.00 | 2.12 | 0.0 % | 0 | – |
| dense + chord | Phase 77 | 48 | 2.82 | 3.19 | 3.34 | 65.1 % | 48 | 2.19 | 2.57 | 2.75 | 2.7 % | 216 | 3 |
| light | Bells | 8 | 1.16 | 1.38 | 1.43 | 0.0 % | 8 | 1.16 | 1.38 | 1.42 | 0.0 % | 0 | – |
| dense | Bells | 32 | 2.01 | 2.35 | 2.44 | 0.1 % | 32 | 2.01 | 2.33 | 2.37 | 0.1 % | 0 | – |
| light + chord | Bells | 24 | 1.55 | 1.90 | 2.07 | 0.1 % | 24 | 1.54 | 1.88 | 2.04 | 0.0 % | 0 | – |
| dense + chord | Bells | 48 | 2.41 | 2.83 | 3.03 | 15.7 % | 48 | 2.05 | 2.54 | 2.74 | 2.1 % | 165 | 4 |

Natively the same songs cost about the same: dense mix mean 2.57 ms against 2.31 in WebAssembly (LTO, one codegen unit, simd128), light mix 1.52.

## Overload relief

`src/web/relief.js`, used by the worklet and by the speed reading. The desktop never calls it, and the parity tests assert the session's relief count is 0 in every block. It allocates nothing.

The processor keeps a running mean (1/32 per quantum) of its own render time, read with `Date.now()`: whole milliseconds, but the difference of two readings is an unbiased estimate. The audio's strain is one phase:

- `clear`: the mean is under 90 % of the quantum's time, or has come back under 75 %;
- `strained`: it went over 90 %. The processor publishes the phase, the host puts it in health as `audioPressure.strain`, and the [picture governor](#the-picture-governor) steps down on its first strained window;
- `relieving`: still strained `GRACE_SECONDS` later. One voice stops every 8th quantum, every 2nd while the mean is over the whole quantum, each with the shared short fade.

`GRACE_SECONDS` is 0, so voices are shed as soon as the strain begins. A 2 s grace, meant to let the picture give way first, was rejected: a held Waves chord ran over budget in 43–47 % of quanta during the grace against about 2 % without it (peak voices 62 against 38), because the picture cannot give the audio thread its time back.

`WebSession::shed_tails` picks the voice, oldest first within each class (a tail decays as it ages):

1. the release tails of song notes on tracks the player is not playing;
2. the release tails of song notes on the armed track;
3. song notes still sounding on tracks the player is not playing (never one built ahead and not yet due);
4. the player's own release tails.

Never a key the player or the pedal holds, a song note held on the armed track, or a drum hit. When what relief may not touch is over budget by itself, the quantum overruns: the output has a gap, but the engine does not fault or stall, and the song stays in time. Each state message carries `relief: {on, engaged, shed, load, level}`, and `host.js` logs `NOTE: the engine cannot keep up; shortening <what>.` as the level deepens. `rust/web-session/tests/session.rs` checks the order.

## Idle instruments sleep

`note_dsp::mixer` (both hosts) stops running a bus chain once its input has been silent for `tail_frames()` plus `CHAIN_IDLE_SECONDS` (4 s). The next sound, onset or parameter change wakes it in the same frame. A **freshly configured** chain starts counting from 0, so it runs on silence for its whole tail plus 4 s before it may sleep. That is deliberate: a prepared chain's wow, flutter, delay wobble and reverb modulation start from rest and its parameters glide from their prepared values. When chains started asleep, that settling landed on the first note (a tape's wow read three times its depth, and an echo came in under its level). For the same reason, running only the chains of instruments in use was rejected: a cold chain would settle on its first note, or delay it.

The suite installs every instrument and the default kit at start, so they settle together: most sleep 8–12 s after the engine starts, the plate reverbs at about 28 s. Nothing playing costs about 1 ms a quantum at first and **0.09–0.10 ms** once asleep. An instrument change does not restart the window (the chains are installed once and a selection only routes); a Sound square move does, since its chains are configured again.

The same songs in the start-up window and after it (`--skip=2` and `--skip=30`, 10 s each, relief off, load 2.0–4.9, ten stock instruments):

| case | voices | start median | start p99 | start over | steady median | steady p99 | steady over |
|---|---|---|---|---|---|---|---|
| nothing playing | 0 | 1.04 | 1.16 | 0 % | **0.09** | 0.13 | 0 % |
| drums alone | 9 | 1.09 | 1.21 | 0 % | 0.24 | 0.28 | 0 % |
| light mix | 19 | 1.65 | 1.86 | 0 % | 1.06 | 1.21 | 0 % |
| dense mix | 50 | 2.53 | 2.89 | 19.7 % | 1.96 | 2.18 | 0 % |
| light mix + chord | 30 | 1.85 | 2.10 | 0 % | 1.26 | 1.55 | 0 % |
| dense mix + chord | 59 | 2.71 | 3.13 | 57.8 % | 2.15 | 2.46 | 0.1 % |
| light mix + drums | 27 | 1.69 | 1.98 | 0.3 % | 1.29 | 1.54 | 0.1 % |
| dense mix + drums | 59 | 2.57 | 3.09 | 30.4 % | 2.15 | 2.43 | 0 % |
| light Electric piano | 25 | 1.84 | 2.25 | 0.2 % | 1.09 | 1.28 | 0 % |
| dense Electric piano | 59 | 3.16 | 3.68 | 85.9 % | 2.36 | 2.73 | 1.7 % |
| light Electric piano + chord | 40 | 2.40 | 2.70 | 1.9 % | 1.60 | 1.93 | 0 % |
| dense Electric piano + chord | 68 | 3.50 | 4.50 | 99.9 % | 2.73 | 3.09 | 62.2 % |
| dense Electric piano + drums | 67 | 3.17 | 3.60 | 91.8 % | 2.52 | 2.87 | 13.5 % |
| light Clav | 8 | 1.36 | 1.80 | 0 % | 0.47 | 0.75 | 0 % |
| dense Clav | 32 | 2.44 | 3.39 | 27.5 % | 1.57 | 2.13 | 0 % |
| light Clav + chord | 24 | 1.87 | 2.51 | 0.1 % | 1.02 | 1.68 | 0.3 % |
| dense Clav + chord | 44 | 2.90 | 3.63 | 66.9 % | 2.15 | 2.76 | 3.8 % |
| light Waves | 16 | 1.71 | 2.06 | 0.4 % | 0.83 | 1.09 | 0 % |
| dense Waves | 52 | 3.16 | 3.69 | 77.1 % | 2.41 | 2.92 | 11.8 % |
| light Waves + chord | 32 | 2.16 | 2.79 | 4.9 % | 1.52 | 2.09 | 0.5 % |
| dense Waves + chord | 68 | 3.70 | 4.34 | 99.3 % | 3.01 | 3.54 | 92.5 % |
| light Phase 77 | 12 | 1.51 | 1.84 | 0.2 % | 0.60 | 0.76 | 0 % |
| dense Phase 77 | 44 | 2.72 | 3.35 | 55.9 % | 1.89 | 2.22 | 0 % |
| light Phase 77 + chord | 24 | 1.90 | 3.24 | 1.8 % | 0.97 | 1.38 | 0.3 % |
| dense Phase 77 + chord | 48–52 | 3.02 | 3.83 | 69.9 % | 2.19 | 2.64 | 0.9 % |
| light Bells | 8 | 1.28 | 1.56 | 0.1 % | 0.42 | 0.62 | 0 % |
| dense Bells | 32 | 2.14 | 2.58 | 0.5 % | 1.35 | 1.61 | 0 % |
| light Bells + chord | 24 | 1.66 | 2.19 | 0 % | 0.80 | 1.29 | 0 % |
| dense Bells + chord | 48 | 2.53 | 3.16 | 28.5 % | 1.75 | 2.31 | 0.2 % |

With relief on, the three dense single-instrument songs (Electric piano + chord, Waves, Waves + chord) still need it in steady state: that is the voices' own cost.

| case | start median | start over | steady median | steady over | relief engaged, voices stopped, deepest level (whole run) |
|---|---|---|---|---|---|
| dense mix | 2.14 | 0.1 % | 1.97 | 0 % | 6, 133, 3 |
| dense mix + chord | 2.16 | 0.5 % | 2.10 | 0.5 % | 10, 205, 3 |
| dense Electric piano | 2.17 | 1.3 % | 2.15 | 1.0 % | 27, 537, 3 |
| dense Electric piano + chord | 2.12 | 3.0 % | 2.16 | 0.7 % | 33, 717, 3 |
| dense Waves + chord | 2.20 | 4.5 % | 2.19 | 1.3 % | 25, 864, 4 |

At half speed (`--slow=2`, every cost taken twice, relief on):

| case | start: voices, median, over | steady: voices, median, over |
|---|---|---|
| nothing playing | 0, 2.08, 0.6 % | 0, **0.19**, 0 % |
| light mix | 16, 2.44, 12.7 % | 19, 2.10, 0 % |
| dense mix | 25, 2.76, 63.4 % | 28, 2.20, 4.0 % |
| light mix + chord | 17, 2.71, 54.6 % | 29, 2.08, 0.7 % |
| light Electric piano | 17, 2.26, 0.5 % | 24, 1.92, 0 % |
| light Electric piano + chord | 21, 2.98, 60.3 % | 25, 2.01, 1.0 % |
| 8 held keys, Electric piano | 8, 2.76, 57.6 % | 8, **0.98**, 0 % |
| 16 held keys, Electric piano | 16, 3.36, 70.1 % | 16, **1.50**, 0 % |

On this Mac in steady state the fixed cost is about 0.1 ms, leaving about 2.3 ms before relief: about 55 voices of the Electric piano, Waves, Bells or Phase 77 (about 0.04 ms each), about 40 of the Clav, and more than the 96-voice pool of the Piano. A machine half as fast has room for about 25 voices of the expensive instruments.

## Resting chains

A chain hearing exact silence checks every 128 frames whether every block, fed zeros, would play exact zeros with its signal state staying as it is (`note_dsp::chain::Chain::process`, both hosts). Then each frame only moves what processing would have moved on the silence: LFO, sweep and rotor phases, tape wander and dropout generators, control clocks and glides, loudness and compressor decay. A resting chain therefore **is** the running chain: it wakes exactly where running would have been. Blocks that cannot tell when they rest (noise floor, limiter, dynamic EQ, impulse, spring, amp, crush, flanger, soundboard, string resonance, a compressor keyed by anything but its own input) keep their chain running.

| chain | rests after |
|---|---|
| Bells, Waves, Strings, Tight kit | 0.003 s |
| Clav, Bass, Analog synth | 0.28 s |
| Electric piano | 0.55 s |
| Organ | 0.90 s |
| Piano, Phase 77, Basement kit, Boom kit | not before the mixer's sleep (tail plus 4 s), as before |
| Dust kit | never (its noise floor crackles on, by design) |

The four that do not rest: a biased saturation starts by letting the rounding of its operating point (about 1e-8) through its DC blocker, which reaches the reverb, whose input all-passes then hold the smallest f32 subnormal going round for ever. It never plays, but it is state.

The waveshaper's convolutions also run in WebAssembly SIMD (`rust/dsp/src/waveshaper.rs`, `History::convolve_many`), in the NEON path's order, with sums equal to the scalar ones bit for bit. The worklet's own JavaScript makes nothing per quantum: messages are kept and refilled from pools and read through one float64 view.

The output is unchanged, bit for bit: `rust/instrument/tests/chain_rest.rs` compares resting against `set_resting(false)` for every stock instrument, kit and character chain and hand-built chains, and `rust/web-session/tests/rest.rs` does the same for whole web sessions.

Speed with SIMD and resting, ms per 128-frame quantum:

| case | before median | before p99 | after median | after p99 |
|---|---|---|---|---|
| nothing playing, the first second (`idle:mix`, `--skip=0`) | 1.06 | 1.17 | **0.43** | 0.61 |
| nothing playing, after 30 s | 0.10 | 0.12 | 0.10 | 0.29 |
| after an instrument change (at 30 s, the next 2 s) | 0.10 | 0.14 | 0.10 | 0.17 |
| after a Sound square move on every track (at 30 s, the next 2 s) | 0.47 | 0.53 | **0.23** | 0.45 |
| light four-track mix (2-8 s) | 1.74 | 1.96 | **1.23** | 1.49 |
| dense four-track mix (2-8 s) | 2.69 (56 % over) | 3.04 | **2.18** (2.4 % over) | 3.06 |
| dense mix + drums (2-8 s) | 2.76 (72 % over) | 4.55 | **2.16** (0 % over) | 2.42 |
| dense mix, after 30 s | 2.11 | 2.57 | **1.92** | 2.25 |
| dense mix + drums, after 30 s | 2.30 | 2.71 | **2.12** | 4.54 (one stall) |

Held voices with the pedal down, 2–5 s after the start, where an older computer chokes:

| instrument | voices | before median | before p99 | before over | after median | after p99 | after over |
|---|---|---|---|---|---|---|---|
| Piano | 8 | 1.26 | 1.36 | 0.0 % | **0.58** | 0.64 | 0.0 % |
| Piano | 16 | 1.34 | 1.44 | 0.0 % | **0.66** | 0.74 | 0.0 % |
| Piano | 32 | 1.41 | 1.53 | 0.0 % | **0.73** | 0.86 | 0.0 % |
| Electric piano | 8 | 1.41 | 1.51 | 0.0 % | **0.80** | 0.92 | 0.0 % |
| Electric piano | 16 | 1.72 | 1.83 | 0.0 % | **1.10** | 1.18 | 0.0 % |
| Electric piano | 32 | 2.33 | 2.52 | 0.0 % | **1.67** | 1.81 | 0.0 % |
| Organ | 8 | 1.47 | 1.60 | 0.0 % | **0.86** | 0.97 | 0.0 % |
| Organ | 16 | 1.82 | 1.99 | 0.0 % | **1.24** | 1.37 | 0.0 % |
| Organ | 32 | 2.48 | 2.72 | 1.7 % | **1.97** | 2.61 | 0.9 % |
| Clav | 8 | 1.54 | 1.62 | 0.0 % | **0.96** | 1.05 | 0.0 % |
| Clav | 16 | 2.06 | 2.29 | 0.0 % | **1.47** | 1.63 | 0.0 % |
| Clav | 32 | 3.10 | 3.66 | 99.9 % | **2.27** | 2.57 | 0.5 % |
| Bells | 8 | 1.40 | 1.63 | 0.0 % | **0.77** | 0.87 | 0.0 % |
| Bells | 16 | 1.71 | 2.00 | 0.0 % | **1.11** | 1.26 | 0.0 % |
| Bells | 32 | 2.38 | 2.76 | 2.9 % | **1.74** | 1.89 | 0.0 % |
| Waves | 8 | 1.41 | 1.60 | 0.1 % | **0.82** | 0.96 | 0.0 % |
| Waves | 16 | 1.76 | 2.00 | 0.1 % | **1.16** | 1.32 | 0.0 % |
| Waves | 32 | 2.48 | 2.95 | 19.6 % | **1.83** | 2.04 | 0.0 % |
| Bass | 8 | 1.31 | 1.65 | 0.0 % | **0.68** | 0.78 | 0.0 % |
| Bass | 16 | 1.46 | 1.76 | 0.0 % | **0.84** | 0.97 | 0.0 % |
| Bass | 32 | 1.64 | 1.85 | 0.1 % | **1.02** | 1.20 | 0.0 % |
| Analog synth | 8 | 1.34 | 1.52 | 0.0 % | **0.76** | 0.87 | 0.0 % |
| Analog synth | 16 | 1.61 | 1.85 | 0.1 % | **1.01** | 1.10 | 0.0 % |
| Analog synth | 32 | 2.12 | 2.31 | 0.1 % | **1.55** | 1.89 | 0.4 % |
| Strings | 8 | 1.28 | 1.52 | 0.2 % | **0.64** | 0.89 | 0.0 % |
| Strings | 16 | 1.49 | 1.65 | 0.0 % | **0.82** | 1.02 | 0.0 % |
| Strings | 32 | 2.04 | 2.25 | 0.0 % | **1.35** | 1.56 | 0.0 % |
| Phase 77 | 8 | 1.49 | 1.65 | 0.0 % | **0.75** | 1.26 | 0.0 % |
| Phase 77 | 16 | 1.86 | 2.28 | 0.3 % | **1.10** | 1.20 | 0.0 % |
| Phase 77 | 32 | 2.50 | 2.79 | 8.6 % | **1.68** | 1.85 | 0.0 % |

SIMD alone takes 0.15–0.3 ms off a quantum while voices play; resting takes the start-up window from about 0.9 ms to about 0.3 ms. In steady state the mixer's sleep already did most of the latter.

## Changes not made

Each of these changes the sound, so none is in the engine:

- **A lower voice cap.** Held voices cost, per voice per quantum: Piano 0.007 ms, Bass 0.014, Strings 0.028, Synth 0.033, Electric piano 0.036, Phase 77 0.039, Bells 0.040, Waves 0.042, Organ 0.046, Clav 0.054. A cap of 32 would take 0.6–1.5 ms off the worst quanta of dense songs, but steal tails and pedal chords sooner; relief does this only when needed.
- **Bus saturation at 1x** instead of 2x/4x: saves 0.01–0.05 ms per playing track, but aliases audibly (at 18 dB of drive, 2x keeps aliases near -39 dBc and 4x under -60).
- **No instrument room on a slow machine**: saves about 0.02–0.03 ms per playing chain, but each instrument loses its room.
- **Letting the four chains above rest** (flush the reverb's all-passes, or start a biased saturation's DC blocker at its operating point): about 0.075 ms per chain while they would otherwise run, inaudible, but it changes output bits, so every reference render would move.
- **A larger device buffer** (`latencyHint: 'balanced'` or `'playback'`): saves no CPU. An engine pull costs its frames and nothing more (128 frames cost the same as one, two or four pulls), so bigger internal blocks save nothing either. A larger buffer only absorbs a slow quantum in its neighbors, at 2.7 ms of key latency per 128 frames.
- **Cheaper modal math** for the Clav and Bells (a sine table and a running decay): changes their sound slightly on both hosts.

## The page's own work

The song control runs on the page's main thread, so its cost shows as dropped frames. It publishes the song by revision: each part of the lanes is kept serialized with a revision (`rust/src/web_control.rs` `lanes_since`; `src/web/state-lane.js`), and a poll returns only the parts that moved. The song (notes, takes, document) moves with the loop revision; a recording pass sends only the notes drafted since the host's copy. The control is pumped only when its next timer is due (every answer carries `next`); stopped with the click off, nothing is pumped. The looper ticks every 25 ms and schedules notes 100 ms ahead, so a timer a few ms late is safe. The interface's canvases draw at most 60 times a second (`createFrameCap()` in `src/core/frame-loop.ts`).

Rebuilding the whole song on every poll was the design this replaced. Measured with `tests/perf/control-speed.mjs` (four tracks, 3,840 notes, a drum groove, Node 22):

Rebuilding everything on every poll:

| case | pumps/s | pumps ms/s | polls/s | poll mean ms | poll worst | polls ms/s | **total ms/s** |
|---|---|---|---|---|---|---|---|
| empty song | 123 | 0.39 | 10 | 0.05 | 0.10 | 0.54 | 0.9 |
| song, stopped | 123 | 0.53 | 10 | 18.6 | 19.4 | 186 | **187** |
| playing | 123 | 1.74 | 10 | 18.7 | 19.2 | 187 | **188** |
| recording (600-note pass) | 123 | 1.84 | 10 | 35.2 | 38.5 | 352 | **354** |
| recording + keys | 131 | 2.23 | 10 | 35.2 | 38.6 | 352 | **355** |

By revision:

| case | pumps/s | pumps ms/s | polls/s | poll mean ms | poll worst | polls ms/s | **total ms/s** |
|---|---|---|---|---|---|---|---|
| empty song | 0 | 0 | 10 | 0.04 | 0.07 | 0.37 | 0.4 |
| song, stopped | 0 | 0 | 10 | 0.04 | 0.06 | 0.35 | **0.35** |
| playing | 39 | 1.49 | 10 | 0.04 | 0.08 | 0.41 | **1.9** |
| recording (600-note pass) | 40 | 1.25 | 10 | 0.16 | 0.23 | 1.58 | **2.8** |
| recording + keys | 48 | 1.42 | 10 | 0.16 | 0.18 | 1.55 | **3.0** |

An edit costs one rebuild of the song part on the next poll (7 ms at 3,840 notes). A state poll with nothing changed costs 0.035 ms against 18.5 ms. `rust/src/web_control_tests.rs` and `tests/state-lane.mjs` hold the composed lanes to the whole ones.

The interface core's build profile no longer matters for periodic work; it only changes the rebuild after an edit:

| `note_core.wasm` | bytes | brotli | gzip | poll, nothing changed (whole lanes) | poll after an edit (by revision) | after: recording, total ms/s |
|---|---|---|---|---|---|---|
| `opt-level = "z"` (kept) | 2,919,440 | 685,503 | 910,516 | 19.9 ms | 7.1 ms | 3.1 |
| `"s"` | 3,638,678 | 776,037 | 1,058,311 | 13.7 ms | 4.8 ms | 2.4 |
| `3` | 4,749,289 | 902,722 | 1,287,336 | 10.5 ms | 3.6 ms | 2.0 |
| `3` + `simd128` | 4,685,943 | 898,106 | 1,272,962 | 9.8 ms | 3.6 ms | 1.8 |

`opt-level = "z"` is kept: `3` exceeds the 4 MiB offline precache budget for this file (`RUST_CORE_PRECACHE_LIMIT`).

The desktop's delivery (`src-tauri/src/delivery.rs`) sends the whole loop lane on each poll while a pass records.

## The picture governor

`src/core/scene-quality.ts`. The Rust model (mean frame interval over 2 s windows) sets a scale, and a second limit, the hitch scale, catches what a mean misses. The scale drawn is the smaller of the two.

| Input | Where it comes from | Effect |
|---|---|---|
| Long frames | the same drawn-frame intervals the Rust model samples | a frame longer than 2.5x the previous 1 s window's median is a long frame; 3 in a window (2 while recording) make it rough |
| Audio pressure | `reportPicturePressure({audio})`, fed by `src/core/picture-pressure.ts` from the host's health | any frame drawn while the audio is strained makes the window rough |
| The take | the transport's phase (`recording`, `overdubbing`) | steps after 1 rough window instead of 2; recovers after 16 calm windows instead of 8 |

It steps down 0.1 from what is drawn (to a floor of 0.5) after 2 rough 1 s windows in a row, 1 while recording or under audio strain, and up 0.05 after 8 calm windows (16 while recording). Long frames are not counted for 3 s after a scene is entered, gaps over 200 ms are ignored, and `?quality=off` or a fixed number bypasses the layer. With no long frames and no pressure the hitch scale stays exactly 1.

The state is published as `pictureQuality()`, on `<html data-picture-quality …>`, in `NoteDesktop.diagnostics().picture` and on the stats line. Audio pressure is the worklet's strain on the web. On the Mac it is `health.audioPressure.overruns` and `.lateNotes`, cumulative counts; the audio reads strained for 1 s after either rises.

Pool, Aquarium, Galaxy and the Dance Floor take a `setRenderScale`; Living Garden has its own controller.

Work is also skipped where the full-quality result is identical:

| Change | Why the full-quality picture is identical |
|---|---|
| Signal copies a video into its texture only when it has a new picture (`scenes/gl/video-frames.ts`, used for the shot and for a loaded video file) | The texture already holds the frame it was last given. A copy is made for a video not copied yet (whatever its state), a seek that has landed, a presented frame where the browser announces them (`requestVideoFrameCallback`), else when its `currentTime` moved; a paused video's picture is the one at its `currentTime`. One caveat, not a pixel change by design: where frames are announced, a frame is copied in the rendering update whose callbacks announced it, which is the update it is presented in. Uploads: 24 a second for a 24 fps shot (was 60), none while paused or seeking (was one per frame). Shimmer keeps its own, stricter rule. |
| Pool's canvas is not multisampled (`antialias:false`) | Every scene pass draws into its own (not multisampled) target; the canvas receives only the full-screen post quad (tested from the source), so all its pixels are fully covered and the resolve returns the shaded value. Caveat: the quad is two triangles; along their shared diagonal a multisampled pixel averaged both triangles' shading of the same pixel center, which can differ from one triangle's in the last bits of the interpolated `vUv` (the grain uses `gl_FragCoord`, so it is unaffected). At worst a 1/255 step on a one-pixel diagonal line. three's own multisampled targets do not follow the canvas setting (transmission is always 4 samples; only XR reads it: tested). |
| Shimmer skips the treatment's passes (emitters, their blur, gusts, composite, halation: 8 of 16 draws) when `Math.fround(treat) === 0` | The final pass draws `mix(plain, treated, u_treat)`; the uniform is a 32-bit float, so once treat rounds to 0.0 (below 2^-150, about 62 s after the last gust at tau 0.6 s) the result is exactly `plain` (x*1 + y*0, or x + (y-x)*0, with a finite y). The threshold is exact zero, not "below one 8-bit step": a contribution below 1/255 can still move a value across a rounding boundary. The skipped passes keep no state between frames (each reads only this frame's source, analysis and fixed fields: tested from the shaders), and the source, analysis and samples still run every frame. One caveat: the sampled analysis is read back asynchronously, and when it lands depends on how busy the GPU is; a lighter GPU can make it land a frame sooner. |
| Shimmer's sample reads fill kept buffers; its blur kernels are made once per sigma | Same values, same sort, same order; a new analysis copies them. At rest no Float32Array is made per frame (was 5 per read plus 6 kernels a frame; tested). |
| The main loop asks for the take's canvas only while a film take records | `captureFrame` copies nothing without a film surface (its gate), and `activeCanvas()` is a read-only query; the recorder now says `filming`. |
| The audio-track input meters draw on the 60-a-second cap | Like the Display, timeline and Mixer meters: identical at 60 Hz; on a 120 Hz screen they paint every other refresh (a meter, not the scene). |

Not done because identity is not clear: capping Cumulus on very large screens (it would change the look), dropping the Dance Floor's canvas multisampling (its cast mode draws straight to the canvas), skipping Signal's sort at zero mask (it changes which frame the next sort reads), and turning off `preserveDrawingBuffer` in Signal and Prism (a film copies the canvas).

## Square preparation

The web session builds [the Sound square's first move](WEB-HOST.md#the-sound-squares-first-touch) ahead of time. That work runs inside the span relief times, and only for an instrument whose square the page shows.

## Latency and recovery details

- **The live-key lead.** The web applies a key on the renderer's own thread at a quantum boundary, so it starts live keys at `WEB_LIVE_LEAD_SECONDS` (2 ms) rather than the desktop's 12 ms (`rust/browser-audio` `suite::new_engine`). Key to first sample is 17.48 ms against 27.48 ms (`rust/browser-audio/tests/suite_lead.rs`). Song notes keep their own moments; live drum pads keep the desktop's lead.
- **A key's age.** The interface sends each live note and pad hit with `age`, the milliseconds since its event, so a key that waited for a busy main thread is recorded where it was played. It still sounds on arrival (`tests/web-host-key-age.mjs`).
- **A failed service is retried** on the following quanta (`src/web/service-health.js`) and becomes a reported fault only after 64 failures in a row. The renderer's own faults are final.
- **Start-up compiles.** `compileWasm` (`src/core/wasm-module.ts`) compiles while downloading when the server sends `application/wasm`, and from bytes otherwise, once per address per page. The app and the host's song control share one compile of `note_core.wasm`. The engine is still built in the processor's constructor, since an AudioWorklet has no other thread.

## Checks

The Node tests run headless. `tests/web-audio-strain.mjs`, `tests/web-engine-processor.mjs`, `tests/picture-governor.cjs`, `tests/picture-pressure.mjs`, `tests/frame-cap.cjs` and `tests/web-wasm-compile.mjs` cover the behavior above; the `tests/picture-governor.cjs` run is `NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs tests/picture-governor.cjs`. Node's V8 stands for Chromium here: AudioWorklet timing in Safari and Firefox, and picture timing on a real screen, are not covered by these figures.
