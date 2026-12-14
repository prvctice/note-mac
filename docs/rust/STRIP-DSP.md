# Shared track and master strip processing

The Rust strip now passes **114** native, actual-WASM and actual Web Audio
comparisons. This is a DSP checkpoint. Neither application selects the new strip
yet; the native Piano/Felt preview and the website remain unchanged.

`rust/dsp/src/strip.rs` owns three independent stereo EQ bands, optional stereo
pan, linear gain and their live smoothing state. The shared `note_core::mixer`
model continues to own channel identities, ranges, the -60 dB silence floor,
dB conversion, saved values and the 7 ms target time constant. The processor
receives band specifications and linear gain instead of duplicating that policy.
NOTE supplies low shelf 120 Hz, peaking 1000 Hz/Q 0.8, then high shelf 6000 Hz.
The master has no panner. Mono voices enter as duplicated stereo, matching the
website's explicit two-channel input; center pan preserves that signal's level.

Construction, initial values, processing and target changes use fixed state and
allocate/free nothing. Initialization is accepted only before the instance's
first sample. A lazily activated strip can begin at the host's current sample
clock with its latest requested values. This supports the website's separate
per-instrument strip instances without restarting their global clock or applying
an existing instance's partially completed glide to a newly created instance.

The new EQ coefficient arithmetic preserves the browser's float exp wrapper,
normalized frequency and reciprocal coefficient normalization. Automated filters
retain float output feedback; a quantum whose parameter values are all identical
uses the static double-history path again. Retuning preserves filter histories.
Existing voice-filter arithmetic is unchanged. Stereo pan likewise preserves
the browser's distinct static and automated arithmetic. A replacement target at
a quantum boundary carries the preceding event's empty-span value without
incorrectly snapping that carried value during convergence.

## Verification and boundary

`artifacts/strip-gate-v1/comparison/report.json` covers 19 fixtures at 8, 22.05,
44.1, 48, 96 and 192 kHz: flat/boost/cut/master EQ, both pan edges and an
intermediate pan, exact fader silence, mono center, individual/combined glides,
same-frame replacements, filter-tail retuning, initially silent input, master
glides and consecutive render-quantum updates. Native and WASM PCM are byte
identical in all 114 cases. Maximum browser error is
`0.000006087124347686768`; minimum finite SNR is `96.32583852447858 dB`.
The unchanged gates are maximum error `0.00001` and minimum SNR 80 dB.

The oracle inserts controls at **currentTime while rendering is suspended**,
matching website UI changes. It verifies the actual insertion clock before each
batch. Native/WASM use the same command frames with independently varied render
chunks. No alignment, gain fitting or comparison-time normalization is used.
WASM has no imports, stable scratch/memory during processing, and zero remaining
proof handles. Maximum observed post-preparation WASM memory is 1,245,184 bytes.

This API does not queue future automation. Initial off-quantum/pre-scheduled
diagnostic reports are preserved under `artifacts/strip-probe-v*` and
`artifacts/strip-matrix-v1`; they are not acceptance evidence. Publishing all
future browser events before rendering changes timeline pruning/convergence and
can select automated filter arithmetic before an event is issued to Rust.
`NOTE_STRIP_TIMING=future` explicitly selects that unsupported diagnostic mode;
it does not extend the current-clock API or claim future automation parity.

All **206** DSP tests pass (122 library, 84 integration). Construction, activation,
two seconds of live controls/signal/silence, and rendering report zero allocations
and zero frees in debug and release. Rejected control/input tests verify atomic
failure and stable scratch. Strict lint and audio-assets/native-audio/native-window
consumer checks pass. The actual browser is Chrome 156.0.8078.80 on this Mac;
other browser/OS combinations, device performance and audible listening remain
separate acceptance work.

`npm run test:strip` runs the module gate. `NOTE_STRIP_RATES`/`NOTE_STRIP_CASE`
select diagnoses; `NOTE_STRIP_ARTIFACTS` retains evidence. Successful default
runs remove temporary files; failed runs retain evidence. Passing PCM is hashed,
failed vectors are retained, and transfers are bounded to 131072 bytes. The
frozen native/WASM binaries and 19-file source snapshot are in
`artifacts/strip-evidence-v1`. `NOTE_STRIP_NATIVE`/`NOTE_STRIP_WASM` can select
those binaries. Chromium notices are included with the DSP license directory.

## Application work ahead

Connect the strip to the complete per-track/per-instrument bus graph, shared
compression/trim and room. Verify the master/output guard and recording,
monitor-volume/mute, external-input and click routing. Then adopt that graph in
the native host and website and verify real workflows and listening. The recorded
broad compressor edge discrepancy remains open. This checkpoint does not rebuild
the application, change production, push or deploy anything.

Validation receipt ·
[Architecture map](../ARCHITECTURE-MAP.md) ·
[Native Piano/Felt preview](../../rust/native-audio/src/control/piano_host.rs)
