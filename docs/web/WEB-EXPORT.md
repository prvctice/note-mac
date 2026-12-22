# Exporting on the web

Use **Export MIDI…** in Tracks to move notes to another music app. To keep editing in NOTE, [save a song file](WEB-SAVE.md). Audio, stem and video exports require the Mac app.

## Export MIDI

- **Where**: Tracks band → Song Menu → Export MIDI…, and ⌥⇧⌘E (Ctrl+Alt+Shift+E off the Mac). Grayed while the song has nothing to play.
- **What comes out**: a Standard MIDI File, the same bytes the Mac app's Export MIDI… writes for the same song: one track per track the song uses, named "Track N · Instrument" (or the track's own name), with the instrument's General MIDI program; the drums on channel 10, named for the kit; ending on the bar line after the music.
- **How it arrives**: the browser's own download. The page keeps nothing.
- **What it says**: "Exported Song.mid.", or a refusal in the desktop's words: "Record something before exporting." (nothing to play), "Stop recording before exporting." (during a pass).
- **Live playing** is untouched: the file is made from the song control's copy of the song on the page's thread, and the AudioWorklet is not involved.

## Where it lives

| What | Where |
|---|---|
| The song-to-MIDI rules (which tracks, their names and programs, the notes, the drum part, where the file ends) and the file name | `rust/src/session/song_midi.rs` (`note_core::session::song_midi`), used by both hosts |
| The desktop | `bounce::song_midi` builds each track's program and name from its snapshot and instrument set, then calls the shared rules |
| The web | `WebControl::export_midi(name, instruments, kits)` (`rust/src/web_control.rs`); `src/web/control.js` `exportMidi`; `src/web/host.js` command `web_export_midi` (the page passes the instruments' and kits' names, since the core cannot read the definitions); `src/ui/web-save.ts` |
| Capability | `exportMidi` is true in the app and on the web. `exportAudio` is false on the web and covers audio, stems and video |

`rust/native-audio/tests/midi_export.rs` makes a song (`tests/web/fixtures/midi-export-song.json`) and holds both the desktop's and `WebControl`'s export to `tests/web/fixtures/midi-export.mid`. `tests/web/web-control.mjs` exports the same song through `src/web/control.js` in the WebAssembly core, byte for byte the same file.

## Limits

- A song whose drums name a kit the page does not know exports as "Drums", where the desktop names the default kit.
- A track holding a built-in id (such as `piano` or `rhodes`) rather than a stock one carries that built-in's program; the desktop may first migrate an old recorded-piano id.
- Export stems has no web entry.

## Why audio export is not on the web

The desktop export (`rust/native-audio/src/bounce/`) drives a whole desktop control host, which cannot be built for WebAssembly. It builds a fresh renderer and host with a detached copy of the song's instruments, restores the song's settings, waits on pianos, kits, chains, racks and takes, then renders with a pre-roll and a tail rule.

An export that matched it bit for bit would also need the web session to start the way the export does: install only the song's instruments, in order, with the bounce's noise seed (each install draws from one seeded stream, so installing the whole suite gives different noise), and apply the song's settings before the pre-roll. The render rules (`bounce/render.rs`) and the WAV writer with its dither (`bounce/wav.rs`) are platform-free and could move to shared code.
