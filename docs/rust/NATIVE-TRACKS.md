# Native Tracks and loop transport

This historical checkpoint was session only. The following [native persistence milestone](../../rust/native-window/src/persistence.rs)
connects local loop saving and restoration; the evidence below retains its original scope.

The native NOTE interface now records and plays loops through the same Rust Looper used by the website.
Record/finish, play/pause, repeat, track arming, mute/solo, undo/redo, note selection/Delete and zoom/fit are
connected. Backing playback lives in the Play panel; the rail's three transport caps now operate the loop.
Loop position and tempo are read from the model. The Tracks band uses the shared timeline viewport and lanes.

This development slice is **session only**: native saving/restoration is not connected yet. The interface says
so beside Tracks. Full region/take editing, drag gestures, per-track instruments, complete scene presentation,
MIDI devices and media/export remain work. Loop tempo is supported; backing retuning/key selection remains.
The website, its saved data, accepted package `b8d46e6fa18d0854` and selected Web Audio backend are unchanged.

## One musical authority

```mermaid
flowchart LR
    INPUT["Native keyboard/pointer"] --> BUS["Shared NoteBus"]
    BUS -->|player Press / Release| LOOP["Shared Looper\nnotes · tracks · history · recording"]
    LOOP -->|timed note effects| QUEUE["Shared TransportQueue\nseparate backing and track owners"]
    QUEUE --> BUS
    BUS --> VOICE["Shared VoiceControl + Glass DSP"]
    VOICE --> DEVICE["CPAL device callback"]
    LOOP --> VIEW["Owned read-only snapshots\nshared committed notes + small live pass"]
    VIEW --> UI["egui Tracks + shared TimelineViewport"]
    BUS --> PAPER["Shared Paper response"]
```

The native adapter captures the player's bus **Press/Release** seam, matching `src/core/main.ts`; playback
does not feed back into recording. Track voices use the existing bus owners and `loop:<track>` transport
scopes. Cancelling a loop preserves player/backing voices; stopping backing preserves loop/player voices.
The callback still receives preallocated render commands only. No Looper, UI, JSON or file operations run there.

Committed note arrays are shared by `Arc` and refreshed when the document changes. Recording ticks update a
separate live pass instead of copying the full song. A native test verifies retained-array identity while
recording. The painter caches committed pitch sets, fits readable rows to actual pitches and uses the existing
shared viewport for beat positioning, lane geometry, zoom and follow. Full browser row animation is not claimed.
Imported documents/edit vectors are summarized in diagnostics instead of expanded on the music thread.

## Verification

- **31 device-library tests** and strict Clippy pass. New cases cover two-track record/overdub, no playback
  feedback, future-voice cancellation, both directions of backing/loop isolation, immutable views, Delete with
  undo/redo, focus release, close while recording, and sharing committed notes across recording ticks.
- **54 main window tests**, the two existing eight-test raster targets, format, strict Clippy and release build
  pass. The new offscreen check covers Tracks controls/lane bounds at 1280 × 800 and the 740 × 640 minimum.
- The final **6.77-second actual window/device run** passes: record two notes, finish, pause/resume, arm Track 2,
  overdub, finish, pause, undo/redo, mute Track 1, resume, open Play, start/stop backing, play a live note afterward
  and close. The final document contains three notes on two tracks. The fourth live note is not recorded.
- Independent verification compares the backing prefix to the frozen browser sequencer, decodes **322,560
  stereo float frames**, checks its exact fingerprint/peak/RMS and quiet tail, validates both track note sets,
  observes undo/redo and mute, and reconciles native voice generations and visual receipts. All 10 allocated
  voices retire; all 125 commands are acknowledged; all 36 visual events reach and are consumed by Paper.
  Timers, callbacks, queues, note/voice owners and leases are zero, and the device emits zero nonzero samples.

Both actual runtime versions passed. V1's exact sources/binary/results remain archived; render review prompted
the final dark-theme lock, readable pitch rows, the session-only caption and split snapshot storage. The new
cancellation test initially checked before the shared looper's first timer tick; it now advances past that tick
while future onsets remain pending. Intermediate compile/strict-warning logs remain retained. No gate was relaxed.

The checks use simulated input in a real rendered window and real CPAL stream. They do not establish audible
listening, complete OS input/accessibility, moving-image fidelity, all editor gestures or a performance benchmark.
Prior strict native/browser Paper pixel comparisons remain unaccepted. The preview is not signed/notarized.

Bound validation · [Delivery stages](../ARCHITECTURE-MAP.md#delivery-stages)
