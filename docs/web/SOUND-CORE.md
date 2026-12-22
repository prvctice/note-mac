# The sound core and the web session

The web player plays the app's own instruments on the same engine code as the Mac app, so it sounds the same by construction. What turns the player's pad, knobs and Sound square into engine control values lives in a platform-free crate both hosts call, `rust/sound-core`. `rust/web-session` builds one playing session on it for the browser build.

## `rust/sound-core` (`note-sound-core`)

Plain functions and small state over a compiled instrument and a track's sound. No threads, clocks, files or OS calls; builds for `wasm32-unknown-unknown`.

| Module | What it decides |
|---|---|
| `controls` | `player_controls(compiled)` (the pad and knobs a definition declares), `controls_on_track(id, compiled, track's controls)` (the `ControlValues` a note starts with), `moved_controls(...)` (a move: validated, clamped, kept for that instrument) |
| `plan_chain` | `PlanChain::sync`: a bound plan's own chain (attitude, environment) following the player controls; emits only the changed parameters as batches (`MixerControl::Chain`) |
| `fields` | the Sound square: `Characters` (shipped and library character documents), `track_chain` (a track's chosen attitude and environment, a character or the instrument's own section, compiled into one chain led by the instrument's body), `FieldChain` (its live controls: axes, direct parameters, body macros, batches), `FieldChain::copy_of` (a track's own copy of its instrument's chain) |
| `mono` | `MonoVoices`: which held mono voice a note takes over (legato), which key sounds when one comes up (`KeyUp::Release / PlayOn / Slide`) |
| `sound` | `starting_sound(current, compiled)` (a definition's attack, release, Tone, room send, admitted), `note_params(...)` (a note's voice parameters) |
| `drums` | the drum machine's rules; see [drums on the web](WEB-DRUMS.md) |

### What stays in the desktop host

- **Which track plays through which bus**, the plan-bus owner rule (the lowest track with notes) and `installation_of`: they read the looper's tracks, kinds, note counts and the racks, which are desktop state. The web session uses the simple case of the same rule (the lowest track playing the instrument without fields of its own).
- **Publishing**: preparing the chain, impulse files from the library folder, the song document, revisions, notices, the beat grid. These are I/O, clocks and the desktop's document.
- **Suite migration and adoption**: old songs and preferences.
- **Sampled-instrument refusals and recordings**: files.
- The instrument lab's render (`rust/instrument-lab/src/render.rs`) keeps its own control mapping: it renders reference phrases with variations and automation, not a player's track.

## `rust/web-session` (`note-web-session`)

`WebSession` is the stock instruments on `Renderer::desktop_at_frame` with the sound core, driven by messages and pulled in blocks. `rust/browser-audio` re-exports it, so the WebAssembly build has the pad, knobs and Sound square.

It behaves as the desktop does:

- a note starts at its track's controls on its instrument; a move sends the held notes' live fields and glides the plan's chain;
- a mono instrument takes a held voice over and slides back on key-up;
- each instrument starts at its own sound (`starting_sound`: its attack, release, Tone and its room send to the mixer). An instrument without sound defaults (Phase 77) starts from the sound playing the first time it is chosen; afterward each keeps the sound it was left at;
- the room send is written only when it changes, because a resend restarts the mixer's glide;
- choosing an instrument first lets the player's notes go;
- the Sound square's first move gives the track the instrument's own attitude and environment (its definition's sections), else Worn cassette and Small wood room;
- live play (`play` / `release`) starts a key at the live lead, with the desktop note bus's rules: a key restruck under the pedal releases its earlier voice first, past 32 keys the oldest goes, and past 32 release tails the oldest stops.

## Against the desktop host

`rust/native-audio/tests/web_session_parity.rs` drives a desktop `Host` offline (no device: the renderer writes into a buffer) and a `WebSession` natively with the same script of live events, applied at the same block on both, and compares the device output sample for sample. It covers, for the stock instruments: phrases with chords, moves of the pad, knobs and square, the volume and legato lines; the sustain pedal; more than 32 held keys; and instrument changes in mid-phrase, with notes held, with and without the square. All are bit-identical. Later cases cover songs, recording, editing, drums and the Mixer (see the other pages here).

What that comparison needs:

- The desktop host keeps only some custom instruments loaded and parks the least recently used; loading one again draws new host noise and gives another rendition of it. The test pins the stock instruments on the desktop so both sides play the same loaded ones.
- Both sides use the same seeded entropy and install the instruments in `SUITE` order.
- The Sound square publishes each field in turn and then each field's axes, and the instrument's own chain follows on the next `service`, as the desktop's pump does.

`tests/dsp/suite-engine.mjs` (run by `scripts/test-browser-audio.mjs`) plays each stock instrument natively (`examples/suite-render`) and in WebAssembly. Phrases with nothing moving are held to `BOUND_DBFS` (-130 dBFS). Cases with live control moves have their own bound, `MOVED_BOUND_DBFS` = -122 dBFS, because chain glides feed `tan` and `pow` many more inputs than a static render: the Strings differ by up to -127.3 dBFS (RMS -152.9), about 120 dB under the music. The cause is [platform math](ENGINE-PARITY.md).

Not covered by the comparison: library instruments, sampled recordings, and what lies outside the renderer (visual events, recording anchors).
