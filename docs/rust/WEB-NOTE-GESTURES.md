# Shared Rust note editing on the website

This records the note-gesture checkpoint. The subsequent [marquee checkpoint](MARQUEE.md)
also retires the browser's box-selection lifecycle and adds it to native Tracks.

The website now uses the same Rust `NoteEditor` as native Tracks for note selection,
timing/pitch movement, right-edge duration resizing, drag previews and cancellation.
The existing NOTE interface, Canvas drawing, keyboard commands and saved loop format remain.
This is one editor milestone in the GarageBand workflow checklist.

The visible correction is a Quantize preview defect. Previously, Alt/free dragging showed
an unsnapped ghost even when the selected track's Quantize would snap the committed note.
The preview now shows that final position. Alt bypasses gesture snapping; each track's
applied Quantize still governs its notes. Quantize Off continues to restore raw timing.
The frozen previous timeline reproduces the defect through the same trusted browser input.

## Responsibility and data flow

```mermaid
flowchart LR
    browserCanvas["Website Canvas and DOM input"] -->|"pointer coordinates, selection requests"| noteEditor
    nativeTracks["Native Tracks widgets"] -->|"typed pointer and selection requests"| noteEditor
    noteEditor["Shared Rust NoteEditor"] -->|"musical operation"| timelineEdit["Shared Rust Timeline Edit"]
    timelineEdit -->|"edit plan"| noteEditor
    loopModel["Shared Rust Looper"] -->|"notes, grids, document context"| noteEditor
    noteEditor -->|"copied preview and ordered selection"| browserCanvas
    noteEditor -->|"typed preview and ordered selection"| nativeTracks
    noteEditor -->|"completed note batch via host"| loopModel
    loopModel -->|"one history step and compatible document"| storageHost["Existing storage services"]
```

- Rust owns selected-ID membership and first-selection order, anchor/original notes, the
  movement threshold, pointer scale, move/resize plans, preview, cancellation and commit.
  A resize changes the anchor's duration; a move changes the selected group. First-selection
  order preserves the website's command target and clipboard order across tracks. A stationary
  duration-handle click retains the group; a plain note-body click selects that note alone.
- Existing Timeline Edit supplies musical constraints. Looper's shared `fit_note` supplies
  the preview's exact per-track normalization, including differing grids and raw timing.
  Preview never mutates the document. Releasing submits one existing `editNotes` batch.
- The browser's numeric bridge observes note content and musical context. Clock ticks and
  equivalent arrays keep a held gesture alive; changed notes, length, looping or grids cancel
  a stale gesture before release. The native host still checks its authoritative document
  revision and paused/playing edit mode when it receives the asynchronous command.
- The browser facade stages inputs before touching WASM and copies output before exposing
  immutable snapshots. Painting reads that copy; it makes no per-note WASM calls. Disposal
  frees the Rust owner once, including failed construction and terminal callback paths.
- The browser host retains Canvas/hit testing, DOM capture/focus, note indexing and row
  presentation. Marquee/region/track tags, region/loop/cycle gestures, touch navigation and
  application composition still contain TypeScript behavior. Those remain migration work.

The previous local note-selection membership and note drag calculations are retired from
the shipped timeline. The archived implementation under `tests/reference/` is test-only;
startup requires the new Rust backend. Native and web retain their existing edit-admission
rules in this checkpoint; complete recording/editing workflow acceptance remains separate.

## Verification

- Actual WASM passes **567 gesture cases**, **43,391 numeric comparisons** and **32 lifetime
  cases** against unchanged original edit formulas and the original Looper's normalization.
  Maximum measured drift is zero. Selected IDs, command ordering, preview, equivalent
  observations, stale data, cleanup and memory growth are covered.
- **308 shared-core tests**, **119 visual tests plus six allocation checks**, strict root
  Clippy and all **45 original system fixture suites** pass. Native audio passes **48 unit
  tests plus its callback allocation check**; the native window passes **71 unit tests and
  16 raster tests**. Both native checks include formatting, strict Clippy and release builds.
  These are regression checks; this milestone does not claim a new native device/GUI run.
- **155 regular website regressions** pass with zero failures/timeouts and the six
  existing classified skips. The unchanged viewport proof and **30 exact Canvas/navigation
  pairs** pass with both native timeline owners drained.
- Package **`12ea7a0eda81640e`** passes trusted desktop and narrow website input for single/group
  movement, first-selection order, resize, one-step undo/redo, Escape cancellation, applied
  Quantize previews, raw-timing restoration, playback during a held preview and IndexedDB
  save/reopen. Captured input is trusted and page exceptions are absent. The existing broader
  Tracks source-input test also passes track Delete/undo, region/loop/cycle controls, zoom,
  transport keys, Select All, Duplicate and count-in.
- Packaged recording, decoded WAV/MIDI, Session ZIP and offline reload pass. All
  **545** published files/references verify. The core has **647 exports**: all 639
  previous names/kinds plus eight note-editor exports, zero imports, **2,536,001 bytes**.
  All **18 packaged stylesheets** match the previous package after release-version normalization.

The retained browser screencast is a sampled, compressed interaction review, with captured
frame timestamps and a successful decode. It establishes the captured website path, not
FPS, latency, listening acceptance or complete native motion parity. Stills include the
whole website as well as the timeline. Failed fixture runs and the frozen-before failure
remain evidence; no numerical tolerance or existing reference was loosened.

## Delivery and remaining work

This is a locally verified website package. Existing preview servers and production are
preserved; nothing is pushed or deployed. The latest native bundle accepted through actual
device/GUI testing remains `6d6ecdfc2e3e880f`; this milestone's newly compiled executable is
only a checked build. Earlier development bundles and saved user data remain preserved.

The wider editor still needs native marquee/copy/paste/nudge, region/take/cycle/count-in
controls and complete musical-session acceptance on both hosts. Physical MIDI, remaining
instruments/effects, visuals, UI/session/media migration and full native distribution remain
part of the active rewrite.

Bound validation · [Architecture map](../ARCHITECTURE-MAP.md)
