#!/bin/bash
# top-two-stage-fit.sh <iterations>: fit top-two-stage.json on the fitted top keys' recordings (layer 11).
# Run from rust/instrument-lab/data/piano-study/live; renders under artifacts/piano-live/notes.
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
HERE=$(pwd); ROOT=$(cd ../../../../.. && pwd); ART=$ROOT/artifacts/piano-live
B=$LAB_TARGET/release/examples/piano_live
PASS2=${PASS2:-${TMPDIR:-/tmp}/note-grand.pass2.json}
[ -f top-two-stage.json ] || echo '{}' > top-two-stage.json
for it in $(seq 1 $1); do
  cp "$PASS2" "$ROOT/rust/instrument/tables/note-grand.json"
  node top-two-stage.mjs top-two-stage.json "$ROOT/rust/instrument/tables/note-grand.json"
  S=$(shasum "$ROOT/rust/instrument/tables/note-grand.json" | cut -c1-40)
  sed -i '' -E "s/(NOTE_GRAND_SHA1: &str = \")[0-9a-f]{40}/\1$S/" "$ROOT/rust/instrument/src/piano_tables.rs"
  (cd "$ROOT/rust/native-audio" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --example piano_live -j 6 2>&1 | grep -E "^error" || true)
  cd "$ART"
  for kn in 90:Gb6 93:A6 96:C7 102:Gb7 105:A7; do k=${kn%%:*}; n=${kn##*:}
    DUR=1.6 $B note notes/tf-$k.wav $k 11 1.55 bare-x.json
    r1=$($B band 100 0.05 0.6 notes/r12-$n-11.wav | awk '{print $(NF-1)}'); e1=$($B band 100 0.05 0.6 notes/tf-$k.wav | awk '{print $(NF-1)}')
    r2=$($B band 100 0.6 1.5 notes/r12-$n-11.wav | awk '{print $(NF-1)}'); e2=$($B band 100 0.6 1.5 notes/tf-$k.wav | awk '{print $(NF-1)}')
    echo "$k $e1 $r1 $e2 $r2"
  done > "$HERE/tf-meas.txt"
  cd "$HERE"
  node -e '
const fs=require("fs"); const c=JSON.parse(fs.readFileSync("top-two-stage.json"));
for (const line of fs.readFileSync("tf-meas.txt","utf8").trim().split("\n")) { const [k,e1,r1,e2,r2]=line.split(" ").map(Number);
  const d1=e1-r1, d2=e2-r2; const x=c[k]??{prompt:1,after_db:0};
  // the late window answers to the aftersound, the early one to the prompt
  x.after_db=Math.max(-40, Math.min(10, x.after_db - 0.8*d2));
  x.prompt=Math.max(0.5, Math.min(4, x.prompt*10**(0.6*Math.max(-6,Math.min(6,d1))/20*2)));
  c[k]=x; console.log("iter key",k,"early",d1.toFixed(1),"late",d2.toFixed(1),"->",JSON.stringify(x)); }
fs.writeFileSync("top-two-stage.json", JSON.stringify(c,null,1));'
done
