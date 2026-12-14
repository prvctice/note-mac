#!/bin/sh
# LIVE.md pass 11: every key 21-108 rendered alone at one layer (the bare
# voice, rest controls, held 4 s, 6.5 s long: the seam's renders), from a
# patched copy of the tables read through NOTE_GRAND_LAB_TABLES (the tracked
# file is never touched). Writes <out-dir>/s-<key>.wav for seam.mjs.
# usage: render-keys-lab.sh <patched note-grand.json> <out-dir> [layer=9]
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
cd "$(dirname "$0")"
W="$(cd ../../../../.. && pwd)"
(cd "$W/rust/native-audio" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --features note-instrument/lab-tables --example piano_live -j 6 2>&1 | grep -E "^error" || true)
B=$LAB_TARGET/release/examples/piano_live
mkdir -p "$2"
export NOTE_GRAND_LAB_TABLES="$1" DUR=6.5
k=21; while [ $k -le 108 ]; do
  "$B" note "$2/s-$k.wav" $k ${3:-9} 4 "$W/artifacts/piano-live/p8/defs/voice.json" > /dev/null 2>&1
  k=$((k+1)); done
