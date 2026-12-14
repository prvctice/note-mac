# The desktop instrument library

Capture plan decision 7. The running desktop app loads a folder of
instruments, watches it, and plays what is in it live. The capture fitter
(`render-phrase fit`), the MCP server (`rust/note-mcp`) and hand edits write
that folder. **The folder is the seam**: nothing else connects them to the
app. The website is unchanged: built-ins only.

**One contract** (`rust/instrument/src/library/`, `note_instrument::library`).
Every rule about the folder lives there and every side calls it: the app's
loader, the MCP server (on what it is about to write, and on every folder it
reads) and the fitter's library writer. So "can the app play this folder" has
one answer, and every refusal names the file and JSON path the app shows.
`rust/note-mcp/tests/seams.rs` writes folders through all three producers
into one temporary library and checks that the app's loader, the shared
check and the server's listing agree on every one.

## Layout

```text
~/Library/Application Support/NOTE/       (the app's data folder; NOTE_LIBRARY_DIR overrides it)
  instruments/<id>/definition.json        note.instrument/1; its "id" is the folder's name
                  /samples/*.wav          file zones (zones[i].file), e.g. samples/57-1.wav
                  /attitude.json          optional note.character/1: replaces the definition's attitude
                  /environment.json       optional note.character/1: replaces its environment
                  /room-ir.wav ...        impulse files the chain names by path ({"path": "room-ir.wav"})
                  /capture.json           optional capture report (checked to be a JSON object; a warning otherwise)
                  /summary.txt            ignored
  characters/<id>.json                    standalone note.character/1 documents (listed and checked)
```

- QA runs set `NOTE_DESKTOP_DATA_DIR` (or `NOTE_DESKTOP_QA_DIR`), so their
  library is their own folder. Rust tests always pass their own root
  (`library::Paths::at`); nothing in the tests reads or writes the real
  `~/Library`.
- **Hidden names.** Files whose names start with `.`, or end in `.tmp` or
  `~`, and folders whose names start with `.`, are ignored (`hidden_file`,
  `hidden_dir`). A tool writes `.x` or `x.tmp` and renames it into place
  (atomic). A folder named `.incoming` that is renamed to `<id>` arrives
  whole.
- **Paths.** Every path a definition or a folder character names (zone
  files and impulse paths alike) is relative: plain names of a-z, A-Z, 0-9,
  `.`, `_` and `-` that do not start with `.` (so no `.`, `..` or hidden
  parts), joined by `/`, at most 4 parts and 200 characters, ending in
  `.wav` (`library::plain_wav_path`; the schemas' `PATH_PATTERN`). The
  format refuses any other, so no folder walk misses a file a definition
  names: the watcher and the server walk exactly 4 parts deep.
- **Links.** The library root, `instruments/`, `characters/` and each
  `instruments/<id>/` may be symbolic links, followed for reading and
  writing: a whole library, or one big instrument, can live on an external
  drive. Inside an instrument folder links are not followed: its files and
  subfolders must be real ones (a linked file is refused with that message,
  and the server never writes through one). The watcher and the MCP server
  share this rule; removing a linked instrument over MCP moves the link
  into the trash and leaves its files where they are.
- **Writing.** Every producer writes each file atomically (a hidden
  temporary file, synced, renamed into place: `library::write_atomic`),
  recordings first and `definition.json` last. The loader therefore treats
  a missing `definition.json` as a writer at work and retries it quietly
  for the grace period; a folder that holds only `attitude.json` /
  `environment.json` (a character-only capture) is then reported as such.
- **Standalone characters** (`characters/<id>.json`) must be named for
  their id, must not use a shipped character's id (the shipped one is what
  plays) and must not name impulse files (a standalone character has no
  folder to read them from). The loader flags any other with its JSON path
  instead of offering it (`library::check_character`), and the MCP server
  refuses to write one.

## Signature instruments (bundled, read-only)

The four signature instruments (`note_instrument::SIGNATURE`, see `SIGNATURE-SOUNDS.md`) are
listed and installed by the library itself on its first pump after `Library::attach`, ahead of
the folder: entries with `bundled: true`, no folder, never removed. Their ids are reserved
(`check_folder` refuses a folder with one; the entry shows such a folder as a warning), and their
own fields are listed first among the library characters as `<id>-attitude` and
`<id>-environment`, which is what the Sound panel's square chooses. In the current app, the saved Bedroom Felt selection migrates to the synthesized piano. Sampled instruments imported into the library play their own files.

## Threads and flow

