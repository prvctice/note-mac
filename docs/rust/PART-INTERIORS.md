# Complete part-note feedback

The newer [complete-part clipboard foundation](PART-CLIPBOARD.md) corrects take-folder
copy/duplicate/paste data. This document retains its earlier rendering build identities.

Moved parts now show their notes in the destination lane. Repeat drags show the
projected original notes and every additional copy. Both the website and native
Tracks host use the shared Rust `NoteEditor` projection, with Looper remaining the
owner of document mutation, note identity, take groups, history and persistence.
This extends the [earlier same-track projection checkpoint](REGION-NOTE-PREVIEWS.md).

The local website package is `1ee5d6fb03431a51`; the native development bundle is
`eb618ba1c4722c6f`. The native bundle is verified through widget/control tests and
release build; this checkpoint does not claim a new native device run.
Validation receipt binds sources, binaries and reports.

## Shared policy and host paint

Looper's canonical region descriptor now includes `repeatLimit`, computed from the
whole document and every member of the take group. Hidden notes count against the
65,536-note limit. The editor combines that limit with the existing beat bounds and
256-repeat maximum; standalone component inputs also derive a bounded fallback.
A drag cannot allocate millions of projected copies or offer a repeat the document
will reject for note capacity. This is runtime metadata, not a stored session field.

The Rust projection identifies a note by its existing source ID and copy ordinal.
Ordinal zero is the original; additional identities are assigned by Looper only on
commit. Repeat projection includes the original because extending the song can
change its end-of-loop quantization. The projected song length includes inactive
takes' tails. The same retarget/quantize rules predict moves into another track.

Region ABI 5 carries the canonical capacity on press/observe and six values per
projected note: source ID, beat, pitch, duration, track and copy ordinal. Packet
counts remain bounded by the stored-note limit. The browser caches original-note
lookups and copied packets; Canvas paint makes no per-note WASM calls. Malformed
packets leave the previous note, command, region and paint-lookup snapshots intact.
The existing note and command ABIs and all 653 export names/kinds are unchanged.

The Canvas host includes projected pitches in the destination lane's rows, including
an empty lane or a different register. Original notes retain their usual ink and
labels; copies use the existing ghost-note silhouette. Both renderers put repeat
backgrounds before all projected note ink, including the originals. Web and native
paint remain separate platform code, while musical projection is shared Rust.
No stylesheet or stored loop schema changes are introduced.

Preview does not change the song or history. Cancellation drops every projected
note and releases capture; releasing the pointer after cancellation cannot commit
an abandoned edit. Pending feedback remains until the committed revision or command
acknowledgment settles it.

## Evidence and corrected gaps

- 108 repeat transactions compare all 936 projected notes with the actual committed
  Looper results across meters, grids, loop modes, original timing and inactive takes.
  Two real nearly full documents exercise take-group capacity; four malformed-packet
  cases verify atomic host snapshots and paint lookup cleanup. The earlier 498 move
  cases and 301 region gesture cases also pass.
- Packaged Canvas checks at widths 1000 and 390 drive six scenarios: original timing,
  loop extension, transfer to empty/populated lanes and two repeat cases. Trusted input
  performs each drag, component cancellation releases capture without editing history,
  and a second drag commits. Held and committed geometry/ink styles match. Final pixels
  must retain at least half each fixture note rectangle in its own ink; this threshold
  applies to these unobscured fixtures, not a general rule for overlapping notes.
- Visual review found the original of a wrapped repeat could be mostly covered by a
  later repeat background even though geometry comparisons passed. Decoded screenshots
  independently measure 11 own-ink pixels before the ordering fix and 33 afterward.
  The final pixel threshold rejects the old rendering. Geometry alone was insufficient.
- Native widget tests compare original/copy rectangles with committed notes at two
  window sizes, on other tracks and repeats, with one-step history and save admission.
  All 83 window tests, 16 raster tests, strict Clippy and release build pass.
- Unchanged Canvas behavior retains 106 exact pixel/state pairs: 26 same-track region
  moves, 50 note gestures and 30 navigation checkpoints. The old box-only cross-track
  and repeat expectations are superseded by the component requirements above; their
  original fixture is retained in the checkpoint's `before` evidence. Frozen reference
  source remains unchanged.
- 161 regular regressions pass with zero failures/timeouts and six classified skips.
  Core/visual, native audio and original system-contract suites pass as bound in the receipt.
  Both packaged website sizes pass the nine arrangement/playback/history/save/reload checks.

Failed fixture attempts remain failed in the evidence. Independent documents now
settle pitch-row animation before a test starts. Packaged component imports use the
same release query stamps as their dependencies, preventing duplicate uninitialized
singleton modules. The native harness's ordinary edit counter is not used to count
its separate typed region-action channel; actual revision/history changes are checked.

This turn's superseded package and unlaunched bundle were archived and verified
before removal. Recovery uses the delta archive and retained preceding package;
all bindings and observed `df` changes are in the cleanup receipt. User files,
unrelated pending work, prior accepted checkpoints and the running preview remain.

## Remaining architecture work

Region clipboard/command composition, native take-folder and cycle controls,
region resizing, physical MIDI, complete recording/count-in workflows and full
GarageBand-referenced Tracks acceptance remain. DSP, visual/UI/application/session
migration, complete native feature parity and distribution gates also remain.
This is local verified progress; nothing has been pushed or production-deployed.
No listening, real-time performance or complete native visual parity is claimed.
