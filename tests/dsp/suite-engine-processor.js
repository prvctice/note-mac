// Test AudioWorklet processor for the suite engine (tests/dsp/suite-engine.js):
// the desktop renderer and a stock instrument playing a script, one render
// quantum per process() call, as Node plays it. Test code: the page protocol
// is a later stage's.
import {SuiteEngine} from './suite-engine.js';

class SuiteEngineProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const {module, instrument, events, frames, seed} = options.processorOptions;
    try {
      this.engine = new SuiteEngine(new WebAssembly.Instance(module, {}), sampleRate, seed);
      this.engine.install();
      const origin = this.engine.bind(instrument);
      this.engine.script(events, origin);
      this.left = frames;
      this.port.postMessage({ready: true, id: this.engine.id(instrument)});
    } catch (error) {
      this.engine = null;
      this.port.postMessage({error: String(error && error.message || error)});
    }
  }
  process(_inputs, outputs) {
    const [l, r] = outputs[0];
    if (!this.engine || this.left <= 0) return true;
    try {
      const block = this.engine.step(l.length);
      for (let i = 0; i < l.length; i++) { l[i] = block[2 * i]; r[i] = block[2 * i + 1]; }
      this.left -= l.length;
    } catch (error) {
      this.port.postMessage({error: String(error.message || error)});
      this.engine = null;
    }
    return true;
  }
}
registerProcessor('note-suite-engine-test', SuiteEngineProcessor);
