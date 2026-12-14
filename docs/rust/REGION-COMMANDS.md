# Shared editor clipboard and region commands

The subsequent ruler and native take checkpoint connects shared cycle/length
gestures and native take menus. This page records the earlier checkpoint and its evidence.

The shared Rust `NoteEditor` now owns one clipboard for notes or complete parts.
It plans region copy, paste, duplicate, delete, split, cycle-to-selection and track
clear, alongside the existing note commands. The browser's separate region clipboard
and command-selection switch have been removed. This completes application ownership
for these commands; it does not complete the broader UI, audio or native-app rewrite.

The website remains the first-class host. Its DOM/canvas presentation, existing keys,
selection messages and stored song version remain the baseline. Both hosts execute
the planner's typed actions through the shared Looper, which remains the document,
normalization, capacity and history authority.

Local website package: `8d0952ce1f83ac51`. Native development bundle:
`0d12bfd1b989d05e`. These are local validation builds, not a production release.

## Ownership and acknowledgement

Copying a region produces a read request. The Looper returns a complete v2 part
snapshot, including alternate takes, individual spans and original timing. The editor
admits that owned snapshot only for its current document revision. Malformed or stale
replies preserve the prior clipboard. Copying notes replaces the region clipboard;
copying a part replaces notes. Selection changes, deletion and an empty document do
not erase the clipboard. Duplicate leaves the clipboard unchanged.

Paste location, target-track policy, split boundaries and cycle-bar planning now
live in Rust. The browser only maps public command/key names, reports platform method
availability, supplies current context and executes the returned action. It retains
no application clipboard. Its transient JSON packet is a copied wire value, not
another owner or musical implementation. Primitive projection prevents arbitrary
objects from masquerading as numbers through the signed-zero marker.

Commands ABI 2 adds a clipboard kind and region actions to the copied numeric plan.
Three bounded byte-buffer exports carry complete clip data across WASM. The bytes
are copied before decoding or callbacks; signed zero and original timing survive.
Old command adapters are rejected explicitly. Note-gesture ABI 2, region ABI 5,
Looper ABI 2 and stored song version 2 are unchanged.

The native control host revision-checks each action. Its reply carries the accepted
destination region or clipboard, separately from note selection. The UI waits for
that exact published revision before applying the reply. An acknowledgement from an
older document cannot replace a newer selection or clipboard. Region commands use
the existing Tracks menu and keyboard path, including Command-T for split.

The saved model currently refuses a split that would create an empty alternative
inside a take folder. That limitation remains: the operation is rejected atomically.
The website now reports a rejected split/delete as unsuccessful and keeps selection.
Native split tests use a complete folder with notes on both sides in every take.
Persisted empty takes and broader take-folder workflows still require further work.

## Verification boundary

The validation receipt records exact package and bundle identities, source hashes,
test logs and isolated desktop/phone browser reports. New application requirements
cover clipboard replacement, empty-song paste, complete alternatives, one-step
history, stale and malformed replies, track clear, saved reload and byte-buffer
memory growth. Native widget tests drive real selection and key events at both
window sizes; a separate delayed-reply test protects the previous note clipboard.
Existing note and region interaction fixtures continue to exercise the website.

See `region-commands-validation.json` for the final
local evidence. No production deployment or new native device/listening run is
claimed for this checkpoint. Physical MIDI, take selection/cycle and recording
controls, remaining DSP, visual/UI/session migration and complete native parity
remain active work.
