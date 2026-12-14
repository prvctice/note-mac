#!/bin/sh
# LIVE.md passes 6-7: every sampled key's own fit, four at a time.
# usage: hammer-fit-all.sh <kind>...   (phys, old, stulov)
# Results in artifacts/piano-live/p6/fit/; log on stdout.
cd "$(dirname "$0")"
for k in 21 24 27 30 33 36 39 42 45 48 51 54 57 60 63 66 69 72 75 78 81 84 87 90 93 96 99 102 105; do
  for kind in "$@"; do echo "$k $kind"; done
done | xargs -P 4 -L 1 sh -c 'nice -n 12 node hammer-fit.mjs key $0 $1'
