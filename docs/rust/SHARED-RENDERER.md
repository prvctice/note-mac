# Shared real-time audio renderer

The production callback has moved from `rust/native-audio` to `rust/audio-render`.
Native audio supplies OS entropy during preparation and CPAL sample conversion
at the device edge. The shared crate owns audio-clock advancement, bounded
queues, source/graph rendering, capture, meters and resource retirement.
Application scheduling remains in the shared music/control systems.

This removes CPAL and OS randomness from the renderer's dependency boundary.
The complete-runtime WebAssembly verification module needs no browser imports.
The website still uses Web Audio synthesis. Website activation, TypeScript
retirement and the full rewrite remain unfinished.

## Ownership

| Owner | Responsibility |
| --- | --- |
| Shared music/control systems | Note intents, transport, sequencing, requested effects and logical lifetime |
| `Renderer` | Fixed render storage, audio frames, ordered command application, DSP graph, PCM/meters and retirement |
| `Port` | Ordinary-owner commands, acknowledgments, sample reservations/publication and actual returns |
| Native adapter | Device negotiation, callback ownership, entropy, CPAL conversion and OS services |
| Future browser adapter | AudioWorklet lifecycle, resource transfer and borrowed output buffers |

The [crate contract](../../rust/audio-render/README.md) describes queue failure,
preparation, output geometry and teardown. The previous native renderer is
frozen under `tests/reference/native-render-original`, bound to commit `14722ab`
and source hashes. Its only adaptations remove its tests and substitute
deterministic entropy. Application builds never import it.

## Portable math

The initial strict comparison exposed small Ice differences in audio, meters
and conservative tail accounting despite equal note/queue ownership. Isolated
fixtures traced the exposed paths to continuously modulated pitch, swept
low-pass coefficients and wavetable band blending. These now use the existing
portable `libm` implementations for `exp2f`, low-pass `sin`/`cos`/`pow` and lookup
`log2f`, retaining float32 boundaries and operation order. Experimental Ice
envelope/hash and other coefficient changes were removed.

No comparison tolerance was enlarged. The final complete-runtime comparison
checks raw bytes for both audio taps and every state field, including ownership,
clock, meters and tail accounting. Failed diagnostics remain separate evidence.
This proves the exercised programs, not universal numerical identity for every
input or performance/listening acceptance.

## Verification

`npm run test:render-host` runs portable tests and strict lint, compares the
extraction with the frozen previous renderer and executes the shared renderer
in native Rust and actual browser WebAssembly. Its 72 cases cover six rates
(8,000 through 192,000 Hz), each instrument separately and all nine together,
mono/stereo/six-channel output, irregular pulls, live mixer changes, monitor
toggles, sample attachment, disconnection and full tail/resource drain. Prepared
views stay stable; imports and live probe handles return to zero. Focused
diagnostics cannot claim acceptance of the complete matrix.

The native oracle separately compares f32/f64/i16/u16 conversion, three channel
layouts, capture, meters, acknowledgments, returned samples and ownership.
Callback allocation guards and original website voice/primitive comparisons
remain separate checks. The receipt binds
exact binaries, reports and acceptance scope.

Expanding the oscillator primitive comparison to six rates exposed four old
8 kHz fractional-onset failures. The preserved pre-change executable produces
identical failing PCM. Its diagnostic driver incorrectly retained fractional
phase during the first audio-rate parameter quantum; it now follows the
production source's phase-zero initialization. All 264 expanded cases pass.

The complete 408-case Piano/Felt graph rerun retains two failures for Felt's
mixed mono/stereo synthetic samples at 96/192 kHz. Replaying each exact trace
and sample bank through the preserved pre-change executable produces
byte-identical PCM and the same original-browser comparison failure. These
cases remain unaccepted; neither their thresholds nor inputs were changed.
The subsequent filter-tail correction closes these two
cases and passes the full 408-case rerun. This extraction checkpoint's original
failed reports remain preserved.
The four packaged Piano/Felt recording/playback/reopen checks pass at the
actual native device's 48 kHz rate, with speakers hard-muted. Physical input,
audible listening and performance acceptance remain separate.

Broader compressor diagnostics, visual/UI migration, full GarageBand-style
Tracks acceptance, physical MIDI and native media/export services remain work.
Nothing is pushed or production-deployed by this checkpoint.
