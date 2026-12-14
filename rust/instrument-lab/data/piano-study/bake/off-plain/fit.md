# Piano laws (M2 fit)

Fitted keys: A0 C1 F#1 A1 C2 F#2 A2 C3 F#3 A3 C4 F#4 A4 C5 F#5 A5 C6 F#6 A6 C7 F#7 A7  
Held out (never seen by any law, smoothing choice, residual or donor): Eb1 Eb2 Eb3 Eb4 Eb5 Eb6 Eb7  
Excluded: C8

## Tuning and inharmonicity

- Tuning from B (octave matching): A4 -0.98 cents; octave type 5.02 at A0 sliding to 1.68 at C8 (1 = 2:1, 2 = 4:2, 3 = 6:3).
- M1's cubic stretch, for comparison: -0.31 + 12.05 x + 16.61 x^2 + 17.25 x^3 (x = (key - 69) / 39).
- B (Rigaud): exp(-0.1135 k -5.937) + exp(0.0912 k -13.640).

| tuning law | parameters | fitted RMS, cents | leave-one-key-out RMS | held-out RMS |
|---|---:|---:|---:|---:|
| from B, octave matching | 3 | 3.16 | 4.02 | 3.37 |
| cubic stretch (M1) | 4 | 2.94 | 3.50 | 3.65 |

| key | role | cents measured | from B | cubic | B measured | law |
|---|---|---:|---:|---:|---:|---:|
| A0 | fitted | -21.5 | -25.1 | -22.1 | 2.51e-4 | 2.52e-4 |
| C1 | fitted | -21.3 | -17.9 | -18.6 | 1.86e-4 | 1.84e-4 |
| Eb1 | held-out | -12.9 | -13.2 | -15.6 | 1.54e-4 | 1.37e-4 |
| F#1 | fitted | -11.2 | -10.1 | -13.0 | 8.93e-5 | 1.06e-4 |
| A1 | fitted | -6.3 | -8.2 | -10.9 | 9.00e-5 | 8.66e-5 |
| C2 | fitted | -11.1 | -6.6 | -9.1 | 9.07e-5 | 7.62e-5 |
| Eb2 | held-out | -11.0 | -5.6 | -7.6 | 7.81e-5 | 7.33e-5 |
| F#2 | fitted | -5.4 | -4.9 | -6.4 | 7.36e-5 | 7.73e-5 |
| A2 | fitted | -5.7 | -4.6 | -5.5 | 7.87e-5 | 8.81e-5 |
| C3 | fitted | -12.3 | -4.0 | -4.7 | 1.09e-4 | 1.06e-4 |
| Eb3 | held-out | -1.8 | -3.6 | -4.0 | 1.27e-4 | 1.33e-4 |
| F#3 | fitted | -7.0 | -3.3 | -3.5 | 1.72e-4 | 1.69e-4 |
| A3 | fitted | 0.7 | -3.1 | -2.9 | 2.16e-4 | 2.19e-4 |
| C4 | fitted | -1.7 | -2.6 | -2.4 | 2.92e-4 | 2.86e-4 |
| Eb4 | held-out | 1.1 | -2.0 | -1.8 | 3.71e-4 | 3.74e-4 |
| F#4 | fitted | -3.1 | -1.5 | -1.1 | 5.17e-4 | 4.90e-4 |
| A4 | fitted | 1.1 | -1.0 | -0.3 | 6.45e-4 | 6.44e-4 |
| C5 | fitted | 2.4 | -0.0 | 0.7 | 8.31e-4 | 8.46e-4 |
| Eb5 | held-out | 3.3 | 1.1 | 2.0 | 1.15e-3 | 1.11e-3 |
| F#5 | fitted | 4.7 | 2.3 | 3.6 | 1.42e-3 | 1.46e-3 |
| A5 | fitted | 7.3 | 3.7 | 5.5 | 1.86e-3 | 1.92e-3 |
| C6 | fitted | 6.0 | 5.8 | 7.8 | 2.59e-3 | 2.52e-3 |
| Eb6 | held-out | 6.6 | 8.3 | 10.5 | 3.25e-3 | 3.32e-3 |
| F#6 | fitted | 13.6 | 11.3 | 13.7 | - | 4.36e-3 |
| A6 | fitted | 11.1 | 14.9 | 17.4 | - | 5.73e-3 |
| C7 | fitted | 23.5 | 19.6 | 21.7 | - | 7.53e-3 |
| Eb7 | held-out | 20.0 | 25.4 | 26.6 | - | 9.90e-3 |
| F#7 | fitted | 30.2 | 32.5 | 32.2 | - | 1.30e-2 |
| A7 | fitted | 40.7 | 41.2 | 38.5 | - | 1.71e-2 |
| C8 | excluded | 99.5 | 52.4 | 45.6 | - | 2.25e-2 |

## Velocity: the excitation law

Each key: every partial's level at v = 0.5625 plus slope x (v - v_ref) + brightness x f/kHz x log2(v / v_ref) dB. Key laws on the fitted keys.

