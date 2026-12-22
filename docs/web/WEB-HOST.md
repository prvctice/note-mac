# The web host

The web player is the app's own interface in a browser, on the desktop engine. It shares the [fifteen stock instruments](../../rust/instrument/suite/) with NOTE for Mac, including [Star Saw](../instruments/star-saw.md), and supports six tracks plus drums, [the timeline and recording](WEB-TIMELINE.md), [drums](WEB-DRUMS.md), [the Mixer](WEB-MIXER.md) without effects, [song files](WEB-SAVE.md) and [MIDI export](WEB-EXPORT.md).

## Design

The desktop interface talks to its native side through one seam, `invoke(command, args)` (`src/desktop/client.ts`, the shapes in `src/platform/protocol.generated.ts`). The web host is an in-page implementation of that seam, backed by the engine's [web session](SOUND-CORE.md) (`rust/web-session`, compiled to WebAssembly by `rust/browser-audio --features desktop`) running in an AudioWorklet. The interface code is the app's; capabilities decide what is shown.

```text
index.html?engine=web   (the play build: by default, <meta name="note-engine" content="web">)
  src/web/host-hook.js     classic script: window.__NOTE_WEB_HOST__ = {capabilities, core.invoke}
  src/web/host-data.js     what the host lists (the suite's order and definitions, the characters, the axis words),
                           read from the Rust sources: by the dev page as it runs, by the play build at build time
  src/desktop/client.ts    platform = __TAURI__ ?? __NOTE_WEB_HOST__   (desktop = "has a native side")
  src/desktop/capabilities.ts   desktopCapabilities = the app's, with the host's own in place
  src/web/host.js          the host: lanes, commands, events  -> port messages
  src/web/control.js       the song control: transport, tracks, edits, drums, mixer (the interface core's WebAssembly)
  src/web/engine-processor.js   AudioWorklet: one WebSession, messages at quanta, state back
  src/web/engine-session.js     the one message -> engine-call mapping (also the Node reference's)
```

## The protocol calls

| Call | Web host |
|---|---|
| `desktop_events` | the bus edges for the player's notes and drum hits (`voiceOn`, `lightOn`, `voiceOff`, `lightOff`, `hit`), health, the audio clock (`AudioContext.currentTime`), receipts |
| `desktop_state {afterRevision}` | full state first, deltas after: `health`, `configuration` (six tracks and the master strip), `music`, `soundFields`, `library` (the stock instruments with their controls), `loop`, `transport`, `drums`, `drumKits` |
| `desktop_meters` | the engine's master, strip, drum and spectrum readings |
| `desktop_command` | `initialize`; `on`, `off`, `release`; `instrument`, `trackInstrument`; `soundFields`, `sound`, `monitor`; `loop`, `renameTrack`, `tempo`, `countIn`, `click`, `clickVolume`; `edit`, `auditionOn`, `auditionOff`, `recall`; `drum`, `drumFill`, `drumHit`; `mixer`, `spectrum`, `metering`; `midiConfigure`, `midiReset` |
| `desktop_release` | every key lets go (blur, pagehide) |
| `desktop_save`, `desktop_alert`, `desktop_songs`, `plugin:window\|is_fullscreen` | fixed empty answers: nothing is saved in the page |
| `desktop_restart` | reloads the page |
| `web_open_song_file`, `web_save_song_file`, `web_song_file_saved`, `web_song_file_status` | [song files](WEB-SAVE.md) |
| `web_export_midi` | [MIDI export](WEB-EXPORT.md) |

A message the web host does not handle is rejected with "Not available on the web.", and `tests/web/web-host.mjs` asserts that driving every control and shortcut produces none.

## Capabilities

The interface reads capability flags, never which host it runs on. The web host's values are in `src/web/host-hook.js`.

| On | Off |
|---|---|
| `recording`, `tracks`, `trackEditing`, `drumKits`, `mixer`, `songFiles`, `exportMidi` | `files`, `songs`, `exportAudio`, `filmRecording`, `audioSettings`, `assistant`, `library` (your own instruments), `popOut`, `home`, `effects`, `chords`, `audioTracks`, `titleStrip`, `midiHardware`, `desktopApp` |

