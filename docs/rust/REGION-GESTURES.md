# Shared region gestures

Region selection, movement and repeat gestures now belong to the same Rust `NoteEditor`
used for notes, marquee and note commands. Both the website and native Tracks use it.
Looper remains the only document/history writer. This checkpoint migrates the gesture
lifecycle; it does not complete GarageBand-style Tracks acceptance.

The subsequent [region-context source correction](REGION-CONTEXT.md) resolves the meter-only
invalidation gap below. Its validation scope is separate from this packaged/device checkpoint.
The later [authored-part checkpoint](REGION-SPANS.md) resolves part-envelope placement
and original-timing limits; quantized interior note feedback and full Tracks acceptance remain work.

## Ownership

```mermaid
flowchart TB
    WEB["Website Canvas and pointer capture"] --> EDITOR
    NATIVE["Native widgets and pointer input"] --> EDITOR
    EDITOR["Shared Rust NoteEditor<br/>Selection · threshold · move/repeat preview<br/>Cancellation · pending transaction"] --> PLAN
    PLAN["Typed RegionMove or RegionLoop plan"] --> LOOP["Shared Rust Looper<br/>Notes · take membership · normalization · history"]
    LOOP --> VIEW["Canonical notes and regions"]
    VIEW --> EDITOR
    VIEW --> WEB
    VIEW --> NATIVE
```

The editor owns source bounds, the three-pixel movement threshold, snap/free timing,
destination track, repeat count and pending preview. Selection follows surviving note
identities when layer indexes compact. Missing or ambiguously split content clears selection.
It is not a global region identity across unrelated documents that reuse note IDs.

The website's former region-drag state and calculations are retired. Canvas still paints
its existing region bodies, strips, handles and ghosts; the host retains only pointer identity
and gesture kind. Native Tracks adds region bodies, selection outlines, move/repeat ghosts
and the same model actions through its bounded command/acknowledgment transport. Native
snap uses a beat at useful zoom, a bar when zoomed out. An acknowledged no-op also clears
the pending preview, preventing an editor lock at the timeline limit.

Repeats are capped at the Looper's existing 256-repeat limit, including the preview. The
previous preview could exceed the actual operation and perform unbounded paint work.
Cancel, focus loss, viewport changes, disabled editing and delivery failure make no edits.
Document, loop-length and quantize revisions invalidate active gestures. Meter-only context
invalidation remains an explicitly reproduced gap below.

The browser facade copies and validates a fixed 13-number region packet alongside the existing
note and command packets. It commits the three outputs together and caches getters; painting
does not make per-note WASM calls. Region ABI 1 adds three exports without changing the 650
existing export names/kinds. Note gesture ABI 2 and command ABI 1 remain unchanged. The core
has 653 exports and no imports. Saved formats and the 18 website stylesheets are unchanged.

## Verified checkpoint

Website package **`cd9ba6abbd6982f4`** and native development bundle
**`6e7058a66cd2fcdc`** are local, verified artifacts. The bundle matches the frozen accepted
native executable. The validation record binds source,
package, executables, reports, captures and retained failures by SHA-256.

| Check | Result and scope |
| --- | --- |
| Shared library | 321 core tests, 119 visual tests and allocation checks; existing fixtures and note/marquee/command suites pass |
| Region WASM/facade | 295 cases, 864 frames, three lifetime scenarios, zero retained owners; formulas and committed notes match the frozen Edit/Looper reference |
| Regular regression suite | 158 passed, zero failed/timed out, six classified skips |
| Native host | 80 window tests, 16 raster tests, 48 audio tests and callback-allocation check; formatting, strict Clippy and release builds pass |
| Packaged Canvas comparison | 130 exact pixel/state pairs: 50 region, 30 navigation and 50 existing note/marquee pairs, at wide and narrow sizes |
| Actual packaged website | Seven workflow checks at widths 1440 and 390: move, Alt timing, transfer, cancellation/capture release, playback during a held drag, repeat/history, save/reload |
| Actual native window/device | Muted Regions and RegionsRestore runs verify two recorded parts, move/transfer/repeat, undo/redo/cancel, identical saved bytes, playback/pause, live audition and close while a key is held; zero retained owners |
| Website media | Recording, WAV, MIDI, Session ZIP, identical reload and offline service-worker reload pass |

Native GPU captures were converted to lossless PNG and their decoded pixels compared with the
raw data before removing that scratch. Rejected-run executables were similarly archived and
byte-verified. The accepted executable, reports, source, WAVs and previous bundles remain.
The cleanup record contains the exact mappings and before/after `df` measurements.

Failed fixture/development runs remain failed. They include an incorrect Alt-release oracle,
pointer moves missing the explicit held button, a narrow repeat target outside the viewport,
Canvas mode/cancel-fixture mistakes and an old song-specific restore verifier applied to the
new region arrangement. Final browser runs use unmodified packaged application code. The
dedicated region-restore verifier compares its own saved arrangement; the older Restore
schedule and assertions are preserved. No comparison tolerance or old product assertion was
relaxed to obtain acceptance.

## Known gaps and next work

These inherited defects were reproduced against this package and remain unresolved here:

- **Region boundaries disagree with a move preview.** With notes at 0.13 and 1.37 beats in
  a bar-rounded region `[0,4]`, moving by one beat previews `[1,5]`. The notes commit at
  1.13 and 2.37, but Looper recomputes the region as `[0,4]`. Musical note placement is
  correct; arrangement boundaries need a deliberate shared-model correction.
- **Meter-only changes can leave a stale gesture.** Changing 4 to 3 changes canonical
  region bounds without changing the note revision. An active repeat preview retains the
  old four-beat span. The gesture must observe canonical region context and cancel or rebase.

Both reproductions are retained in `artifacts/region-gestures-v1/`. Matching the old behavior
is migration evidence, not acceptance of professional region arrangement.

Region clipboard and region command composition, cycle gestures and take menus remain host
migration work. Native region copy/paste/delete/duplicate/split and complete take controls
are unfinished. Physical MIDI, longer musical sessions and full recording/export workflows
have separate gates. This checkpoint makes no claim of performance improvement, listening
review, physical device-input acceptance, full native visual parity or full rewrite completion.
The existing user preview and production were not replaced; nothing was pushed or deployed.
