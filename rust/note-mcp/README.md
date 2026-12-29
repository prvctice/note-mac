# note-mcp

NOTE exposes its song and instrument tools to external MCP clients through a local
stdio server. The client supplies the model. To work on the open song, the
server sends revision-checked edits to the running desktop app. Instrument tools
read and write the library that NOTE watches. Offline analysis and renders
produce measurements, editable patterns, and audio files.

The transport is newline-delimited JSON-RPC 2.0. The server supports MCP
2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05. A client initializes the
connection, discovers tool schemas with `tools/list`, and invokes tools with
`tools/call`.

## The shared language

An MCP client, the player and NOTE describe a sound through three fields, called
"vibes of truth":

- **Instrument**: what it is.
- **Attitude**: how it is treated: x clean ↔ worn, y gentle ↔ pushed.
- **Environment**: where it lives: x close ↔ far, y small ↔ vast.

Each field carries plain `words` and a one-line `description`, with every block
parameter underneath (stable ids such as `attitude.deck.wow`, with units, ranges,
defaults and glides).

The server's `instructions` say what NOTE is, the person's standing preferences and
the names they see. The know-how for each job lives in **skills** (Agent Skills
`SKILL.md` recipes; NOTE's own five are `rust/skills/`, the person's own are in
the support folder's `Skills/`): the tools `list_skills`, `get_skill` and
`save_skill`, and one MCP prompt per skill (slash commands in Claude apps). Make an
instrument holds this vocabulary, the formats and the workflow (inspect, edit,
validate, render, measure, write to the library). Every tool is on once an
assistant is connected: there are no access switches.

## Build

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/capture-analysis"
cd rust/note-mcp
cargo build --release          # $CARGO_TARGET_DIR/release/note-mcp
cargo test                     # unit and stdio integration tests (temporary folders only)
```

The standard desktop package builds and includes `NOTE.app/Contents/MacOS/note-mcp`.
Use `node scripts/package-desktop.mjs --without-mcp` for a smaller app without
the server, or `--with-mcp=<path>` to supply an existing server binary.

## Connect an external agent

Open **Settings → Assistant** in NOTE. **Connect** registers the bundled server
for Codex, Claude Code or Claude Desktop. Start a new client session after
connecting. **Last used** shows the client that most recently initialized the
server, including clients configured manually.

For any client that launches local **stdio** MCP servers, create a server named
`note` and use the full executable path from **Other MCP clients → Server path**
as its command. Set arguments to an empty list. Keep the entire path in the
command field, including spaces. The client launches the process and
communicates over standard input and output.

- **Codex desktop or CLI** reads the same `mcp_servers.note` entry in
  `$CODEX_HOME/config.toml` (normally `~/.codex/config.toml`). The CLI alternative is
  `codex mcp add note -- "/Applications/NOTE.app/Contents/MacOS/note-mcp"`.
- **Claude Code** can also register it with
  `claude mcp add --scope user note -- "/Applications/NOTE.app/Contents/MacOS/note-mcp"`.
- **Clients that accept `mcpServers` JSON**, including Claude Desktop, can use
  **Other MCP clients → JSON** and merge the entry into their MCP settings:

```json
{
  "mcpServers": {
    "note": {
      "command": "/Applications/NOTE.app/Contents/MacOS/note-mcp"
    }
  }
}
```

For a source build, use the absolute path to the built `release/note-mcp`.
For a separate instrument library, pass `--library` and its absolute directory
as two arguments. The live song connection uses NOTE’s own data directory.
When running an isolated test instance, set `NOTE_DESKTOP_DATA_DIR` to that
instance’s directory in both the app and the MCP server environment. Clients
on another machine need a local process launcher on the Mac that holds the
song and reference media.

## Work in the open song

Open the song in NOTE on the Mac running the server. The external client supplies
the model. NOTE exposes local music operations through MCP over stdio and a
private user-local socket to the desktop process.

For “build a groove with my kit using this MP3 as a guide”:

1. Call `analyze_drum_reference` with the local `path`. By default it searches
   for a rhythmic passage in the first minute, estimates its tempo and returns
   one bar. For a specific passage, supply a downbeat in `start_seconds`,
   the number of 4/4 `bars` (1–4), or the reference `bpm` when known.
   On macOS, the system audio decoder reads the excerpt. The result includes an
   editable `pattern`, estimated kick/snare/closed-hat hits with timing and
   velocity, and the limitations of the estimate. Other instruments in a mix
   can produce false hits or mask drums.
2. Call `get_song_drums`. Pass the returned `session`, `song_id`, and
   `revision` to `put_song_drums` with the analyzed `pattern`. Optional
   `start_bar` places it at a one-based song bar. The kit and tempo come from
   the destination song. The reference audio is never added to the project.
3. Inspect the returned slot with `get_song_drums`. Use
   `edit_song_drum_steps` for follow-up changes to its hits. Each successful
   write is acknowledged after saving and participates in NOTE's undo history.

`get_song_arrangement` also exposes the tempo, tracks, notes, parts and take
identifiers. `edit_song_arrangement` accepts the same session guard and a
timeline action, for example `{"kind":"place","track":0,"at":4,"notes":[{"midi":60,"beat":0,"duration":1,"velocity":0.7}]}`.
Track indices and beats start at zero. The available actions are described
by `tools/list`. If another editor changes the song, read its latest revision
before applying more edits.

### Editable volume automation

Read the `automation` map in `get_song_arrangement` and use the returned session, song_id and revision. Pass one action to `edit_song_arrangement` or an ordered list as the optional `automation` field of `sequence_song_copy`. A copy inherits existing curves at their original beat positions and leaves the source unchanged. This example fades a 16-bar copy and ducks the first track at bar 5.

```json
[
  {"kind":"fade_in","strip":"master","start":0,"end":8},
  {"kind":"duck","strip":"track0","start":16,"end":20,"depth_db":-6,"ramp_beats":0.5},
  {"kind":"volume","strip":"drums","points":[[0,0],[4,1],[64,1]]},
  {"kind":"fade_out","strip":"master","start":56,"end":64}
]
```

Use absolute beats starting at zero. A whole-lane replacement has up to 512 strictly ordered [beat, gain] pairs with linear gain from 0 to 1. The first and last values extend to the song boundaries. Fades replace points within their span. Ducks follow the existing curve, defaulting to −12 dB with each ramp lasting one eighth of the span. `clear_volume` removes one strip's curve. Read back after a live edit. Automated songs use format 8.

`lanes` in the same answer lists the song's other automation (pan, reverb, low cut, sends and effect parameters) as `<strip>:<control>`, each value a place along that control from 0 to 1. It is read only here, and a copy keeps it.

### Options

| option | default | what |
| --- | --- | --- |
| `--library <dir>` | `$NOTE_LIBRARY_DIR`, else `~/Library/Application Support/NOTE` | the library root, holding `instruments/` and `characters/` (the app reads the same variable) |
| `--samples <dir>` | `$NOTE_PIANO_ASSETS` when set | optional external bank for legacy sampled definitions |
| `--scratch <dir>` | `$NOTE_MCP_SCRATCH_DIR`, else `$TMPDIR/note-mcp` | renders (`renders/`) and fit work (`work/`) |
| `--scratch-cap-mib <n>` | 1024 | renders past a day old go, then the oldest past the cap |
| `--timeout <s>` | 90 s renders and analysis, 300 s fits | one limit for every long call |
| `--max-message-bytes <n>` | 16 MiB | the largest JSON-RPC message |

## The library

```text
<root>/instruments/<id>/definition.json      note.instrument/1
                       /samples/*.wav         file zones
                       /attitude.json         note.character/1, replaces the field
                       /environment.json      note.character/1, replaces the field
                       /capture.json          the capture analysis and fit report
                       /room-ir.wav           an impulse environment's response
<root>/characters/<id>.json                   standalone note.character/1
```

- **The app's own check.** Everything the server writes (`put_instrument`,
  `apply_character` in place or with `save_as`, a capture's staged folder) is
  checked first with the library's playability check
  (`note_instrument::library::check`, the one the app's loader runs), on exactly
  the documents and recordings the folder will hold; every instrument it reads
  (`get_instrument`, renders, `list_instruments`) is checked the same way. A
  folder the app would refuse is never reported as written, and refusals carry
  the app's file and JSON path. See `docs/rust/LIBRARY.md`.
- **Atomic writes.** Each file is written to a hidden `.<name>.note-mcp-<n>.tmp` beside
  it, synced and renamed over the target. The app's watcher skips dot files and
  `.tmp`, so it never sees a half-written file. Recordings go first and
  `definition.json` last.
- **What plays** is `definition.json` with the folder's `attitude.json` and
  `environment.json` applied, as the app's loader composes it. `get_instrument` shows
  both. `apply_character` rewrites the definition and removes that field's folder file.
- **Safety.** Ids follow the format's rule (`a-z0-9_-`, starting with a letter, 64 at
  most). Built-in ids are reserved and built-ins are never written. File names come
  only from a validated definition (the library's one path rule: plain names
  joined by `/`, no `.`, `..` or hidden parts, at most 4 parts and 200
  characters). Links follow the library's rule: `instruments/`, `characters/`
  and an instrument folder may be symbolic links (a library or an instrument
  on an external drive) and are followed; inside an instrument folder the server
  refuses links for reads and writes.
- **An id that is taken** is refused unless the call gives `overwrite: true`
  (`put_instrument`, `save_as`, a capture, `put_chain`, `put_character`).
- **The Mac's Trash** takes what the server removes or replaces, so the person can
  put it back: a removed instrument's folder (a linked folder moves as the link; its
  files stay where they are), a copy of a replaced instrument, a replaced chain or
  character. Before the first change in place to an instrument it did not make itself
  (`patch_instrument`, `apply_character` without `save_as`), a server puts a copy of
  it there too. When the Trash refuses, nothing is changed. `--trash <dir>` names a
  folder that stands in for it (tests).
- **Captures** are fitted into a hidden `instruments/.note-mcp-staging/<pid>-<n>/`
  folder, which holds a lock while its server runs (a server starting up removes
  only staging folders whose lock it can take, so two servers never clean up each
  other's captures). The staged folder is checked, then moved into place file by
  file, `definition.json` last; each file it replaces is moved aside first, so a
  move that fails puts the previous version back whole. A fit that fails, times
  out or is canceled leaves the library as it was.
- **save_as** onto an existing instrument removes its `attitude.json` /
  `environment.json`, which would otherwise play over the new definition.

## Tools

| tool | what |
| --- | --- |
| `list_blocks` | the chain block catalog (every block, its fields, options and each parameter's unit, range, default and glide), the fields and axes, budgets, shipped characters, built-ins; `include_schemas` adds the full JSON Schemas |
| `list_instruments` | built-ins and library instruments, in the three fields; library folders that do not load, with the problem and its JSON path |
| `get_instrument` | a definition; for the library also the effective definition, folder characters, files and the capture fit report |
| `put_instrument` | validate, then write atomically, with recordings (copied from a path or base64) |
| `validate_instrument` | `put_instrument`'s every check, nothing written |
| `patch_instrument` | a JSON Patch (RFC 6902) or merge patch (RFC 7396) on a library instrument, checked, then written atomically; `validate_only` previews |
| `remove_instrument` | move a library instrument to the Mac's Trash |
| `describe_parameters` | every chain parameter (`ChainControls::describe`) at given axes, macros and overrides, plus fields, macros and variations |
| `list_characters` / `get_character` / `put_character` | shipped and library characters |
| `apply_character` | replace or append into one field; a built-in needs `save_as`; `write: false` previews |
| `render_phrase` | render a phrase through the app's engine path to a scratch WAV, with try-on characters, axes, macros and parameters; returns the path and a measurement summary (or `detail: "full"`), and with `return_audio` the WAV as MCP audio content when it is 2 MiB or less. With `track` (and `track_state`, `master`) it plays what that track of the open song plays: its Sound panel fields, pad and knobs, room, Tone, effects rack (the Mixer's own chain code), track strip and the master strip, master rack, make-up and limiter. Every result lists `not_included` |
| `compare_to_reference` | render minus reference, bounded: loudness, RMS, centroid, ten octave bands, movement, the worst notes; `detail: "full"` gives every note and the centroid over time |
| `compare_tone` | two recordings' tone with no notes: octave bands, centroid, brightness after the attack against the sustain, decay while held, level and tone movement, stereo, noise floor |
| `analyze_audio` | the capture report of a recording in the three fields, with confidences, `could_not_measure`, guidance and a yardstick (the built-ins on the same notes) for its tone words |
| `get_song_sound` | read-only: each track of the open song (`current-loop.json`, `settings.json` in the app's support folder): instrument, fields, pad and knobs, strip and effects rack (its chain, units, on/off, values changed from the menu's); the master, the master and drums racks and the room |
| `capture_instrument` | fit a recording into a library instrument (room `auto`, `baked` or `dry`; reverb `fdn` or `impulse`); returns the fit report and `could_not` |
| `capture_character` | the attitude and environment only (strums, mixes); saves them and can apply them to an instrument |
| `list_chains` | the saved effects chains a Mixer strip loads by name (shipped and the library's `chains/<id>.json`), with units and cost, and the rack catalog (Add menu, front controls, budgets) |
| `get_chain` | one saved chain (`note.chain/1`) with every unit's values |
| `put_chain` | validate a `note.chain/1` document and write it atomically to the library's `chains/` (shipped ids are reserved) |
| `analyze_drum_reference` | estimate a one- to four-bar kick, snare and closed-hat pattern from a local recording, with the excerpt position, tempo, velocity and timing |
| `get_song_drums` | inspect the open song’s kit, pattern slots, bar assignments and steps |
| `put_song_drums` | place a new editable pattern in the open song, optionally at a specified bar |
| `edit_song_drum_steps` | add, remove, move or adjust hits in an existing pattern |
| `get_song_arrangement` | read the open song’s tracks, tempo, parts, takes and MIDI notes |
| `edit_song_arrangement` | apply a native timeline edit, including volume keyframes, fades, ducking, notes, parts, takes, loop range or song length |
| `sequence_song_copy` | arrange an editable MIDI and drum copy, each part with its knob movement, wheel moves and takes, with optional volume automation |

Every tool's arguments are checked against the JSON Schema it publishes. Problems come
back as tool errors (`isError: true`) with the document and JSON path, for example
`definition $.attitude.chain[0].wow: evaluates to 3 at x = 1, ...` or
`arguments $.notes[1].key: 300 is above the maximum 127`. Unknown tools and malformed
messages are JSON-RPC errors. A panic inside a tool is caught and reported.

**Long calls.** Renders, analysis, comparisons and fits run in a worker copy of the
binary (`note-mcp --worker`), so a time limit or a `notifications/cancelled` really
stops them, and a crash cannot take the server down. With a `progressToken` they send
`notifications/progress` for each stage, and a heartbeat every 2 s while a stage runs.
`ping` is answered at once, even mid-fit.

**Limits.** 16 MiB messages; recordings up to 512 MiB and 600 s (the analysis reads
the first 180 s); renders up to 60 s (last release plus tail) and 512 notes; documents
up to 4 MiB; sample WAVs up to 512 MiB.

**Determinism.** A render's file name is a hash of the definition, phrase, folder and
samples. The same call writes the same WAV bytes and returns the same answer, also
from a fresh server.

## Example: a warm, worn upright through a cassette in a small wooden room

This is an abridged real session (`render_phrase` numbers as measured). The phrase is
a C major chord (C3, G3, E4) with G4 and C5 on top.

**Since corrected:** the session saved a copy of the built-in `piano` as
`worn-upright`. The app never played that folder (a library instrument plays its own
file zones; the Grand's recordings play only as the Piano and Felt), and the server
now refuses that `save_as` with the app's error at `$.voice.sources[0].set`. The
try-on renders below are unchanged; to keep the result in the library, start from an
instrument with its own recordings (a `capture_instrument` of a real upright, or any
file-zone instrument) and apply the same steps to it.

```text
> list_characters {field: attitude} · get_character small-wood-room
  Small wood room (environment): A small wooden live room: close early reflections, a short
  warm tail with the highs absorbed. Words: intimate, woody, warm, close, room.

> render_phrase {instrument: piano, notes: [...], tail: 1.5}
  Grand piano (sampled, built-in): -23.35 LUFS, true peak -9.75 dBTP. music centroid 863 Hz.

> render_phrase {instrument: piano, notes: [...],
                 characters: [{character: worn-cassette}, {character: small-wood-room}],
                 controls: {attitude: {x: 0.7, y: 0.3}, environment: {x: 0.3, y: 0.35}}}
  attitude 'Worn cassette' (worn, wobbly, warm, hazy, cassette); environment 'Small wood
  room' (intimate, woody, warm, close, room). -22.36 LUFS, music centroid 828 Hz.

> apply_character {instrument: piano, character: worn-cassette, save_as: worn-upright,
                   name: "Worn upright"}
  Applied the attitude 'worn-cassette' as piano's attitude; saved as 'worn-upright'.
> apply_character {instrument: worn-upright, character: small-wood-room}

> get_instrument worn-upright, then put_instrument with, in the attitude:
    name "Worn upright cassette", words [warm, worn, upright, wobbly, cassette],
    description "An upright's boxy middle and softened lows, through a worn cassette: soft
    top, gentle wobble, hiss under the music, a little squash.", axes {x: 0.7, y: 0.3},
    and first in its chain an upright EQ:
    {type: eq, id: upright, bands: [low_shelf 140 Hz -4 dB, peak 1600 Hz +2.5 dB,
                                    lowpass "lerp(9000, 6000, x)"]}
  Replaced 'worn-upright' (sampled) in ~/Library/Application Support/NOTE/instruments/
  worn-upright: wrote definition.json.

> describe_parameters worn-upright
  64 chain parameters (18 follow the axes or macros).
  attitude.upright.bands.2.frequency 6900 Hz · attitude.deck.wow 0.31 % · attitude.deck.hiss_db
  -67.4 dBFS · attitude.glue.ratio 2.08:1 · environment.room.decay 0.49 s · environment.room.mix 0.21

> render_phrase worn-upright      → -21.97 LUFS, music centroid 881 Hz
  (the presence bump brightened it past the cassette alone: warm it)
> put_instrument: presence +1.5 dB, lowpass "lerp(7000, 4500, x)"
> render_phrase worn-upright      → -22.15 LUFS, true peak -10.27 dBTP, music centroid 866 Hz
> render_phrase worn-upright {controls: {attitude: {x: 1, y: 0.6}}} → music centroid 771 Hz
```

The app picks `instruments/worn-upright/` up as soon as it is written. The numbers
only show the direction of each change. Whether it sounds like a warm, worn upright
is for the player's ears: the low shelf that makes it boxier also keeps its centroid above
the cassette-only render.

Capturing from a recording follows the same path. `analyze_audio` says what the take
is. `capture_instrument` turns single clean notes into a sampled instrument with its
attitude and room. `capture_character` takes the attitude and environment from a
strum or a mix and can put them on any instrument. Read the fit report's `could_not`
before you claim a likeness.

## Tests

- `tests/protocol.rs`: version negotiation, a snapshot of every tool's name and schema
  (`tests/snapshots/tools.json`; `NOTE_MCP_WRITE_SNAPSHOT=1` rewrites it after a
  reviewed change), and transport errors (invalid JSON, not a request, unknown method
  and tool, an oversized line, batches, a clean exit).
- `tests/tools.rs`: every tool from put to remove on a temporary library; sampled
  instruments with uploaded recordings; refusals with JSON paths and path escapes; a
  polling reader that never sees a partial `definition.json`; the same bytes from the
  same call; audio content; the server refuses what the app refuses (Grand copies,
  id/folder mismatches, uploads the app's reader refuses, recordings too long at
  96 kHz, missing impulse files, characters that name files, stale folder
  characters after `save_as`).
- `tests/seams.rs`: the capture fitter's writer, the MCP tools and hand-written
  folders fill one temporary library; for every folder the app's own loader (at
  44.1, 48 and 96 kHz), the shared check and `list_instruments` agree, with the same
  file and JSON path.
- `src/library.rs` unit tests: a publish that fails keeps the previous version
  whole; staging cleanup never removes a live server's folder.
- `tests/capture.rs`: the lab's known cassette-in-a-room take into a library
  instrument and characters (with progress); a strum gives a character but no
  instrument; a time limit and a cancellation stop the fit and leave the library
  untouched.

Every test uses its own temporary library and scratch folder.