`src/desktop/capabilities.ts` adds a style rule for each missing capability and sets `data-host-lacks` on the root element for layout rules. The Display lays out only the parts that are true on the host.

## Playing

- **Audio start**: the host builds the AudioContext, compiles the engine (`assets/wasm/note_engine.wasm`, or `?wasm=`) and creates the processor at load. Browsers keep a context suspended until a gesture, so it is resumed on a pointer, key or touch, and asked again if the browser interrupts it. A key pressed before the instruments bind waits in the processor's queue. Above 48 kHz the host asks for a 48 kHz context; see [playback performance](PLAYBACK-PERFORMANCE.md).
- **Computer keys and on-screen keys** are the interface's own.
- **MIDI**: Web MIDI where the browser has it, asked on the first gesture (`?midi=0` skips it): note on and off, the sustain pedal (CC 64) and all notes off (CC 120/123). Pitches follow the key's root and, with In key, the scale, through the interface core's `note_quantize` (`rust/src/pitch.rs`), as the desktop's MIDI policy does; a key-up releases the pitch it sounded.

## The processor

`src/web/engine-processor.js`, registered as `note-engine`. It needs no SharedArrayBuffer and no cross-origin isolation: the compiled `WebAssembly.Module` arrives in `processorOptions` (structured clone) and the processor instantiates it; messages arrive on the port; state goes back on it.

- In: the session's messages (`engine-session.js`), each optionally stamped `at` (a context frame: applied at the first quantum starting at or after it).
- Out: `ready`, `state` every 16 quanta (about 23 Hz at 48 kHz), `hits`, `captures`, `error`.
- The session joins the context clock at `currentFrame`; host noise is seeded from a random seed the page picks.

## The audio thread

Everything runs on the worklet's one thread. `pull`, note calls, the song's scheduled notes, drum hits and mixer moves allocate nothing ([web speed](WEB-SPEED.md)). A pad or knob move, the Sound square's first choice, an instrument change and a kit change do allocate.

In Chrome's WebAssembly a 128-frame quantum of a test phrase costs a median 1.0–1.2 ms and at worst 1.2–1.9 ms of the 2.67 ms budget.

### The Sound square's first touch

