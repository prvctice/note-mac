"""Writes rust/instrument/suite/note-organ.json (the stock suite's Organ):
`python3 rust/instrument/suite/note-organ.py rust/instrument/suite/note-organ.json`.

The drawbar journey across the pad (the body's live `drawbars` block) is
written as per-bar piecewise-linear
paths through five registrations, in drawbar steps (0..8, 3 dB a step), so
the expressions stay exact and readable in the JSON.
"""
import json, math, sys

# The level (dBFS) where the tape saturates, set from the organ's own level
# into it (docs/instruments/organ.md, "1977").
SATURATION_DB = 0.0

out = sys.argv[1]

# Footages in bar order: 16, 5 1/3, 8, 4, 2 2/3, 2, 1 3/5, 1 1/3, 1.
# Tonewheel pitches are equal-tempered: the "harmonic" bars are tempered
# fifths and a tempered third (1 3/5' is 13.7 cents sharp of the fifth
# harmonic), which is the beating shimmer of a full registration.
RATIOS = [0.5, 2 ** (7 / 12), 1.0, 2.0, 2 ** (19 / 12), 4.0, 2 ** (28 / 12), 2 ** (31 / 12), 8.0]
# The journey (pad_x at 0, 0.25, 0.5, 0.75, 1).
REG = [
    [0, 0, 8, 4, 0, 0, 0, 0, 0],  # flute ballad
    [6, 0, 8, 5, 0, 0, 0, 0, 0],  # soft trio
    [8, 8, 8, 0, 0, 0, 0, 0, 0],  # the classic jazz three
    [8, 8, 8, 6, 3, 0, 0, 0, 4],  # blues, a little top
    [8, 8, 8, 8, 8, 8, 8, 8, 8],  # full gospel
]


def fmt(v):
    s = f"{v:.6g}"
    return s


def steps(i):
    """The bar's drawbar position over pad_x, piecewise linear."""
    k = [REG[j][i] for j in range(5)]
    terms = [fmt(k[0])] if k[0] else []
    for seg in range(4):
        d = k[seg + 1] - k[seg]
        if d == 0:
            continue
        ramp = f"clamp(4 * pad_x - {seg}, 0, 1)" if seg else "clamp(4 * pad_x, 0, 1)"
        terms.append(f"{fmt(d)} * {ramp}")
    return " + ".join(terms) if terms else "0"


def amp(n):
    return 0.0 if n <= 0 else (n if n < 1 else 1) * 10 ** ((max(n, 1) - 8) * 0.15)


# Loudness: the summed drawbar amplitude at each registration, so the
# envelope level can hold the RMS roughly level across the journey (full
# gospel still peaks harder, so it drives the amp harder, as it does).
def rms(reg):
    return math.sqrt(sum(amp(n) ** 2 for n in reg))


norms = [1.0 / rms(r) for r in REG]
# Allow full registrations to come up 3 dB (they should sound bigger).
lift = [1.0, 1.06, 1.12, 1.25, 1.41]
level = [0.48 * n * l for n, l in zip(norms, lift)]
level_expr = fmt(level[0])
for seg in range(4):
    d = level[seg + 1] - level[seg]
    ramp = f"clamp(4 * pad_x - {seg}, 0, 1)" if seg else "clamp(4 * pad_x, 0, 1)"
    level_expr += f" + {fmt(d)} * {ramp}"

# The voice's bars play at unit level; the busbars (the body's drawbars
# block, live under held notes) carry each bar's journey and the balance.
# Each wheel is caught wherever it is turning when the key closes: nine
# phases from the note's three uniforms (independent enough per press).
PHASES = ["rand", "rand2", "rand3", "1 - rand", "1 - rand2", "1 - rand3",
          "0.5 * (rand + rand2)", "0.5 * (rand2 + rand3)", "0.5 * (rand + rand3)"]
bars = [{"ratio": float(f"{r:.9f}"), "level": 1.0, "phase": ph} for r, ph in zip(RATIOS, PHASES)]
NAMES = ["bar_16", "bar_5_13", "bar_8", "bar_4", "bar_2_23", "bar_2", "bar_1_35", "bar_1_13", "bar_1"]
busbars = {"type": "drawbars", "id": "drawbars"}
for i, name in enumerate(NAMES):
    n = steps(i)
    level_bar = f"min({n}, 1) * pow(10, (max({n}, 1) - 8) * 0.15)"
    if i == 8:
        # The percussion takes the 1' busbar: with it on, the 1' is silent.
        level_bar = f"{level_bar} * clamp(1 - 50 * k1, 0, 1)"
    assert len(level_bar) <= 512, (name, len(level_bar))
    busbars[name] = level_bar
