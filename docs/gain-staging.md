# Gain staging

The signal chain is drawn in [AUDIO_SUITE.md](../AUDIO_SUITE.md#signal-chain-and-gain-staging).

## Output stage

```
mix -> master strip -> make-up (+1.0 dB) -> true-peak limiter -> recording and export tap
                                                              -> + click and input monitor -> Level -> device
```

- The limiter ([`chain/limiter.rs`](../rust/dsp/src/chain/limiter.rs)) estimates true peak with a 4x windowed-sinc, links the channels and does nothing below its ceiling: -1 dBTP, 0.2 s release, 1 ms look-ahead. It delays the music 63 frames at 48 kHz (1.31 ms), and the click, meters, bounces and recorded audio all count it (`Mixer::output_latency`).
- **Why +1.0 dB.** It is the most that leaves the limiter idle on ordinary playing. Aiming every stock instrument at -14 LUFS would need about +8 dB, which puts a piano song under 2.3 dB of limiting and a full arrangement under 7.2 dB. The instruments' own balance spans about 15 LU, so one make-up cannot bring them all to one loudness without changing it.
- **Why not a soft clipper.** A tanh knee near -3 dBFS needed the whole mix cut 4.5 dB to keep hard chords out of it, which made the app quiet at full volume.
- The master meter reads after the make-up and before the limiter. A bounce reports the deepest reduction.

### Measured

Desktop bounce at 48 kHz, master 0 dB, BS.1770 integrated loudness and 8x true peak, with the earlier nine stock instruments at rest (the survey is the ignored test `the_gain_staging_survey`).

| Case | LUFS | dBTP | Max reduction |
| --- | ---: | ---: | ---: |
| Piano, reference song | -12.6 | -1.2 | 0.0 |
| Stock instruments on the same song | -28.0 to -12.6 | -16.8 to -1.2 | 0.0 |
| Drum kit grooves | -19.0 to -18.7 | -6.5 to -3.5 | 0.0 |
| Piano, pedal full, open and hardest | -10.9 | -1.0 | 1.6 |
| Piano six-note forte chords | -12.7 | -1.0 | 0.8 |
| Four tracks and drums | -9.6 | -1.0 | 4.7 (above 0.5 dB for 63% of the song) |

A push recovers within about half a second. [`level_tests.rs`](../rust/native-audio/src/bounce/level_tests.rs) holds the piano song at -12.6 LUFS within 1 dB with the limiter idle, and the hardest piano case under -1 dBTP with at most 2.5 dB of reduction.

## Level control

The monitor **Level** is stored as a linear gain from 0 to 1, so a saved value keeps its loudness. The control moves evenly in decibels: off at the bottom, then -40 to 0 dB in half-decibel steps ([`monitor_level_gain`](../rust/src/mixer_controls.rs), [`sound-controls.ts`](../src/ui/sound-controls.ts)). The Mac app starts at 0 dB.

## Terms

- **Peak** is the sample peak over both channels unless true peak is named.
- **LUFS-M** is the highest 400 ms K-weighted loudness; it follows how loud a struck note sounds for both decaying and sustained voices.
