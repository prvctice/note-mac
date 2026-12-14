# Web playback on slower devices

The web host keeps the device's preferred sample rate through 48 kHz. Above that it requests an interactive 48 kHz context before loading the worklet. If the request fails or the browser ignores the rate, NOTE keeps the original context. It closes the unused context. Open with `?rate=native` to compare the same device without the cap. Switching rates requires a fresh page. Save edits first.

The governor starts reducing the picture after roughly a quarter second of sustained audio load at 70% or higher and the next frame assessment. The warning clears below 60%. The worklet still controls overload relief at 90% and protects held notes and sustain. These numbers describe the moving average of the time spent rendering a block divided by the time the block represents. They do not measure total system CPU.

Under **NOTE → Help → Playing → Audio performance**, Performance mode caps automatic scene resolution at 70% in this tab. An existing lower scale wins. Turning it off restores the automatic governor. A fixed quality override retains its setting. Living Garden has its own pixel ratio and keeps its 0.65 floor. Neither switch alters an instrument or the saved song.

## Reading the audio report

Play until the problem occurs, then choose **Copy audio report** in Help. It takes a snapshot for the clipboard. If clipboard access fails, Help selects the text for manual copying. No report goes to a server.

- A high count of late MIDI key events means the handler began at least 10 ms after the browser event timestamp. This omits any time spent inside the controller before the event. It does not measure key-to-speaker time.
- High peak average load plus shortened voices points to rendering pressure. A short spike can occur between the worklet's periodic reports. The engine retains the largest running average.
- Browser base and output latency are estimates reported by the audio context. Unknown means the browser supplied no figure. Mixer delay describes the engine path. Instrument attack and hardware latency can add time.
- Engine memory is the size of the audio WebAssembly instance's linear memory. Graphics, video, the interface, browser heap and other processes are outside that figure.
- Counters cover this page session. Compare the same passage with the same instrument, sustain, tracks, scene, audio output and window size. On a physical keyboard, compare a wired output with the original route. Check a short recording against playback and watch for missing releases.

## Local checks

Run from the web checkout after building the web assets.

```sh
node tests/web-performance.mjs
node tests/web-engine-processor.mjs
node tests/web-audio-strain.mjs
NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs tests/picture-governor.cjs
node tests/web/midi-performance.mjs
```

The last test accepts a specific web engine WASM file as its first argument. It drives the real host and processor in process with a simulated MIDI port and clock. Forty six-key chords deliver 240 presses and 240 key-ups. The pedal lifts once every four chords. Repeated pitches under the pedal retrigger, so those 240 physical releases produce 222 distinct final pitch releases. The test checks the counts separately, the audio signal, queue, refusals and engine memory. Browser scheduling and audible output still need a physical run.
