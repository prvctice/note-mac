# System boundaries

The Mac app and the web player use the same musical rules. The plug-in has a narrower job. It processes the host's notes and audio buffers and keeps its own patch state. The toolkit exposes individual modules for other projects.

[Follow a note](architecture.md) · [Desktop diagram](ARCHITECTURE-MAP.md) · [Standalone packages](../packages/README.md)

## Systems and ownership

| System | Owns | Receives / produces | Must not own |
| --- | --- | --- | --- |
| Music | Pitch rules, note ownership and lifecycle, musical time, sequencing, tracks, instruments and DSP | Normalized input commands and clock readings; ordered musical effects and read-only state | DOM elements, GPU objects, browser timers, persistence transactions |
| Visual | Scene models, response to notes/audio analysis, simulation, camera and rendering state | Musical events, analysis frames, viewport and frame time; rendered scene and capture frame | Keyboard ownership, note scheduling, audio-device lifecycle, UI panel state |
| UI | Layout, accessible controls, focus, gestures, presentation state | Read-only application state; commands describing user intent | Tempo/loop calculations, voice ownership, note scheduling, storage formats |
| Platform | Device and OS/browser services: audio output, MIDI/input, timers, render surfaces, storage, media encoding | Typed requests and results at each system's boundary | Musical decisions, instrument-specific product policy |
| Composition | Which inputs, scenes, controls and services form an experience; startup/shutdown wiring | Concrete instances of the systems above | Copies of their internal state or rules |

Session models and versioned saved-data formats are shared Rust domain code. Platform storage executes their reads
and writes. The original frontend owns layout, controls, focus and presentation;
it retains its existing Rust helpers and does not become a second musical owner.

The visual system must not care whether a note came from a key, MIDI, backing playback or a track. Audio analysis is
a separate input with energy/time information; it does not invent pitched notes. The current external audio-pulse
path already demonstrates this distinction. UI controls address capabilities and commands rather than reaching into
a particular scene's or instrument's internals.

## Host contracts

- **Capacity.** The engine supports six tracks plus a separate drum part. Generate interface constants from Rust. The mixer sends one strip per engine track followed by the master.
- **Audio.** Prepare instruments, files and buffers outside the callback. Keep file access, graphics and UI work off the render path. See the [renderer](../rust/audio-render/README.md) and [audio control](../rust/audio-control/README.md) guides.
- **Browser.** The main thread sends commands and receives state. The [processor](../src/web/engine-processor.js) applies them through [EngineSession](../src/web/engine-session.js). The [browser bridge](../rust/browser-audio/) exposes the Rust session to WebAssembly.
- **Storage.** A Mac library is persistent. Web file sessions support explicit open and save. The [plug-in](../plugins/instrument/README.md) delegates project recall to the DAW.
- **UI.** The [kit](../src/ui/kit.ts) consumes a resolved palette. The app adapter owns page preferences. A [standalone consumer](../packages/ui/README.md) can supply a palette without opening a song.

## Verification

Run the [build checks](release/BUILD.md), then test the affected host. [Web control](../tests/web/web-control.mjs) checks the mixer, recording, editing and file round trips. The [plug-in probe](../plugins/instrument/tests/HostProbe.cpp) checks host integration without a playback device.
