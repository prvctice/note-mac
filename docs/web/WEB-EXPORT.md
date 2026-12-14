# Exporting on the web

Export MIDI works on the web. Export audio, stems and video do not yet:
they still open "NOTE on the web". Branch `web/engine`, 2026-11-19,
commits `1f33ef19`, `f482f692`, `33183e51` (and this document).

The owner's rule: the web leaves a feature out only when a browser would
do it worse or cannot do it. Exporting what you made is not one of those,
so audio export is next; the analysis for it is below.

## Export MIDI: what the web does

- **Where**: Tracks band → Song Menu → Export MIDI…, and ⌥⇧⌘E
  (Ctrl+Alt+Shift+E off the Mac). Greyed in the menu, as in the app, while
  the song has nothing to play.
- **What comes out**: a Standard MIDI File, the same bytes the desktop's
  Export MIDI… writes for the same song: one track per track the song uses,
  named "Track N · Instrument" (or the track's own name), with the
  instrument's General MIDI program; the drums on channel 10, named for
  the kit; ending on the bar line after the music.
- **How it arrives**: the browser's own download (a Blob and a link with
  `download`), named `Song.mid` (the web has no song names; the desktop
  names an unnamed song "Song" too). The page keeps nothing.
- **What it says**: the band's voice line says "Exported Song.mid."; a
  refusal is said in the desktop's words: "Record something before
  exporting." (nothing to play), "Stop recording before exporting."
  (during a pass).
- **Live playing**: untouched. The file is made from the song control's
  copy of the song on the page's thread in well under a millisecond for a
  song of this size; the AudioWorklet is not involved.

## Where

| What | Where |
|---|---|
| The song-to-MIDI rules (which tracks, their names and programs, the notes the song plays, the drum part, where the file ends) and the export's file name | `rust/src/session/song_midi.rs` (`note_core::session::song_midi`: `song_midi`, `midi_end`, `drum_part`, `track_program`, `file_stem`), beside the shared writer `parts_and_drums_midi`. Moved from `rust/native-audio/src/bounce/midi.rs` and `bounce/publish.rs` |
| The desktop | `bounce::song_midi` builds each track's program and name from its snapshot and instrument set and calls the shared rules; `bounce::midi_end` and `bounce::file_stem` are the shared ones; `document_midi` unchanged |
| The web's export | `WebControl::export_midi(name, instruments, kits)` (`rust/src/web_control.rs`): refusals, the song from the looper, the shared rules; the WebAssembly call kind 6 of `note_web_control_call` (ABI version unchanged: an older core answers "Unknown call.") |
| The page | `src/web/control.js` `exportMidi`; `src/web/host.js` command `web_export_midi` (names: the stock suite's, the engine's kits); `src/desktop/client.ts` `webExportMidi`; `src/ui/web-save.ts` `exportDoor`, `downloadFile`, `exportMidiOnWeb`, `keyActionFor`; `src/app.ts` |
| Capability | `exportMidi`: true in the app (`src/desktop/capabilities.ts`) and on the web (`src/web/host-hook.js`). `exportAudio` stays false on the web and still covers audio, stems and video |

The plate's list ("the desktop app adds … export: audio, stems, video")
is still true and was not changed. The product page mock was not touched.
`assets/wasm/note_core.wasm` (git-ignored; the play build copies it) was
replaced by the new core; the old one is kept at
`$NOTE_SCRATCH/tmp-ui-build/web-export/note_core.before.wasm`.

## Proof

