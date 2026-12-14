#!/bin/bash
LAB_TARGET=${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/note-lab-target}  # where the lab examples build
# toplevel.sh <tagA> <tagB>: total level 0.05-0.6 / 0.6-1.5 s, layer 11, engine renders (gather) vs recording, every recorded key
B=$LAB_TARGET/release/examples/piano_live
names=(C Db D Eb E F Gb G Ab A Bb B)
for k in $(seq 21 3 105); do n=${names[$((k%12))]}$((k/12-1)); r=notes/r12-$n-11.wav; [ -f $r ] || continue
 line="$k $n"; for w in "0.05 0.6" "0.6 1.5"; do rv=$($B band 100 $w $r | awk '{print $(NF-1)}'); line="$line | $w ref $rv"; for tag in "$@"; do ev=$($B band 100 $w notes/$tag-e6-$k-11.wav | awk '{print $(NF-1)}'); line="$line $tag $(node -e "console.log(($ev-($rv)).toFixed(1))")"; done; done; echo "$line"; done