| key | role | slope dB per unit v (law) | brightness dB/oct/kHz (law) | strike ratio (law) |
|---|---|---:|---:|---:|
| A0 | fitted | 8.3 (7.1) | 6.92 (6.17) | 8.60 (8.22) |
| C1 | fitted | 8.9 (7.6) | 4.02 (5.95) | 8.25 (8.29) |
| Eb1 | held-out | 7.5 (8.2) | 7.28 (5.73) | - (8.37) |
| F#1 | fitted | 6.7 (8.8) | 5.34 (5.51) | 8.50 (8.45) |
| A1 | fitted | 5.9 (9.3) | 6.23 (5.29) | 8.00 (8.52) |
| C2 | fitted | 8.3 (9.9) | 5.84 (5.07) | 8.50 (8.60) |
| Eb2 | held-out | 10.5 (10.5) | 2.99 (4.85) | - (8.67) |
| F#2 | fitted | 15.7 (11.1) | 3.15 (4.63) | 8.40 (8.75) |
| A2 | fitted | 19.9 (11.8) | 2.31 (4.41) | 13.00 (8.82) |
| C3 | fitted | 12.3 (12.4) | 3.85 (4.19) | 8.50 (8.90) |
| Eb3 | held-out | 13.0 (13.1) | 2.42 (3.97) | - (8.98) |
| F#3 | fitted | 17.8 (13.8) | 2.55 (3.75) | 8.50 (9.05) |
| A3 | fitted | 13.2 (14.6) | 6.06 (3.53) | 10.40 (9.13) |
| C4 | fitted | 9.2 (15.4) | 4.28 (3.31) | 8.70 (9.20) |
| Eb4 | held-out | 6.7 (16.3) | 3.43 (3.10) | - (9.28) |
| F#4 | fitted | 9.4 (17.3) | 4.32 (2.88) | 8.60 (9.35) |
| A4 | fitted | 18.8 (18.3) | 2.48 (2.66) | 9.00 (9.43) |
| C5 | fitted | 16.1 (19.5) | 2.28 (2.44) | 10.40 (9.51) |
| Eb5 | held-out | 19.1 (20.7) | 2.21 (2.22) | - (9.58) |
| F#5 | fitted | 18.0 (21.9) | 2.55 (2.00) | 9.80 (9.66) |
| A5 | fitted | 35.8 (23.3) | 1.25 (1.78) | 11.05 (9.73) |
| C6 | fitted | 27.9 (24.6) | 1.58 (1.56) | 8.80 (9.81) |
| Eb6 | held-out | 22.5 (26.1) | 1.48 (1.34) | - (9.89) |
| F#6 | fitted | 27.9 (27.5) | 0.88 (1.12) | - (9.96) |
| A6 | fitted | 23.9 (29.0) | 1.22 (0.90) | - (10.04) |
| C7 | fitted | 35.2 (30.6) | 0.31 (0.68) | - (10.11) |
| Eb7 | held-out | 35.7 (32.1) | 0.44 (0.46) | - (10.19) |
| F#7 | fitted | 26.1 (33.7) | 0.10 (0.24) | - (10.26) |
| A7 | fitted | 43.5 (35.3) | 0.00 (0.02) | - (10.34) |
| C8 | excluded | 35.6 (36.9) | 0.00 (0.00) | - (10.42) |

### Held-out velocities

Each key's own law fitted on three of its four layers predicts the fourth (partials within 50 dB of that take's strongest; RMS dB). Beside it, M1's form on the same layers: a line in velocity per partial (M1 also had a per-key curvature, which needs all four layers). Layers 7 and 11 are interpolated, 3 and 15 extrapolated.

| keys | register | layer 7 from 3, 11, 15 | layer 11 from 3, 7, 15 | layer 3 from 7, 11, 15 | layer 15 from 3, 7, 11 |
|---|---|---|---|---|---|
| held-out | bass | **1.3** (M1 form 3.3) | **1.8** (M1 form 2.4) | **2.6** (M1 form 3.8) | **4.3** (M1 form 3.8) |
| held-out | middle | **1.5** (M1 form 3.0) | **2.1** (M1 form 1.0) | **5.1** (M1 form 2.7) | **5.3** (M1 form 3.9) |
| held-out | treble | **4.1** (M1 form 4.4) | **2.6** (M1 form 2.3) | **11.2** (M1 form 7.4) | **4.9** (M1 form 5.0) |
| held-out | all | **1.7** (M1 form 3.3) | **2.0** (M1 form 2.0) | **4.6** (M1 form 3.9) | **4.8** (M1 form 3.9) |
| fitted | bass | **2.1** (M1 form 3.7) | **2.0** (M1 form 1.6) | **3.3** (M1 form 4.6) | **4.0** (M1 form 4.4) |
| fitted | middle | **2.4** (M1 form 4.3) | **1.8** (M1 form 2.2) | **3.3** (M1 form 6.3) | **4.0** (M1 form 6.0) |
| fitted | treble | **3.8** (M1 form 2.7) | **3.2** (M1 form 3.2) | **7.3** (M1 form 5.3) | **6.6** (M1 form 6.1) |
| fitted | all | **2.3** (M1 form 3.8) | **2.0** (M1 form 1.9) | **3.6** (M1 form 5.1) | **4.2** (M1 form 5.0) |