```mermaid
flowchart LR
  Disk[(instruments/&lt;id&gt;/)] -->|poll 200 ms, settle 350 ms| Watcher[note-library thread]
  Watcher -->|load_instrument: validate, read WAVs, resample, read impulses| Prepared
  Prepared -->|bounded channel| Pump[Library::pump on the control thread]
  Pump -->|Host::put_library| Host
  Host -->|zone recordings, then the plan, one ordered queue| Renderer[audio callback]
  Renderer -->|Ack::Plan / Ack::PianoSample| Host
  Renderer -->|retired recordings| Host
  Pump --> Catalog[(Catalog)] --> Tauri[desktop_state / Message::Library] --> UI[track instrument menu]
```

- **Watcher** (`rust/native-audio/src/library/mod.rs`). It polls; polling is
  robust on macOS and adds no dependency. An instrument loads once its
  files have not changed for 350 ms. Its files are fingerprinted again after
  the load; if anything changed meanwhile, the load is dropped and it waits
  again. A load that fails on a truncated WAV or JSON (a writer still at
  work) is retried quietly for 4 s after the last change, then reported. Ten
  saves 20 ms apart load once (tested).
- **Loading** (`library/load.rs`, ordinary thread). It does the following:
  - Runs the shared check (`library::check_folder`) before it decodes
    anything: the folder name is an id and not a built-in's;
    `definition.json` validates (errors carry its own JSON paths) and its
    `id` is the folder's name; it is not a tonewheel; `attitude.json` /
    `environment.json` are characters of their field (else `$.field`) and
    apply with `apply_character(.., Replace)`; the result plays its own file
    zones (not the built-in Grand's bank set, `$.voice.sources[0].set`);
    every zone's recording and impulse file is a WAV the strict reader
    accepts, mono or stereo, within the frame limit and the memory budget at
    the worst-case engine rate; the chain prepares with its impulse files.
  - Reads every zone's WAV with the library's one strict reader
    (`library::wav`, shared with audio tracks, the MCP server and the lab:
    8/16/24/32-bit integer or 32/64-bit float, plain or extensible with the
    standard subformat GUID; a chunk that runs past the end is a truncation,
    retried quietly; non-finite float samples read as 0). Each one is
    converted to the engine rate with `audio_input::resample_offline`, the
    Kaiser windowed-sinc resampler audio-track takes already use.
  - Prepares the bus chain once at the engine rate. This checks it and reads
    every impulse file it names (also converted to the engine rate). The
    plan later resolves them from memory (`PreparedImpulses`), so the control
    thread never reads a file.
- **Install** (`control/library_host.rs`, control thread). `Host::put_library`
  stages the definition in the shared set and checks there is room in the
  command queue for every packet. It then publishes each new zone's
  recording (`PreparedSample` under `Key::zone(i)`, a fresh token), then the
  plan (with its burst and chain), then commits. The queue is ordered, so
  the recordings are resident before the plan can bind. Notes start only
  once the version is bound.
- **Pump** (`Library::pump`). It follows each put to `Ready` or `Refused` and
  keeps the `Catalog` (revisioned) that the Tauri app reads. It never
  returns an error to the session: every problem is an entry's error.

## Zones in the bank

Every file-zone definition numbers its zones from 0. Two captured
instruments in one renderer would therefore collide in the bank's key table,
and so would the old and new version of one instrument during a swap. Zone
keys (`root == ZONE_ROOT`) are therefore **owned by token, never cached by
key** (`Bank::install`). Many recordings can hold zone 0 at once. A voice
binds its exact tokens (`AttachPiano`), which is how sampled voices already
attach. Zone recordings do not count against the Salamander cache's 64 /
192 MiB limits; the library keeps its own budget. Bank recordings are cached
exactly as before. Tested: two captured instruments, both with zone 0, sound
together, and replacing one leaves the other untouched.

## Live swap (step 7 semantics)

- **Replace.** The new version gets the next generation. Zones whose index
  and file are unchanged (same size and FNV-1a hash of the bytes) keep their
  recording, so a definition-only edit copies nothing. Notes started before
  finish on the old plan's bus with the old recordings; new notes use the new
  version once it is bound. Once it binds, recordings that only older
  versions used are retired. The bank hands each one back when no voice reads
  it, and it is dropped on the control thread.
- **Refused replacement keeps the previous version.** This closes the step 7
  gap. If the renderer refuses a replacement, or rejects one of its
  recordings, the previous bound version is installed again (a new
  generation, with its own recordings) and keeps playing. The refusal is
  reported (`Host::refusal`, `Host::library_outcome`). `wait_bound` tells the
  caller that the put failed but the id still plays. The same rule now holds
  for `put_instrument` definitions. A first version with nothing to go back
  to is removed, as before. A refused restoration is not restored again.
- **An invalid edit** never reaches the set: the stage refuses it, the entry
  shows the error with its path, and the previous version plays on
  (`playing: true`).
- **Remove** (the folder deleted). The plan is removed first, so sounding
  notes finish. Then every recording is retired. New notes for the id play
  the fallback.

## Choosing and playing

- `control::Choice` is `Builtin(Instrument)` or `Custom(id)`. The player's
  selection and every track's instrument can be either. The shared selection
  controller is unchanged. The native host answers its catalog questions
  for custom ids, and the Looper already stores any id string.
- A custom note starts with `LogicalVoice::prepare_custom` on the plan's
  custom bus. A sampled note's zone tokens attach in the same command order.
  A note that cannot sound (a key no zone covers, a version still binding)
  is refused at admission (`custom-note-refused`); it never fails the
  session.
- Sound settings for a library instrument start from its definition's sound
  defaults and are kept per id for the session. Settings files persist
  built-ins only: the selection's saved instrument is the last built-in, and
  the armed track's library instrument is selected again through follow.
- **Songs store the id.** A song that names a library instrument restores
  and saves with it. While the instrument is missing, the track plays
  `FALLBACK` (Glass), the header shows the id, and the snapshot reports the
  id (`LoopSnapshot::instrument_ids`). When the folder returns, the same song
  plays it.
- **One shared set.** The Tauri app creates one `Instruments`, which the
  session's host (`DeviceSession::open_interactive_with_instruments`) and the
  library share (`Worker::spawn_interactive_with_library`). A new host
  republishes plain definitions. Definitions that need their folder (zones,
  impulse paths) leave the set at republish, and the library installs them
  again (`Library::attach`).
- **Frontend.** This is desktop-only, gated on
  `desktopCapabilities.instrumentLibrary`:
  - The track instrument menu lists the library after the built-ins, under a
    rule, in the same words-as-buttons.
  - An instrument that cannot play is shown but not offered, with `loading`
    or `not playing` beside it.
  - Protocol v17 adds `Message::Library`, which replies with the listing:
    id, name, description, words, family, status, playing, errors and
    warnings with file and JSON path, generation, zones, bytes and load
    time, plus the characters.
  - `StateChange::Library` delivers every change.

## Limits

| what | limit |
| --- | --- |
| library instruments installed at once | 12 custom plan slots, four of them the signature instruments: eight for the folder. More are listed with an error naming the limit; they install when one is removed |
| recording memory | 384 MiB per instrument, measured at the worst-case engine rate (96 kHz; about 8.7 minutes of stereo there, so the verdict does not depend on the device, and a device faster than 96 kHz is held to its own rate), and 1 GiB for the library at the engine's own rate (after conversion, 32-bit float). Reported with the zone, what was already loaded and the budgets |
| recordings in one renderer | 256 tokens, shared with the Salamander cache (64 resident). A put that cannot reserve them is refused with that message |
| zones per definition | 256 (`MAX_FILE_ZONES`) |
| one recording | 8 M frames at the worst-case engine rate (about 83 s at 96 kHz); WAV files up to 512 MiB, JSON documents up to 4 MiB |
| paths | 4 parts and 200 characters (zone files and impulse paths) |
| folders | 256 instrument folders scanned |

## Proof

- `rust/instrument/tests/library.rs`: the contract itself (the schemas'
  path rule, zone and impulse path refusals, every check refusal with its
  path, limits at 96 kHz, standalone characters, walk depth and links).
- `rust/note-mcp/tests/seams.rs`: every producer against the app (see
  above); `tools.rs` `the_server_refuses_what_the_app_refuses`; the
  server's publish rollback and staging locks (`library.rs` unit tests).
- `rust/native-audio/src/library/tests.rs` (18 tests, 1 ignored):
  - every rate (44.1/48/96 kHz), every format (int16/24/32, float32) and both
    layouts load at 48 kHz, at pitch (±0.05 Hz) and level (±0.01), and stay
    stereo;
  - validation paths (missing zone file, bad value, unknown field, id
    mismatch, wrong character file, three channels, not JSON, built-in id,
    character-only capture);
  - characters applied;
  - impulse files resolved from memory, and named by their JSON path when
    missing;
  - a linked instrument folder loads, a linked file inside one does not;
  - standalone characters with a shipped id or an impulse file are flagged;
  - the memory budget;
  - half-written WAV and JSON;
  - debounce, a half-written file that waits, a broken one reported;
  - atomic folder and file renames;
  - an invalid edit keeps the previous version;
  - a song keeps a missing id and plays the fallback until the folder
    arrives;
  - replace and remove under sounding notes;
  - a refused replacement restores the previous version;
  - uncovered keys refused quietly;
  - two captured instruments with the same zone numbers;
  - **end to end** on a real host and simulated clock: a folder written to
    the library becomes playable (186 ms after writing in a debug build),
    plays A3 at 220 Hz and A4 at 440 Hz, is retuned on disk and heard three
    semitones lower without copying its recording, and is deleted. After
    that its notes no longer start and every recording is returned.
  - The ignored `a_folder_the_capture_fitter_wrote_plays_live` loads a folder
    written by `render-phrase fit` (`NOTE_FITTED_INSTRUMENT=<folder>`). With
    the fitter's output from a synthetic three-note capture (fdn and
    `--reverb impulse` with `room-ir.wav`), each zone played within 8 cents
    of its root.
