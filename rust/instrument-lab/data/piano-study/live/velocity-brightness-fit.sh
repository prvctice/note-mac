#!/bin/bash
# velocity-brightness-fit.sh <iterations> <base tables>: fit velocity-brightness.json on the fitted keys (layers 3, 15).
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
HERE="$(pwd)"; ROOT="$(cd ../../../../.. && pwd)"; ART="$ROOT/artifacts/piano-live"
B=$LAB_TARGET/release/examples/piano_live
BASE="$2"
[ -f velocity-brightness.json ] || echo '{}' > velocity-brightness.json
names=(C Db D Eb E F Gb G Ab A Bb B)
for it in $(seq 1 $1); do
  cp "$BASE" "$ROOT/rust/instrument/tables/note-grand.json"
  node velocity-brightness.mjs velocity-brightness.json "$ROOT/rust/instrument/tables/note-grand.json"
  S=$(shasum "$ROOT/rust/instrument/tables/note-grand.json" | cut -c1-40)
  sed -i '' -E "s/(NOTE_GRAND_SHA1: &str = \")[0-9a-f]{40}/\1$S/" "$ROOT/rust/instrument/src/piano_tables.rs"
  (cd "$ROOT/rust/native-audio" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --example piano_live -j 6 2>&1 | grep -E "^error" || true)
  cd "$ART"
  : > "$HERE/vb-meas.txt"
  for k in 24 30 33 36 42 45 48 54 57 60 66 69 72 78 81 84 90 93; do n=${names[$((k%12))]}$((k/12-1)); f=$(node -e "console.log(440*2**(($k-69)/12))")
    line="$k"
    for L in 3 15; do
      DUR=0.5 $B note notes/vb-$k-$L.wav $k $L 0.45 bare-x.json
      line="$line $($B attack $f 0.0004 notes/r12-$n-$L.wav notes/vb-$k-$L.wav | awk '{h1=$6; o1=$8; h2=$13; o2=$15; e1=10*log(10^(h1/10)+10^(o1/10))/log(10); e2=10*log(10^(h2/10)+10^(o2/10))/log(10); printf "%.2f ", (e1+e2)/2}')"
    done
    echo "$line" >> "$HERE/vb-meas.txt"
  done
  cd "$HERE"
  node -e '
const fs=require("fs"); const fac=JSON.parse(fs.readFileSync("velocity-brightness.json"));
const raw={};
for (const l of fs.readFileSync("vb-meas.txt","utf8").trim().split("\n")) { const [k,r3,e3,r15,e15]=l.split(/\s+/).map(Number);
  const R=r15-r3, E=e15-e3; const ratio=Math.max(0.5,Math.min(2,R/Math.max(E,1))); raw[k]=(fac[k]??1)*ratio**0.8;
  console.log("iter key",k,"ref range",R.toFixed(1),"engine",E.toFixed(1),"factor",raw[k].toFixed(2)); }
// smooth: the median of each fitted key and its two neighbours, clamped
const ks=Object.keys(raw).map(Number).sort((a,b)=>a-b); const out={};
ks.forEach((k,i)=>{ const v=[raw[ks[Math.max(0,i-1)]],raw[k],raw[ks[Math.min(ks.length-1,i+1)]]].sort((a,b)=>a-b); out[k]=Math.max(0.7,Math.min(3.5,v[1])); });
fs.writeFileSync("velocity-brightness.json", JSON.stringify(out,null,1));'
done
