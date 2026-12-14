#!/bin/sh
# LIVE.md pass 10: the owner's song (his.wav, rest.wav) from a patched copy of
# the tables, then the shipped tables put back (nothing committed).
# usage: song-patched.sh <patched note-grand.json> <out-dir> [definition.json]
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
cd "$(dirname "$0")"
W="$(cd ../../../../.. && pwd)"; T="$W/rust/instrument/tables/note-grand.json"
SAVE="${TMPDIR:-/tmp}/note-grand-shipped-song.json"
cp "$T" "$SAVE"; trap 'cp "$SAVE" "$T"' EXIT
cp "$1" "$T"
(cd "$W/rust/instrument-lab" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --example song_render -j 6 2>&1 | grep -E "^error" || true)
ONLY_HIS_AND_REST=1 $LAB_TARGET/release/examples/song_render "$W/artifacts/piano-live/p10/song/song.json" "$2" ${3:+"$3"} 2>&1 | grep -i error || true
