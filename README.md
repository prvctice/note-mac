# NOTE

NOTE is a music app for Mac with 15 synthesized instruments and 15 visuals that respond to what you play. Play with chords, record up to six tracks and a drum part, add effects, and export the result. NOTE works on its own or alongside a DAW. The same engine plays in the browser and in the NOTE Instruments plug-in.

[**Download NOTE and NOTE Instruments**](https://prvctice.com/note/download/) · [Play in your browser](https://prvctice.com/note/) · [Build from source](#build-from-source) · [Explore the toolkit](packages/README.md)

![NOTE playing the Constellation scene](site/download/note-constellation-1440.jpg)

## Where to start

| To… | Start here |
| --- | --- |
| Record and arrange a song | [NOTE for Mac](#install-on-mac) |
| Play NOTE inside a DAW | The [NOTE Instruments preview](plugins/instrument/README.md), VST3 on Mac and Windows x64 and Audio Units on Mac |
| Build a control panel | [NOTE UI](packages/ui/README.md) includes knobs, faders, switches, meters and dot-matrix displays. |
| Generate a readable palette | [NOTE Color](packages/color/README.md) offers eight presets, seeded variations and contrast checks. |
| Play or render sound from JavaScript | The [NOTE Audio JavaScript module](packages/audio/README.md) runs the instruments in WebAssembly, live or offline. |
| Work on NOTE itself | Read the [architecture guide](docs/architecture.md), the [documentation index](docs/README.md) and the [contribution terms](CONTRIBUTING.md#license-of-contributions). |

[Build the offline toolkit gallery](packages/README.md#building-from-the-note-source-tree) and open `dist/parts/index.html` in Chrome. Try a control, change the palette or play a note, then choose **Code** to copy the example into your own page.

## What NOTE does

- **Instruments.** Studio Piano, Piano, Phase 77, Electric piano, Organ, Clav, Reed 71, Bells, Waves, Bass, Pocket Bass, Analog synth, Parlor Poly, Strings and [Star Saw](docs/instruments/star-saw.md). All are synthesized as you play. **Sound → Presets** saves three sounds for each.
- **Chords.** Choose **Play → Chords**, or use the chord plate at the left end of the keyboard. In a major or minor key, one key plays a chord, which can be held, strummed, arpeggiated or played as a pattern. On Mac, **Edit** on the plate also adds a bass that follows the chords: roots, fifths or a walking line, recorded on a track of its own.
- **Tracks and drums.** Six tracks of notes or audio, plus a drum machine with four kits. Record loops and passes, choose takes, move, trim and copy parts. On Mac, knob, pad and wheel moves are recorded with the take, and recordings follow the song's tempo. Undo covers recordings, edits, instruments, sounds, the Mixer, tempo and Clear all.
- **Recall.** NOTE keeps up to the last three minutes of the notes you played. Click the clock beside Mixer (⇧⌘R) to hear them and keep them on a track or save them as MIDI. It records no microphone audio.
- **Effects.** On Mac, every Mixer strip (each track, the drums and the master) has a rack of up to eight effects, with saved chains.
- **Mastering in Export.** Audio and video exports can take a finish: **As is**, **Warm** or **Loud**. **Listen…** compares them before you export.
- **Visuals.** Fifteen scenes, including video, camera and street-camera sources in [Signal and Shimmer](scenes/README.md). **Video Out** shows the scene on another screen.
- **A local assistant.** The [assistant server](rust/note-mcp/README.md) lets an assistant you connect build instruments, edit the drum part and arrangement, and master exports.

## Install on Mac

The signed and notarized universal DMG runs on Intel and Apple silicon Macs with macOS 13.3 or later. Save your work and quit any previous copy. Open the DMG, drag **NOTE** into **Applications**, eject the disk image and open NOTE from Applications. Keep the app in a writable Applications folder so it can update itself.

The [download page](https://prvctice.com/note/download/) lists matching source archives and checksums for each release.

## Install the plug-in

Quit your DAW and use the separate [NOTE Instruments installer](https://prvctice.com/note/download/). Choose AU for Logic Pro or GarageBand, or VST3 for hosts such as Ableton Live. The Windows x64 preview is unsigned. Rescan plug-ins in your DAW and load **NOTE Instruments** on an instrument track. The plug-in runs independently of the Mac app.

The plug-in in this source plays all 15 instruments, and instruments made in NOTE, which travel inside the DAW project. The published 0.1.3 preview was built before that and has twelve; its [source ZIP](https://prvctice.com/note/download/NOTE-Instruments-0.1.3-source.zip) includes the matching license and third-party notices. See the [plug-in guide](plugins/instrument/README.md) for controls, source builds and verification.

## Make a first recording

1. Choose **Studio Piano** on an empty track. Select **MIDI** for a built-in instrument or **Audio** for a mic or interface.
2. Press **Record**, play a phrase and stop. Open **Tracks** to see your take. You can layer six tracks and a drum part.
3. Export WAV, MP3, MIDI or a [universal folder](#move-a-song-to-ableton-live-logic-pro-or-reason), or [play into a DAW](#connect-to-a-daw-on-a-mac).

Click the tempo display to open **Play**. Set **Click volume** before turning on **Click**. It controls the metronome and count-in together. It starts at 25%. Set it to 0% for a silent count-in with the beat lights still visible. NOTE remembers the level across songs and restarts.

## Privacy and connections

NOTE keeps songs on your Mac. The app contains no usage analytics or automatic crash reporter.
Release builds check for updates at prvctice.com when they open and every few hours, and download a new release while NOTE is quiet. Turn off **Download updates** under **Settings → General** to download only when you choose, or **Check for updates** to check manually. The update server can see the IP address used for the request.
Choosing **Live** in Signal or Shimmer connects to the camera provider (Keelung, Taichung or Statens vegvesen), which can see your IP address.

MIDI Out, Link and Link Audio start off. MIDI Out sends notes to local apps. Link shares timing, and Link Audio can share the stereo mix and monitored inputs with listeners on your network. Enable only the connections you want. When you connect a local assistant, review the permissions and data handling of that assistant.

## Updates and backups

NOTE checks for a new release when it opens and every few hours, and downloads it while nothing is playing or recording. Once it is ready, **Update** appears in the title bar. Click it to save your song, back up the Library and restart in the new version; the key beside it shows what changed. NOTE never restarts by itself. **Settings → General → Updates** turns automatic downloads or checks off. The [download page](https://prvctice.com/note/download/) has current installers.

Library backups are in `~/Library/Application Support/NOTE Backups/`. In Finder, press **Shift-Command-G**
and paste that folder path. Each `Library-…` snapshot includes songs, recordings, instruments and settings.
See [recovery instructions](docs/release/BUILD.md#recover-a-library) if you need an older Library.

## MIDI keyboards

NOTE has [MIDI Learn and MiniLab 37 controls](docs/midi-controllers.md) and a response setting for each keyboard. Open **Settings → MIDI**, select your keyboard and, under **Key response**, start with **Normal**. For the same keystroke, **Soft** plays quieter and **Hard** plays louder. **Custom…** opens a live graph with a single adjustment. The response applies to new notes and recordings. Drum pads and existing recordings keep their original velocities.

## Playing and exporting a song

**File → Export audio…** writes WAV, AIFF, FLAC, M4A or MP3. The File menu also exports MIDI, video, a universal folder and DAWproject.

In Tracks, drag **End** to change the song length. Drag the colored bar above the ruler to set a loop. Click it to turn the loop on or off.
Hold a part at the edge of the timeline to scroll, or choose **Add 8 bars** from the Tracks menu.
Hold **Option** before dragging a part’s top strip or empty area to copy it. To copy an entire song, open
the song’s **…** menu in the Library and choose **Duplicate song**. The original stays open.
**Fit whole song** brings the full timeline into view.

When you export audio or video from the open song, **Loop** prints the marked bars once. **Last part** goes
through the last instrument or audio part when it ends before the timeline. You can also type the first and
last bars to keep. These cuts stop every track, including repeating drums, without changing your song.
**Song + release** keeps the normal song ending and lets the last sounds ring out.

**Sound → Output** controls how loud NOTE plays on your computer. It has no effect on the exported mix.
To hear the full mix, turn your speakers down first, then choose **Match export · 0 dB**.

## Record a microphone or audio input on a Mac

On an empty track, click the instrument dropdown (for example, **Studio Piano ▾**). Choose **Audio**,
select your microphone or interface and input, then press **Record**. Choose **MIDI** on an
empty track to play an instrument again. If a track already has parts, use another empty track.

### Bring in an audio file

Drag WAV, AIFF, FLAC, MP3 or M4A files from Finder onto a track, or choose **Import audio file…** from the
**⋯** menu in Tracks.

Recordings and imported files follow the song's tempo with their pitch kept, from about 25% slower to 33%
faster. Beyond that a part plays at its own speed. To keep a part at its own speed at any tempo, turn off
**Follow tempo** in the track's **⋯** menu while the part is selected.

Songs that hold recorded knob moves, or an audio part with its own tempo setting, do not open in NOTE 0.9.30 or older.

## Move a song to Ableton Live, Logic Pro or Reason

Choose **File → Export universal folder…** in NOTE on Mac, then choose a destination.
Open **info.txt** in the new **〈song〉 stems** folder for the tempo and import steps.
Start the WAV files from **As heard** on separate tracks at bar 1. Keep **Mix.wav**
muted for comparison. To edit just one part, drag its file from **MIDI** onto an
instrument track and mute the matching WAV. Audio-only songs skip the MIDI files.

## Connect to a DAW on a Mac

To send notes or timing from the standalone app, open **Settings → DAW**. Pick a recording app under **Setup guide**
to see its instrument, recording and timing steps. The picker only shows instructions.
Turn on **MIDI Out** to send notes. **Link** is optional for timing. To capture NOTE’s
own sound, use **File → Export universal folder…** or a compatible Link Audio receiver.

See [DAW setup references](docs/DAW-SETUP.md) for the host manuals and test checklist.

### Record NOTE in Ableton Live

Choose either route or both under **Connect to a DAW**.
An empty NOTE song works. Play the keys, touch the canvas, tap drum pads or play an arrangement.
The switches reset on quit.

**Editable notes.** Enable **MIDI Out**. In [Live’s MIDI settings](https://help.ableton.com/hc/en-us/articles/209774205-Live-s-MIDI-Settings),
turn **Track** on for the **NOTE** input. On a MIDI track choose **MIDI From → NOTE → All Channels**,
set Monitor to **Auto** and arm the track. Click **Arrangement Record** at the top of Live, then play in NOTE.
Stop in Live and double-click the recorded clip to edit the notes. To separate instruments, use one
armed track per channel. Channels 1–6 follow NOTE’s tracks and channel 10 carries the drums.
The counter confirms notes leaving NOTE. The input meter in Live confirms reception.
MIDI Out works without Link. Use the audio route to keep the sound of NOTE’s instruments and effects.

**Hear just the Live instrument.** With MIDI Out enabled, the speaker beside Loop becomes
**NOTE + MIDI**. Click it to switch to **MIDI Only**. Click again to hear NOTE too.
Leave the individual track unmuted so its notes reach Live. If you see **MIDI + Mix**,
Link Audio is still sharing the stereo mix. Switch off **Link Audio** for MIDI Only.

In **MIDI Only**, NOTE disables local Record (including ⌘R). Use **Arrangement Record** in Live.
Switch to **NOTE + MIDI** to record locally again. If you change modes during a take, you can still stop it in NOTE.
For shared playback, enable Link and Start/Stop sync in both apps. With an empty NOTE timeline, start playback in Live.

**Stereo sound.** In Live 12.4 or newer, enable **Link**, then **Link Audio** in its dropdown.
Enable those two switches in NOTE. Choose **Audio From → Link Audio** on a Live audio track
and select **NOTE** and its **Mix** stream. Arm that track and click **Arrangement Record**.
When listening through NOTE, set the Live audio track’s Monitor to **Off** to avoid hearing a delayed second copy.
See [Ableton’s Link Audio setup](https://help.ableton.com/hc/en-us/articles/25425913328924-Link-Audio-FAQ).

Use a trusted network. While enabled, Link Audio makes the stereo master, including monitored inputs,
available to other Link Audio peers. NOTE’s speaker mute and listening level are local.
Turn off **Link Audio** to stop sharing the mix. Turning off **Link** also ends audio sharing.
The independent **MIDI Out** switch controls the local MIDI port.

### Optional timing and playback sync

In **Settings → DAW**, turn on **Link**. Enable Link in Live or another compatible app
on this Mac or the same local network. Allow local network access if macOS asks. The peer count
and tempo appear in Settings. NOTE joins at the existing tempo. A tempo change in either app reaches
the other. With a peer connected, Play queues the current song position for the next four-beat bar.
Press Space again to cancel. Without a peer, Play works immediately.

Turn on **Sync Start/Stop** in both apps to share playback commands. Leave it off for independent
transport. Neither switch is saved when you quit. Join only sessions you trust. If the peer leaves,
NOTE keeps its last tempo and continues playing. Each app keeps its own song position and recording controls.
Recordings follow a tempo change made in either app, within the same range as in NOTE alone.

## Build from source

Start at the root of a clone or extracted source archive. You’ll need a Mac with the Xcode Command Line Tools,
CMake 3.14 or later, Rust 1.95 or later with its WebAssembly target, and Node.js 22 or later.
`scripts/setup.sh` checks the prerequisites and prints installation commands for anything missing.
You can build locally without an Apple developer account or publisher credentials.

```sh
npm ci
rustup target add wasm32-unknown-unknown aarch64-apple-darwin x86_64-apple-darwin
sh scripts/setup.sh --universal
npm run fetch:media      # optional: the scenes' footage, about 820 MB from prvctice.com
npm run check            # type-check the interface
npm run release:mac -- --universal  # add --without-media if you skipped fetch:media
```

The universal build includes the app, MCP helper, and MP3 library for Intel and Apple silicon.
It signs the app locally and writes `dist/release-universal/NOTE-mac-universal.zip`. Unzip it and open `NOTE.app`.
If you built with `--without-media`, Signal and Shimmer use stills for missing footage, and Blue Hour does not open.

Rust build output goes to `$CARGO_TARGET_DIR` if set or to your temporary folder otherwise.
See the [build and test guide](docs/release/BUILD.md) for verification steps.

| Command | Purpose |
|---|---|
| `npm run dev` | Build the web version and serve it at http://127.0.0.1:8882 |
| `npm test` | Check interface logic, compare rendered audio with the baseline, and run engine tests |
| `npm run notices` | Regenerate `THIRD_PARTY_NOTICES.md` from the Cargo lockfiles |

## Repository structure

| Path | Purpose |
| --- | --- |
| `src/`, `styles/` | TypeScript interface, shared controls and [design tokens](DESIGN_SYSTEM.md). The build emits JavaScript beside each TypeScript module. |
| `packages/` | [Standalone UI, Color and Audio modules](packages/README.md), demo gallery and tests. |
| `scenes/`, `assets/` | WebGL and Three.js scenes, images, models and [media credits](scenes/signal/assets/CREDITS.md). |
| `rust/src/` | Shared musical state, transport and editing logic. Also built as WebAssembly. |
| `rust/dsp/`, `rust/instrument/`, `rust/audio-render/` | NOTE Audio’s signal processing, [instrument definitions](rust/instrument/README.md) and [audio renderer](rust/audio-render/README.md). |
| `rust/native-audio/`, `rust/web-session/`, `rust/browser-audio/` | Native device handling, browser playback and the WebAssembly audio interface. |
| `rust/note-file/`, `rust/note-mcp/`, `rust/note-mp3/` | Song files, the [local assistant server](rust/note-mcp/README.md) and the separate MP3 library. |
| `src-tauri/` | Tauri 2 macOS host, windows, storage and native commands. |
| `plugins/instrument/`, `rust/note-plugin/` | [NOTE Instruments](plugins/instrument/README.md) host integration, editor and instrument processing from NOTE Audio. |
| `scripts/`, `tests/`, `tools/` | Builds, packaging, test fixtures and instrument analysis. |
| `docs/` | [Documentation index](docs/README.md). |
| `site/download/` | README screenshot. |

## Contributing and security

Small, focused pull requests are welcome. Read the [contribution terms](CONTRIBUTING.md#license-of-contributions) first. They include permission for Tim Moore to reuse contributions under other licenses. Keep private recordings and crash logs out of pull requests. See the [security policy](SECURITY.md) for sensitive reports.

## Credits

Thanks to Marco Arment for [FLAME](https://github.com/marcoarment/flame), whose audio comparison tools helped fine-tune Electric piano and Bells and check exports.

## License

Copyright (C) 2026 Tim Moore.

NOTE is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as
published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.
See [LICENSE](LICENSE). The MP3 add-on in `rust/note-mp3` is a separate library under the LGPL-3.0. Third-party code
and data are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The same GPL terms apply to the standalone toolkit and the five [character models](assets/walk/cast/README.md). NOTE Instruments uses JUCE 7 under its GPLv3 option. See the [plug-in guide](plugins/instrument/README.md) for dependencies.

Tim Moore reserves the rights to his films. The Signal and Shimmer films are optional downloads (`npm run fetch:media`). Blue Hour’s eight clips were generated with AI from Tim Moore’s art direction. The included poster frames have [separate terms for NOTE and its forks](scenes/signal/assets/CREDITS.md).
