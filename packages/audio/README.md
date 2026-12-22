# NOTE Audio

The NOTE Audio JavaScript module lets you use NOTE’s audio engine in your own projects. It gives you one playable track with fifteen stock instruments, sustain, volume, pan and three-band EQ. The engine runs in WebAssembly for both live playback through an AudioWorklet and offline rendering. Studio Piano (`note-overtone`) is the default. Select `note-piano` to play the original Piano.

The piano is synthesized. You don't need separate samples, a NOTE project, external hardware or microphone access.

## Play in the browser

Copy the built `audio/` directory intact. Serve this HTML next to the audio folder on localhost or HTTPS. Start the player from a user gesture.
Keep it open across notes and close it when the instrument leaves the page.

```html
<button id="play">Play C</button>
<script type="module">
  import {createPlayer} from './audio/index.js'
  let player
  const play = document.querySelector('#play')
  play.onclick = async () => {
    play.disabled = true
    try {
      player ??= await createPlayer({instrument: 'note-overtone', volume: .7})
      player.noteOn(60, .8)
      setTimeout(() => player.noteOff(60), 600)
    } finally {
      setTimeout(() => { play.disabled = false }, 650)
    }
  }
  window.addEventListener('pagehide', () => { player?.close(); player = null })
</script>
```

By default `engine.wasm` and `worklet.js` are resolved beside `index.js`. For a bundler or CDN, pass
`{engine: '/audio/engine.wasm', worklet: '/audio/worklet.js'}`. Serve the worklet as JavaScript.
The returned `output` node connects to `context.destination`. To add your own effects,
disconnect it and route it through nodes in that same context. Startup errors reject the promise.
The optional `onError(error)` handles a fatal processor error after startup. Recreate the player to recover.

## Render in Node

Save this as `render.mjs` beside the audio directory. Run `node render.mjs`.
The two channels are floating-point PCM, ready for analysis or a file encoder.

```js
import {readFile} from 'node:fs/promises'
import {createRenderer} from './audio/index.js'
const engine = await readFile(new URL('./audio/engine.wasm', import.meta.url))
const synth = await createRenderer({engine, instrument: 'note-organ', sampleRate: 48000})
try {
  synth.mix('low', 2)
  synth.noteOn(60)
  const {left, right} = synth.render(48000)
  synth.noteOff(60)
  const tail = synth.render(24000)
  console.log(left.length, right.length, tail.sampleRate)
} finally {
  synth.close()
}
```

Use 44100 or 48000 Hz. Each call advances the clock by the requested number of frames, up to 60 seconds per call.
Render additional frames for release tails. For many sessions, compile once with `await loadEngine(bytes)`
and pass the resulting module as `engine`.

## Shared controls

| Call | Range or behavior |
| --- | --- |
| `select(id)` | Choose from `instruments`, an array of stock IDs. Selection releases held notes and sustain. |
| `noteOn(key, velocity = .7)`, `noteOff(key)` | Whole MIDI keys 0–127, velocity 0–1 |
| `sustain(true)`, `sustain(false)` | Pedal down and up |
| `volume(value)` | Master volume 0–1, default .8 live or 1 offline |
| `mix(name, value)` | `level` −60 to +6 dB, `pan` −1 to 1, `low`, `mid` or `high` −12 to +12 dB |
| `control(index, value)` | 0–1 for an instrument macro at index 0–4. Check `controlNames` for available indices. |
| `releaseAll()` | Lift the pedal and release every note |
| `close()` | Free the session. Await the promise for a live player. |

Keep the matching NOTE source and notices with the built engine when sharing it. The source build command is
`npm run build:parts -- --audio` after installing the toolkit build dependencies and Rust WebAssembly target.