- **The desktop's bytes did not change.** `rust/native-audio/tests/midi_export.rs`
  makes a song (`tests/web/fixtures/midi-export-song.json`: four tracks,
  one with no instrument, a track renamed, one muted, tempo 92, a drum
  groove with a ratchet on the Tight kit) and exports it the desktop's way
  (`bounce::document_midi`, the stock suite installed, the title the file's
  stem). Before the move its bytes were written to
  `tests/web/fixtures/midi-export.mid` (801 bytes, sha256
  `b0c58853…bbbbde0`, commit `1f33ef19`); after the move the same test
  holds the desktop to that file: equal. The desktop's existing MIDI
  tests (`bounce::tests::midi_*`, `span_tests::midi_ends_on_the_bar_after_the_music`,
  `midi_import_tests`, the drums song-mode export, the stems folder's MIDI)
  pass.
- **The web's bytes are the desktop's.** The same test file:
  `WebControl::export_midi` natively equals the desktop's bytes and the
  fixture; the names the page gives (the fixture's) are the suite
  definitions' and the kits' own. `tests/web/web-control.mjs` exports the
  same song through `src/web/control.js` in the WebAssembly core: **byte
  for byte the fixture** (801 bytes). MIDI is integer bytes from the same
  code; there is no platform-math difference here.
- **The desktop's sound did not change**: `render_hashes` 152 lines, sha256
  `7ff891bb5148bdfb932da8c51170d1127f07a330427b3d51d4dedb804a57a3fe`;
  `web_session_parity` 20 pass; `web-session` `allocations` 5 pass.

## Not covered

- Not seen in a browser (no browser was opened): the Song Menu's
  Export MIDI… and ⌥⇧⌘E on the play build (Chrome, Edge, Safari: a
  browser may ask where to save, or keep the key), the voice line, the
  greyed state with an empty song.
- A song whose drums name a kit the page does not know: the desktop names
  the default kit, the web writes "Drums". The web cannot open such a song
  today (no song files on the web).
- A track holding a built-in id (`piano`, `rhodes` …) rather than a stock
  one: the web carries that built-in's program; the desktop may first
  migrate an old recorded-piano id (`Choice::from_id`) and carry the
  Glass's. The web's tracks only ever name stock instruments today.
- Export stems has no web entry (the desktop offers it only in its menu
  bar).

## Export audio: the analysis for the next stage

The brief was to render the whole song offline with the desktop's own
export, bit for bit, in a Worker. It is bigger than that: three blockers.

### Blocker 1: the desktop export runs on the desktop's host

`rust/native-audio/src/bounce/` drives a whole desktop control host,
`crate::control::Host`, which cannot build for WebAssembly:

- `Bounce::prepare_with` (`bounce/prepare.rs`) builds a fresh
  `Renderer::with_mix` and `Host::interactive_with_instruments` holding a
  detached copy of the live instrument set cut to the song's instruments
  (`Instruments::detached_with`, `custom_ids`); restores the song's
  settings (`Host::restore_music_settings`, `settings_host.rs`); installs
  library instruments (`install_library`, `library::load_bundled`); loads
  the document (`replace_loop_document`); waits on pianos, kits, track
  chains, racks and takes (`ready`).
- `bounce/render.rs` renders: a 0.5 s pre-roll, Play, beat 0 at the
  looper's lead plus the mixer's latency (`Bounce::play`), 512-frame pulls
  with a host pump between (`pull_frames`), then the tail rule (`SILENCE_DBFS`
  −70 dBFS held `TAIL_HOLD_SECONDS` 0.5 s, at most `TAIL_CAP_SECONDS` 10 s,
  `fade_out` over `CAP_FADE_SECONDS`), from the `pre_master` capture.
- Platform-free and movable as they are: the render rules in `render.rs`
  (pre-roll, span, tail, fade, progress: generic over "pull frames" and
  "press Play"), the WAV writer and its TPDF dither (`bounce/wav.rs`
  `WavFile`, `Dither`: 24-bit, mulberry32 seeded 'NOTE'; the desktop's WAV
  default is `Format::Pcm24`). `file_stem` has moved already.

The web's equivalent of the host is `WebControl` (song control, page
thread) plus `WebSession` (engine, worklet), proven bit-identical to the
desktop host for live playing by `web_session_parity.rs`, but they are not
the export host.

### Blocker 2: bit-identity needs the export host's setup in `WebSession`

The parity tests start both sides from the same live state: all ten stock
instruments installed and pinned. The desktop export starts differently,
and each difference changes bits:

- **Host noise**: each instrument install draws noise from one seeded
  stream (`render::host_entropy`, `SeededEntropy::enter(SEED)`, the bounce's
  seed `0x4e4f_5445_626f_756e` "NOTEboun"). The export installs only the
  song's instruments, in the live set's order (`republish_instruments`).
  `WebSession::install_suite` installs all ten in `SUITE` order: different
  draws.
- **Settings**: the export restores the song's mix before the pre-roll:
  the built-in, per-built-in sounds, `MixerControl::Warm(selected)`, the
  mixer, the volume and Sound settings, the organ, `warm_piano`.
- **The tap**: the export records the renderer's `pre_master` capture
  (music without the click, before the monitor gate). `WebSession::pull`
  fills `capture` from the renderer's capture queue; that it is the same
  tap is likely but not checked.

So bit-identity needs an "export start" in `WebSession` (install the
song's instruments in order with the bounce's seed, apply the song's
settings as `restore_music_settings` does, pre-roll, Play) and the render
rules shared with `render.rs`.

### Blocker 3: on the web, the song's sound lives only in the engine

What a song sounds like beyond its notes, the desktop keeps where its
export (and its song files) read it; the web keeps most of it only inside
the AudioWorklet's `WebSession`, where nothing else can read it.

| Sound | Desktop keeps it in | Web keeps it in |
|---|---|---|
| Each track's pad and three knobs (player controls) | the song document: `Document.sound` (`loop_format::SongSound` → `TrackSound.controls`), written by the host (`control/sound.rs` `sound_document_now` → `Command::SetSound`) | `WebSession` only (`set_controls`, per track) |
| Each track's Sound square: attitude and environment fields and their axes | `Document.sound` → `TrackSound.attitude` / `.environment` (`FieldSound`), the song's environment `SongSound.environment` | `WebSession` only (`square`, `square_reset`, `install_fields`); the page's host (`src/web/host.js` `sound`) keeps the choices for its state lane |
| The Sound panel's attack, release, Tone per instrument | `MusicSettings.sounds` (per built-in) and the host's per-instrument sound; saved with a song in its mix (`song_mix::SongMix`, `control/song_mix_host.rs`) | `WebSession` only (`set_sound`, `Installed.sound`) |
| Volume, room send | `MusicSettings.sound` (`Sound`), the song's mix | `WebSession` (`set_volume`); the room is each instrument's own |
| Each track's instrument | `Document.instruments` | `WebControl`'s looper (`Document.instruments`): shared |
| Mixer strips (level, pan, EQ, mute, solo) | `MusicSettings.mixer` / the song's mix | `WebControl` (`MixerState`): shared |
| Drums (pattern, kit, strip) | `Document.drums` | `WebControl`'s looper: shared |
| Tempo | `MusicSettings.bpm`, the song's `bpm` | `WebControl` (`tempo`): shared |

`WebControl`'s copy of the song has no `sound` (nothing sends it
`SetSound`). An export, a second engine or a saved song file built from
`WebControl` would play without the player's pad, knobs, Square and
Sound-panel settings. The fix, before audio export and before "Save song
as file…" on the web: the page's sound messages go through `WebControl`
first, which keeps them as the desktop host does (`SetSound` into the
document, the per-instrument sounds as `MusicSettings.sounds`) and hands
them on to the engine; a parity test shows the document and settings equal
the desktop host's after the same moves.

