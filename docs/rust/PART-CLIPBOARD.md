# Complete part clipboard data

The subsequent [shared editor command checkpoint](REGION-COMMANDS.md) moves clipboard
ownership and region command planning into Rust. This page records the data-model foundation.

The shared Rust model now copies and duplicates complete take folders. The old
paths copied only the active take and flattened it into a standalone part.
Alternatives, active choice, per-take rests and original timing now travel together.
This corrects a data-model prerequisite for shared region commands; clipboard
ownership and command composition still remain in the browser host, and native
part/take controls are not completed by this checkpoint.

Local website package: `a09023035003a0fe`. Native development bundle:
`84153b204968a820`. Validation receipt binds the
sources, executables and checked workflows. No new native device run is claimed.

## Contract and ownership

`rust/src/looper/region_clip.rs` defines clipboard version 2. A clipboard contains
all selected folders' layers, grouped together, with each layer's track, authored
or inferred bounds, take identity, active flag, notes and optional original timing.
Duplicate selections of one folder are deduplicated; requested part order and the
folder's existing take order remain intact. Clipboard creation changes no history.
Note identities are assigned only when the destination document accepts placement.

Offsets are relative to the earliest selected part start. Displayed or original
onsets may precede an authored part boundary, so negative relative timing is valid
clipboard data. At the song start, paste advances the anchor only enough to retain
those values without negative stored onsets. It never silently filters a take or
loses a note to make a complete folder fit. A placement beyond the upper song bound
is rejected. Individual take spans remain distinct; the folder's visible envelope
continues to cover their union.

Complete placement validates the whole clipboard and document capacity before
history, identities, group tags or layers change. Each copied folder gets a fresh
group, with one active take. Exhausted identity counters are rejected atomically;
capacity checks use subtraction to avoid rounding across the f64 safe-integer limit.
The projected song length covers rests and every take's note tails before destination
quantize runs. Quantize Off retains the established arrangement policy of clearing
raw timing while translating the displayed onset.

Publication callbacks may clear or replace the song. Created-layer results are
captured before publication, and source reads check the document revision after
meter callbacks. No old layer index is dereferenced after those callbacks. A frozen
pre-fix WASM reproduction traps on a callback-driven clear; the final regression
cases complete and release their owners.

The browser adapter projects only the primitive wire fields; musical validation
lives in Rust. The projection also prevents malformed objects from becoming numeric
values through the existing negative-zero wire marker. Invalid complete folders,
including null original timing or missing alternatives, are rejected as a whole.
Legacy v1 clip admission remains available and keeps its permissive note filtering.
Unknown clipboard versions are rejected rather than treated as v1.

Looper ABI 2 prevents an old field-dropping adapter from being combined with the new
model. All 653 export names/kinds remain and the WASM has no imports. Stored songs
remain version 2; this clipboard is transient data, not a new session schema. The
existing 18 stylesheets are unchanged. The website additionally permits region paste
into an empty song, which the model already supports.

## Verification

- 225 requirements-based cases include 219 admitted save/reload roundtrips, complete
  folder duplicate/paste, three meters, source/destination grids, both loop modes,
  either active take, negative relative timing, loop-edge quantize and all originals.
  Seventeen malformed/capacity/identity cases reject without partial mutation. Callback
  re-entry cases cover both publication and meter-driven document changes.
- A nearly full real document cannot admit only the active take. Freeing one note
  admits the whole two-note folder with the next expected IDs and group tag.
- Existing 1,258 unchanged operation/view/effect traces remain exact. The old fixture
  expectation of an active-only folder duplicate is replaced by full-folder data and
  one-step undo requirements; its subsequent split/repeat checks still run.
- Packaged website controls at desktop and phone widths exercise copy, delete to an
  empty song, paste, duplicate, undo/redo, choosing the previously inactive take through
  its actual menu, and identical stored reload. The nine existing arrangement workflows
  also pass at both widths.
- Core/visual/original system-contract, 162 regular regression, 49 native audio/control,
  callback-allocation, 83 native window, 16 raster, formatting, strict Clippy and release
  checks pass as recorded in the receipt. Native control tests exercise the typed complete
  clipboard, alternate take selection, duplicate, history and save admission.

## Next work

Move the opaque region clipboard state and region command planning into the shared
Rust application/editor owner. Wire copy/paste/duplicate/delete/split/cycle commands
through the native menu and keys, then complete take-folder and recording workflows.
The overall audio, visual/UI/application/session rewrite, full native feature parity,
physical MIDI and distribution verification remain active. Production is unchanged.
