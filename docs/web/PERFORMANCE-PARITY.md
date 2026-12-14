# How close is NOTE on the web to the desktop app?

Measured November 25, 2026, on an Apple M4 Pro. Opening NOTE, seeing a key respond and rendering a song have different bottlenecks. Each comparison below measures one of them.

## Opening the instrument

On the public Play release `79d8b26b4a3df77d`, the interface loaded before it asked for the audio engine. For the candidate, the Play page starts the host as soon as its script runs. The catalog, engine, interface core and audio worklet script can all download together. The interface and song controller share one core compilation. Audio and MIDI permission still follow a user gesture.

| From navigation | Public release, median | With earlier audio startup, median |
| --- | ---: | ---: |
| First contentful paint | 0.278 s | 0.276 s |
| Browser starts the engine download | 1.786 s | 0.452 s |
| Audio host ready | 2.450 s | 1.190 s |
| First piano note produced with the interface visible and ready | **2.477 s** | **1.284 s** |

Eight cold Chrome 158 profiles alternated between policies in ABBAABBA order against the same public CDN. The test substituted the two startup scripts inside the browser in both arms. Every run pressed a real browser key and detected signal at the audio tap before the muted monitor. Each WebAssembly file downloaded once. The first-note ranges were 2.047–3.313 seconds and 1.249–1.370 seconds. A separate pair with a gesture required started with both audio contexts suspended and silent. Both sounded on the first key.

An additional ten cold visits tested preloading the app entry module. It arrived earlier, but the following modules still waited. First-note medians were 1.332 s and 1.282 s, with overlapping results. The candidate uses the audio startup change alone.

## Playing keys and drums

The in-page web host used to hold key and drum-light events for a 25 ms poll. It now wakes the interface when an event arrives, delivering all the edges for that input together. A quiet page still receives its regular clock and health updates. Keyboard feedback in Chromium, measured from a trusted keydown to the piano key's pressed state in the DOM, improved from **18.0 to 0.6 ms median** and **27.7 to 0.7 ms at the 95th percentile**. The same warm page ran both policies in ABBA order with 24 presses each. Ten fast four-key chords delivered all 40 presses and 40 releases, with zero dropped events.

These numbers end at the DOM state change. Screen scanout, keyboard hardware and speaker latency are outside that measurement. The automated check is `node tests/perf/key-light.mjs`.

Two scenes also ran at full resolution during drum playback in muted headless Chromium at 1440 × 900 and device pixel ratio 1. Constellation with the drum panel open and closed and Galaxy each sustained 60 fps over three seconds per condition. The 95th-percentile frame interval was 16.7–16.8 ms. This sample covered the two named scenes on this Mac.

## Audio rendering

The shared oscillator now reuses identical sine wavetable bands over the range where their output is identical. This removes repeated work for each ringing voice. In four alternating real Chrome AudioWorklet runs, the same chords produced the same peak voice counts with automatic voice shedding disabled. Each render block contained 128 frames at 48 kHz, a budget of 2.67 ms.

| Instrument | Peak voices | Median time per block, before → after | 99th percentile, before → after |
| --- | ---: | ---: | ---: |
| Electric piano | 56 | 2.37 → 2.19 ms | 2.90 → 2.67 ms |
| Phase 77 | 41 | 2.16 → 2.00 ms | 2.57 → 2.40 ms |

Electric piano exceeded the individual block budget 359 times in 6,758 blocks before and 66 times in 6,756 blocks after. Chrome grouped blocks for delivery to its output device. Both builds met every grouped callback deadline in this test. Across all ten stock instruments, 100 seeded stereo render comparisons matched sample for sample, including pedal, dense chords, moved controls and the Sound square.

## The remaining desktop advantage

The same two arrangements ran in the current native callback harness and in the public and candidate WebAssembly engines. All ran at 48 kHz with 128-frame blocks. The native callback and seven helpers joined a macOS audio workgroup. The WebAssembly throughput harness ran the web renderer on one thread in Node 22, with voice shedding off to keep the musical load fixed. Each cell is the average of two run medians. No effects racks were loaded.

