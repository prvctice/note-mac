# Shared timeline viewport

The timeline viewport now runs in shared Rust in accepted local package `95446d0f7db83047`. Native, differential, all 148 default regressions, 30 exact Canvas pairs, real Tracks input, recording/export and offline/session checks pass. The checked preview is [port 8802](http://127.0.0.1:8802/note/?mute=1). Nothing was pushed or deployed; the complete native editor remains future work.

## Ownership

[`TimelineViewport`](../../rust/src/timeline_view.rs) owns zoom, scroll, follow/pause/pinning, the observed playhead/running state, meter, split, viewport dimensions and lane layout. It exposes a typed API for native callers and a numeric ABI for the website. The model consumes already observed playback values; it does not schedule playback or read the browser.

```mermaid
flowchart LR
  Looper["Existing Rust Looper<br/>notes, regions, playback"] -->|observed values| Host["Timeline browser host<br/>input, callbacks, Canvas, RAF"]
  Edit["Existing Rust Timeline Edit<br/>musical edit commands"] <--> Host
  Host -->|navigation / frame inputs| View["Rust TimelineViewport<br/>zoom, scroll, follow, lane layout"]
  View -->|copied state and lanes| Snapshot["Read-only host snapshot"]
  Snapshot -->|paint coordinates| Host
  Native["Future native editor host"] -. typed API .-> View
```

The [`browser facade`](../../src/ui/rust-timeline-view.ts) copies the small output packet after every commit. Rendering reads that snapshot synchronously, including after nested callbacks; it makes no per-note WASM calls. Rust remains the sole mutation authority. The snapshot is a projection of that state, not another policy implementation. Public lane boxes are fresh arrays, as before.

The [`timeline host`](../../src/ui/note-timeline.ts) retains note indexing, selections, gesture capture, Canvas painting, platform dimensions and the RAF loop. Existing [`Timeline Edit`](../../rust/src/timeline_edit.rs) and Looper authorities are unchanged. Pitch-row animation still extends the host's local `easing` flag after native viewport advancement; that renderer-local decision is not viewport state. No native window/editor UI has been activated by this integration.

## Callback stages

Zoom captures the old pixel scale before its optional playhead getter. The later native commit uses that captured scale with the current scroll, width, meter and zoom after any nested callback. An explicit anchor avoids the playhead read. Nonempty zoom-fit similarly reads musical data before committing against current dimensions.

Empty zoom-fit remains two stages: `zoomTo(1, 0)`, including its original change callbacks, then reset scroll. A thrown callback prevents the final reset. Draw captures frame/playback inputs before note/track/region callbacks, then advances against current viewport state. Resize commits dimensions before Canvas width/height setters. Split preview/cancel and pinch retain their existing expression and notification order.

The numeric policy retains supported JavaScript NaN, infinity, default and signed-zero behavior. Structural flags and lane counts are validated. Native lane storage is fixed at construction; there is no new registry of notes, per-note ABI, scheduler or generic lifecycle framework.

## Lifetime

Each timeline instance owns one native handle. Hiding retains it. Terminal destruction attempts every owned listener, observer, RAF and Canvas cleanup, frees the handle once and preserves the first cleanup error. Repeated destroy is harmless; the final public zoom/follow/split values remain readable. Late platform callbacks cannot revive the instance. Mutating facade calls after disposal reject.

Host scratch allocation precedes native acquisition. Construction failures release the acquired owner and host resources. Every callback-capable export result is checked before pointer use, and views are recreated from current WASM memory after growth. Borrowed native buffers never cross a platform callback.

## Validation status

These results were executed by the coordinating agent against the integrated candidate:

| Gate | Result and retained evidence |
|---|---|
| Native core | **284 passed**, including 10 typed viewport and 4 ABI cases. Log |
| Strict Clippy | **Passed**. Log |
| TypeScript/WASM build v2 | **201 TypeScript files**, core **2,789,129 bytes**. Log |
| Independent actual-WASM differential | **3,618 checkpoints**, **47,034 numeric comparisons**, **3,600 frames**, **6 callback cases**, **37 lifetime cases**; measured maximum drift **0**. All 11 native commands executed. Both standalone and preload-enabled execution passed. Standalone, preloaded v2 |
| Full source regression | **148 passed**, zero failures/timeouts, six skips in 216.5 s. The corrected rerun preserves every existing assertion. Log |
| Actual Canvas comparison | **Passed first execution**: four realms, 30 exact original/candidate state and pixel pairs across wide and narrow layouts. Fixed musical data/clock, trusted zoom/wheel/divider controls, follow/wrap, resize and hide/show; intended actions took effect. Owners, RAF and Canvas resources drained, with no page exceptions. This is direct-component parity, not full application or performance acceptance. Report, log |
| Packaged application/media/offline regression | **Passed**: actual Tracks selection/Delete/undo, region/loop/cycle gestures, zoom keys/slider and play/stop; packaged Ink Film export/decode and offline/session reload. Tracks, Film, offline/session |

The expected viewport source is the exact frozen TypeScript transpilation, with source/compiler/output provenance in `rust-timeline-view-reference-v1.json`. The independent fixture extracts unchanged original formulas and compares them against the emitted candidate host plus actual WASM. Its scalar limits are 2e-10 absolute + 1e-12 relative; branches, effects, lane layout and signed zero remain exact.

Build v1 caught a host integration error: `easing` had been declared const even though later pitch-row animation updates it. The v2 correction restores the original mutable local, with no formula, callback, fixture or native change. Failed source/log/provenance are retained in `rust-timeline-view-host-v1-failed`, and the exact correction is bound in `rust-timeline-view-host-correction-v2.json`.

The broad suite preloads backend installers, so its first run exposed a fixture assumption: missing-backend assertions had used the already-installed canonical module. Test v3 now checks both failure paths through a fresh query import, then installs the canonical backend for every remaining case. No application, native model or oracle changed. The failed test/suite/freeze are retained in `rust-timeline-view-test-v2-failed`; the exact test-only correction is in `rust-timeline-view-test-correction-v3.json`.

The bound validation record records the accepted package, exact inputs, failures and corrections. Frozen pending drafts are preserved byte-for-byte in the staged artifact archive; no historical result was relabeled. The independent artifact audit decodes every Canvas PNG and confirms all 30 pairs, retained actions and terminal cleanup. Browser JSON does not establish signed-zero identity; the separate actual-WASM differential covers that contract.
