# Shared note commands and clipboard

Tracks now uses the same Rust note clipboard and command plans in the website and native
preview. Copy, paste, duplicate, delete, Select All, arrow nudges, octave nudges and
Cycle to Selection belong to `NoteEditor`. The existing Rust Looper remains the sole
owner of notes, quantize, normalization and undo/redo.

This advances the GarageBand-informed workflow requirements.
Matching the old implementation alone does not satisfy those requirements.

## How an edit reaches the document

```mermaid
flowchart TB
    WEB[Website keys and menus] --> EDITOR
    NATIVE[Native keys and Tracks menu] --> EDITOR
    subgraph SHARED[Shared Rust]
        EDITOR[NoteEditor selection and private clipboard] --> PLAN[Command plan with document revision]
        PLAN --> RULES[Timeline Edit musical rules]
        LOOP[Looper notes and history]
    end
    RULES --> HOST[Host executes typed edit or batch]
    HOST --> LOOP
    LOOP --> VIEW[Canonical document observation]
    VIEW --> WEB
    VIEW --> NATIVE
    LOOP --> ACK[Native completion and revision]
    ACK --> SELECT[Apply returned IDs when that revision is visible]
    SELECT --> NATIVE
```

The browser copies numeric WASM packets into immutable projections. Its previous note
clipboard, paste/duplicate arithmetic and note-command composition are retired. Canvas,
DOM capture, labels, capability checks and the opaque region clipboard remain adapters;
region/cycle gestures and region command composition remain migration work.
The gesture packet stays at ABI 2. An additive command packet has ABI 1 and three new
exports; the prior export names and kinds remain available.

The native control thread checks the plan's revision and editing mode before mutation.
A bounded reply returns canonical revision and new IDs. The GUI waits for that revision
before replacing selection; a newer document discards an obsolete selection update.
Delivery failure releases the pending UI state and preserves selection. Menu navigation
does not nudge notes, and text editing retains its own keyboard input.

## Workflow corrections

- Copying notes, deleting every note and pasting works. The clipboard survives selection
  changes and the emptied document. Paste recreates enough complete bars for the whole
  phrase, preserving the existing quantize rules. The first addition establishes the
  Looper's track; the planned length is applied before later additions. One enclosing
  batch makes this one undo step.
- Paste and duplicate reject a phrase that cannot fit inside the current timeline end.
  They show a message and leave notes, clipboard and history intact. This intentionally
  replaces the old behavior, which could place part of a phrase beyond the audible loop
  or clamp quantized starts at its end. Extend the timeline before placing that phrase.
- Logical primary Command modifiers are normalized at the native input boundary.
  Note-editing shortcuts cannot also strike piano keys. Key releases remain unconditional.

The clipboard is internal to an editor instance. It is not an operating-system clipboard
format. As before, copied notes paste into the selected track, or the armed track when
there is no selection; copying across tracks does not preserve multiple destination tracks.
Duplicate does not replace the clipboard. Existing timing, duration, velocity, raw quantize
behavior, track-target order and saved formats stay with the established music systems.

## Verified local checkpoint

- Website package **`cb5f4101f4f26de7`**, 545 files; all 18 stylesheets unchanged after
  release-stamp normalization. The WASM core has 650 exports, no host imports and three
  additive command exports. All previous exports retain their names and kinds.
- **317 core tests**, the existing visual/allocation checks and original fixture suites;
  **252 actual-WASM command scenarios** and four extra lifetime checks. Existing 567
  gesture cases and 402 marquee cases still pass with zero comparison drift or retained owners.
- **157 default website regressions**, zero failures/timeouts and six classified skips.
  Actual packaged desktop and 390px keyboard workflows verify a twenty-beat phrase,
  grouped history/nudging, whole-phrase rejection, save and reload. The frozen old component
  independently reproduces blocked paste after deleting every note.
- **30 navigation and 50 gesture Canvas pairs are exact** against the frozen reference.
  Packaged WAV/MIDI/Session ZIP recording/export and offline reload pass.
- Native audio checks: **48 tests plus the callback allocation check**. Native window:
  **77 tests plus 16 raster tests**, formatting, strict Clippy and release build. Widget
  tests cover both window sizes, menu geometry/focus, command history, delivery failure
  and delayed/stale completion.
- Fresh native GPU/device command and restore runs pass, including exactly two intended
  recording on/off pairs, four accepted note actions, playback, equal saved bytes,
  silent device output and zero retained owners. Development bundle
  **`c9f6d4308b66f733`** matches the frozen accepted executable. Final native and website
  captures were inspected; the website's empty-message fade remains the existing animation.

The first native command run was rejected by the independent verifier: logical Command
events also reached piano input. Its report, capture, source and failed verification are
retained. The input adapter was corrected and the unchanged two-note requirement passes
in a fresh run. Earlier verifier field-name and browser input-fixture mistakes are retained
with their failed runs; they are not reclassified as successful product checks.

See the validation record for exact source/artifact bindings.
Own temporary loop stores were frozen and removed. Existing previews and production were
not replaced. No deployment, OS-input/MIDI-device acceptance, listening review, performance
improvement, complete native motion parity or full Rust rewrite completion is claimed.

Regions/takes, complete recording controls, physical MIDI, longer musical sessions and
the remaining audio/visual/UI/session work continue under the active architecture goal.