### Options

- **A. Bit-identical to the desktop** (the original brief). Fix blocker 3.
  Move the render rules and the WAV writer from `bounce/render.rs` and
  `bounce/wav.rs` into shared code; the desktop export calls them (the 152
  hashes and `bounce` tests hold it unchanged). Add the export start to
  `WebSession` (blocker 2). A Worker runs a second core and engine,
  replays the song into them, renders off the page and the worklet,
  reports progress to the band's voice line, gives a 24-bit WAV. Proof:
  the export of the same song natively equals `Bounce` bit for bit; the
  WebAssembly export equals the native one within ENGINE-PARITY's
  −130 dBFS bound. Several days.
- **B. Same song as the web plays.** Fix blocker 3, share the render rules
  and the WAV writer, and render a fresh `WebControl` + `WebSession` with
  the song replayed into it. Provable: WebAssembly against native for the
  same web export. Equality with the desktop's export is measured, not
  promised, until blocker 2 is done. Smaller than A.

Either way, blocker 3 is the next stage.

## Run log

Every command ran in the worktree with `CARGO_TARGET_DIR=$NOTE_SCRATCH/note-rust/usability-qa`
and `TMPDIR=$NOTE_SCRATCH/tmp-ui-build`, one at a time, load 2.7–5.8,
the internal disk 78–79 GB free and `$NOTE_SCRATCH` 7.4 GB free
throughout. Outputs in `$NOTE_SCRATCH/tmp-ui-build/web-export/`.

