# Connect to a DAW on Mac

Open **Settings → MIDI → Connect to a DAW → Setup guide**. Choose a recording app to see its steps offline. The choice only changes the help text. NOTE leaves MIDI, network sync, audio sharing and monitoring under your control.

## Transfer a finished arrangement

Choose **File → Export universal folder…** or **Library → Export → Universal folder (stems + MIDI)**.
This expands the former **Export stems** command. You can leave MIDI Out and Link off.
Open **info.txt** for tempo, meter, audio settings, muted parts and import instructions.
Set the project tempo first, then import **As heard** at bar 1, one WAV per track.

- [Ableton Live](https://help.ableton.com/hc/en-us/articles/360000843404-Importing-and-exporting-stems) — Disable Auto-Warp Long Samples. Hold Command on Mac or Ctrl on Windows when dropping files into Arrangement View.
- [Logic Pro](https://support.apple.com/guide/logicpro/lgcpd1e675e5/mac) — Drag the files below the last track in the Tracks area and create new tracks.
- [Reason](https://docs.reasonstudios.com/reason14/importing-and-exporting-audio) — Move the song position to bar 1 and choose File → Import Audio File. Select the WAVs together.

Use **Dry** instead of **As heard** for tracks without the room sound. Both versions
include the track effects and omit the master processing. Solo **Mix.wav** for the
original mix. The combined MIDI file and individual files in **MIDI** start at bar 1.
Load instruments for the parts you want to edit and mute their matching audio.
Audio recordings stay in the WAVs. Songs without note or drum events skip MIDI.

## Check a setup

1. Enable **MIDI Out** in NOTE. In the receiving app, enable the **NOTE** input, load an instrument and follow the selected guide to monitor and arm it. If the port is missing, refresh the app’s MIDI inputs with MIDI Out enabled.
2. Leave the NOTE track unmuted. Play and release a few keys. Check NOTE’s sent count and the receiving instrument’s activity. To hear the receiving instrument alone, leave Link Audio off and click **NOTE + MIDI** beside Loop to get **MIDI Only**.
3. In **MIDI Only**, start recording in the receiving app. NOTE disables local Record until you switch back to **NOTE + MIDI** or leave MIDI Only. Play a short phrase in NOTE, stop recording, then inspect the recorded notes and play them back. Start with all channels. For separate parts, use channels 1–6 for the numbered tracks and 10 for drums.
4. For shared timing, follow **Tempo** where available. Test tempo separately from recording. If you only need notes you can leave Link off.
5. For NOTE’s sound with effects, use **File → Export universal folder…** and import **Mix.wav** or the individual **As heard** tracks. For live stereo in Live 12.4 or later, follow **NOTE sound** in the Ableton Live guide. Link Audio shares the mix and monitored inputs on the local network even when NOTE’s speakers are muted. Turn it off when finished.

## Manuals for the in-app guides

These are setup references. Host versions and editions can change the menu names. The automated Settings test checks guide selection and routing state. Verify the recording workflow above in each host before claiming a tested integration.

| App | Manufacturer instructions |
| --- | --- |
| Ableton Live | [MIDI ports](https://help.ableton.com/hc/en-us/articles/209774205-Live-s-MIDI-Settings) · [Recording clips](https://www.ableton.com/en/live-manual/12/recording-new-clips/) · [Link Audio](https://help.ableton.com/hc/en-us/articles/25425913328924-Link-Audio-FAQ) |
| Bitwig Studio | [Controller and sync settings](https://www.bitwig.com/userguide/latest/the_dashboard/) · [Recording clips](https://www.bitwig.com/userguide/latest/recording_clips/) |
| Cubase | [Instrument tracks](https://www.steinberg.help/r/cubase-pro/16.0/en/cubase_nuendo/topics/tracks_about/tracks_about_add_track_instrument_settings_r.html?contentId=dGz0kUxeHk8wrQ_eKK0YyQ) · [Link in Pro 16](https://www.steinberg.help/r/cubase-pro/16.0/en/cubase_nuendo/topics/synchronization/synchronization_ableton_link_c.html) |
| Digital Performer | [DP 12 user guide, recording](https://cdn-data.motu.com/manuals/software/dp/v1200/Digital%20Performer%20User%20Guide.pdf#page=173) |
| Fender Studio Pro | [Keyboard setup](https://fenderstudiopromanual.fender.com/en/Content/Setup_Topics/Set_Up_Your_MIDI_Devices.htm) · [Instrument tracks](https://fenderstudiopromanual.fender.com/en/Content/Recording_Topics/Instrument_Tracks.htm) · [Synchronization](https://fenderstudiopromanual.fender.com/en/Content/Setup_Topics/Advanced_Options.htm) |
| FL Studio | [MIDI inputs](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/envsettings_midi.htm) · [Recording notes](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/recording_scores.htm) · [Audio when switching apps](https://support.image-line.com/action/knowledgebase?ans=27) |
| GarageBand | [Connect a keyboard](https://help.apple.com/garageband/mac/10.3/en.lproj/gbndd5278cd1.html) · [Software instrument recording](https://help.apple.com/garageband/mac/10.3/en.lproj/gbnd58362a62.html) |
| Logic Pro | [MIDI input](https://support.apple.com/en-is/guide/logicpro/lgcp8a4693ee/mac) · [Ableton Link](https://support.apple.com/en-euro/guide/logicpro/lgcp528602e4/mac) |
| Maschine | [Input and MIDI preferences](https://docs.native-instruments.com/online-guides/maschine-software-manual/en/basic-concepts) · [Transport](https://docs.native-instruments.com/online-guides/maschine-software-manual/en/quick-reference) |
| MPC Beats | [MIDI input setup](https://support.akaipro.com/en/support/solutions/articles/69000798879) · [MPC recording controls](https://cdn.inmusicbrands.com/akai/214SMPCSTEMS/MPC%20Software%20-%20User%20Guide%20-%20v2.14.pdf#page=53) |
| Nuendo | [Select a MIDI input](https://www.steinberg.help/r/nuendo/15.0/en/cubase_nuendo/topics/recording/recording_setting_the_midi_input_t.html) |
| Pro Tools | [MIDI keyboard setup](https://kb.avid.com/pkb/articles/en_US/Knowledge/MIDI-Keyboard-Not-Working-in-Pro-Tools) · [Link in the reference guide](https://resources.avid.com/SupportFiles/PT/Pro_Tools_Reference_Guide_2020.11.pdf#page=540) |
| REAPER | [User guide, MIDI inputs and recording](https://dlx.reaper.fm/userguide/html/) |
| Reason | [Easy MIDI Inputs](https://docs.reasonstudios.com/install/setting-up) · [Recording](https://docs.reasonstudios.com/reason14/recording-in-the-sequencer) · [Sync](https://docs.reasonstudios.com/reason14/synchronization-and-advanced-midi) |
| Studio One | [New Keyboard](https://support.presonus.com/hc/en-us/articles/360045189351-Basic-Midi-Setup-New-Keyboard-Control-Surface-Instrument-Faderport) · [Studio One Pro 7 synchronization](https://www.fmicassets.com/sites/presonus.com/img/misc/Studio-One-7-1-0_Release-Notes.pdf#page=6) |
| Waveform | [Input monitoring and recording](https://assets.tracktion.com/pdf/2024/waveform-user-guide-2024.pdf#page=116) · [Pro features](https://www.tracktion.com/products/waveform-pro-features) |

Choose **Other DAW** for a general MIDI setup in any other recording app.
