# Shared audio renderer

This crate mixes voices, tracks and drums for NOTE Audio, the engine behind the Mac app and web player. See [the audio engine](../../docs/rust/SHARED-RENDERER.md).

`note-audio-render` owns the real-time clock, ordered bounded commands, generation-stamped voice acknowledgments, sample publication and return credits, instrument routing, the mixer, room and master graph, meters and pre-monitor PCM capture. It also builds for `wasm32-unknown-unknown` without platform imports.

Preparation takes an entropy service for the Rhodes strike bank. It is called only during construction, after the sample rate is admitted. Device discovery, file access, decoding workers, wall timers and scheduling stay outside the callback.

`Output` is a statically dispatched borrowed buffer. The native adapter converts to the device's sample format; float buffers use the built-in implementation. Its length stays fixed during a pull, and clear and write must not allocate, lock, block, perform I/O or call application code. A device pull can span several prepared 256-frame blocks. Capture is stereo music before monitor volume and click; extra device channels stay silent.

Logical note completion, DSP source completion, render retirement and returned sample ownership are separate acknowledgments. Consumers must drain the bounded queues. A full queue reports a fault rather than dropping work. After the renderer is dropped, `Port::discard_piano_after_device_drop` reclaims queued samples.

Run `node scripts/test-render-host.mjs` from the repository root. The `probe` feature adds only the deterministic verification program; applications do not enable it.
