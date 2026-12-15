# Inside NOTE

![Desktop interface, Tauri bridge and native Rust audio paths](NOTE-ARCHITECTURE.svg)

The desktop app separates the interface, the [Glimmer audio engine](../AUDIO_SUITE.md) and storage. The interface sends commands through Tauri and receives events, state changes and meters. [The browser host](../src/web/host.js) implements the same command interface in the page. [NOTE Instruments](../plugins/instrument/README.md) connects to a DAW instead.

## Where a change belongs

| Area | Code | Check |
| --- | --- | --- |
| Shared controls and themes | [UI kit](../src/ui/kit.ts), [palettes](../src/ui/palette.ts) | [Toolkit examples](../packages/README.md) |
| Playback, tracks and drums | [Core](../rust/src/), [audio rendering](../rust/audio-render/) | `npm run test:quick` |
| Device setup and recording | [Native audio](../rust/native-audio/) | [Device checks](device-acceptance.md) |
| Song exchange | [File format](../rust/note-file/) and [web session](../src/web/song-file-session.js) | [Interchange tests](../tests/web/web-control.mjs) |
| DAW plug-in | [JUCE host adapter](../plugins/instrument/), [Rust processor](../rust/note-plugin/) | [Build and probe](../plugins/instrument/README.md) |

## Delivery stages

The [implementation ledger](rust/IMPLEMENTATION.md) records earlier migration stages. For the current structure, see the [architecture guide](architecture.md) and [system boundaries](SYSTEMS.md). For packaging and testing, see [Building NOTE](release/BUILD.md).