busbars["level"] = level_expr

# The 1977 desk and tape (docs/instruments/organ.md, "1977"). The channel
# EQ is the engineer's (a little low warmth, a little off the boxy mids);
# the console's line amplifier is a transformer stage, gently driven; the
# levelling amp is slow (an optical one); the machine is a 2-inch 16- or
# 24-track at 15 ips, NAB, its oxide saturating TAPE_HEADROOM_DB over the
# organ's own level (a hot 456: 3 % distortion about 9 dB over 0 VU).
DESK_AND_TAPE = [
    {
        "type": "eq",
        "id": "desk",
        "bands": [
            {"shape": "highpass", "frequency": 30},
            {"shape": "low_shelf", "frequency": 160, "gain_db": -0.5},
            {"shape": "peak", "frequency": 420, "q": 0.8, "gain_db": -1.0},
        ],
    },
    {
        "type": "saturation",
        "id": "console",
        "curve": "transformer",
        "oversampling": 2,
        "drive_db": 4,
    },
    {
        "type": "compressor",
        "id": "glue",
        "detector": "rms",
        "threshold_db": -22,
        "ratio": 1.8,
        "attack": 0.03,
        "release": 0.3,
        "knee_db": 8,
    },
    {
        "type": "tape",
        "id": "tape",
        "wow": 0.03,
        "wow_rate": 0.5,
        "flutter": 0.02,
        "drift": 0.3,
        "bump_db": 1.5,
        "bump_hz": 55,
        "hf_loss": 18000,
        "hiss_db": -86,
        "age": 0.1,
        "saturation_db": SATURATION_DB,
    },
    {"type": "gain", "id": "loudness", "gain_db": "lerp(1.6, -3.4, k2)"},
]

