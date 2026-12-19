// One track, no application state. Live and offline voices use the same Rust
// instrument suite and the same message boundary as the web player.
import {EngineSession, CONTROL_NAMES} from '../../src/web/engine-session.js';

export async function loadEngine(source = new URL('./engine.wasm', import.meta.url)) {
  source = await source;
  if (source instanceof WebAssembly.Module) return source;
  if (typeof source === 'string' || source instanceof URL) {
    const response = await fetch(source);
    if (!response.ok) throw Error('NOTE engine download failed (' + response.status + ')');
    source = await response.arrayBuffer();
  }
  return WebAssembly.compile(source);
}

function range(value, min, max, name) {
  if (!Number.isFinite(value) || value < min || value > max) throw RangeError(name + ' must be in ' + min + '…' + max);
  return value;
}
function pitch(value) {
  if (!Number.isInteger(value)) throw TypeError('Use a whole MIDI note number');
  return range(value, 0, 127, 'MIDI pitch');
}

const bands = ['level', 'pan', 'low', 'mid', 'high'];
function controls(instruments, send) {
  const ids = Object.freeze(instruments.map(item => item.id));
  let selected = 0;
  // Preserve the original control numbers even if a voice skips some.
  const names = instruments.map(({controls}) => Object.freeze(
    CONTROL_NAMES.map((name, index) => controls & (1 << index) ? name : null)
  ));
  function releaseAll() {
    send({type: 'pedal', down: false});
    send({type: 'releaseAll'});
  }
  return {
    instruments: ids,
    get controlNames() { return names[selected]; },
    select(id) {
      const index = ids.indexOf(id);
      if (index < 0) throw RangeError('Unknown NOTE instrument ' + id);
      releaseAll();
      send({type: 'select', track: 0, index});
      selected = index;
    },
    noteOn(key, velocity = .7) {
      send({type: 'on', key: pitch(key), velocity: range(velocity, 0, 1, 'Velocity')});
    },
    noteOff(key) { send({type: 'off', key: pitch(key)}); },
    releaseAll,
    sustain(down) { send({type: 'pedal', down: Boolean(down)}); },
    volume(value) { send({type: 'volume', value: range(value, 0, 1, 'Volume')}); },
    mix(band, value) {
      const key = bands.indexOf(band);
      if (key < 0) throw RangeError('Unknown mixer control ' + band);
      const [min, max] = key === 0 ? [-60, 6] : key === 1 ? [-1, 1] : [-12, 12];
      send({type: 'strip', strip: 0, key, value: range(value, min, max, band)});
    },
    control(index, value) {
      if (!Number.isInteger(index)) throw TypeError('Use a whole control index');
      if (!names[selected][index]) throw RangeError('No such control for ' + ids[selected]);
      send({type: 'control', n: index, value: range(value, 0, 1, 'Control')});
    }
  };
}

// Own the playback context, so close() also stops the worklet's rendering thread.
// Invoke from a user action. No context, device, or microphone is opened on import.
export async function createPlayer({
  engine, worklet = new URL('./worklet.js', import.meta.url), instrument = 'note-overtone',
  volume = .8, onError = console.error
} = {}) {
  if (typeof AudioContext === 'undefined' || typeof AudioWorkletNode === 'undefined') {
    throw Error('Web Audio needs a current browser on localhost or HTTPS.');
  }
  const context = new AudioContext({latencyHint: 'interactive'});
  let node, closed = false, timeout;
  async function close() {
    if (closed) return;
    closed = true;
    if (node) {
      node.onprocessorerror = null;
      node.port.close();
      node.disconnect();
    }
    await context.close();
  }
  try {
    const [, module] = await Promise.all([context.resume(), loadEngine(engine), context.audioWorklet.addModule(worklet)]);
    node = new AudioWorkletNode(context, 'note-engine', {
      numberOfInputs: 0, outputChannelCount: [2], processorOptions: {module}
    });
    const ready = await new Promise((resolve, reject) => {
      let started = false;
      function fail(error) {
        if (closed) return;
        if (!started) reject(error);
        else { void close(); onError(error); }
      }
      timeout = setTimeout(() => fail(Error('The NOTE worklet did not start')), 15000);
      node.onprocessorerror = () => fail(Error('The NOTE processor stopped'));
      node.port.onmessage = ({data}) => {
        if (data.type === 'ready') { started = true; resolve(data); }
        if (data.type === 'error') fail(Error(data.error));
        if (data.type === 'state' && data.refused > 0) fail(Error('The engine refused a command'));
      };
      node.connect(context.destination);
    });
    const player = controls(ready.instruments, msg => {
      if (closed) throw Error('Player closed');
      node.port.postMessage(msg);
    });
    player.select(instrument);
    player.volume(volume);
    return Object.assign(player, {context, output: node, close});
  } catch (error) {
    await close();
    throw error;
  } finally { clearTimeout(timeout); }
}

// Offline PCM in a browser or Node. Each render advances this voice's clock.
// Keep one renderer per continuous performance, then free it with close().
export async function createRenderer({engine, instrument = 'note-overtone', sampleRate = 48000, volume = 1} = {}) {
  if (![44100, 48000].includes(sampleRate)) throw RangeError('Use 44100 or 48000 Hz');
  const module = await loadEngine(engine);
  const session = new EngineSession(await WebAssembly.instantiate(module), sampleRate);
  let closed = false;
  function close() {
    if (!closed) session.free();
    closed = true;
  }
  const player = controls(session.instruments, msg => {
    if (closed) throw Error('Renderer closed');
    if (!session.apply(msg)) throw Error('NOTE refused ' + msg.type);
  });
  function render(frames) {
    if (closed) throw Error('Renderer closed');
    if (!Number.isInteger(frames)) throw TypeError('Use a whole frame count');
    range(frames, 1, sampleRate * 60, 'Frames');
    const left = new Float32Array(frames), right = new Float32Array(frames);
    for (let i = 0; i < frames; i += 128) {
      const end = Math.min(frames, i + 128);
      if (session.render(left.subarray(i, end), right.subarray(i, end))) throw Error('NOTE render failed');
    }
    return {left, right, sampleRate};
  }
  try {
    player.select(instrument);
    player.volume(volume);
    // Bind stock plans before accepting the very first live key.
    render(8192);
    return Object.assign(player, {sampleRate, render, close});
  } catch (error) { close(); throw error; }
}
