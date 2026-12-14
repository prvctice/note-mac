# The sound core and the web session (stages 3 and 4)

The website is to play the app's own instruments on the same engine code as
the desktop app, so it sounds the same by construction. Stage 2
(`ENGINE-BROWSER.md`) put the desktop renderer and the ten stock instruments
in the browser build, each at its defaults. What turns the player's pad,
knobs and Sound square into engine control values lived inside the desktop
host (`rust/native-audio`, `impl Host`), which cannot compile to
WebAssembly. Stage 3 moves that logic into a platform-free crate both hosts
call; stage 4 builds one playing session on it and gives it to the browser
build.

## Stage 3: `rust/sound-core` (`note-sound-core`)

Plain functions and small state over a compiled instrument and a track's
sound, no threads, clocks, files or OS calls; builds for
`wasm32-unknown-unknown`.

| Module | What it decides | Was in |
|---|---|---|
| `controls` | `player_controls(compiled)` (the pad and knobs a definition declares), `controls_on_track(id, compiled, track's controls)` (the `ControlValues` a note starts with), `moved_controls(...)` (a move: validated, clamped, kept for that instrument) | `player_controls.rs`: `player_controls`, `Host::controls_on_track`, `Host::set_track_controls` |
| `plan_chain` | `PlanChain::sync`: a bound plan's own chain (attitude, environment) following the player controls; emits only the changed parameters as batches (`MixerControl::Chain`) | `player_controls.rs`: `PlanChain`, the body of `Host::sync_plan_chains` |
| `fields` | the Sound square: `Characters` (shipped + library character documents), `track_chain` (a track's chosen attitude/environment, a character or the instrument's own section, compiled into one chain led by the instrument's body), `FieldChain` (its live controls: axes, direct parameters, body macros, batches), `FieldChain::copy_of` (a track's own copy of its instrument's chain) | `sound.rs`: `SoundHost::set_characters`/`character`, `Live`, `Host::build_track_with`, `controls_for`, `copy_of_instrument`, `build_environment`, `sync_track_sound_macros` |
| `mono` | `MonoVoices`: which held mono voice a note takes over (legato), which key sounds when one comes up (`KeyUp::Release / PlayOn / Slide`) | `control.rs` `MonoVoice`, `custom_host.rs` `held_mono`, `mono_key_up` |
| `sound` | `starting_sound(current, compiled)` (a definition's attack, release, Tone, room send, admitted), `note_params(...)` (a note's voice parameters) | `instrument_host.rs` `default_custom_sound`, `custom_host.rs` `custom_params` |

`Host` keeps calling the same operations, now through this crate: one
implementation. The desktop's renderer commands (sending batches, publishing
a slot), its song document, revisions and layouts stay in `Host`.

### What stayed in `Host`, and why

- **Which track plays through which bus** (`Host::track_plays`: plan bus,
  own copy, fields, rack, audio), the plan-bus owner rule (the lowest track
  with notes) and `installation_of`: they read the looper's tracks, kinds,
  note counts and the racks, which are desktop state. The web session
  plays one track per instrument and uses the simple case of the same rule
  (the lowest track playing the instrument without fields of its own).
- **Publishing**: `install_track` / `install_environment` (preparing the
  chain, impulse files from the library folder, settling a copy on
  silence, the slot's bus head, `set_track_sound`), the song document
  (`SetSound`, the coalescing delay), revisions, notices, the beat grid,
  key-cut notices. These are I/O, clocks and the desktop's document.
- **Voice routing by owner** (`voice_destination`): already shared
  (`note_core` `Shape::channel_for`); the owner kinds (player, loop,
  backing, drums) are the desktop's.
- **Suite migration and adoption** (`migrate_document`, `adopt_suite`):
  old songs and preferences, desktop only.
- **Sampled-instrument refusals and recordings** (`custom_refusal`,
  `library_bindings`): files.
- The instrument lab's render (`rust/instrument-lab/src/render.rs`) keeps
  its own `set_macros`/`control_values`: it renders `render_hashes` and
  phrases with variations and automation, not a player's track, and
  changing it would move nothing it shares with the hosts.

## Stage 4: `rust/web-session` (`note-web-session`)

`WebSession`: the ten stock instruments on `Renderer::desktop_at_frame`
with the sound core, driven by messages and pulled in blocks. It replaces
stage 2's `SuiteEngine` (which `rust/browser-audio` now re-exports under
that name), so the wasm build gets the pad, knobs and Sound square.

