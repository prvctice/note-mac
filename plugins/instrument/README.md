# NOTE Instruments · 0.1.3 preview

Play NOTE's stock instruments on a MIDI track in a DAW on Mac or Windows. The plug-in shares NOTE Audio’s synthesis and instrument processing code with the Mac app and web player.
It receives MIDI and returns stereo audio directly to the host. It doesn't launch NOTE, open a sound device, read your
songs or require Link. It has its own build, independent of the desktop app and its installer.

New instances open on Studio Piano. Its modeled hammers respond to touch and the
strings share vibrations through the bridge. Move the pad from Muted to Open or
Small room to Big room, then adjust Hammer, Pedal and Wood.

The original Piano keeps its Tape control. Older projects reopen on the same
instruments, including the original Piano. The editor offers both pianos directly.
To automate them in a DAW, set Instrument to Piano and choose Piano or Studio
Piano on the new Piano model lane. Other instruments ignore that lane. The
eleven positions on the existing Instrument lane stay the same.

**Reed 71**, **Pocket Bass** and **Parlor Poly** are on the **More instruments** lane. While it
is anything but Off, it decides the sound and the Instrument lane is ignored.

## Instruments made in NOTE

The instrument menu lists the NOTE library under **Your instruments** and always offers
**Load instrument file…** for a `.noteinstrument` file, with the room, character, recordings
and impulse files saved in it. The old sound plays until the new one is ready. A file the
plug-in cannot play is refused with a message.

The instrument is stored in the DAW project, so the project opens on a Mac without the library.
A file over 100 MB is not stored: the project keeps its name and fingerprint, finds the same
instrument in the library if it is there, and otherwise stays silent and shows **Instrument file
needed** with a **Load** button. A project holds one such instrument. To automate it, set More
instruments to Loaded.

A sandboxed host may not be able to see the NOTE library. Load the file there. On Windows the
menu has only **Load instrument file…**.

## Install