doc = {
    "format": "note.instrument/1",
    "id": "note-organ",
    "version": 1,
    "name": "Organ",
    "author": "NOTE",
    "gm_program": 16,
    "tags": ["organ", "tonewheel", "drawbars", "rotary"],
    "license": "NOTE stock instrument",
    # The 1977 session organ (docs/instruments/organ.md, "1977").
    "description": "A tonewheel organ as a 1977 session had it: the classic three drawbars with soft third percussion, the scanner on chorus 3, the two-rotor cabinet on slow with its tube amp just breaking up, miked close in a wooden room and printed to 2-inch tape at 15 ips.",
    "macros": [
        {"name": "pad_x", "label": "Drawbars", "poles": ["soft drawbars", "full drawbars"], "default": 0.5},
        {"name": "pad_y", "label": "Rotary", "poles": ["rotary slow", "rotary fast"], "default": 0.25},
        {"name": "k1", "label": "Percussion", "default": 0.45, "readout": {"from": 0, "to": 100, "unit": "%"}},
        {"name": "k2", "label": "Drive", "default": 0.4, "readout": {"from": 0, "to": 100, "unit": "%"}},
        {"name": "k3", "label": "Room", "default": 0.4, "readout": {"from": 0, "to": 100, "unit": "%"}},
    ],
    "voice": {
        # A tonewheel organ has no velocity: the drawbars' level never
        # follows it. A note softer than the computer keys' 0.7 (edited
        # down in the timeline, or a soft MIDI key) is a slower press: the
        # contacts close over the key's travel and round the click, and
        # the percussion is struck lighter. From 0.69 up (MIDI 88 and the
        # computer keys' 0.7, however it is rounded) nothing moves
        # (docs/instruments/organ.md, "Velocity").
        "velocity": {"response": "on"},
        "sources": [
            {
                "type": "drawbars",
                "waveform": "sine_table",
                "limit": {"hz": "min(5900, 0.42 * sr)", "rule": "fold_back"},
                # The generator: every key closes onto the same turning
                # wheels, each leaking -40 dB of its neighbours and its
                # shaft partner (setBfree's model of the B3 generator).
                "leakage": 0.01,
                "contacts": {
                    "spread": 0.0035,
                    "bounce_after": 0.0005,
                    "bounce": 0.00025,
                    "release": 0.0025,
                    # A key contact is a wire touching a live busbar: it
                    # switches in microseconds (one sample, the format's
                    # least), so the step at the wheel's phase is the click.
                    "ramp": 0.00002,
                    "vary": 0.3,
                    # A slow press, below the computer keys' velocity: at
                    # velocity 0 the bars come in from the 16' up over 30 ms
                    # more, each switching over 2 ms.
                    "press": {"below": 0.69, "spread": 0.03, "ramp": 0.002},
                },
                "bars": bars,
            },
            {
                "type": "percussion",
                # One envelope on one busbar, as the organ's percussion is:
                # every key down when it is struck sounds it (a chord's
                # notes all ring), a key added later joins it decayed.
                "when": "shared",
                "enabled": "clamp(50 * k1 - 1, 0, 1)",
                "waveform": "sine_table",
                "ratio": 3.0,
                # The percussion is the 2 2/3' busbar's tone, from the same
                # tonewheels as the drawbars, so it folds back an octave
                # above the generator's top wheel as they do.
                "limit": {"hz": "min(5900, 0.42 * sr)", "rule": "fold_back"},
                # Struck lighter by a slower press (below 0.69; at 0, 0.3 of it).
                "level": "lerp(0.12, 0.33, k1) * (1 - 0.7 * clamp(1 - v / 0.69, 0, 1))",
                "decay": "lerp(1.0, 3.0, k1 * k1)",
                "stop": "lerp(1.0, 3.0, k1 * k1)",
            },
        ],
        "chain": [{"type": "lowpass", "q": 0.707, "cutoff": "clamp(6400 * b, 0, 0.45 * sr)"}],
        "envelope": {"curve": "linear", "level": 1.0},
        "parameter_start": "admission",
        "ends": "release",
    },
    "controls": {
        "shown": [],
        "attack": {"seconds": 0.0003},
        "release": {"seconds": 0.012, "inverse": "heard"},
        "defaults": {"attack_ms": 1, "release_ms": 12, "brightness": 6200, "reverb": 0.15},
    },
    "bus": [
        {"type": "gain", "value": 0.8},
        {"type": "compressor", "preset": "suite"},
        {"type": "trim", "balance_db": -2.35},
    ],
    "body": {
        "description": "The organ itself after its keys: the busbars the drawbars set (live under held notes), the chorus-vibrato scanner on chorus 3, a tube amp that growls when you lean on it, and the two-rotor cabinet.",
        "chain": [
            busbars,
            # The scanner sits in the organ, before its preamp and the
            # cabinet's amp: C3, the scanned line mixed equally with its
            # input (V3's depth, the motor's 7 Hz).
            {"type": "scanner", "id": "scanner", "rate": 7.0, "depth": 0.65, "mix": 0.5},
            {
                "type": "saturation",
                "id": "amp",
                "curve": "tube",
                "oversampling": 2,
                "drive_db": "lerp(1, 24, k2)",
                "bias": 0.18,
                "tone": "lerp(14000, 7000, k2)",
            },
            {
                "type": "rotary",
                "id": "cabinet",
                "speed": "pad_y",
                "horn_slow": 0.72,
                "drum_slow": 0.57,
                "doppler": 0.83,
                "width": 0.9,
                "reflection": 0.32,
                "horn_db": "lerp(0.8, 1.8, k2)",
            },
        ],
    },
    "attitude": {
        "name": "Two-inch tape",
        "description": "A 1977 desk and a 2-inch machine at 15 ips: the console's transformers, a slow levelling amp, the tape's low bump and its highs softening when hit hard. No cassette wobble.",
        "words": ["warm", "tape", "1977", "console"],
        "axes": {"x": 0.4, "y": 0.4},
        "chain": DESK_AND_TAPE,
    },
    "environment": {
        "name": "Basement room",
        "description": "A low-ceilinged wooden room: close and a little boxy at the bottom of the knob, a bigger, longer room at the top.",
        "words": ["wooden", "close", "warm", "roomy"],
        "axes": {"x": 0.35, "y": 0.35},
        "chain": [
            {
                "type": "reverb",
                "id": "room",
                "size": "lerp(0.22, 0.6, k3)",
                "decay": "lerp(0.45, 1.6, k3)",
                "predelay": "lerp(0.004, 0.018, k3)",
                "early": 0.45,
                "diffusion": 0.75,
                "damping": 0.55,
                "damping_hz": 4800,
                "modulation": 0.2,
                "low_cut": 20,
                "mono_below": 140,
                "bass_ratio": 1.1,
                "high_cut": 9000,
                "mix": "lerp(0.06, 0.24, k3)",
            }
        ],
    },
}
with open(out, "w") as f:
    json.dump(doc, f, indent=2, ensure_ascii=False)
    f.write("\n")
for name in NAMES:
    print(name, len(busbars[name]))