The key laws on the held-out keys: slope RMS 4.16 dB per unit velocity, brightness RMS 1.10 dB/oct/kHz.

Held-out takes predicted from the laws alone (no render), partials 1-16 within 70 dB of the strongest: level RMS 4.8 dB per take on average, 4.0 dB with each take's mean offset removed (its spectral shape).

## The strike-position notch

The level surface fitted with no notch and with the notch at each depth (strike ratio per fitted key against the notch-free surface, then a key law of it). The smallest cross-validated error chooses.

| notch depth (power floor) | fitted RMS dB | CV RMS dB |
|---|---:|---:|
| none | 6.54 | 7.37 |
| 0.003 (-25 dB) | 7.35 | 8.17 |
| 0.01 (-20 dB) | 6.92 | 7.78 |
| 0.03 (-15 dB) | 6.59 | 7.45 |
| 0.1 (-10 dB) | 6.30 | 7.17 |

## Partial laws

RMS residuals: on the fitted keys; leave-one-key-out on the fitted keys (CV); on the held-out keys by the law alone and by the law plus the neighbours' residuals at weight w (w chosen on the fitted keys).

| law | points | smoothing (key, n) | fitted RMS | CV RMS | held-out RMS, law | w | held-out RMS, law + w neighbours |
|---|---:|---|---:|---:|---:|---:|---:|
| level dB (v ref, notch out) | 702 | 1.00, 0.10 | 6.303 | 7.167 | 6.132 | 0.20 | 5.846 |
| early decay log2 T60 | 468 | 1000.00, 1000.00 | 0.891 | 0.914 | 0.811 | 0.25 | 0.771 |
| late decay log2 T60 | 413 | 0.00, 0.00 | 0.595 | 0.695 | 0.677 | 0.00 | 0.677 |
| two-stage share | 471 | 1.00, 0.01 | 0.354 | 0.384 | 0.419 | 0.02 | 0.418 |
| prompt log2 T60 | 287 | 1.00, 0.10 | 0.737 | 0.803 | 0.774 | 0.00 | 0.774 |
| aftersound log2 T60 | 258 | 0.10, 0.10 | 1.190 | 1.259 | 1.101 | 0.00 | 1.101 |
| knee s | 287 | 0.01, 1.00 | 1.862 | 1.951 | 1.968 | 0.00 | 1.968 |
| beat share | 471 | 0.00, 0.00 | 0.308 | 0.351 | 0.432 | 0.05 | 0.433 |
| beat log2 Hz | 373 | 1.00, 0.10 | 0.878 | 0.933 | 1.176 | 0.00 | 1.176 |
| beat depth dB | 373 | 1.00, 1.00 | 2.312 | 2.457 | 2.051 | 0.00 | 2.051 |
| strongest mode log2 T60 | 470 | 0.10, 0.01 | 0.794 | 0.857 | 0.907 | 0.07 | 0.906 |

| key law | points | fitted RMS | CV RMS | held-out RMS |
|---|---:|---:|---:|---:|
| rise ms (log2) | 22 | 1.029 | 1.113 | 1.291 |
| partials (log2) | 22 | 0.152 | 0.189 | 0.145 |
| decay log2 T60 per unit velocity | 21 | 0.161 | 0.222 | 0.122 |
| excitation slope dB per unit velocity | 22 | 5.192 | 6.146 | 4.156 |
| excitation brightness dB per octave of velocity per kHz | 22 | 1.051 | 1.139 | 1.097 |
| strike ratio (length / hammer distance) | 17 | 1.204 | 1.311 | NaN |

## The unison modes

541 fitted partials (partials 1-40 of the fitted keys) have their modes from the recordings: 9 one-mode, 19 two-mode, 513 three-mode.

## How far the laws can see (held-out takes, no render)

Each held-out take's own measurements predicted straight from the laws, scored as compare scores a render (pitch: |cents| of partial 1; decay: per take the median over partials 1-8 of |log2 T60 ratio|, then the mean). A render of the law cannot score better than this on these keys.

