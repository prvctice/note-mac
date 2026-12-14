#!/bin/bash
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
# brightrange.sh <tag>: >2 kHz re <2 kHz (0-120 ms average of the two windows) at layers 3 and 15, recording and engine (renders from brightsurvey)
B=$LAB_TARGET/release/examples/piano_live
TAG=$1
: "${NOTE_PIANO_ASSETS:?Set NOTE_PIANO_ASSETS to an external reference bank}"
names=(C Db D Eb E F Gb G Ab A Bb B)
for k in $(seq 24 3 102); do n=${names[$((k%12))]}$((k/12-1)); f=$(node -e "console.log(440*2**(($k-69)/12))")
 line="$k"
 for L in 3 15; do
  [ -f notes/r12-$n-$L.wav ] || ffmpeg -v error -y -i "${NOTE_PIANO_ASSETS}/${n}v$L.flac" -c:a pcm_f32le notes/r12-$n-$L.wav
  [ -f notes/$TAG-$k-$L.wav ] || DUR=0.5 $B note notes/$TAG-$k-$L.wav $k $L 0.45 bare-x.json
  line="$line $($B attack $f 0.0004 notes/r12-$n-$L.wav notes/$TAG-$k-$L.wav | awk '{h1=$6; o1=$8; h2=$13; o2=$15; e1=10*log(10^(h1/10)+10^(o1/10))/log(10); e2=10*log(10^(h2/10)+10^(o2/10))/log(10); printf "%.1f ", (e1+e2)/2}')"
 done; echo "$line"
done