- `rust/native-audio/tests/library_callback.rs`: the callback under library
  swaps, removals and refused-and-restored versions, with notes on the
  player and a looping track (1,600 blocks, 40 puts, 307 custom notes, 107
  recordings returned). It made zero allocations and zero frees, counted per
  thread on the callback's own thread.
- `custom_host` tests: a refused replacement restores the previous version;
  `wait_bound` says so.
- `native-window` persistence: a saved song keeps a library id through
  restore and save.
- `npm run test:desktop-library` (`scripts/test-desktop-library.mjs`,
  `tests/desktop/library-workflow.js`) drives the packaged QA app silently,
  with its own data folder (never `~/Library`):
  - It writes a two-zone instrument (44.1 kHz mono and 96 kHz stereo float
    WAVs, the fitter's `samples/<key>-<n>.wav` names, the definition renamed
    into place).
  - The workflow lists the instrument over `Message::Library` and picks it
    from track 1's instrument menu. The selection follows, and the header
    names it.
  - It records three notes from the keyboard. The runner then retunes the
    instrument on disk; the change installs live and the header follows.
  - The runner adds a broken instrument. It is reported at
    `$.voice.sources[0].zones[0].root_key` and shown, but not offered, in
    the menu.
  - The song saves `plucked`.
  - The reopen runs without the folder. The song keeps the id, the header
    shows `plucked`, and playback falls back with no error, no refused note
    and silent output.
  - Both processes drain and save. Run with
    `--app=<NOTE QA.app> --out=artifacts/<dir>`.
