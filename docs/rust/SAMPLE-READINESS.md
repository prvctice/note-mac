# Shared sampled-voice readiness

`note_audio_assets::pending::PendingVoices` now owns the waiting-note recording
holds previously embedded in the native Piano loader. The native host calls this
shared Rust model; no file, browser, worker, audio-device or application callback
is part of it. Cache/LRU policy and actual DSP PCM ownership remain in their
existing shared modules.

A pending voice retains every required recording, including a zero-weight
readiness neighbor. A wholly cached pair preserves LRU order; a partially loaded
pair refreshes existing hits and prioritizes missing keys. A held generation
survives cache eviction while its neighbor loads. Repeated ready polls during
render-queue pressure acquire no duplicate holds.

The host checks that the logical voice is still live before polling readiness.
After successfully enqueuing attachment, it releases those pending holds; the
renderer queue preserves publication/attachment/retirement order. Release,
cleanup and failed required recordings cancel waiting requests before any late
worker result can attach. Failure membership is keyed by recording, so an
unrelated waiting voice is unaffected. Duplicate logical IDs are rejected before
existing ownership can be overwritten. Shutdown cancels all holds before closing
the cache; actual render returns still determine when PCM can be destroyed.

Six independent model tests cover these boundaries, alongside the existing
native loader tests for real Piano/Felt files, release-before-load, missing-file
failure, close during loading and device-failure teardown. The
validation receipt records source and checks.

The [shared voice controller](VOICE-CONTROL.md) now has a browser interface; its
session/lease/cache/worker orchestration still needs application integration.
This model is a shared building block,
not an activated website cache or completed voice host. The website's current
backend and latest packaged native preview are unchanged. The full rewrite,
high-rate Felt diagnostics, UI/visual/media and Tracks acceptance remain work.
