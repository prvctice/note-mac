# Region context invalidation

The shared editor now cancels a region gesture when its canonical source bounds,
track, visibility or snap grid changes, even if the note document revision stays the
same. This fixes the meter-only stale-repeat reproduction retained by the
[region-gesture checkpoint](REGION-GESTURES.md). It changes no notes or saved formats.

`NoteEditor::observe_region` compares the current canonical region and grid with
the captured gesture context. It discards stale active or pending previews and
preserves region selection. Looper remains the document/history writer. Both hosts
call this shared method before applying pointer motion or completing a gesture.
The website also refreshes the meter on the input path, so pointer release is safe
when a meter change happens before the next animation frame. Cancellation releases
the Canvas pointer capture. The facade now reports an active region cancellation
through its existing boolean `cancel()` result.

Region ABI **2** adds operation 18 for canonical-context observation. The output
packets and 653 export names/kinds stay unchanged; note gesture ABI 2 and command
ABI 1 remain unchanged. A new adapter rejects the older region ABI at startup.

## Verification scope

- **322 shared-core tests** pass. The new test covers active and pending move/repeat
  gestures, unchanged context, changed bounds/start/track/grid and missing regions.
- **301 WASM region cases**, 864 frames and three lifetime checks pass with zero
  retained owners. New cases preserve the exact note array, document and note
  revision while changing canonical bounds or grid, then verify no completed action.
  Existing note, marquee, command and viewport suites pass.
- **24 trusted-pointer Canvas cases** pass across widths 1000 and 390. Moves and
  repeats cancel for changed bounds/grid or a missing region, both during painting
  and immediately on pointer release without another animation frame. No document
  or undo/redo state changes; capture releases and selection survives.
- **81 native window tests**, 16 raster checks, formatting, strict Clippy and the
  release build pass. The new native widget case changes canonical region bounds
  without changing notes/revision, at both window sizes, and verifies that neither
  move nor repeat emits an edit. Native currently has a fixed four-beat meter;
  this is synthetic metadata input to the real widgets, not native meter-control QA.
- The complete source website passes its existing seven region/edit/history/save/
  reload checks at widths 1440 and 390. **50 exact region Canvas pixel/state pairs**
  also pass against the frozen reference when context is unchanged.

The first new Canvas-fixture runs failed because the fixture had not activated the
component. Those failed reports/HTML remain. After activating the fixture, all 24
cases pass with the same assertions. The application was not changed to accommodate
that fixture correction.

See the validation record for exact source and
artifact bindings. This is a source/native-build correction ahead of website package
`cd9ba6abbd6982f4` and the earlier native device-tested bundle `6e7058a66cd2fcdc`.
No new packaged release, native device run, deployment, listening/performance review
or complete Tracks acceptance is claimed. Existing previews remain untouched.

The later [authored-part checkpoint](REGION-SPANS.md) resolves the bar-rounded
canonical region versus translated part-envelope mismatch and protects original
timing with canonical constraints. Quantized interior note feedback, region
commands/takes and full musical sessions remain active architecture work.
