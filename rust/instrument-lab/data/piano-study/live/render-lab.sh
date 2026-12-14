#!/bin/sh
# LIVE.md pass 10: as render-patched.sh, but the patched tables are read
# through NOTE_GRAND_LAB_TABLES (the lab-tables feature): the tracked tables
# are never touched.
# usage: [DUR=<render s>] render-lab.sh <patched note-grand.json> <tag> <layers e.g. "3 11 15"> [point] [held s]
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
cd "$(dirname "$0")"
W="$(cd ../../../../.. && pwd)"
(cd "$W/rust/native-audio" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --features note-instrument/lab-tables --example piano_live -j 6 2>&1 | grep -E "^error" || true)
B=$LAB_TARGET/release/examples/piano_live; P=${4:-voice}; H=${5:-1.0}
mkdir -p "$W/artifacts/piano-live/p8/n"
export NOTE_GRAND_LAB_TABLES="$1"
for L in $3; do k=21; while [ $k -le 105 ]; do
  "$B" note "$W/artifacts/piano-live/p8/n/$2-$P-$k-$L.wav" $k $L $H "$W/artifacts/piano-live/p8/defs/$P.json" > /dev/null 2>&1
  k=$((k+3)); done; done
