// The recording modules main.js wires (src/record/recorder.ts, takes.ts, take-log.ts; their emitted .js) on stand-ins:
// an audio context with the two taps, a MediaRecorder, the PCM recorder worklet, the app's real scene table on the real
// scene host (tests/lib/scene-table.cjs: every entry, Galaxy's and Pool's included, with stand-in scenes) and a fake
// DOM. Nothing sounds; timers are manual.
//
//   const r = require('./lib/recording-rig.cjs')();
//   await r.recording.start('audio');        // r.recorders.at(-1) is the MediaRecorder it made
//   r.recording.stop(); await r.finished();  // the take is r.shelf.takes[0]
//   r.ground = 'signal'; r.scenes.sync();     // the scene on screen (r.scenes is the real scene host)
//   r.ground = 'pool'; r.scenes.sync(); await r.settle(); r.poolReady();   // Pool loads, then its meshes are in
//
// Options: rate (48000), library (a NoteLibrary stand-in; default one that saves at once), film (MediaRecorder
// supports film, default true), pcm ('answer' | 'silent': whether the worklet answers stop), resume (a Promise the
// context's resume() returns).
const {createRecorder, RECORD_MAX_BYTES, SHELF_MAX_BYTES, requiredBytes} = require('../../src/record/recorder.js');
const {createTakeShelf} = require('../../src/record/takes.js');
const {createTakeLog} = require('../../src/record/take-log.js');
const fakeDom = require('./fake-dom.cjs');
const sceneTable = require('./scene-table.cjs');
const Transport = require('../../src/audio/audio-transport.js');

const tick = () => new Promise(r => setImmediate(r));

