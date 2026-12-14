#!/bin/sh
# LIVE.md pass 9: render every sampled key (voice alone) from a patched copy
# of the tables, then put the shipped tables back (nothing is committed).
# usage: [DUR=<render s>] render-patched.sh <patched note-grand.json> <tag> <layers e.g. "3 11 15"> [point] [held s]
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
cd "$(dirname "$0")"
W="$(cd ../../../../.. && pwd)"; T="$W/rust/instrument/tables/note-grand.json"
SAVE="${TMPDIR:-/tmp}/note-grand-shipped.json"
cp "$T" "$SAVE"; trap 'cp "$SAVE" "$T"' EXIT
cp "$1" "$T"
(cd "$W/rust/native-audio" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --example piano_live -j 6 2>&1 | grep -E "^error" || true)
B=$LAB_TARGET/release/examples/piano_live; P=${4:-voice}; H=${5:-1.0}
mkdir -p "$W/artifacts/piano-live/p8/n"
for L in $3; do k=21; while [ $k -le 105 ]; do
  "$B" note "$W/artifacts/piano-live/p8/n/$2-$P-$k-$L.wav" $k $L $H "$W/artifacts/piano-live/p8/defs/$P.json" > /dev/null 2>&1
  k=$((k+3)); done; done
