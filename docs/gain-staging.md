# Gain staging

The signal chain is drawn in [AUDIO_SUITE.md](../AUDIO_SUITE.md#signal-chain-and-gain-staging).

## Shared channels

```
track:  strip -> fader -> instrument chain -> rack -> its bus -> master
                                                   \-> send -> shared channel
drums:  machine -> kit chain -> rack -> fader ------> its bus -> master
                                                   \-> send -> shared channel
shared channel:  sends -> low cut -> rack -> fader and pan -> master
```

- A send taps the strip where it joins the mix, after its fader, pan, mute and effects, and is a linear gain from 0 to 1. A shared channel cannot send to another, so there is no loop.
- Everything that joins the master strip waits for the slowest rack, shared ones included, so an effect with look-ahead on a shared channel keeps in time with the sound it was sent.
- An effect with a mix starts fully wet on a shared channel: the strips already give the dry sound.
- Soloing a strip keeps the shared channels it sends to, hearing only it. Soloing a shared channel plays that channel alone. Muting a strip silences its sends.

## Automation

A lane is up to 512 points on the song's clock, straight between them and held outside them (`rust/dsp/src/mixer/lanes.rs`, `rust/native-audio/src/control/lane_host.rs`).

- **Volume** multiplies the strip after its fader, which stays free: the tracks, the drums, the shared channels and the master.
- **Pan, reverb, low cut, a send, an effect's parameter** are held where the lane is, from 0 to 1 along the control's own travel. The control's setting waits underneath and comes back when the points go. A held control does not move under the hand, and recorded movement of the same parameter is not played.
- Low cut is off below 0.02, then 20 to 400 Hz by equal ratios. An effect's parameter in Hz, seconds or milliseconds with a wide range runs by equal ratios too, the rest evenly.
- Live, looped, after a locate, in an export and in stems the values are the same. An effect's parameter keeps the effect's own glide.
- At rest, the lanes hold their controls at the playhead. Volume lets go, so a tried key is heard.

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

## Readings

The Mixer's Master strip shows integrated loudness since Play, short-term loudness over the last 3 seconds and true peak, and the Export window shows a finished audio file's integrated loudness. A shared channel is a stem of its own, as the mix plays it, and the strips' stems leave it out, so the set still adds up. Stems are not limited: when a 24-bit set would go over full scale the whole set is written as 32-bit float, so it still adds up to the mix.
