# Tracks: parts, takes and the timeline

The Looper in [`rust/src`](../../rust/src) owns the song: notes, parts, takes, history, normalization, capacity and persistence. A shared editor (`NoteEditor`) turns gestures and commands into typed actions for it, and a shared viewport ([`timeline_view.rs`](../../rust/src/timeline_view.rs)) owns zoom, scroll, follow, split and lane layout. The interface supplies pointer rectangles and paints what comes back.

```mermaid
flowchart LR
  Input[Pointer and keys] --> Editor[NoteEditor: selection, previews, clipboard]
  Editor -->|typed action| Looper[Looper: document and history]
  Looper -->|notes and parts| Editor
  Viewport[Timeline viewport] --> Paint[Canvas]
  Editor --> Paint
```

## Recording and takes

Passes are counted by the cycle range, not by the song length. Held input closes exactly at the cycle edge while the voice keeps sounding until the key is released, and the release adds no note to the next pass. Each completed pass is an alternative take with one selected; an empty pass adds nothing. A first take stopped up to a quarter beat or 150 ms after a barline, whichever is longer, ends on that barline.

## Parts

A part may store an authored span, `[start, end]` in beats, so its opening and closing rests move with it. Parts without one take their bounds from their notes.

- A move carries the whole span, clamped to the song limits, and extends the song to cover it.
- Duplicate keeps the width, split makes exact left and right spans, and repeat uses the width. Repeats are independent copies, not linked loops, and are limited to 256.
- Takes share one envelope, so choosing another take does not move the part. Moving or repeating keeps every alternative.
- Quantize and meter changes keep authored bounds. Adding or moving notes can widen a part; deleting them does not shrink it.
- A split that would leave a take empty is refused, because empty takes are not stored.

## Editing gestures

A drag starts after 3 pixels. Box selection adds hits in paint order, and Shift adds to the existing selection; inactive takes and open notes cannot be selected. Escape, lost focus, a resize or a changed document, meter or grid cancels the gesture without touching notes or history.

Previews use the same quantize and length rules as the committed edit, including the destination track's grid and every take's note tails, so a ghost note lands where the note will.

The clipboard holds either notes or whole parts, with all takes and their original timing. Offsets are relative to the earliest part, so timing just before a boundary survives. A paste that would pass the song or note limits is refused before anything changes.

## Limits

| Limit | Value |
| --- | --- |
| Song length | 4,096 beats |
| Stored notes | 65,536 |
| Repeats of one part | 256 |

## Saving

The song format is versioned (up to 8). A song is written in the lowest version that holds what it uses, so an older build refuses a song it would open incompletely rather than dropping tracks, drums or effects. [`loop_format.rs`](../../rust/src/loop_format.rs) validates everything that is read.

[`loop_persistence.rs`](../../rust/src/loop_persistence.rs) decides when to write and restore. Writes are admitted as ordered tickets and run one at a time. If the stored song cannot be read or loaded, it is never overwritten or deleted.