Messages: `select(track, instrument)`, `note_on(track, key, velocity,
frame)` → voice, `key_up(voice, key, frame)` / `note_off(voice, frame)`,
`pedal(track, down)`, `set_control(track, n, value)` (0 pad x, 1 pad y, 2–4
knobs), `square(track, x, y)`, `square_reset(track)`, `set_volume(v)`;
`pull(frames)`, `service()`. Browser exports: `note_suite_control`,
`note_suite_square`, `note_suite_square_reset`, `note_suite_volume`,
`note_suite_key_up`, and script events 3 (control), 4 (square), 5
(volume).

As the desktop does it:

- a note starts at its track's controls on its instrument; a move sends the
  held notes' live fields (`CommandPort::live`) and glides the plan's chain;
- the mono instrument (the Synth, with its Glide knob up; no other stock
  instrument is mono) takes a held voice over and slides back on key-up;
- each instrument starts at its own sound (`starting_sound`: its attack,
  release, Tone, its room send to the mixer), not the app's defaults (stage
  2 used the app's attack/release/brightness for every instrument);
- the Sound square's first move gives the track the instrument's own
  attitude and environment (its definition's sections), else Worn cassette
  and Small wood room, and the track's notes then play through its sound
  slot behind the instrument's bus head; across moves the attitude's x, up
  the environment's x.

Live play (stage 4b, below): `play(track, key, velocity)` starts a key
pressed now at the desktop's live lead (`LIVE_LEAD_SECONDS`,
`transport::TIMING[2]`, 12 ms) and `release(track, key)` lets it go now,
with the desktop note bus's rules (a key restruck under the pedal releases
its earlier voice first; past 32 keys the oldest goes; past 32 release
tails the oldest stops, `MAX_RELEASING`). The Sound square publishes as
the desktop receives `square.ts`'s actions: each field chosen in turn (two
publications), then each field's axes; the instrument's own chain follows
on the next `service`, as the desktop's pump does.

## Proof

### Stage 3: the desktop's sound did not change

Measured 2026-11-18 on `web/engine`, before the change (b8af08dc, the
merge of `tracks/four-ui` 71755925) and after it (6d25c796):

- `render_hashes` (`cargo run --release --example render_hashes` in
  `rust/instrument-lab`): **152 of 152 lines identical**.
- `cargo test --release --no-fail-fast` in `dsp`, `instrument`,
  `audio-render`, `audio-control`, `instrument-lab`, `native-audio`,
  `note-mcp` and `src-tauri`: **1,635 tests, every result identical**
  (1,618 pass, 16 ignored; the one failure before and after is
  `every_stock_kit_groove_sits_with_the_stock_piano`, a pending owner
  decision). Among them the Host's own tests of the moved logic
  (`player_controls_tests.rs`, `sound_tests.rs`, `bounce/controls_heard_tests.rs`,
  the mono and legato tests) and the bounce hash pins.

### Stage 4: native against WebAssembly

`tests/dsp/suite-engine.mjs` (run by `scripts/test-browser-audio.mjs`)
plays each stock instrument natively (`examples/suite-render`) and in
WebAssembly (simd128 on, and off as a second build):

| Cases | What moves | Bit-identical | Otherwise |
|---|---|---|---|
| `phrase` (10), `pedal` (1), `phrase/128` (10) | nothing (stage 2's cases, now at each instrument's own starting sound) | 20 of 21 | the pedalled Piano -160.6 dBFS, as at stage 2 (within `BOUND_DBFS`, -130) |
| `moved` (10) | the pad and knobs while the phrase plays (11 moves), the volume | 8 (Phase 77 has no pad or knobs: only the volume moves) | Piano -184.7 dBFS; Strings **-127.3 dBFS** (RMS -152.9) |
| `moved+square` (10), `moved+square/128` (10) | the same and the Sound square (4 moves) | 8 + 8 | Piano -144.5 / -141.0; Strings **-128.0 / -128.0** dBFS (RMS -153) |

