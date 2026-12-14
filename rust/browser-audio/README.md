# Browser audio boundary

This crate connects NOTE's production `note-audio-render` to an AudioWorklet.
It owns fixed borrowed input/output views and numeric transport encoding. It
contains no second synthesizer, scheduler, voice-stealing rule or sample cache.
The website still selects its existing Web Audio engine; application adoption
and retirement of that implementation remain work.

`BrowserAudio` prepares the same graph as native at the host's initial sample
frame. Each pull accepts up to 256 frames and two stereo input buses: external
music before master EQ/guard, and live-input monitoring after the recording tap.
It produces stereo monitor and stereo recording buses. Float monitor output
retains over-unity values; the native device adapter keeps its existing clamp.

Resource preparation/publication, event polling, actual sample returns and
destruction run in ordinary control tasks. Pull copies inputs/outputs and renders
without allocating, freeing PCM, calling application code or performing I/O.
JavaScript views must be refreshed after memory growth during resource transfer.
The processor does that before the next pull; growth during pull is a fault.

## Browser services

`src/audio/rust-render-node.js` installs the worklet, supplies platform entropy,
transfers messages and returns a node with two inputs and two outputs. Nothing
connects it to speakers automatically. `ready` is separate from node creation:
an OfflineAudioContext owner may need to start rendering before awaiting it.

Construct while the context is paused. Resume through the adapter's `resume()`:
it records the actual suspended context clock and processing-buffer budget,
awaits the processor's receipt, then resumes the context. Concurrent resumes
share one operation. The renderer permits only that exact observed clock and a
bounded whole-quantum gap; it never turns an arbitrary underrun into a seek.
Oscillator, recorded-PCM, filter, cabinet and room histories remain retained.
Control/stop times remain absolute. A context without `baseLatency` permits only
the minimum one-quantum budget unless the host supplies an observed budget.

The owner handles lifecycle policy, operation deadlines and recovery. Dispose
the node before closing its context. Disposal frees resources in the message
handler, never inside process. An audio fault silences the whole output block;
the caller receives it and must dispose/recover the stopped processor.

## Numeric API

The ABI version is 2. `note_browser_audio_fields` returns command/event/state
widths (kinds 0–2), the mixer strip count (3) and the state poll's first meter
field (4); the processor reports them in `ready` and `rust-render-node.js`
refuses a renderer whose layout differs from its own.
Opaque preparation and sample-stage handles have explicit consume/free rules
documented in `boundary.rs`. Only JavaScript-safe integer clocks are admitted.

Commands are 32 f64 fields. `wire.rs` is authoritative. Field zero is the opcode;
voice operations use slot/generation in fields 1/2. Operations 0–9 construct,
control and attach voices; 10–14 control the graph; 15/16 request monitoring and
metering; 17/18 evict/retire samples; 19 submits the existing Rust click-route
command. Construction includes its original parameter clock in field 14,
enqueued atomically with the source. The shared logical controllers remain
responsible for resolving source modes, envelopes, held keys and generations.

Success means queued, not applied: generation-matched acknowledgment events
report the actual frame and status. A batch refusal reports its accepted prefix,
so the caller can distinguish accepted and unsubmitted work. Resource transfer
can clone or transfer ArrayBuffers. Refused transferred PCM is returned in the
error's `planes` for retry; no successful publication is fabricated.

Events reuse 12 f64 fields. Families 1–6 are command, retirement, source-ended,
mixer, sample and Organ acknowledgments. Family 7 contains the click route's
typed report (including observed resumes); families 8/9 are actual sample return
and accepted publication, with slot/generation/root/layer/owned-byte metadata.
The state poll contains audio frames, ownership, faults and cached Rust meters.
It never advances the audio clock.

The engine-sized parts of the wire follow the engine's track capacity
(`note_audio_render::TRACKS`, the generated `ENGINE_TRACK_COUNT` on the
JavaScript side; `RUST_RENDER_WIRE` in `rust-render-node.js`): mixer strips
are every track, then the master at index `TRACKS`; voice destination `TRACKS`
is the backing bus. Command 11 addresses strip `0..=TRACKS` in field 3;
command 12 carries five fields per strip (gain, pan, low, mid, high) from field
3, then `initial`. The state poll's fields 0–13 are fixed and each strip's peak
and rms follow from field 14, the master last, so a capacity change only
lengthens it. The website uses tracks 0 and 1 and the master; its unused track
strips stay at unity. `tests/wire_layout.rs` and `tests/dsp/browser-audio-wire.mjs`
hold both sides to the same numbers.
The separate Rhodes gain query writes family 10: slot, generation, presence,
published f32 value and actual audio frame. Absence remains distinct from zero;
the shared voice controller owns the initial-value policy. Voice packet encoding
and decoding now share `note_audio_render::voice_wire` with that controller.

## Checks and remaining adoption

`npm run test:browser-audio` checks native models, debug/release allocation
guards, strict lint, WASM compilation and the actual browser AudioWorklet.
The frozen native replay example uses the browser's exact command clocks and
checks all four PCM channels byte-for-byte at six rates, with early/late graph
creation. Separate tests cover input routing, refusals/retries and live-context
pause/resume with all nine held instruments. No automated test plays speakers.

This is the low-level boundary. The application still needs its main-thread
Rust control/lease and cache policies connected to these services, its initial
gesture/readiness and interruption workflows verified, and its existing
recording/export services adopted before the website switches engines.
