# How close is NOTE on the web to the desktop app?

Opening NOTE, seeing a key respond and rendering a song have different bottlenecks. Each comparison below measures one of them, on an Apple M4 Pro.

## Opening the instrument

The Play page starts the host as soon as its script runs, so the catalog, engine, interface core and audio worklet script download together, and the interface and song controller share one core compilation. Audio and MIDI permission still follow a user gesture. The comparison below is with a build whose interface loaded before it asked for the audio engine.

| From navigation | Audio requested after the interface, median | Audio started early, median |
| --- | ---: | ---: |
| First contentful paint | 0.278 s | 0.276 s |
| Browser starts the engine download | 1.786 s | 0.452 s |
| Audio host ready | 2.450 s | 1.190 s |
| First piano note produced with the interface visible and ready | **2.477 s** | **1.284 s** |

Eight cold Chrome 158 profiles alternated between the two policies in ABBAABBA order against the same public CDN, with the two startup scripts substituted inside the browser in both arms. Every run pressed a real browser key and detected signal at the audio tap before the muted monitor. Each WebAssembly file downloaded once. The first-note ranges were 2.047–3.313 seconds and 1.249–1.370 seconds. With a gesture required, both audio contexts started suspended and silent, and both sounded on the first key.

Preloading the app entry module as well was rejected: it arrived earlier, but the modules that follow still waited, and first-note medians over ten cold visits (1.332 s and 1.282 s) overlapped.

## Playing keys and drums

The in-page web host wakes the interface when a key or drum-light event arrives, delivering all the edges for that input together, rather than holding them for a 25 ms poll. A quiet page still receives its regular clock and health updates. Keyboard feedback in Chromium, measured from a trusted keydown to the piano key's pressed state in the DOM, was **0.6 ms median** and **0.7 ms at the 95th percentile**, against 18.0 ms and 27.7 ms with the poll (24 presses each, same warm page). Ten fast four-key chords delivered all 40 presses and 40 releases with no dropped events.

These numbers end at the DOM state change. Screen scanout, keyboard hardware and speaker latency are outside the measurement. The automated check is `node tests/perf/key-light.mjs`.

Constellation (with the drum panel open and closed) and Galaxy each sustained 60 fps during drum playback in muted headless Chromium at 1440 × 900 and device pixel ratio 1, with a 95th-percentile frame interval of 16.7–16.8 ms. This covers the two named scenes on this Mac.

## Audio rendering

The shared oscillator reuses identical sine wavetable bands over the range where their output is identical, which removes repeated work for each ringing voice. In real Chrome AudioWorklet runs, the same chords produced the same peak voice counts with automatic voice shedding disabled. Each render block is 128 frames at 48 kHz, a budget of 2.67 ms.

| Instrument | Peak voices | Median time per block, without → with reuse | 99th percentile, without → with |
| --- | ---: | ---: | ---: |
| Electric piano | 56 | 2.37 → 2.19 ms | 2.90 → 2.67 ms |
| Phase 77 | 41 | 2.16 → 2.00 ms | 2.57 → 2.40 ms |

Electric piano exceeded the individual block budget 359 times in 6,758 blocks without the reuse and 66 times in 6,756 blocks with it. Chrome grouped blocks for delivery to its output device, and both builds met every grouped callback deadline. Across ten stock instruments, 100 seeded stereo render comparisons matched sample for sample, including pedal, dense chords, moved controls and the Sound square.

Removing redundant interpolation at very low frequencies was also tried. All 6.6 million comparison samples matched, but the ten instrument trials moved by less than 1%, so it is not used.

## The remaining desktop advantage

The same two arrangements ran in the native callback harness and in the WebAssembly engine, all at 48 kHz with 128-frame blocks. The native callback and seven helpers joined a macOS audio workgroup. The WebAssembly throughput harness ran the web renderer on one thread in Node 22, with voice shedding off to keep the musical load fixed. Each cell is the average of two run medians. No effects racks were loaded.

| Arrangement | Native multicore | WebAssembly without wavetable reuse | WebAssembly | Time available |
| --- | ---: | ---: | ---: | ---: |
| Electric Piano, Strings, Bass, Analog Synth and drums at 100 BPM | 0.39 ms | 1.53 ms | 1.47 ms | 2.67 ms |
| Four Waves tracks playing six-note chords each beat, 72 peak voices | 0.75 ms | 3.16 ms | 2.97 ms | 2.67 ms |

The band stayed inside budget in every measured block on all three. The dense Waves song missed the individual block budget in 91% of WebAssembly pulls with relief disabled, while the native runs met every deadline. On the website, relief can shorten voices under pressure.

The same band and drum pattern also ran inside the production AudioWorklet in Chrome, with a median of 1.40 ms, a 99th percentile of 1.68 ms and a worst block of 1.88 ms. All 9,000 blocks met the 2.67 ms budget, with 47 drum hits, 40–41 voices and no refused events or voices shed.

Key onset inside the engine is much closer. The web piano's middle C first registered at 17.65 ms. With the desktop's live 128-frame scheduling lead substituted for the offline test lead, the corresponding desktop value was 16.29 ms. The Bass results were 17.44 ms on web and 20.10 ms on desktop. These begin when the engine accepts the key. Hardware-to-speaker and screen latency were not measured.

## Why the web does not render in a worker

A separate worker rendering the NOTE engine into a shared stereo buffer, read by a Chrome AudioWorklet without blocking, was tested on an isolated local origin, following the browser's documented [worker-and-audio-thread design](https://developer.chrome.com/blog/audio-worklet-design-pattern/). With one 128-frame block of lead (2.67 ms), the worker's result was unavailable on 1,688 of 3,375 reads in each active run of 16 Electric piano keys, and in the idle control runs too: Chrome requests blocks in pairs. Two blocks (5.33 ms) covered every measured read. A full-engine worker pipeline would spend that buffering time on live keys too, so the live rendering path is unchanged. Rendering already scheduled backing parts ahead on workers, keeping the armed instrument in the audio callback, has not been built; it would need to preserve timing across transport changes, sustain, track arming and the final mix.

## Checking a packaged build

Build the Play release with the public base path, run the release verifier and serve it locally. See the [release procedure](../../RELEASE.md).

```sh
node scripts/serve-play.mjs dist/play/site --base=/note/ --port=4183 --root-page
```