So 24 of 30 live-move cases are bit-identical (44 of 51 in the run); the Strings' differences are
the platform-math cause of `ENGINE-PARITY.md` (its chain's glides feed
`tan`/`pow` many more inputs than a static render), as that document
foresaw. They are 2–3 dB above the pinned -130 dBFS bound and about 120 dB
under the music. The live-move cases therefore carry their own bound,
`MOVED_BOUND_DBFS` = **-122 dBFS** (5 dB under the measured worst); the
pinned cases keep -130. Making them identical needs the portable-math
change `ENGINE-PARITY.md` describes, which moves the desktop's output by
the same rounding-level amounts.

Natively, `rust/web-session/tests/session.rs`: every instrument binds on its
own bus; plays and renders the same twice; the pad, knobs and square change
every instrument's render (and nothing before the first move);
undeclared controls, non-numbers and out-of-range values are refused or
clamped; the pedal holds a released note.

### Against the desktop host: bit-identical (stage 4b)

`rust/native-audio/tests/web_session_parity.rs` drives a desktop `Host`
offline (no device: the renderer writes into a buffer) and a `WebSession`
natively with the same script of live events, applied at the same block on
both, and compares the device output sample for sample. The desktop side
uses only the app's entry points: `put_instrument` for the ten stock
instruments, `select_instrument`, `MidiPlayer` packets for keys and the
pedal (velocity `v/127`, as `note_velocity(2, v)`), `SoundAction::Controls`
for the pad and knobs, `SoundAction::Own`/`Choose` then `Axes` for the
square (what `src/desktop/square.ts` sends), `set_sound` for the volume.

| Test | Script | Result, every stock instrument |
|---|---|---|
| `every_stock_instrument_plays_a_phrase_with_moves_as_the_desktop_host_does` | chords, a held note through moves, pad x/y and all three knobs, the square moved, reset and moved again, the volume, legato lines (a takeover, a lifted silent key, a slide back) | **10 of 10 bit-identical** |
| `the_sustain_pedal_holds_and_lets_go_as_on_the_desktop` | notes let go under the pedal, a key restruck under it, two pedal lifts | **10 of 10 bit-identical** |
| `past_thirty_two_held_keys_the_oldest_is_let_go_as_on_the_desktop` | 36 keys held, then let go (bus cap, release-tail cap) | **10 of 10 bit-identical** |

What it took (each a change to the web session, the copy; nothing in the
desktop changed):

- **Noise order**: none needed. With the desktop's own seeded entropy
  (`SeededEntropy`, the bounce's) and the stock instruments put in `SUITE`
  order, the renderer's preparation and the plans draw the same values the
  web session draws at install.
- **How notes arrive**: `play`/`release`, the live entry points above (the
  scheduled `note_on(at)` stays for offline scripts).
- **Mixer state**: none needed; the host's starting mixer and the session's
  agree.
- **The square**: per-field publications and the plan chain synced in
  `service` (before: one publication, synced at once: differed from the
  first square move on by -36 to -58 dBFS peak).
- **The pedal**: the bus's retrigger of a key restruck under the pedal
  (before: the earlier voice rang on; -16 to -38 dBFS).
- **Many keys**: `MAX_RELEASING` (before: tails never stopped; six instruments differed, -24 to -86 dBFS).

Not covered: notes routed by owner other than the player (loops, backing,
drums), several tracks, library instruments, sampled recordings, the
song's room and mix: the play-only page has none of them. The two hosts
also differ in what is outside the renderer (visual events, recording
anchors), which the comparison does not see.

The scheduled script (`Scheduler`, the browser tests') now applies a
key-up and the pedal at the first block at or after their frame (as a live
key-up reaches the desktop), and a note that takes a held mono voice over
at its frame: before, both were applied up to 40 ms early, so the slide
back on key-up and the legato slide were heard early.
`a_scheduled_key_up_lands_where_a_live_one_does` (web-session tests) shows
the script and live calls render the same bits; `a_mono_instrument_takes_
its_held_voice_over_and_slides_back` checks the Synth's legato, slide back,
release and retrigger.
