// The production AudioWorklet processor of the web page (docs/web/WEB-HOST.md): one web session of the desktop engine
// (engine-session.js) in this worklet's own WebAssembly instance, driven by messages on its port, one render quantum per
// process() call. No SharedArrayBuffer and no cross-origin isolation: the compiled module arrives in
// processorOptions (a WebAssembly.Module is structured-cloneable), messages arrive on the port, state goes back on it.
//
// processorOptions: {module, seed, reportEvery?, relief? (default true), clock? (measuring)}. The session joins the context's clock at the frame the processor is
// built (`currentFrame`), so a message's `at` is a context frame.
// Port in: the session's messages (engine-session.js), plus {type:'report'} (state now).
// Port out: {type:'ready', instruments, kits, block, frame, latency} once built; {type:'hits', hits} when drum hits sounded; {type:'captures', captures} when the player's
// messages pressed or let go keys (for recording); {type:'state', state, refused, pending, latency, relief, service} every
// `reportEvery` quanta (default 16: about 23 times a second at 48 kHz) and on request; {type:'error', error} when
// the session cannot be built, the renderer faults, or the engine's housekeeping (`service`) failed SERVICE_RETRIES
// quanta in a row (it then outputs silence). A single failed service is retried (service-health.js), not a fault.
//
// Overload relief (the web's only; relief.js, docs/web/WEB-SPEED.md): the processor times its own work (Date.now()
// around each quantum's render and the Sound square's preparation, the only clock an AudioWorklet scope has: millisecond steps, but their difference is unbiased,
// and relief's mean over about 32 quanta is good to a few hundredths of a millisecond; not read with relief off) and relief shortens ringing tails in a fixed order (the song's on other
// tracks first, the player's own last; never a key the player or the pedal holds) while the engine cannot keep up.
// What it did is in each state message (relief: {phase, engaged, shed, load, level}; phase 'clear', 'strained' (the
// picture gives way first) or 'relieving' (voices are shed too, once the strain lasted relief.js GRACE_SECONDS).
//
// On the audio thread: process() applies the due messages, pulls one quantum and services (the engine's ordinary
// per-block work: answered plans, ended voices, timers). What allocates where is measured natively in
// rust/web-session/tests/allocations.rs: a pull never allocates; a service only when a voice ends (one small
// allocation) or after a Sound square choice; the heavy work (the first Sound square move builds and prepares the
// track's chain) happens in a message, and is the one known long call (docs/web/WEB-HOST.md, "The audio thread").
// The processor's own JavaScript makes nothing per quantum: the state, hits and captures messages are objects and
// arrays it keeps and refills (postMessage copies them as they are when posted), and applied messages leave the queue
// in place (WEB-SPEED.md, "Nothing allocated on the audio thread").
import {EngineSession} from './engine-session.js';
import {createRelief, relieve} from './relief.js';
import {createServiceHealth, serviceStep, SERVICE_FAILED, SERVICE_RETRIES} from './service-health.js';

/** The processor's phases and the ones each may become (NoteEngineProcessor.phase). */
const NEXT = {building: ['binding', 'faulted'], binding: ['ready', 'faulted'], ready: ['faulted'], faulted: []};
/** The longest a plan still waiting (-1) holds the keys, in seconds (rust/web-session `BIND_WAIT_SECONDS`): a plan
    pending for a bus that never frees must not hold every key for good. */
const BIND_WAIT_SECONDS = 10;
/** Quanta of timings kept while measuring (about 21 s at 48 kHz). */
const TIMES = 8192;

class NoteEngineProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const {module, seed = 0x5eed, reportEvery = 16, clock = null, relief = true} = options.processorOptions || {};
    this.relief = relief ? createRelief(sampleRate) : null;
    this.queue = [];
    // The messages it posts, kept and refilled (above).
    this.stateMessage = {type: 'state', state: [], refused: 0, pending: 0, latency: 0, relief: null, service: null};
    /** The engine's housekeeping health (service-health.js, B10): a failed service is retried, not a fault. */
    this.service = createServiceHealth();
    this.reliefState = {phase: 'clear', engaged: 0, shed: 0, load: 0, level: 0};
    this.hitsMessage = {type: 'hits', hits: []};
    this.capturesMessage = {type: 'captures', captures: []};
    this.hitPool = [];
    this.capturePool = [];
    this.reportEvery = reportEvery;
    this.quanta = 0;
    this.peakLoad = 0;
    this.session = null;
    /** The processor's phase (docs/architecture.md, "State and phases"), changed only by `enter`: 'building' (the
        constructor), 'binding' (built: the instruments' plans are answered in the first quanta, and a key waits while
        one is still waiting), 'ready' (none waits: every key applies at once), 'faulted' (the session could not be built,
        or its render faulted: silence; the error was posted once and nothing sent to it is kept). */
    this.phase = 'building';
    // Measuring (tests/web/engine-stress.mjs only): `clock`, a SharedArrayBuffer whose first float64 another thread keeps
    // at performance.now() (an AudioWorklet scope has no clock of its own). Each quantum's start and cost (ms) go into a
    // ring made here, so measuring allocates nothing on the audio thread; {type:'times'} posts them and empties it.
    this.clock = clock ? new Float64Array(clock) : null;
    if (this.clock) { this.times = new Float64Array(2 * TIMES); this.timed = 0; }
    this.port.onmessage = event => {
      const m = event.data;
      if (m && m.type === 'report') { this.report(); return; }
      if (m && m.type === 'times') { this.postTimes(); return; }
      if (m && typeof m.type === 'string' && this.phase !== 'faulted') this.queue.push(m);
    };
    try {
      this.session = new EngineSession(new WebAssembly.Instance(module, {}), sampleRate, currentFrame, seed);
      this.enter('binding');
      this.bindBy = currentFrame + Math.round(sampleRate * BIND_WAIT_SECONDS);
      this.port.postMessage({type: 'ready', instruments: this.session.instruments, kits: this.session.kits, block: this.session.block, frame: this.session.frame(), latency: this.session.latency()});
    } catch (error) {
      this.fault(String(error && error.message || error));
    }
  }
  enter(phase) {
    if (!NEXT[this.phase].includes(phase)) throw Error('engine processor: ' + this.phase + ' cannot become ' + phase);
    this.phase = phase;
  }
  /** Faulted: the error posted once, the session gone, the queue emptied in place. */
  fault(error) {
    this.enter('faulted');
    this.session = null;
    this.queue.length = 0;
    this.port.postMessage({type: 'error', error});
  }
  /** Whether keys may apply: ready, or binding with no instrument still waiting (-1: no answer yet, or a plan pending
      for a free bus). An instrument the engine reports not bound for good (-2: refused, removed) does not hold the
      queue: its own keys are refused by the engine, everything else plays. Past BIND_WAIT_SECONDS nothing holds it. */
  bound() {
    if (this.phase === 'binding' && this.session.instruments.every((_, i) => this.session.bound(i) !== -1) || this.phase === 'binding' && currentFrame >= this.bindBy) this.enter('ready');
    return this.phase === 'ready';
  }
  report() {
    const r = this.relief, s = this.session;
    if (!s) return;
    const m = this.stateMessage;
    s.stateInto(m.state);
    m.engineBytes = s.x?.memory.buffer.byteLength;
    m.reportEvery = this.reportEvery;
    m.peakLoad = this.peakLoad;
    m.refused = s.refused; m.pending = this.queue.length; m.latency = s.latency(); m.service = this.service;
    if (r) {
      const q = m.relief = this.reliefState;
      q.phase = r.phase; q.engaged = r.engaged; q.shed = r.shed; q.load = r.load; q.level = r.level;
    }
    this.port.postMessage(m);
  }
  postTimes() {
    const n = Math.min(this.timed || 0, TIMES), first = (this.timed || 0) - n, times = new Float64Array(2 * n);
    for (let k = 0; k < n; k++) { const i = ((first + k) % TIMES) * 2; times[2 * k] = this.times[i]; times[2 * k + 1] = this.times[i + 1]; }
    this.port.postMessage({type: 'times', times, lost: first}, [times.buffer]);
    this.timed = 0;
  }
  process(_inputs, outputs) {
    const t0 = this.clock ? this.clock[0] : 0, d0 = this.relief ? Date.now() : 0;
    this.render(outputs);
    if (this.relief && this.session) {
      this.prepareAhead();
      // The quantum's whole time, the square's preparation included: relief's mean sees what this thread did.
      relieve(this.relief, this.session, Date.now() - d0, this.quanta);
      // Load can peak and clear between the 16-block reports.
      if (this.relief.load > this.peakLoad) this.peakLoad = this.relief.load;
    }
    if (this.clock) { const i = (this.timed++ % TIMES) * 2; this.times[i] = t0; this.times[i + 1] = this.clock[0] - t0; }
    return true;
  }
  /** Room to spare (the audio clear and under 40 % of the quantum on average, the preparation's own cost counted in that
      mean): the Sound square's next first move is made ready a step at a time even while notes sound
      (WebSession::prepare_step; the session itself only does it when all is quiet; it prepares only for an instrument
      whose square the page shows). */
  prepareAhead() {
    const r = this.relief;
    if (r.phase === 'clear' && r.load < 0.4 * r.budget && this.quanta % 4 === 2) this.session.prepare();
  }
  render(outputs) {
    const out = outputs[0], left = out[0], right = out[1] || out[0];
    const s = this.session;
    if (!s) return true;
    // Due messages, in arrival order: one with an `at` still ahead holds the ones behind it.
    let n = 0;
    while (n < this.queue.length) {
      const m = this.queue[n];
      if (m.at !== undefined && m.at > currentFrame) break;
      // A key pressed before the instruments have bound (the context's first quanta, just after the gesture that
      // started it) waits for them rather than being refused.
      if (m.type === 'on' && !this.bound()) break;
      s.apply(m);
      n++;
    }
    if (n) {
      // Off the queue in place (a splice would return the taken ones in a new array).
      const q = this.queue;
      for (let i = n; i < q.length; i++) q[i - n] = q[i];
      q.length -= n;
      // The player's presses and releases the messages made: to the page at once, for recording.
      if (s.capturesInto(this.capturesMessage.captures, this.capturePool)) this.port.postMessage(this.capturesMessage);
    }
    const code = s.render(left, right, left.length);
    if (code === SERVICE_FAILED) {
      // The block rendered; the housekeeping after it failed: the next quanta try again, and only a run of failures
      // gives up (service-health.js).
      if (serviceStep(this.service, false) === 'gaveUp') {
        this.fault('the engine stopped: its housekeeping failed ' + SERVICE_RETRIES + ' times in a row');
        left.fill(0); if (right !== left) right.fill(0);
        return true;
      }
    } else if (code) {
      // The renderer itself faulted: final.
      this.fault('the engine stopped (' + code + ')');
      left.fill(0); if (right !== left) right.fill(0);
      return true;
    } else serviceStep(this.service, true);
    // The drum hits that sounded (their moment came in the messages or the service): to the page at once, for the pads,
    // the steps and the scene.
    if (s.hitsInto(this.hitsMessage.hits, this.hitPool)) this.port.postMessage(this.hitsMessage);
    if (++this.quanta % this.reportEvery === 0) this.report();
    return true;
  }
}
registerProcessor('note-engine', NoteEngineProcessor);