| | law |
|---|---:|
| pitch, cents (tuning from B) | 2.88 |
| pitch, cents (M1's cubic) | 3.31 |
| early decay, octaves | 0.41 |
| late decay, octaves | 0.46 |
| rise, ms (the fitted keys' rise law; bass / middle / treble / all) | 15.3 / 2.1 / 5.6 / 6.9 |

## Body ring (bands free of partials)

| body law | points | fitted RMS | CV RMS |
|---|---:|---:|---:|
| 50-500 ms level dB (v ref) | 229 | 5.057 | 6.189 |
| velocity slope dB/unit | 215 | 6.028 | 6.774 |
| log2 T60 | 128 | 0.503 | 0.617 |

## The knock (M3)

The excess of each take's residual over the voice's own render without a knock, per third-octave band, fitted per key as a force pulse into the body (see `piano_fit/knock.rs`).

| law | points | fitted RMS | CV RMS |
|---|---:|---:|---:|
| band level, dB (first window, v_ref, no pulse) | 638 | 18.351 | 19.134 |
| band drop to the second window, dB | 363 | 4.365 | 4.774 |
| log2 contact at v_ref, s | 22 | 0.474 | 0.531 |
| contact exponent alpha | 22 | 0.119 | 0.134 |
| broadband slope, dB per unit velocity | 22 | 3.275 | 3.567 |

| key | role | contact at v_ref, ms | alpha | slope dB/unit v | model RMS dB | bands read (of 29), layers |
|---|---|---:|---:|---:|---:|---|
| A0 | fitted | 0.80 | 0.50 | 14.5 | 1.5 | 12 14 14 18 |
| C1 | fitted | 0.80 | 0.20 | 17.8 | 2.9 | 10 10 11 12 |
| Eb1 | held-out | 0.80 | 0.50 | 15.1 | 1.7 | 23 17 19 21 |
| F#1 | fitted | 1.09 | 0.60 | 5.9 | 2.8 | 3 8 6 15 |
| A1 | fitted | 0.50 | 0.50 | 18.3 | 1.5 | 14 18 23 22 |
| C2 | fitted | 0.80 | 0.60 | 14.6 | 1.8 | 15 14 14 14 |
| Eb2 | held-out | 0.93 | 0.10 | 12.3 | 1.7 | 24 23 21 21 |
| F#2 | fitted | 0.86 | 0.20 | 15.6 | 1.7 | 21 22 21 23 |
| A2 | fitted | 1.17 | 0.50 | 7.5 | 1.8 | 15 15 13 13 |
| C3 | fitted | 0.86 | 0.20 | 14.5 | 2.1 | 16 17 13 17 |
| Eb3 | held-out | 0.69 | 0.20 | 8.4 | 2.4 | 18 17 12 11 |
| F#3 | fitted | 0.63 | 0.30 | 13.7 | 1.5 | 24 25 27 27 |
| A3 | fitted | 0.93 | 0.20 | 18.9 | 2.6 | 23 15 24 24 |
| C4 | fitted | 0.50 | 0.30 | 16.3 | 2.1 | 27 25 27 25 |
| Eb4 | held-out | 0.37 | 0.20 | 13.9 | 2.0 | 25 25 23 21 |
| F#4 | fitted | 0.40 | 0.30 | 19.7 | 1.7 | 24 25 25 25 |
| A4 | fitted | 0.50 | 0.40 | 18.6 | 1.9 | 23 23 23 23 |
| C5 | fitted | 0.32 | 0.30 | 17.6 | 2.1 | 24 24 24 24 |
| Eb5 | held-out | 0.27 | 0.30 | 17.8 | 2.7 | 24 23 24 24 |
| F#5 | fitted | 0.37 | 0.20 | 17.0 | 2.5 | 24 24 24 24 |
| A5 | fitted | 0.86 | 0.20 | 17.1 | 2.7 | 25 25 25 24 |
| C6 | fitted | 0.80 | 0.10 | 14.2 | 2.0 | 23 26 26 25 |
| Eb6 | held-out | 0.37 | 0.10 | 18.3 | 2.0 | 25 26 27 26 |
| F#6 | fitted | 0.63 | 0.10 | 16.9 | 1.7 | 25 25 24 24 |
| A6 | fitted | 0.32 | 0.30 | 14.9 | 1.9 | 25 25 25 24 |
| C7 | fitted | 0.29 | 0.20 | 19.4 | 2.0 | 24 24 23 23 |
| Eb7 | held-out | 1.01 | 0.10 | 16.7 | 2.4 | 22 24 23 24 |
| F#7 | fitted | 0.27 | 0.20 | 15.7 | 2.0 | 21 25 23 24 |
| A7 | fitted | 0.32 | 0.30 | 22.0 | 2.4 | 22 23 24 23 |

Held-out takes' knock bands from the laws alone (no render): 6.9 dB RMS, 5.3 dB with each take's mean taken out (28 takes).

Refined on the analysis' own knock reading (fitted takes, octave bands within 40 dB of the strongest, recording minus render): round 1: 4.20 dB RMS; round 2: 3.60 dB RMS; round 3: 3.47 dB RMS; 

## When the strings start (M3)

Per fitted key, the string delay and ramp whose renders (knock included) read the recordings' attack best (1 ms envelope over 100 ms and the 10-90 % rise); laws in key for the delay in periods of f0 and log2 of the ramp.

| law | fitted RMS | CV RMS |
|---|---:|---:|
| delay, periods of f0 | 2.401 | 3.028 |
| log2 ramp, s | 1.415 | 1.671 |

| key | delay ms | periods | ramp ms | envelope + rise cost | rise err ms |
|---|---:|---:|---:|---:|---:|
| A0 | 3.0 | 0.08 | 1.0 | 15.70 | 8.5 |
| C1 | 4.0 | 0.13 | 10.0 | 14.02 | 9.5 |
| F#1 | 6.0 | 0.28 | 7.0 | 11.79 | 5.0 |
| A1 | 0.0 | 0.00 | 14.0 | 11.03 | 6.0 |
| C2 | 0.0 | 0.00 | 40.0 | 13.95 | 10.0 |
| F#2 | 0.0 | 0.00 | 2.0 | 24.80 | 27.2 |
| A2 | 15.0 | 1.65 | 1.0 | 8.48 | 1.5 |
| C3 | 0.0 | 0.00 | 14.0 | 9.77 | 4.2 |
| F#3 | 15.0 | 2.77 | 14.0 | 8.07 | 3.8 |
| A3 | 0.0 | 0.00 | 14.0 | 7.13 | 3.2 |
| C4 | 2.0 | 0.52 | 14.0 | 6.95 | 4.2 |
| F#4 | 2.0 | 0.74 | 14.0 | 5.74 | 1.8 |
| A4 | 4.0 | 1.76 | 10.0 | 3.22 | 0.8 |
| C5 | 4.0 | 2.09 | 20.0 | 3.40 | 0.5 |
| F#5 | 0.0 | 0.00 | 20.0 | 3.54 | 3.0 |
| A5 | 3.0 | 2.64 | 2.0 | 4.12 | 2.0 |
| C6 | 0.0 | 0.00 | 3.0 | 3.57 | 0.5 |
| F#6 | 6.0 | 8.88 | 3.0 | 2.42 | 1.0 |
| A6 | 1.0 | 1.76 | 14.0 | 5.25 | 0.0 |
| C7 | 5.0 | 10.47 | 1.0 | 8.93 | 1.0 |
| F#7 | 1.0 | 2.96 | 3.0 | 6.35 | 1.8 |
| A7 | 3.0 | 10.56 | 3.0 | 5.97 | 1.8 |

## The image (M4)

Measured: 541 partial images on the fitted keys (each key the mean of its layers), from the mode fits' per-channel amplitudes; 22 fitted keys' knocks per channel.

| law | fitted RMS | CV RMS (leave one key out) |
|---|---:|---:|
| left power share s (key, log2 f) | 0.248 | 0.252 |
| partial correlation x = Re 2RL*/(L^2+R^2) | 0.519 | 0.523 |
| side y = Im 2RL*/(L^2+R^2) | 0.492 | 0.493 |
| knock left-minus-right level by octave band, dB | 2.013 | 2.145 |
| knock correlation at its lag | 0.047 | 0.077 |
| ring correlation by octave band (bands free of partials) | 0.503 | 0.531 |
| ring left-minus-right level by octave band, dB | 5.473 | 5.627 |
| knock lag, bass bridge (A0-B1, a line), ms | 0.25 | 0.47 |
| knock lag, treble bridge (C2-C8, c + a u / sqrt(1 + u^2)), ms | 0.60 | 0.72 |

Lag laws: bass -0.74 -0.115 (k - 26.9) ms; treble 0.19 -1.39 u / sqrt(1 + u^2), u = (k - 74.6) / 10.1 ms.

The laws alone on the held-out keys (no render): partial balance 6.1 dB RMS, partial correlation 0.52 RMS (173 partials); knock lag 0.56 ms RMS (7 keys).

## The bass (BASS.md)

### The board's low radiation

Steady levels ([(0.05, 0.55), (0.3, 1.3)] s from the onset, Blackman-Harris) of the recordings minus the renders, per fitted key, the median of its layers and windows.

| law | points | before, RMS dB | fitted RMS dB | leave-one-key-out RMS dB | corner Hz | slope dB/oct |
|---|---:|---:|---:|---:|---:|---:|
| partials under 200 Hz | 28 | 7.98 | 4.39 | 5.20 | 89.8 | 12.75 |
| ring, octave bands off the partials, under 200 Hz | 66 | 13.21 | 11.98 | 12.01 | 106.8 | 5.00 |

| key | partial | Hz | recording minus render, dB | law |
|---|---:|---:|---:|---:|
| A0 | 1 | 27.0 | -19.8 | -22.1 |
| A0 | 2 | 54.2 | -5.9 | -9.3 |
| A0 | 3 | 81.3 | +0.5 | -1.8 |
| A0 | 4 | 108.7 | +0.1 | +0.0 |
| C1 | 1 | 32.2 | -23.2 | -18.9 |
| C1 | 2 | 64.5 | -0.2 | -6.1 |
| C1 | 3 | 96.8 | -1.0 | +0.0 |
| F#1 | 1 | 46.0 | -1.4 | -12.3 |
| F#1 | 2 | 91.9 | +0.1 | +0.0 |
| A1 | 1 | 54.7 | -26.2 | -9.1 |
| A1 | 2 | 109.5 | -0.6 | +0.0 |
| C2 | 1 | 65.0 | -9.5 | -5.9 |
| F#2 | 1 | 92.2 | -0.6 | +0.0 |
| A2 | 1 | 109.6 | -2.8 | +0.0 |

| ring band, Hz | keys | recording minus render, median dB | law |
|---:|---:|---:|---:|
| 31.2 | 22 | -9.5 | -8.9 |
| 62.5 | 22 | -2.6 | -3.9 |
| 125.0 | 22 | -2.3 | +0.0 |
### The longitudinal motion

Per fitted key (A0-C5): the off-partial peaks above max(600 Hz, 3 f0) of the loud layers (v11, v15; (0.05, 0.55) s) cluster round one or two frequencies. A key has a motion when they grow with the strike: at least 4 dB more, against the note, at v15 than at v7. The resonance's width (T60) is chosen by the shape of the rendered cluster against the recorded one; the level by rendering, the recording minus the render within a third of an octave of each resonance at v11 and v15, then all the resonances together so the phantoms' total there is the recording's.

| key | resonances, Hz (share) | growth v7 to v15, dB | T60 ms | spread, f0 | shape error dB | levels dB | phantoms per layer (every off-partial peak from the floor up): recording / render, dB re the note |
|---|---|---:|---:|---:|---:|---|---|
| A0 | 1250 (0.53), 1814 (0.38) | 6.4 | 128 | 0.75 | 2.8 | 25.2, 68.6 | v3 -36.8 / -38.7; v7 -24.8 / -27.1; v11 -20.0 / -20.3; v15 -16.2 / -15.8 |
| C1 | 1404 (0.84) | 8.5 | 4 | 3.00 | 6.9 | 27.6 | v3 -31.7 / -36.4; v7 -27.2 / -28.1; v11 -22.6 / -22.6; v15 -18.3 / -18.3 |
| F#1 | 1205 (0.76) | 5.6 | 8 | 3.00 | 2.7 | 13.3 | v3 -47.4 / -49.6; v7 -38.2 / -41.1; v11 -35.7 / -35.7; v15 -31.5 / -31.5 |
| A1 | 2177 (0.70), 1430 (0.24) | 12.7 | 64 | 1.50 | 2.4 | 21.0, 22.7 | v3 -48.3 / -53.1; v7 -37.3 / -40.2; v11 -32.4 / -32.1; v15 -25.6 / -25.9 |
| C2 | 1716 (0.83) | 8.0 | 4 | 1.50 | 7.2 | 10.5 | v3 -49.1 / -58.4; v7 -41.5 / -45.5; v11 -37.1 / -37.9; v15 -32.9 / -32.2 |
| F#2 | 2081 (0.46), 3259 (0.35) | 12.1 | 128 | 6.00 | 12.6 | 12.0, 28.0 | v3 -53.3 / -65.4; v7 -49.2 / -53.8; v11 -45.5 / -45.5; v15 -38.5 / -38.5 |
| A2 | 2603 (0.77) | 13.8 | 128 | 0.75 | 7.3 | 35.3 | v3 -63.0 / -67.4; v7 -53.9 / -57.7; v11 -49.3 / -49.4; v15 -42.1 / -42.1 |
| C3 | 1981 (0.87) | 8.7 | 4 | 6.00 | 4.4 | 2.0 | v3 -56.6 / -68.9; v7 -49.7 / -54.5; v11 -46.0 / -46.6; v15 -40.9 / -40.3 |
| F#3 | 2624 (0.77), 2022 (0.21) | 9.2 | 4 | 6.00 | 7.3 | -22.3, -21.2 | v3 -58.9 / -64.9; v7 -49.5 / -54.5; v11 -46.1 / -46.9; v15 -41.2 / -40.4 |
| A3 | 3166 (0.62), 6290 (0.17) | 17.5 | 32 | 3.00 | 5.6 | 8.3, 8.5 | v3 -56.1 / -77.8; v7 -57.4 / -66.9; v11 -51.0 / -53.4; v15 -44.0 / -41.7 |
| C4 | 3644 (0.83) | 14.2 | 4 | 6.00 | 10.1 | -7.7 | v3 -61.0 / -77.1; v7 -57.8 / -62.1; v11 -51.1 / -52.5; v15 -46.7 / -45.3 |
| F#4 | 4982 (0.33), 1763 (0.31) | 9.5 | 128 | 1.50 | 7.2 | 27.7, 10.4 | v3 -65.7 / -89.1; v7 -61.8 / -71.7; v11 -58.1 / -60.6; v15 -54.6 / -52.1 |
| A4 | 1960 (0.38), 5836 (0.32) | 2.5 | - | - | - | none | v3 -64.5 / NaN; v7 -55.1 / NaN; v11 -52.2 / NaN; v15 -48.7 / NaN |
| C5 | 2999 (0.50), 1938 (0.30) | 8.8 | 128 | 6.00 | 8.9 | -5.7, 18.5 | v3 -64.1 / -77.1; v7 -56.9 / -64.4; v11 -54.0 / -55.7; v15 -50.3 / -45.2 |

Laws over the 13 keys with a motion (A0 to C5; law keys between them take one resonance):

| law (kernel in key) | width, keys | fitted RMS | leave-one-key-out RMS |
|---|---:|---:|---:|
| main resonance, octaves | 8 | 0.249 | 0.340 |
| T60, octaves | 27 | 2.257 | 2.514 |
| spread in f0, octaves | 18 | 1.011 | 1.158 |
| phantoms' total at v11 and v15, dB re the note | 3 | 1.43 | 3.42 |

| law key | resonance Hz | T60 ms | target dB re the note | level dB |
|---|---:|---:|---:|---:|
| Bb0 | 1419 | 20.9 | -19.4 | 37.4 |
| B0 | 1436 | 20.9 | -19.9 | 40.3 |
| C#1 | 1475 | 20.9 | -22.0 | 31.9 |
| D1 | 1498 | 20.9 | -24.0 | 33.1 |
| Eb1 (held out) | 1522 | 20.9 | -26.5 | 31.3 |
| E1 | 1549 | 21.0 | -28.8 | 43.2 |
| F1 | 1577 | 21.0 | -30.4 | 37.7 |
| G1 | 1640 | 21.0 | -31.6 | 39.5 |
| Ab1 | 1674 | 21.1 | -31.7 | 31.3 |
| Bb1 | 1748 | 21.1 | -32.2 | 22.8 |
| B1 | 1788 | 21.2 | -32.8 | 17.3 |
| C#2 | 1870 | 21.3 | -34.7 | 15.5 |
| D2 | 1913 | 21.3 | -36.3 | 14.5 |
| Eb2 (held out) | 1957 | 21.4 | -38.3 | 13.0 |
| E2 | 2001 | 21.4 | -40.2 | 11.8 |
| F2 | 2046 | 21.5 | -41.7 | 12.1 |
| G2 | 2140 | 21.6 | -43.4 | 13.0 |
| Ab2 | 2188 | 21.7 | -43.8 | 11.9 |
| Bb2 | 2289 | 21.8 | -44.1 | 18.0 |
| B2 | 2343 | 21.9 | -44.2 | 19.1 |
| C#3 | 2458 | 22.1 | -44.0 | 21.9 |
| D3 | 2520 | 22.2 | -44.0 | 21.7 |
| Eb3 (held out) | 2584 | 22.2 | -44.1 | 25.3 |
| E3 | 2651 | 22.3 | -44.4 | 19.7 |
| F3 | 2721 | 22.4 | -44.8 | 19.9 |
| G3 | 2867 | 22.7 | -45.8 | 13.3 |
| Ab3 | 2941 | 22.8 | -46.3 | 11.3 |
| Bb3 | 3091 | 23.0 | -47.4 | 9.6 |
| B3 | 3165 | 23.1 | -48.0 | 10.3 |
| C#4 | 3304 | 23.4 | -49.5 | 5.1 |
| D4 | 3367 | 23.6 | -50.6 | 2.6 |
| Eb4 (held out) | 3426 | 23.7 | -52.0 | -4.2 |
| E4 | 3477 | 23.9 | -53.4 | 3.6 |
| F4 | 3522 | 24.0 | -54.5 | -7.7 |
| G4 | 3589 | 24.3 | -55.1 | -0.0 |
| Ab4 | 3609 | 24.5 | -54.8 | 7.3 |
| Bb4 | 3627 | 24.9 | -53.5 | 2.3 |
| B4 | 3625 | 25.1 | -53.0 | -0.7 |

## How the strings arrive (ATTACK)

The bass (A0-B2): each string mode arrives at its group delay's share of the fundamental's delay (high partials first), the body ring with the fundamental; the board's modes take `board` of their drive over the lead-in (one raised cosine from the strike to the fundamental's arrival) and the rest as the hammer's pulse with the fundamental; the knock's noise bands start at the strike; every mode rises over `rise`. The fundamental's delay is `scale` times the wave's travel from the hammer to the bridge, `(1 - 1 / R) / (2 f0)` (R the strike ratio's law). One law for the bass, chosen on a grid (210 points) by the summed cost over the fitted bass keys' renders (the three bands' 1 ms envelopes over 70 ms from the first sound, dB RMS, plus the front: build and band leads at 2 ms per unit, the lead-in's two bands at 3 dB per unit), then the bass knock retuned to it; 2 rounds. Above B2, M3's delay, ramp and knock. Run last, on the tables as baked (knock, image, bass).

### Round 1

Chosen: scale 1.10, board 0.50, rise 1.0 ms.

Mean cost over the fitted bass keys at each value, the others at their best:

- scale: 0.8000: 13.58, 0.9000: 13.25, 1.0000: 12.62, 1.1000: 12.42, 1.2000: 12.62
- board share over the lead-in: 0.0000: 16.04, 0.1000: 14.27, 0.2000: 13.13, 0.3500: 12.62, 0.5000: 12.42, 1.0000: 14.01
- rise ms: 0.5000: 12.65, 1.0000: 12.42, 2.0000: 12.58, 3.0000: 12.47, 5.0000: 12.62, 7.0000: 13.58, 10.0000: 14.37

| key | delay ms (law) | cost, law | cost, leave this key out | own best: scale / board / rise ms | own best cost | cost, M3 onset | front cost, law |
|---|---:|---:|---:|---|---:|---:|---:|
| A0 | 17.8 | 12.63 | 14.56 | 0.9 / 0.35 / 0.5 | 11.38 | 36.54 | 6.11 |
| C1 | 15.0 | 12.05 | 16.72 | 1.1 / 1.00 / 1.0 | 11.25 | 38.61 | 6.03 |
| F#1 | 10.6 | 14.80 | 14.80 | 1.0 / 1.00 / 2.0 | 11.44 | 14.06 | 8.21 |
| A1 | 8.9 | 12.52 | 12.52 | 0.9 / 1.00 / 3.0 | 8.42 | 12.57 | 7.04 |
| C2 | 7.5 | 12.80 | 12.80 | 0.9 / 1.00 / 5.0 | 8.10 | 19.49 | 7.85 |
| F#2 | 5.3 | 11.72 | 26.55 | 1.2 / 0.20 / 3.0 | 7.50 | 29.30 | 6.71 |
| A2 | 4.4 | 10.45 | 14.25 | 1.2 / 0.20 / 3.0 | 8.69 | 17.64 | 4.94 |

Mean cost: the law 12.42, leave-one-key-out 16.03, each key's own best 9.54.


The bass knock retuned: round 1: 6.43 dB RMS (kernel 8 semitones, leave-one-key-out 2.00 dB); round 2: 6.28 dB RMS (kernel 4 semitones, leave-one-key-out 1.83 dB); round 3: 6.31 dB RMS (kernel 8 semitones, leave-one-key-out 1.87 dB); 

### Round 2

Chosen: scale 1.20, board 0.50, rise 1.0 ms.

Mean cost over the fitted bass keys at each value, the others at their best:

- scale: 0.8000: 13.70, 0.9000: 13.49, 1.0000: 13.12, 1.1000: 12.81, 1.2000: 12.79
- board share over the lead-in: 0.0000: 16.35, 0.1000: 14.69, 0.2000: 13.49, 0.3500: 13.17, 0.5000: 12.79, 1.0000: 14.64
- rise ms: 0.5000: 13.09, 1.0000: 12.79, 2.0000: 13.02, 3.0000: 13.49, 5.0000: 13.49, 7.0000: 13.70, 10.0000: 15.08

| key | delay ms (law) | cost, law | cost, leave this key out | own best: scale / board / rise ms | own best cost | cost, M3 onset | front cost, law |
|---|---:|---:|---:|---|---:|---:|---:|
| A0 | 19.4 | 12.94 | 15.33 | 1.1 / 0.35 / 1.0 | 11.57 | 36.54 | 5.89 |
| C1 | 16.3 | 18.00 | 21.04 | 1.1 / 1.00 / 2.0 | 13.50 | 38.61 | 11.04 |
| F#1 | 11.5 | 15.15 | 15.15 | 1.0 / 1.00 / 2.0 | 11.33 | 14.06 | 8.54 |
| A1 | 9.7 | 8.47 | 8.47 | 0.9 / 0.35 / 3.0 | 7.73 | 12.57 | 3.15 |
| C2 | 8.2 | 12.58 | 12.92 | 1.0 / 1.00 / 5.0 | 8.37 | 19.49 | 7.35 |
| F#2 | 5.8 | 12.10 | 27.79 | 1.2 / 0.20 / 5.0 | 8.08 | 29.30 | 7.29 |
| A2 | 4.9 | 10.28 | 10.28 | 1.2 / 0.20 / 3.0 | 8.15 | 17.64 | 4.96 |

Mean cost: the law 12.79, leave-one-key-out 15.85, each key's own best 9.82.


The bass knock retuned: round 1: 6.40 dB RMS (kernel 16 semitones, leave-one-key-out 1.80 dB); round 2: 6.50 dB RMS (kernel 16 semitones, leave-one-key-out 1.91 dB); round 3: 6.50 dB RMS (kernel 16 semitones, leave-one-key-out 1.92 dB); 


## The strings' starting phases (BASS2)

Per fitted bass take (layers 7 and 15): the strongest mode of each fitted partial, its left-channel phase at the onset, compensated by the delay (within +-30 ms) that lines the partials up best; the mean resultant length there (1: a pulse train), against the same partials at uniformly drawn phases searched the same way. Bass keys without a recording take a uniformly drawn turn per partial (`--phase off` leaves it out).

| take | partials | recording | uniform draw |
|---|---:|---:|---:|
| A0v7 | 35 | 0.42 | 0.41 |
| A0v15 | 34 | 0.48 | 0.35 |
| C1v7 | 34 | 0.63 | 0.43 |
| C1v15 | 35 | 0.55 | 0.36 |
| Gb1v7 | 40 | 0.38 | 0.36 |
| Gb1v15 | 40 | 0.40 | 0.40 |
| A1v7 | 40 | 0.39 | 0.43 |
| A1v15 | 40 | 0.40 | 0.42 |
| C2v7 | 40 | 0.41 | 0.48 |
| C2v15 | 40 | 0.42 | 0.36 |
| Gb2v7 | 39 | 0.37 | 0.45 |
| Gb2v15 | 40 | 0.41 | 0.40 |
| A2v7 | 37 | 0.49 | 0.42 |
| A2v15 | 40 | 0.42 | 0.38 |
| mean | | 0.44 | 0.40 |

## Tables

88 keys, 9526 modes in all, at most 230 on one key.
