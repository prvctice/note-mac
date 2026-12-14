# Shared ordinary-thread voice control

The subsequent [shared voice-session owner](VOICE-SESSION.md) also replaces the
native voice map, ID/lease accounting and all host wall timers. Evidence below
documents the earlier single-voice controller checkpoint.

The native host now executes `note-audio-control` for all nine instruments.
Canonical voice preparation, source/detune identity and Suite/Rhodes effect
translation have moved out of the native adapter into shared Rust. The existing
domain controllers and real-time renderer remain separate systems. The
[crate contract](../../rust/audio-control/README.md) documents effect execution,
ownership, numeric views and remaining integration.

The previous native controller loops are retired. Native services now supply
the real audio clock, generation-stamped renderer gain, ordered queue, cleanup
timers and shared cache/Organ-key effects. Per-note volume now reaches the
renderer for non-Rhodes instruments as well, including after release; a new
native regression covers the previously missing path.

The main-thread browser WASM boundary uses the same typed controller. Its small
JavaScript adapter copies views and manages opaque handles. Voice transport
encoding/decoding now lives in `note_audio_render::voice_wire`, shared with the
actual AudioWorklet. This avoids separate source/envelope message definitions.
The processor also exposes a read-only query of the real published Rhodes gain.

## Evidence

The receipt binds sources, binaries and reports.
Twelve prepared all-nine programs cover 8, 22.05, 44.1, 48, 96 and 192 kHz with
early/late graph creation. Native and WASM control effects/state match exactly,
and actual four-channel AudioWorklet output matches native render replay
byte-for-byte. Programs exercise pitch bend, per-note volume, release, controls
after release, repeated stop, explicit cleanup and actual voice/sample returns.

This gate caught a tiny native/WASM Rhodes pitch difference after bending. Its
three f32 exponent conversions now use the same portable math path already used
by the generic renderer. Failed diagnostics and their binaries remain retained.
The corrected program passes without an audio tolerance, and 270 comparisons
against the frozen original Rhodes voice pass across six rates with their
existing numerical limits unchanged.

The complete native audio suite passes 67 unit tests, mixer integration and all
five callback allocation guards. Shared control tests separately cover failed
configuration consumption, retryable invalid replies, generation isolation,
sample readiness, actual gain anchors and logical cleanup before real lease
retirement. The existing worklet input/suspension/refusal suite also passes,
including eight live virtual-sink contexts and debug/release pull allocation
guards. Native-window verification is compile-only; no new GUI run is claimed.

## Remaining application work

Prepared browser programs freeze audio time while executing effects, record
timer requests and explicitly drive cleanup. They do not establish real
application timer execution, command outbox pressure, first-gesture readiness,
interruption or full recording/export acceptance. The native host owns its
existing session services; the browser still needs the shared session/lease and
cache/worker orchestration connected to this interface. Capacity/polyphony
parity is required before backend activation.

The selected website audio engine and packaged native preview remain unchanged.
This checkpoint does not retire the website's existing synthesis implementation
or complete the full Rust UI/visual/session/native rewrite. Broader compressor
edge diagnostics and GarageBand-style Tracks/media/MIDI acceptance remain work.
Nothing was pushed or production-deployed.