- Host tests stop and drain with library instruments installed (every
  recording returned, every packet acknowledged).

## Measured (release build, `cargo run --release --example library_load`)

| instrument | on disk | resident at 48 kHz | load |
| --- | ---: | ---: | ---: |
| 30 zones x 4 s stereo 24-bit, 44.1 kHz (a root every minor third) | 30.3 MiB | 43.9 MiB | 232 ms |
| the same at 48 kHz (no conversion) | 33.0 MiB | 43.9 MiB | 55 ms |
| 88 zones x 3 s stereo 24-bit, 96 kHz | 145 MiB | 96.7 MiB | 904 ms |
| the fitter's three-zone capture (stereo float, 44.1 kHz, debug build) | 2.4 MiB | 2.5 MiB | 0.66 s |

Loading runs on the watcher thread; the control thread only publishes
pointers. With the app's timing, a folder written to the library plays about
0.4-0.6 s after its last write: up to one 200 ms poll, the 350 ms settle,
then the load. The tests use a 60 ms settle and see about 190 ms.

## Not done / risks

- More than 8 library instruments cannot be installed at once; loading on
  demand (install what the song and the selection use) is the next step.
- Settings files do not persist a selected library instrument or its sound
  settings (the core settings schema validates built-in ids).
- A device rate change in a running session keeps the recordings at the old
  rate. The sample source converts while it plays, at its interpolation
  quality. A new host (session) reloads them at its rate.
- Standalone characters are listed, checked and offered in the sound
  fields' character list after the shipped ones, and the MCP
  `apply_character` tool applies them. They cannot name impulse files;
  characters inside instrument folders can (the files are that folder's).
- The fitter writes its recordings at the recording's rate. This loader
  converts them; a host that publishes them unconverted is refused by the
  engine (`install_piano_sample` requires the engine rate).
