"""Write modal-baseline.json: the closest piano the engine's modal voice can
play today (11 modes: partials 1-10 of a stiff string and one knock mode),
its laws read off the Salamander analysis (piano-study analyze):

- B per key: 7e-5 at F#2, doubling every 7.8 semitones above and every 15
  below (measured: 2.5e-4 A0, 6.9e-5 F#2, 2.9e-4 C4, 8.4e-4 C5, 2.5e-3 C6,
  7e-3 C7);
- stretch: -22 cents at A0 to +28 at A7 (Railsback, measured);
- partial levels: a slope of -(6 + 16 pitch_t) dB per octave at layer 15,
  4.5 dB/oct steeper at layer 3; radiation falls below 100 Hz; the 8th
  partial notched 12 dB below C4 (the hammer at about 1/8 of the string);
- T60 per partial: 35 s * 2^(-(key - 36) / 14) (at most 60 s), divided by
  1 + f_n / 2500 Hz; one exponential per partial (the modal voice has no
  two-stage decay, beating or coupling);
- level: -(10 + 9 pitch_t) dB from layer 15 to layer 3;
- knock: one short sine mode at 220-650 Hz;
- the bus 20 dB down so its required compressor never acts.

Run: python3 modal-baseline.py > modal-baseline.json
"""
import json

B = "7e-5 * (pow(2, max(0, key - 42) / 7.8) + pow(2, max(0, 42 - key) / 15) - 1)"
STRETCH = "-22 * pow(max(0, 57 - key) / 36, 1.5) + 28 * pow(max(0, key - 69) / 36, 2)"
SLOPE = "(-(6 + 16 * pitch_t) - 6 * (0.9375 - v))"
T60 = "min(60, 35 * pow(2, -(key - 36) / 14))"

modes = []
for n in range(1, 11):
    level = f"0.25 * pow({n}, 0.1661 * {SLOPE}) * ({n} * hz) / pow(pow({n} * hz, 2) + 10000, 0.5)"
    if n == 8:
        level += " * lerp(0.25, 1, clamp((key - 60) / 12, 0, 1))"
    fn = f"({n} * hz * pow(1 + {B} * {n * n}, 0.5))"
    t60 = f"{T60} / (1 + {fn} / 2500)"
    decay = f"clamp({t60} * (20 * log(max({level}, 0.0000101) / 0.00001) / log(10)) / 60, 0.002, 120)"
    modes.append({
        "ratio": f"{n} * pow(1 + {B} * {n * n}, 0.5)",
        "detune": STRETCH,
        "level": level,
        "attack": "lerp(0.004, 0.001, pitch_t)",
        "decay": decay,
    })
modes.append({
    "ratio": "min(lerp(220, 650, pitch_t) / hz, 64)",
    "level": "0.25 * lerp(0.35, 0.55, pitch_t) * (0.5 + 0.5 * v)",
    "attack": 0.0005,
    "decay": "lerp(0.15, 0.4, pitch_t)",
})
doc = {
    "format": "note.instrument/1",
    "id": "modal-piano-baseline",
    "version": 1,
    "gm_program": 0,
    "name": "Modal piano baseline",
    "license": "NOTE",
    "description": "The engine's modal voice set up as a piano from the Salamander analysis: the starting point the synthesized piano is measured from.",
    "voice": {
        "velocity": {"min": 0.01, "max": 1},
        "sources": [{
            "type": "modal",
            "waveform": "sine",
            "drop_above": {"fraction_of_sr": 0.45},
            "modes": modes,
        }],
        "chain": [{"type": "lowpass", "q": 0.707, "cutoff": "0.45 * sr"}],
        "envelope": {"curve": "linear", "level": "GAIN * pow(10, -(10 + 9 * pitch_t) * (0.9375 - v) / 0.75 / 20)"},
        "ends": "release",
    },
    "controls": {
        "shown": ["release"],
        "attack": {"seconds": 0.0015},
        "release": {"seconds": "0.12 + release * 0.2", "inverse": "(heard - 0.12) / 0.2"},
    },
    "bus": [{"type": "gain", "value": 0.1}, {"type": "compressor", "preset": "suite"}, {"type": "trim", "balance_db": 0}],
}
text = json.dumps(doc, indent=2).replace("GAIN", "1.0")
print(text)
