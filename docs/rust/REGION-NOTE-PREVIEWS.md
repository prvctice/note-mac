# Quantized part-note previews

The newer [complete part-interior checkpoint](PART-INTERIORS.md) adds cross-track and repeat
interiors. This document and its receipt retain the earlier same-track build identities.

The shared Rust editor now projects each note in a moved part through the same
quantize rules as Looper's committed edit. The website Canvas and native Tracks
renderer paint these positions rather than translating the old note rectangles.
The part's authored bounds, NOTE styling, saved format and history behavior remain
as established by the [authored-part checkpoint](REGION-SPANS.md).

## Ownership and timing

Looper supplies canonical region bounds, movement limits, the current bar length
and `reach`: the maximum part end or note tail across every take. Hidden takes count
because moving a part extends the song before destination quantize is applied.
These are runtime descriptors; `reach` and `bar` are not stored session fields.

`NoteEditor` captures that descriptor and the musical context when a drag begins.
`covered_length` and `retarget_note` are shared with Looper. A projected note shifts
both its displayed and original timing, then uses the destination track's grid and
the projected song length. Quantize Off retains the existing arrangement contract:
it clears reversible timing and preserves the translated displayed onset.

This ordering matters at a loop edge. A note with beat 0 and original timing 3.9
in a four-beat song can land at beat 4 when a small part move extends the song.
Translating its old rectangle would leave the preview near beat 0. The left-boundary
case is also corrected: beat 4 / original 3.8, moved by -3.8, previews and commits
at beat 0 while the authored part starts at beat 0.2.

Region ABI 4 carries `reach` and `bar` on press/observe, and a copied output packet
with projected song length and note positions. Older region adapters are rejected.
The existing note-gesture and note-command contracts remain unchanged. The browser
caches the packet at input boundaries; paint does not call WASM separately for each
note. Native uses the same typed editor method. Preview does not edit the document
or history; pending feedback survives until revision/acknowledgment settles it.

A changed hidden-take tail or meter can affect projection without changing visible
notes or authored bounds. Observing the fresh descriptor cancels active and pending
gestures in that case, preserving region selection.

## Verification scope

Validation receipt binds the current sources,
WASM, native executable and test reports. It records the final accepted runs separately
from failed build/fixture attempts.

- 498 WASM drag cases compare all 978 projected notes against the actual committed
  Looper results, including three meters, destination grids, both loop modes, hidden
  takes, song limits, history and moves between tracks. Six lifecycle cases use fresh
  canonical descriptors after actual hidden-take reloads or meter changes.
- Actual browser Canvas paths at widths 1000 and 390 match held and committed note
  geometry and ink exactly for original-timing and loop-extension cases. Trusted
  pointer input drives the real component and shared Looper/editor. These are component
  checks with controlled frames, not a whole-app or real-time performance benchmark.
- Native widget tests at two window sizes compare the painted ghost rectangle with
  the committed note rectangle and check original timing, history and save admission.
- The frozen unquantized region Canvas workflow retains 50 exact pixel/state pairs.
  Broader Rust, regular regression and native checks are recorded in the receipt.

## Remaining work

Both renderers retain the existing box-only feedback when transferring a part to
another track and when dragging repeats. Rust already projects destination-track
notes for moves; drawing those notes in another lane and full repeat interiors remain
presentation work. Region clipboard/command composition, native take controls,
region resizing and full GarageBand-referenced arrangement acceptance remain open.
This is a local rewrite checkpoint, not completion of Tracks, the native application,
physical MIDI testing, listening/performance acceptance or a production deployment.