Quit your DAW first. Choose a [download for your computer](https://prvctice.com/note/download/). The page also provides checksums and the matching source archive.

- **Mac** · The universal PKG for Intel and Apple silicon offers Audio Units and VST3.
  Leave both selected or use Customize to select the formats your hosts need. The installer
  uses the system Components and VST3 folders in `/Library/Audio/Plug-Ins/`.
- **Windows** · The x64 MSI installs VST3 to
  `C:\Program Files\Common Files\VST3\NOTE Instruments.vst3`. This preview is unsigned.
  Windows may show an unknown publisher warning. To remove it use Settings → Apps → Installed apps.

Keep only one copy of each format. If you manually installed a plug-in preview in a user
folder, move the old preview out of the scan path before installing system-wide.

## Play

1. Reopen your DAW, rescan plug-ins and look for **NOTE Instruments** by **prvctice**.
2. Load it on a MIDI or software instrument track. Use VST3 in Live or AU in Logic. Play a MIDI clip
   or arm the track and play a keyboard. The on-screen keys audition the sound inside the plug-in.
3. Select **Studio Piano**, **Piano**, **Phase 77**, **Electric piano**, **Organ**, **Clav**, **Bells**, **Waves**,
   **Bass**, **Analog synth**, **Strings**, **Star Saw**, **Reed 71**, **Pocket Bass** or
   **Parlor Poly**, or one of your own. Each instance has its own settings.
4. Drag the pad and the three sound knobs. The synths have a fourth, **Glide**: above zero they
   play one note at a time and slide between held notes. **Reset** restores these controls to the
   selected instrument's defaults and leaves **Output** alone. Double-click a knob to reset it.
   Output starts at −6 dB and mutes at its minimum.
5. Click **Meridians** at the upper right to cycle through six patterns. Drag the globe to
   rotate it. Click **Constellation** to fold or reopen the display. Closing the editor stops
   the animation while the instrument keeps playing. Save the project to keep the pattern and
   folded state. Manual rotation is temporary.

To play from the NOTE app, enable MIDI Out in the Mac app under Settings → DAW
and select this plug-in as the receiving instrument. Choose **MIDI Only** in the app to avoid
hearing two copies. Existing MIDI clips and controllers can play the plug-in directly.

## Scope

- Stock voices and instrument processing use [NOTE's Rust engine](../../rust/note-plugin).
  The standalone mixer, song effects and drum machine stay in the app. A loaded instrument has
  its pad and knobs for the controls it names. The others are greyed out.
- The processor handles up to 32 voices, sustain (CC64), pitch bend (±2 semitones) and note
  events at offsets within the host buffer. Instrument changes clear the previous voices.
- The ten host automation lanes are Instrument, Pad X/Y, Control 1–3, Output, Piano model, More
  instruments and Glide. The pad, three sound lanes and Glide use relative offsets. Zero means the current patch's default. The editor
  shows the resulting values. Switching patches retains the offsets.
- Shorter signal paths are delayed to match the longest chain. The plug-in reports that latency
  to the host. Allow for it when monitoring live, in addition to your audio interface buffer.
- This native adaptation of Constellation uses NOTE's Rust visual voices, six point arrangements
  and a compact renderer. MIDI stamps cross to the editor through atomics. The 25 Hz display
  update and point rendering run on the message thread.

## Build on Windows x64

Use 64-bit PowerShell 7, Visual Studio 2022 with C++ desktop tools and a Windows SDK, Rust
stable MSVC, CMake 3.22 or newer, Ninja and WiX Toolset 3.14. Set `WIX` to the WiX installation
root if its bin directory is missing from PATH. Start at the repository root.

```powershell
rustup target add x86_64-pc-windows-msvc
./scripts/build-instruments-windows.ps1
```

The script selects the x64 compiler and static runtime, runs the Rust tests, verifies the
VST3 in an offline host, renders Constellation and builds the MSI. Find the result under
`artifacts/instrument-build/verified/` or set `NOTE_INSTRUMENT_BUILD` to a short, writable
path before starting. Only a disposable CI runner should use `-TestInstall`. That test
installs the MSI, verifies the installed files, replays the host checks and removes the package.

## Build on Mac

Use macOS with Apple command line tools, CMake 3.22 or newer, and a current stable Rust toolchain.
From the repository root run

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/build-instruments.sh --with-tests
```

The script builds universal arm64 and x86_64 VST3 and AUv2 bundles for macOS 11 and later.
It uses local ad hoc signatures and never installs, notarizes or publishes a build.
Set `NOTE_INSTRUMENT_BUILD` to use a different output directory, `CARGO_TARGET_DIR` to share a
compiler cache or `NOTE_JUCE_SOURCE` to use an existing JUCE 7.0.12 source tree. CMake otherwise
downloads the SHA-256 pinned JUCE archive. The default output directory is
`artifacts/instrument-build/cmake/NoteInstruments_artefacts/Release/`.

For local testing without a system installer, quit the host before replacing a plug-in.
Copy the **whole bundle** for the desired format.

| Build output | User plug-in directory |
| --- | --- |
| `VST3/NOTE Instruments.vst3` | `~/Library/Audio/Plug-Ins/VST3/` |
| `AU/NOTE Instruments.component` | `~/Library/Audio/Plug-Ins/Components/` |

To inspect an unsigned test installer, build the two formats above and run

```sh
build="${NOTE_INSTRUMENT_BUILD:-$PWD/artifacts/instrument-build}"
products="$build/cmake/NoteInstruments_artefacts/Release"
scripts/package-instruments-mac.sh --test \
  --au "$products/AU/NOTE Instruments.component" \
  --vst3 "$products/VST3/NOTE Instruments.vst3" \
  --output "$build/NOTE Instruments test.pkg"
```

The release mode requires separately signed input bundles and the installer signing identity
in the local environment. No signing material is required to build or test the sources.

## Verify on Mac without playing through speakers

`--with-tests` runs the Rust tests, creates an editor image at `editor.png`, checks visual
state recall, loads made-up instruments and runs the offline probe against the built VST3 and
Audio Unit. The Audio Unit is registered inside the probe, so nothing is installed. After
installing, use

```sh
build="${NOTE_INSTRUMENT_BUILD:-$PWD/artifacts/instrument-build}"
host="$build/cmake/NoteHostProbe_artefacts/Release/NoteHostProbe"
"$host" "$HOME/Library/Audio/Plug-Ins/VST3/NOTE Instruments.vst3"
auval -v aumu Ntin Prvc
"$host" AU
```

The probe loads the plug-in, tests every bundled sound, opens and closes its editor, exercises
automation and project recall, and checks MIDI timing, instance isolation and sustain.
The snapshot tool also supports `NoteSnapshot --demo /path/to/prefix` for a 25 fps BGRA
capture and matching 48 kHz stereo float audio. The raw capture uses about 1.5 GB.

Offline tests do not cover live monitoring or every DAW. Verify project recall and bouncing in
your host before relying on this preview. Plug-in updates use the separate plug-in installers.

## License and source

NOTE's plug-in code is GPL-3.0-or-later. This build uses JUCE 7.0.12 and its bundled VST3 SDK under their GPLv3 options. Keep the [license](../../LICENSE), [third-party notices](../../THIRD_PARTY_NOTICES.md) and corresponding source available with redistributed builds. The build scripts include the license and notices in the plug-in resources.
