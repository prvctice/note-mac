# NOTE documentation

## Start here

- [Architecture guide](architecture.md): the parts, how a note travels, how the page starts and where to make a change.
- [Desktop diagram](ARCHITECTURE-MAP.md) and [system boundaries](SYSTEMS.md).
- [Building NOTE](release/BUILD.md), [testing](testing.md) and [releases](../RELEASE.md).

## Sound

- [NOTE Audio](../AUDIO_SUITE.md), [the audio engine](rust/SHARED-RENDERER.md) and [gain staging](gain-staging.md).
- Instruments: [Piano](rust/STOCK-PIANO.md), [Electric piano](instruments/electric-piano.md), [Organ](instruments/organ.md), [Clav](instruments/clav.md), [Bells](instruments/bells.md), [Waves](instruments/waves.md), [Bass](instruments/bass.md), [Analog synth](instruments/analog-synth.md), [Strings](instruments/strings.md) and [Star Saw](instruments/star-saw.md).
- [Instrument format](../rust/instrument/README.md) and [instrument library](rust/LIBRARY.md) ([live state file](library/LIVE-STATUS.md)).
- [Effects rack protocol](mixer-rack/PROTOCOL.md).

## Songs, recording and devices

- [Tracks and the timeline](rust/TIMELINE.md), [audio tracks](rust/AUDIO-TRACKS.md) and [data and export](data.md).
- [Devices](device-setup.md), [MIDI controllers](midi-controllers.md), [DAW setup](DAW-SETUP.md) and [device acceptance](device-acceptance.md).

## Web player

- [Host](web/WEB-HOST.md), [engine in the browser](web/ENGINE-BROWSER.md), [parity with the Mac app](web/ENGINE-PARITY.md) and [sound core](web/SOUND-CORE.md).
- [Song control](web/SONG-CONTROL.md), [timeline](web/WEB-TIMELINE.md), [mixer](web/WEB-MIXER.md), [drums](web/WEB-DRUMS.md), [saving](web/WEB-SAVE.md) and [export](web/WEB-EXPORT.md).
- [Speed](web/WEB-SPEED.md), [playback performance](web/PLAYBACK-PERFORMANCE.md) and [performance parity](web/PERFORMANCE-PARITY.md).

## Performance, interface and tests

- [Engine budget](engine/BUDGET.md) and [engine performance](engine/PERFORMANCE.md).
- [Interface system](note-interface.md) and [design system](../DESIGN_SYSTEM.md).
- [Background desktop tests](rust/QA-BACKGROUND.md).