Building and preparing a track's chain inside the quantum that applied the square's first move cost 1.0–11.3 ms in Chrome, dropping one to four quanta. Most of that was compiling the fields (parsing the definition's sections and the characters: 1–3.4 ms per publication natively), not preparing the chain (0.25–0.6 ms). The web session does both ahead, and uses what it made only when the publication's inputs are exactly those it was made for:

- **Compiled chains are kept** (`chain_parts`, keyed by the instrument, each field and the body), compiled for every stock instrument's square choices at install.
- **The first move is prepared** (`prepare_square`) for an instrument whose square the page shows (one that declares no player controls: Phase 77), once nothing sounds, or one publication per quantum while the measured load is under 40 %. A pad or knob move makes it stale, and the chain is then built at the move from the compiled parts.

With preparation the first move costs about 0.1 ms in Chrome on the Phase 77 (0.9–2.4 ms from compiled parts elsewhere) and natively 5 µs. `rust/web-session/tests/session.rs` `fields_made_ahead_sound_as_fields_built_when_chosen` shows the result is bit-identical to building on choice.

## Performance

`tests/web/engine-stress.mjs` runs the production processor in a real-time `AudioContext` in headless, muted Chrome: a 10-note chord every 0.4 s with the pedal down, so held keys and release tails both reach their caps, for 20 s. The page is cross-origin isolated for measuring only, with a worker keeping the clock in a `SharedArrayBuffer`. Figures below are ms per quantum (budget 2.67) on an Apple silicon Mac, with overload relief off, for the ten instruments the suite then had; "real time" under 1 means gaps, and "half speed" takes every cost twice.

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

The `playback` latency hint changes the device buffer, not the work (within 0.05 ms per quantum). Light playing (a 3-note chord every second) costs a median 0.96–1.20 ms with no quantum over.

What was tried to lower the cost:

- Adding the WebAssembly features all major browsers support (`bulk-memory`, `nontrapping-fptoint`, `sign-ext`, `mutable-globals`, `multivalue`, `reference-types`, `extended-const`) changed nothing measurable, so they are not used.
- A 256-frame internal block is no cheaper per frame than 128, since cost is per voice-frame, and would add 2.7 ms of latency.
- [Overload relief](WEB-SPEED.md#overload-relief) is what keeps heavy playing running. It cannot help an instrument whose held keys alone are over budget.

### Why the Clav costs more here

The same heavy pattern, mean ms per quantum:

| | Piano | Electric piano | Organ | Clav | Bells | Waves | Bass | Analog synth | Strings | Phase 77 |
|---|---|---|---|---|---|---|---|---|---|---|
| native | 0.97 | 1.91 | 1.36 | 1.42 | 1.30 | 2.33 | 0.88 | 1.46 | 1.42 | 1.67 |
| WebAssembly | 1.66 | 3.22 | 2.19 | 2.85 | 2.44 | 3.45 | 1.63 | 2.13 | 2.23 | 2.99 |
| ratio | 1.71 | 1.68 | 1.61 | **2.01** | 1.88 | 1.48 | 1.84 | 1.46 | 1.57 | 1.78 |

Natively the Clav is mid-pack; in WebAssembly it is twice its native cost. It is a modal voice: eleven sine modes a key, each sample a `sin` of its phase and each decay a `powf` of the time, so 32 held keys make about 700 `sin` and 700 `pow` calls a frame. Natively those are Apple's libm; in WebAssembly they are portable software routines, about 40 % of the Clav's time. Cheaper math (a sine table, a running decay multiplier) would change the Clav's sound on the desktop too, or break the web's bit-identity with it, so it is left as it is.

## The play build

`node scripts/build-release.mjs --play [--out=<folder>] [--download=<url>] [--base=<path>]` writes a self-contained static folder, `<out>/site`, plus `manifest.json` (every file with its size and hash) and `headers.json` (the CSP and other headers, with `'wasm-unsafe-eval'`). It uploads nothing. See the [release procedure](../../RELEASE.md).

- `index.html` gets `<meta name="note-engine" content="web">` (`?engine=` still overrides).
- The engine is built into `assets/wasm/note_engine.wasm` (`rust/browser-audio`, feature `desktop`, profile `web`, `+simd128`).
- No Rust sources are published: `src/web/host-data.js` reads the stock instruments' order, the characters and the axis words from them at build time and ships `src/web/host-data.json`.

With ten instruments the engine measured 8.42 MiB raw and 1.70 MiB brotli, and the interface core 2.60 and 0.61 MiB. Scene images and models are most of a release and load only when their scene is shown.

Serve it on this computer:

```text
node scripts/serve-play.mjs <out>/site
```

then open `http://127.0.0.1:8080/play/` (`--port=`, `--base=` to change).

## Proof

| Test | What |
|---|---|
| `tests/web/engine-worklet.mjs` | each stock instrument plays a scripted phrase of page messages through the production processor in an `OfflineAudioContext`, byte-identical to Node running the same session code |
| `tests/web/web-host.mjs` | the page boots on the web host; only what the host can do is shown; keys, instruments, pads, the Sound square and MIDI reach the engine; no console error and no failed load. With `--play=<folder>/site`, the same against the play build |
| `rust/native-audio/tests/web_session_parity.rs` | the session against the desktop host, sample for sample ([sound core](SOUND-CORE.md)) |
| `rust/web-session/tests/session.rs`, `allocations.rs` | session behavior and allocation-free calls |

`scripts/test-browser-audio.mjs` runs the browser checks. Audio is measured at the host's tap, before the monitor gain; the page runs muted.

## NOTE on the web

On the web the NOTE mark opens a plate that says what the desktop app adds and how to get it (`src/ui/web-about.ts`; its words are `WEB_ABOUT`). **Get the app** comes from `<meta name="note-download">`, which the play build writes from `--download=<url>`; without it the key reads "Mac app: coming soon" and is inert. A first visit also shows one small line, "sound starts when you press a key or click", which goes at the first gesture and is remembered.

## Limits

- Overload relief cannot help an instrument whose held keys alone are over budget (the Clav, heavy, with the pedal down). A machine half as fast would be over budget in heavy playing on every instrument.
- The figures above come from Chrome and Node. Safari and Firefox audio worklet timing, real speakers, MIDI hardware, touch and phones are not covered by them.