| Arrangement | Native multicore | Public WebAssembly | Candidate WebAssembly | Time available |
| --- | ---: | ---: | ---: | ---: |
| Electric Piano, Strings, Bass, Analog Synth and drums at 100 BPM | 0.39 ms | 1.53 ms | 1.47 ms | 2.67 ms |
| Four Waves tracks playing six-note chords each beat, 72 peak voices | 0.75 ms | 3.16 ms | 2.97 ms | 2.67 ms |

The normal band stayed inside budget in every measured block on all three engines. The dense Waves song missed the individual block budget in 91% of candidate WebAssembly pulls with relief disabled. The native runs met every deadline. On the actual website automatic relief can shorten voices under pressure. These fixed-load numbers quantify the remaining headroom gap.

The same band and drum pattern also ran inside the production AudioWorklet in Chrome. Its median was 1.43 ms on the public build and 1.40 ms on the candidate. The candidate's 99th percentile was 1.68 ms, with a worst block of 1.88 ms. Every one of the 9,000 candidate blocks and 9,001 public blocks met the 2.67 ms budget. Each run registered 47 drum hits, reached 40–41 voices and completed without refused events or voices shed. This is a workload the web version already plays comfortably on the test Mac.

Key onset inside the engine is much closer. The candidate web piano's middle C first registered at 17.65 ms, identical to the public version. With the desktop's live 128-frame scheduling lead substituted for the offline test lead, its corresponding value was 16.29 ms. The Bass results were 17.44 ms on web and 20.10 ms on desktop. These begin when the engine accepts the key. Hardware-to-speaker and screen latency still need a physical measurement.

## Would a browser worker help?

I tested a separate worker rendering the existing NOTE engine into a shared stereo buffer, with a real Chrome AudioWorklet consuming it without blocking. The test ran on an isolated local origin and left the public site's headers alone. The two active runs played 16 Electric Piano keys, periodically restruck. The two control runs kept the same engine idle. This follows the browser's documented worker-and-audio-thread design. [Chrome AudioWorklet design patterns](https://developer.chrome.com/blog/audio-worklet-design-pattern/)

With one 128-frame block of lead (2.67 ms), the worker's result was unavailable on 1,688 of 3,375 reads in **each** run, even when idle. Chrome was requesting blocks in pairs. Two blocks (5.33 ms) covered every measured read on this Mac. A full-engine worker pipeline like this would spend that buffering time on live keys too. The more promising follow-up is to render **already scheduled backing parts** ahead on workers and keep the armed instrument in the audio callback. It would need to preserve timing across transport changes, sustain, track arming and the final mix, and to be tested on slower devices before shipping. The preview keeps the existing live rendering path.

A separate experiment removed redundant interpolation at very low frequencies. All 6.6 million comparison samples matched, but the ten stock-instrument trials moved by less than 1% and the band stayed at 1.47 ms. The candidate omits that change.

## Local preview and reproduction

Local Play release `34c13eb45847ad4b` uses the same `/note/` base path as the public site. The release verifier checked all 509 files, their hashes and runtime references. The full quick check passed, including 152 reference sound renders. I also repeated the 100 stereo render comparisons against the packaged engine. A private Chrome run played a piano key and a drum groove under the release's security headers, then opened a fresh tab and played piano with the origin disconnected.

A fresh native macOS WebKit view reached the ready interface with its audio context suspended. Its first trusted A key unlocked sound, produced a 0.0792 linear peak at the muted monitor's input and lit the matching key. Key-up cleared the light. All ten stock instruments bound, with no errors or recovery screen. From the `ui-build` checkout, this command serves the packaged site on this Mac.

```sh
node scripts/serve-play.mjs artifacts/web-parity-2026-11-25/play/site --base=/note/ --port=4183 --root-page
```

The browser measurements, native callback logs and worker experiment are in the local results folder. The native reference and the WebAssembly harness use the `band` and `band:band` fixtures respectively. The Chrome comparison reuses that song's 336 notes and its kick, hi-hat and snare pattern.
