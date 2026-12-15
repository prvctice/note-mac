# Shared audio renderer

This crate mixes voices and tracks for NOTE Audio, the engine behind the Mac app and web player.

`note-audio-render` owns the real-time clock, ordered bounded commands,
generation-stamped voice acknowledgments, sample publication/return credits,
instrument routing, mixer/room/master graph, meters and pre-monitor PCM capture.
The native device adapter uses this crate directly. It also builds for
`wasm32-unknown-unknown` without platform imports.

Preparation receives an entropy service for the Rhodes strike bank. It is called
only during construction, after rate admission. Device discovery, file access,
decoding workers, wall timers and application scheduling remain outside the
callback. The shared control/DSP crates retain their existing responsibilities.

`Output` is a statically dispatched borrowed buffer. Native CPAL owns conversion
to its device sample format; portable float buffers use the built-in
implementation. Its length stays fixed during a pull. Clear/write must not
allocate, lock, block, perform I/O or invoke application code. Device pulls can
span multiple prepared 256-frame blocks. Capture remains stereo music before
monitor volume and click; extra device channels remain silent.

Logical note completion, DSP source completion, render retirement and returned
sample ownership remain separate acknowledgments. Consumers must drain the
bounded queues. A full queue reports a fault rather than dropping successful
work. After dropping the renderer, ordinary-owner teardown can reclaim queued
samples through `Port::discard_piano_after_device_drop`.

Run `npm run test:render-host` from the repository root. Feature `probe` adds
only the deterministic verification program and its numeric ABI; applications
do not enable it. It is not the website AudioWorklet adapter.

See [the migration record](../../docs/rust/SHARED-RENDERER.md). Website activation,
remaining UI/scenes, full Tracks acceptance and native media services remain.