function recordingRig({rate = 48000, library = null, film = true, pcm = 'answer', resume = null} = {}) {
  const dom = fakeDom(), {document} = dom;
  // Manual timers: run(ms) fires what is due.
  let now = 0, nextId = 0;
  const timers = new Map();
  const clock = {
    setTimeout(fn, ms) { const id = ++nextId; timers.set(id, {fn, at: now + ms}); return id; },
    clearTimeout(id) { timers.delete(id); },
  };
  const run = ms => { now += ms; for (const [id, t] of [...timers]) if (t.at <= now) { timers.delete(id); t.fn(); } };
  const node = name => ({name, connected: new Set(), connect(t) { this.connected.add(t); return t; }, disconnect(t) { if (t === undefined) this.connected.clear(); else this.connected.delete(t); }});
  const statuses = [], sessions = [], events = [], stoppedTracks = [];
  const track = kind => ({kind, stopped: false, stop() { this.stopped = true; stoppedTracks.push(this); }});
  const stream = tracks => ({tracks, getTracks() { return this.tracks; }, getVideoTracks() { return this.tracks.filter(t => t.kind === 'video'); }, addTrack(t) { this.tracks.push(t); }});
  const ctx = {sampleRate: rate, currentTime: 1, state: 'running', destination: node('destination'),
    resume: () => resume || Promise.resolve(), audioWorklet: {addModule: async () => {}},
    createMediaStreamDestination() { const d = node('stream-destination'); d.stream = stream([track('audio')]); return d; }};
  const audio = {ctx, preMaster: node('preMaster'), recordingInput: node('recordingInput'), ensure() {}, status(t) { statuses.push(t); }};

  // MediaRecorder: stop() fires onstop on the next turn, as the browser does.
  const recorders = [], FILM = ['video/mp4;codecs=avc1.640028,mp4a.40.2', 'audio/mp4;codecs=mp4a.40.2'];
  class MediaRecorder {
    static isTypeSupported(type) { return FILM.includes(type) && (film || type.startsWith('audio')); }
    constructor(s, options) { this.stream = s; this.options = options; this.mimeType = options.mimeType || ''; this.state = 'inactive'; this.stops = 0; recorders.push(this); }
    start(slice) { this.state = 'recording'; this.slice = slice; }
    stop() { this.stops++; this.state = 'inactive'; setImmediate(() => this.onstop && this.onstop()); }
  }
  // The PCM recorder worklet: announces its start frame, answers stop with done unless pcm === 'silent'.
  const worklets = [];
  class AudioWorkletNode {
    constructor(c, name, options) {
      this.name = name; this.options = options; this.connected = new Set(); worklets.push(this);
      this.port = {closed: false, onmessage: null, close() { this.closed = true; },
        postMessage: m => setImmediate(() => {
          if (m === 'start') this.port.onmessage({data: {started: Math.round(rate * 2)}});
          if (m === 'stop' && pcm === 'answer') this.port.onmessage({data: {done: true}});
        })};
    }
    connect(t) { this.connected.add(t); }
    disconnect() { this.connected.clear(); }
    send(l, r) { this.port.onmessage({data: {l, r}}); }
  }
  // Canvases: the recording surface records what is drawn on it; captureStream gives a video track (requestFrame on 0 fps).
  const draws = [], surfaces = [];
  const realCreate = document.createElement;
  document.createElement = tag => {
    const e = realCreate(tag);
    if (tag === 'canvas') {
      surfaces.push(e); e.requests = 0;
      e.getContext = () => ({fillRect() {}, drawImage: (...args) => draws.push(args)});
      e.captureStream = fps => { e.fps = fps; const t = track('video'); if (fps === 0) t.requestFrame = () => { e.requests++; }; return stream([t]); };
    }
    return e;
  };
  // The app's scene table. A scene canvas starts at a fresh canvas's 300x150; a scene sizes it to the page (1000x800)
  // when it loads. Module scenes resolve to stand-ins at once; Pool's meshes arrive when the test says (r.poolReady()).
  const r = {ground: 'cloud'};
  const stand = canvas => { if (canvas) Object.assign(canvas, {width: 1000, height: 800}); return {setActive() {}, frame() {}, noteOn() {}, noteOff() {}, dispose() {}}; };
  let poolReady = () => {};
  const importScene = path => Promise.resolve(/shared-pool/.test(path)
    ? {create: h => { stand(h.canvas); return {...stand(), ready: new Promise(ok => { poolReady = ok; })}; }}
    : {create: canvas => stand(canvas)});
  const scenes = sceneTable({settings: {get ground() { return r.ground; }}, importScene,
    globals: {ink: {create: stand}, prism: {create: stand}, skate: {create: stand}},
    element: () => ({style: {}, dataset: {}, setAttribute(k, v) { this[k] = v; }, parentNode: null, width: 300, height: 150}),
    surface: {id: 'light-canvas', style: {}, dataset: {}, width: 1000, height: 800}});
  scenes.mount();
  const lightCanvas = scenes.surface;

  const listeners = new Map();
  const win = {MediaRecorder, AudioWorkletNode, HTMLCanvasElement: {prototype: {captureStream() {}}},
    addEventListener(t, f) { listeners.set(t, f); }, removeEventListener(t) { listeners.delete(t); }, confirm: () => true};
  const saved = [];
  const lib = library || {saveTake: async take => { saved.push(take.id); return {downloaded: !!take.downloaded}; }, updateTake: async () => {}, getTake: async () => null, listTakes: async () => [], deleteTakes: async () => {}};
  let ids = 0;
  const emit = (name, detail) => events.push([name, detail]);
  const store = {session: {recording: {state: 'idle', mode: null}}, get() { return {session: this.session}; }, setSession(p) { this.session = {...this.session, ...p}; sessions.push(p); }};
  const held = new Map();
  const log = createTakeLog({Transport, transport: {grid: () => null}, Session: {keySignature: () => null}, instruments: [{id: 'rhodes', name: 'Rhodes'}],
    ctx: () => ctx, settings: () => ({bpm: 100, root: 0, scale: 'chromatic', scaleMode: 'chromatic', instrument: 'rhodes'}), instrumentFor: () => 'rhodes',
    looper: () => null,
    scene: () => ({id: r.ground, name: r.ground, look: null}), release: () => 'dev'});
  let rendered = 0;
  const shelf = createTakeShelf({library: () => r.library, Batch: {}, window: win, navigator: {}, recording: () => recording.active,
    render: () => { rendered++; }, stopPlayback() {}, download() {}, status: t => statuses.push(t), release: () => 'dev', emit});
  const recording = createRecorder({window: win, document, audio, scenes, lightCanvas, world: () => r.ground,
    interrupted: () => !!r.recovery, held: () => held, log, shelf, showTakes() { r.shown = (r.shown || 0) + 1; },
    takeId: () => 't' + (++ids), stamp: () => ({label: '00:00:00', file: '20261024-000000'}), store, emit, worklet: 'src/audio/pcm-recorder.js?v=2',
    timers: clock, now: () => r.ms});
  recording.contextCreated(ctx);
  Object.assign(r, {recording, shelf, log, scenes, audio, ctx, document, dom, win, listeners, recorders, worklets, surfaces, draws, statuses, sessions, events,
    stoppedTracks, held, lightCanvas, timers, run, library: lib, saved, ms: 1000, rendered: () => rendered, poolReady: () => poolReady(),
    RECORD_MAX_BYTES, SHELF_MAX_BYTES, requiredBytes,
    // Settles every pending turn (the recorder's awaits, onstop, the worklet's answers).
    async settle(n = 20) { for (let i = 0; i < n; i++) await tick(); },
    // Waits until the take is idle again (saved to the shelf), after a stop.
    async finished() { for (let i = 0; i < 200 && recording.state !== 'idle'; i++) await tick(); if (recording.state !== 'idle') throw Error('take did not finish: ' + recording.state); },
    status: () => dom.el('record-status').textContent});
  return r;
}
module.exports = recordingRig;
