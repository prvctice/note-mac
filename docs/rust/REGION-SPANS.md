# Authored part boundaries

The newer [quantized note-preview checkpoint](REGION-NOTE-PREVIEWS.md) addresses the interior
ghost gap recorded below. This document and its receipt retain the earlier build identities.

Rust Looper now stores an optional `span: [start, end]` on an arranged layer.
This corrects the reproduced region move that previewed `[1,5]` but committed
`[0,4]` after the notes moved. A part's opening and trailing rests now move with
it, and commit, undo/redo and reload retain the intended boundaries.

This is a shared document-model correction used by both hosts. It does not add
a second editor or document store. The existing region gesture owner still
produces typed actions, and Looper owns notes, arrangement, history and persistence.

## Model and compatibility

The stored document remains version 2. `span` is an optional additive field,
validated as two finite beats with `0 <= start < end <= 4096`. Untouched v1/v2
documents retain their existing data and omit it. New recordings still infer
their bounds until arranged. Older app versions can retain the notes but do not
retain this new metadata; this is not an assertion of backward editing support.

The browser schema adapter projects the field into Rust rather than discarding
it, and loop-format ABI 2 prevents a new adapter from silently using an old core
that cannot preserve it. Region ABI 3 carries canonical movement limits through
the numeric input boundary; editor output packets and all 653 export names/kinds
are unchanged. The core has no imports. All 18 website stylesheets remain unchanged.

Canonical `Region.moveLimits` covers the whole part plus every displayed and original
note onset in every take. Looper and the gesture editor use the same limits. This
fixes negative original timing when a quantized part moves left, bounds repeats near
the song end, and cancels stale gestures when an inactive take changes the constraints
without changing the visible note revision. The Canvas host obtains the descriptor
from Looper at press time; painted rectangles do not supply musical constraints.

- Move translates the whole span, including its rests, and clamps the whole part
  at song boundaries. The song extends to cover its full reach.
- Duplicate retains the source span width. Split creates exact left/right spans.
  Repeat uses that width, including a fractional width created by a split.
- Region clipboard data already carries start/end; Rust paste now retains those
  bounds and rejects invalid or out-of-range authored spans before editing.
- Alternate takes use one envelope, so choosing another take does not jump the
  region box. Moving or repeating a take group keeps every alternative together.
- Quantize and meter changes preserve authored boundaries. Explicit note timing
  edits/additions can expand a part; deleting notes does not shrink its rest space.
  A shorter song end retains the full authored part and its notes for later use.
- History snapshots and native/web saves include the same metadata. There is no
  host-maintained boundary map to become detached from the musical document.

## Intentional corrections to the old comparison reference

The original Looper remains frozen under `tests/reference/`. Its region boxes
were inferred from note extents, and its movement limit could consume an opening
rest. Those behaviors cannot be used as acceptance oracles for authored parts.

The former mixed arrangement trace is frozen with the before-source manifest in
`artifacts/region-spans-v1/`. Its duplicate/move/split/repeat/clipboard sequence now
has independent part/history requirements in `tests/rust-region-spans.mjs`, along
with generated musical comparisons against the old Looper, roundtrips, song-limit
checks and schema admission. The legacy exact comparison retains unchanged
operations, effects, property order, reentry and no-op region moves. The gesture
suite still compares every musical note against the frozen Looper and separately
checks the intended spans and full song reach.

The existing CJS contract now expects an opening rest to survive a left-boundary
clamp, the song to cover the trailing rest, and a split part to repeat at its exact
width. These are explicit behavior corrections, not claims of identical old bounds.

## Verified checkpoint

Website package **`ab3c6e62c5edf57a`** and native development bundle
**`74eef2db72b396be`** are local checkpoints. The native bundle matches the accepted
frozen executable. The validation record binds source,
package, reports, saved data, binaries and captures by SHA-256.

- 324 core tests, 119 visual tests and allocation checks pass. The complete WASM
  fixture set and 45 original system-contract suites pass; region requirements are
  updated explicitly for authored boundaries and new descriptor fields.
- 224 independent span cases and 208 roundtrips pass, including original timing,
  inactive alternatives, limits, exact fractional repeat periods, schema admission,
  whole-part history and copy/paste. The 301 region-gesture cases and existing note,
  marquee, command and viewport suites pass with no retained owners.
- 159 regular regressions pass, with zero failures/timeouts and six classified skips.
- 82 native window tests, 16 raster tests, 48 native audio tests, callback-allocation,
  formatting, strict Clippy and release builds pass. Quantized original/inactive-take
  limits are exercised through the real widgets at both native window sizes.
- The immutable website passes nine real input/history/persistence checks at widths
  1440 and 390, including region clipboard bounds and quantized movement followed by
  identical reload. Normal-context Canvas equivalence covers 130 exact pixel/state
  pairs across region, navigation and note/marquee modes.
- Actual muted native Regions/RegionsRestore runs pass with 404,992 and 43,008 stereo
  frames, identical saved bytes, preserved authored spans, playback/pause, audition,
  close while held and zero retained owners. These runs use unquantized recorded
  parts; the quantized native checks above are widget/control-host checks.
- Packaged recording, WAV, MIDI, Session ZIP, reload and offline worker checks pass.

The negative-original-timing reproduction is preserved beside its corrected
preview/commit/history/reload proof. Failed numeric and readiness fixtures remain
failed: decimal expectations now follow the exact input arithmetic, loaded-loop undo
uses its actual contract, and the second website load waits for the same loader/audio
readiness as its first load. No application code was changed for that readiness fix.

GPU captures were encoded as lossless PNG, decoded and compared byte-for-byte before
32,768,000 bytes of raw scratch were removed. The isolated native loop store was
frozen, verified and removed. User files, pending work and prior checkpoints remain.
Existing previews and production were not replaced; nothing was pushed or deployed.
No listening, physical MIDI, performance improvement or complete native motion parity
is claimed by these checks.

## Remaining workflow work

Empty takes are not yet a persisted layer type. A split that would require an empty
alternative is refused atomically; previously it could promote an inactive take
into a separate playing part. Complete take-folder splitting needs empty-take
representation and interface support. Whole notes crossing a split retain the
existing timing/duration policy. Repeats remain copied notes, with independent
editing; linked loop-source editing is not implemented here.

Part-envelope previews and original-timing safety are verified here. The website's
quantized interior note ghost still uses the inherited translation of its old
rectangle; that can differ from the committed quantized note position. A source-level
reproduction is retained as `quantized-interior-ghost-gap.json`; shared per-note region
previews and actual visual verification remain required before full editing acceptance.

Region clipboard/command composition and cycle gestures still have website host
work. Complete native region commands/takes, physical MIDI, recording controls,
long musical sessions and the wider Rust rewrite remain active. This part-model
correction does not establish complete GarageBand-style Tracks acceptance.
