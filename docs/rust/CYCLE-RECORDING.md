# Cycle recording follows the cycle range

The subsequent ruler and native take checkpoint connects shared cycle/length
gestures and native take menus. This page records the earlier checkpoint and its evidence.

The shared Looper now keeps recording passes together when a cycle is shorter than the song.
The old code counted completed passes using song length instead of cycle length. For a 4–8 beat cycle
in a 12-beat song, it repeatedly closed the pass after the first wrap. Notes in the second pass could
become separate tiny takes. The live recording region also incorrectly began at beat 0.

Rust now counts wraps using the cycle length, begins each live region at the cycle's left edge and
closes held recording input at the exact musical boundary. Timer delivery can happen slightly later;
that delay no longer extends a completed take into a small, unintended wrapped tail.

NOTE retains its existing takes policy: completed cycle passes are alternatives, with one selected take.
A held player voice continues sounding until the key is released; closing its recorded take does not
release that live voice. The later key release creates no duplicate note in the next pass. Empty passes
create no phantom layers, and one completed pass is stored as a normal region. Independently authored
notes that extend across a seam still play their full wrapped duration. A different merge/carry recording
mode would be separate policy rather than an accidental consequence of timer timing.

## Verification

- **Six independent actual-WASM workflows** cover whole-song cycles, 4–8 within 12 beats and 4–12 within
  16 beats. Each checks three recorded passes with note counts **1, 2, 1**, full note timing/duration,
  live-region origin, one-step recording undo/redo, take choice and document restoration. Held-note cases
  check exact boundary closure, no later duplicate and no empty take. All model/operation/buffer owners drain.
- Two native host tests exercise the actual shared controller and sample renderer: three range layouts,
  continuous note timing, recording history and a player key held past the boundary. The recorded note ends
  exactly at the cycle edge while the live player owner remains held. Native audio passes **43 unit tests
  plus its callback allocation integration test**. Window checks pass **67 unit and 16 raster tests**,
  formatting, strict Clippy and a release build, without opening a window or device.
- Core verification passes **298 tests**, **119 visual tests and six allocation checks**, required-WASM
  comparisons and 45 original system fixture suites. All **154 regular website regressions** pass with
  zero failures/timeouts and the six existing classified skips.
- Packaged website `fe1b996a2e0e69eb` reproduces a complete recording through trusted keys and controls.
  A fixture supplies the initial 12-beat document and its 4–8 cycle; recording uses normal count-in.
  The check records three passes, holds the last key across the boundary, selects all three alternatives
  through the track menu and reopens the exact saved document from IndexedDB. The previous package
  `e2fef6bc53f6ad45` fails the live-region-origin assertion, visibly drawing the pass from beat 0.
  Before/after first-wrap frames and the restored website were inspected.
- All **544 package files**, references and offline resources verify. Packaged Sound recording, decoded
  WAV/MIDI and Session ZIP exports, playback after reload and service-worker offline boot pass.

The frozen production looper remains unchanged. Its mixed nonzero-cycle recording scenario described the
defect, so the compatibility fixture now records before wrapping and uses explicit saved alternatives to
exercise navigation/take choice. The six independent workflows establish the corrected wrap requirements.
The retained compatibility run still checks **1,263** operation/view/property-order/effect traces.
An older seam-playback fixture accidentally depended on the late-tick tail; it now loads a real note with
the intended cross-boundary duration and continues checking sustain, release, reattack and phase-preserving undo.

Retained failures include the original **1,1,1,1** take fragmentation, the live region starting at 0,
the first single-pass assertion expecting a take group before normal format tidying, strict Clippy's
fixed-chunk requirement and the browser fixture using an array lookup on the app's active-note map.
No sound comparison, allocation, timing or pixel threshold was relaxed.

## Build outputs and delivery

The same checkpoint makes [native and WebAssembly build outputs explicit](RUST-BUILD-OUTPUTS.md),
keeping one compiler cache while avoiding native library collisions. The website core is 2,490,642 bytes,
with all 639 export names/kinds retained and no imports. Its export ordering can differ; consumers use names.

The website package is local and verified. Existing previews, including port 8803, were preserved.
Nothing was pushed or deployed. Native host/model behavior is verified, but ordinary native cycle-range
controls are still unfinished; this checkpoint adds no native window launch or new accepted desktop bundle.
The existing native preview remains partial.

The Tracks checklist remains active. Native editing, quantize/cycle/count-in controls,
regions/takes UI, MIDI devices and longer complete sessions remain work, along with the other instruments,
effects, scenes, shared UI/session and media systems in the full rewrite.

Bound validation · [Architecture map](../ARCHITECTURE-MAP.md)