| Command | Result |
|---|---|
| start: `pwd && git rev-parse --short HEAD && git status --short` | worktree `ui-build`, `b799abb2`; ` M docs/web/WEB-HOST.md`, `?? docs/ui-pass/usability-findings-2026-11.md` |
| `NOTE_WRITE_MIDI_FIXTURE=1 cargo test --release --test midi_export` (`rust/native-audio`, desktop code as at `b799abb2`) | 1 passed; wrote `tests/web/fixtures/midi-export.mid`, 801 bytes, sha256 `b0c58853547b55e5f30d8d8b727909b124e79e1a7e7c3b9cd3126f5ebbbbbde0` |
| `cargo test --release --test midi_export` (after the move) | 3 passed (the desktop unchanged, the web equals the desktop, the refusals); no warnings |
| `cargo rustc --lib --crate-type cdylib --locked --release --target wasm32-unknown-unknown` (`rust/`) | built `note_core.wasm` (2,896,861 bytes, no imports) |
| `node tests/web/web-control.mjs <note_core.wasm> <web/note_browser_audio.wasm>` (the engine as built 2026-11-18 21:49, after the last engine change) | every section PASS, new: "export MIDI: the fixture song's file in WebAssembly is the desktop's byte for byte (801 bytes, Night drive.mid); an empty song refused in the desktop's words" |
| `cargo test --release --no-fail-fast` (`rust/`, note-core) | 518 passed, 0 failed |
| `cargo test --release --lib midi` (`rust/native-audio`) | 19 passed (the desktop's MIDI export tests among them) |
| `cargo test --release --lib -- the_synthetic_song_mode_song_exports_with_its_chained_drums a_stems_folder_holds_every_strip_twice_as_long_as_the_mix` | 2 passed |
| `cargo test --release --test web_session_parity --test midi_export` | 20 passed; 3 passed |
| `cargo test --release --test allocations` (`rust/web-session`) | 5 passed |
| `cargo run --release --example render_hashes` (`rust/instrument-lab`) | 152 lines, sha256 **`7ff891bb5148bdfb932da8c51170d1127f07a330427b3d51d4dedb804a57a3fe`** (unchanged) |
| `cargo test --release export` (`src-tauri`) | 24 passed (the desktop shell builds against the moved `file_stem`) |
| `node scripts/build-ts.mjs`, `npm run check` | 291 files, no errors |
| `node tests/web/web-save.mjs` | 17 passed |
| `rustfmt --check` on the new and changed Rust files | clean after formatting `song_midi.rs` and `midi_export.rs`; `bounce/midi.rs` clean |
| `cargo test --release --test midi_export` (at the committed state) | 3 passed |

Not run: the whole `native-audio` and `src-tauri` suites (only the MIDI,
export, stems, parity and named tests), so the two known red tests
(`every_stock_kit_groove_sits_with_the_stock_piano`,
`keys_and_voice_land_on_the_beat_at_every_buffer_step`) were not seen.
Nothing in a browser, the app or a window; no sound; `build-release.mjs`
not run.

Decided on my own:

- The web names the file `Song.mid`: the web has no song names, and the
  desktop's own default for an unnamed open song is "Song".
- The page passes the instruments' and kits' names to the export (the
  core cannot read the instrument definitions); the native test checks
  they are the definitions' own.
- Export MIDI is a capability of its own (`exportMidi`), not a split of
  `exportAudio`; `exportAudio` keeps meaning audio, stems and video.
- The song is exported from the live song control's state (its looper's
  publication and instruments), not reloaded into a scratch looper as the
  desktop's `document_midi` does; the test shows the bytes are the same for
  the fixture song.
- `assets/wasm/note_core.wasm` was replaced with the new core so a rebuilt
  preview has Export MIDI.
- While this ran, `scripts/build-release.mjs` showed changes in the
  worktree that were not mine (a `--base=` option for the play build).
  They were left alone and are not in these commits.
