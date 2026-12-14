#!/bin/sh
# LIVE.md pass 11: the owner's November 11 song (his.wav at his controls,
# rest.wav at rest) through the app's engine path, from a patched copy of
# the tables read through NOTE_GRAND_LAB_TABLES (the tracked file is never
# touched; song-patched.sh copied it in and out), then twang and weight
# (song-bands.mjs chords against the reference composite).
# usage: song-lab.sh <patched note-grand.json> <out-dir>
set -e
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
cd "$(dirname "$0")"
W="$(cd ../../../../.. && pwd)"
(cd "$W/rust/instrument-lab" && CARGO_TARGET_DIR="$LAB_TARGET" CARGO_INCREMENTAL=0 nice -n 15 cargo build --release --example song_render -j 6 2>&1 | grep -E "^error" || true)
mkdir -p "$2"
NOTE_GRAND_LAB_TABLES="$1" ONLY_HIS_AND_REST=1 $LAB_TARGET/release/examples/song_render "$W/artifacts/piano-live/p10/song/song.json" "$2" 2>&1 | grep -i error || true
S="$W/artifacts/piano-live/p10/song"
node song-bands.mjs chords "$S/song.json" "$S/ref-composite.wav" "$2/his.wav" "$2/rest.wav" > "$2/chords.txt"
# twang and weight exactly as LIVE.md defines them (section "Twang: the one definition")
node -e '
const L=require("fs").readFileSync(process.argv[1],"utf8").split("\n"); let who=null; const out=[];
const m=x=>x.reduce((a,b)=>a+b,0)/x.length;
for (const l of L) { if (/engine minus reference/.test(l)) { who=l.split(":")[0].split("/").pop(); out.push({who,w:{}}); continue; }
  const r=l.match(/^\s+(\d+)-(\d+)\s+ms \(\s*\d+ chords\):\s+(.*)$/); if (r&&who) out[out.length-1].w[r[1]]=r[3].trim().split(/\s+/).map(Number); }
for (const o of out) { const w=o.w, hi=k=>m(w[k].slice(4,7)), wt=k=>m(w[k].slice(0,2))-m(w[k].slice(2,4));
  console.log(`${o.who}: twang ${(hi("500")-(hi("0")+hi("30"))/2).toFixed(2)}; weight ${["0","30","150","500"].map(k=>wt(k).toFixed(2)).join(" / ")}`); }' "$2/chords.txt"
