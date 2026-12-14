# Shared box selection in Tracks

The website and native Tracks now use Rust `NoteEditor` for marquee selection as well as
note movement and resizing. Dragging a box can select notes across both lanes. Shift adds
hits to the existing selection in order; Escape or focus loss cancels the gesture. Selection
does not edit notes, create history, or change a saved document.

The browser's previous marquee state, movement threshold, hit-union calculation and cancel
base are retired. The established website frame and note highlights are retained. The native
window gains the same selection gesture and a visible frame, through its ordinary widgets.

## Boundary

```mermaid
flowchart LR
    renderer["Website Canvas or native note layout"] -->|"rendered note rectangles"| editor["Shared Rust NoteEditor"]
    inputHost["Pointer, focus and visibility services"] -->|"begin, move, finish, cancel"| editor
    loopModel["Shared Looper"] -->|"notes and document context"| editor
    editor -->|"ordered selected IDs and selection frame"| renderer
    editor -->|"completed note move or resize via host"| loopModel
```

The host supplies rectangles in its pointer coordinate space; it does not decide which
notes join the selection. Rust owns the start/end points, three-pixel threshold, travelled
state, base IDs, inclusive rectangle intersection, ordered union, completion and cancellation.
Hit order follows the renderer's existing lane/paint order, with Shift base IDs first.
Inactive alternative takes, open/draft notes and missing IDs cannot join the selection.

Changing notes or musical context cancels a stale gesture and prunes the restored base.
Clock-only updates and equivalent note arrays keep it active. Resize/zoom/split changes,
hiding, lost capture and disabled input also cancel through the host. A click that never
travels clears note selection; the browser can then select the region under that click.

The native host lays out note rectangles before applying marquee input and drawing selected
notes, so the current selection is visible in the same frame. Follow is held during either
kind of note interaction. Painting and platform capture remain host responsibilities.

The website facade stages geometry before writing WASM and exposes copied, immutable frame
and ID snapshots. A throwing or disposing projection cannot partially apply a box. The
numeric note-editor ABI is now **version 2**, with the same eight export names and an extended
header. The installer requires that version; old and new packages keep their own matched
scripts/core through the existing atomic release/service-worker path.

## Verification

- **402 actual-WASM cases**, **1,600 frames**, **6,400 numeric and 1,600 selection comparisons**
  against the exact frozen original marquee branch, with zero measured drift. Reverse drags,
  threshold, Shift order, shrinking a box, equivalent observations and cancellation are covered.
  Seven lifetime/malformed-input cases include memory growth and throwing/disposing getters.
  No native owners remain. The existing 567 move/resize cases and 43,391 comparisons also pass.
- **313 core tests**, **119 visual tests plus six allocation checks** and all **45 original
  system fixture suites** pass. Root strict Clippy passes. Native audio passes **48 unit tests
  plus the callback allocation check**. Native window passes **73 unit and 16 raster tests**,
  formatting, strict Clippy and release build. Its real widget paths cover both 1280×800 and
  740×640 layouts, grouped movement after selection and all six cancellation conditions.
- Actual hard-muted native window/device runs record two parts, box-select with Shift,
  cancel, select again, move the group, resize, undo/redo, cancel a note drag and save/reopen.
  The independent verifier reconciles selection before/after Escape, rectangle bounds,
  note batches, clock placement, history and terminal ownership. The reopened save is
  byte-identical. The captured marquee and restore GPU stills were inspected after lossless
  raw-RGBA/PNG identity checks. These establish that UI/device boundary, with OS events
  suppressed; full OS interaction, listening, motion and performance acceptance remain work.
- Package **`e5b5c9525bf5e081`** passes **156** regular website regressions with
  no failures/timeouts and six existing classified skips. Desktop/narrow trusted input covers
  cross-lane and reverse boxes, Shift order, cancellation, existing note edits and save/reopen.
  Both a held marquee and note preview survive the playing clock and remain cancellable.
  Four actual-app marquee Canvas pairs and **50 fixed-clock component gesture/animation
  pairs** match exactly, alongside the existing **30 navigation pairs** and broader track
  controls. All **18 packaged stylesheets** are unchanged after version normalization.
  Recording/WAV/MIDI/Session ZIP and offline reload also pass.

The extra free-running note-preview captures were taken at different animation times and
remain unequal in four of twelve comparisons. They are not relabeled as an exact-pixel
pass. The fixed-clock proof covers intermediate move/resize and pitch-row animation frames
with identical input and time. Its first attempt reused a note-handle flag for viewport
resizing, correctly causing Rust to cancel; the corrected fixture separates those flags.
Failed runs and the exact failed fixture are retained, with no product or tolerance change.

The new native development bundle is **`dc588858515912c7`**, matching the accepted device-run
executable. Earlier accepted bundles are preserved. Existing preview servers and production
remain unchanged; this checkpoint is local, with no push or deployment.

## Remaining work

Website clipboard/command composition and region/cycle behavior still need retirement into
Rust. Native copy/paste/duplicate/nudge, region/take/cycle/count-in controls, physical MIDI
and complete musical sessions remain in the GarageBand workflow checklist.
Remaining instruments/effects, website Rust DSP activation, visuals, UI/session/media and
full native release acceptance remain part of the active rewrite.

Bound validation · [Architecture map](../ARCHITECTURE-MAP.md)
