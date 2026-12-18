"""Revoice the stock grand from its felt-corrected base. Offline only.

Use Python 3.10+ and pass the input table followed by a fresh output path.
The velocity curves, felt strip, board, arrival, knock and dampers stay as
recorded. See ../bake/PROVENANCE.md for the calibration and listening limits.
"""
import hashlib
import json
import math
import sys
from pathlib import Path

BASE = "d71d7a71e4987178e5e682ddbcef93288e49cf47"

# A0 through C8, twelve consecutive keys per line. One offset for all
# velocities keeps each key's response to the player intact.
TENTHS_DB = [
     26, -26,  -6,  14, -12,  14, -17,   0,   0,   7,  16, -20,
      0,  -8,  10,  19, -20,   0,   0, -10,   6,   0,   7,  -9,
      9, -20,   9,  20, -18,  22,  -6, -24,   0,   5,  11,   8,
    -17,   0,   8,   0,   9,   7,   0,   0, -24,  18,  27,  -8,
     -9,   0,   0,   0, -12,  17,  20,   0, -20,  17,  24,  -7,
    -11,   0,  -8,  32, -22, -23,  32, -17, -22,  23,   0,   0,
     -7, -18,  12,  16,   7, -26,  21,   0, -15,   0,  10, -17,
      9,  -6,  10,   5,
]

# Percentage of the original interchannel phase difference to keep.
PHASE_PERCENT = [
    100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100,  79, 100,  45, 100, 100,  84, 100, 100,  77,  70,
     53, 100,  50,  85,  87,  58,  82, 100,  58,  65, 100,  81,
     91,  58, 100,  63,  54, 100,  70,  95,  59,  59,  88,  94,
     82,  45,  45,  49, 100, 100,  89, 100,  87, 100,  81,  91,
    100,  60,  60,  45,
]


def voice(key, db, amount):
    for partial in key["partials"]:
        if db:
            partial[1] = round(partial[1] + db, 5)
    if amount == 1:
        return
    for partial, pans in zip(key["partials"][:6], key["image"]["partials"][:6]):
        if partial[0] > 6400:
            continue
        for pan in pans:
            if key["midi"] == 78:
                # F♯5's image leans into a cancellation in the room. Change
                # the channel balance, keeping each mode's stereo power.
                left, right = pan[0] + 2, pan[2] - 2
                power = 10 ** (left / 10) + 10 ** (right / 10)
                old = 10 ** (pan[0] / 10) + 10 ** (pan[2] / 10)
                trim = 10 * math.log10(power / old)
                pan[0], pan[2] = (round(max(-60, a - trim), 4) for a in (left, right))
            # Rotate the pair in opposite directions along the short arc.
            delta = math.remainder(pan[3] - pan[1], math.tau)
            bias = (1 - amount) * delta / 2
            pan[1] = round(pan[1] + bias, 5)
            pan[3] = round(pan[3] - bias, 5)


def main(source, destination):
    raw = Path(source).read_bytes()
    if hashlib.sha1(raw).hexdigest() != BASE:
        raise ValueError("Expected the felt-corrected grand " + BASE)
    table = json.loads(raw)
    for key, gain, width in zip(table["keys"], TENTHS_DB, PHASE_PERCENT, strict=True):
        voice(key, gain / 10, width / 100)
    with Path(destination).open("x", encoding="utf-8") as out:
        json.dump(table, out, separators=(",", ":"))


if __name__ == "__main__":
    main(*sys.argv[1:])
