// A speed reading of the web engine (not a pass/fail test): the production session code (src/web/engine-session.js)
// over the play build's engine WebAssembly, driven by the page's song control (src/web/control.js over the interface
// core) as src/web/host.js drives it, rendered in 128-frame quanta as the AudioWorklet renders them, timed per quantum
// (the batch applied, the pull, the service: the worklet's work). Pure Node: no browser, no audio device, nothing plays
// aloud. Node's WebAssembly is the V8 a Chromium browser runs. docs/web/WEB-SPEED.md has the readings.
//   node --expose-gc tests/web/engine-speed.mjs <note_core.wasm> <note_browser_audio.wasm (feature desktop)> [--seconds=12]
//        [--cases=a,b,...] [--relief] [--slow=2] [--skip=2] [--json=<file>]
// Cases: `<song>:<instrument>[:chord]`, song light | dense | idle | idle1 | held8 | held16 | held32, instrument a stock id
// without "note-" or `mix` (Piano, Electric piano, Organ, Bass: tests/web-session speed.rs's song); `:chord` adds the
// player holding a heavy pedal chord on the armed track (track 1); `:drums` adds a busy groove on the drum machine (the
// stock Basement kit: kick, snare, sixteenth hats, open hat, toms, a crash; docs/web/WEB-DRUMS.md). Song `drums`: the
// groove alone. `:mixer` adds the Mixer in use (docs/web/WEB-MIXER.md): the display's live spectrum on the master, and a
// fader or knob moved every 12 quanta (a person dragging), across every strip. `:change` selects another instrument
// (the next stock one) on every track as the measured window starts; `:square` moves every track's Sound square then
// (both with --skip=30: once the start has passed, what a change alone costs). `--relief` runs the processor's overload relief
// (src/web/relief.js) as the worklet runs it, fed with the measured time.
// Added for docs/engine/PERFORMANCE.md (scripts/bench-engine.mjs drives them; the same songs as callback_cost.rs):
//   `chords:<instrument>`: the instrument alone on track 1, song chords growing by `--ramp=4,8,...` (one segment of
//     `--segment=2` s each after a 1 s lead-in; each segment lets go of the last chord and strikes that many keys at
//     once, spread over the keyboard as `21 + 13k mod 88`, held; sent 0.1 s ahead as the song control sends notes); each segment's quanta reported apart, the run ends
//     after two segments in a row break up (2 or more quanta over budget).
//   `band:band`: callback_cost's `band` (Electric piano, Strings, Bass, Analog synth at 100 bpm, the kit's kick, hat and
//     snare); `pianos4:<instrument>`: callback_cost's `pianos 4` dense pattern (four tracks of the instrument, six notes
//     on every beat; `pianos4:piano` is `pianos 4 stock`); both take `:drums` (pianos4) and `:chord`. The web has no effects racks.
//   `--keys`: instead of timing, key to first sample: for each case's instrument a key pressed (`on`, as the page sends
//     it, applied at the next quantum) after 0.25 s of silence; ms from the quantum it was applied in to the first
//     sample above the silence before it, above -60 and -40 dBFS (keys 48, 60, 72).
import {readFileSync, writeFileSync} from 'node:fs';
import {loadavg} from 'node:os';
import {performance} from 'node:perf_hooks';
import {createSongControl} from '../../src/web/control.js';
import {EngineSession} from '../../src/web/engine-session.js';

const args = process.argv.slice(2);
const [corePath, enginePath] = args.filter(a => !a.startsWith('--'));
if (!corePath || !enginePath) throw Error('usage: engine-speed.mjs <note_core.wasm> <note_browser_audio.wasm> [--seconds=12] [--cases=...] [--relief]');
const option = (name, fallback) => { const a = args.find(x => x.startsWith('--' + name + '=')); return a ? a.slice(name.length + 3) : fallback; };
const SECONDS = Number(option('seconds', 12)), RELIEF = args.includes('--relief');
// --slow=2: a machine half as fast, every cost taken twice (what relief sees and what is reported).
const SLOW = Number(option('slow', 1));
// --skip=30: leave the first 30 s out (default 2). The mixer runs a freshly configured bus chain on silence for its tail
// plus 4 s before it sleeps (note_dsp::mixer CHAIN_IDLE_SECONDS), so every installed instrument's bus runs for the first
// 8–28 s after the engine starts: a reading inside that window measures the start, not a song that has been playing.
const SKIP = Number(option('skip', 2));
const RATE = 48000, QUANTUM = 128, PUMP_QUANTA = 4, BUDGET = QUANTUM / RATE * 1000;
const core = (await WebAssembly.instantiate(readFileSync(corePath))).instance.exports;
const engine = await WebAssembly.compile(readFileSync(enginePath));
const relief = RELIEF ? await import('../../src/web/relief.js') : null;

// The song of rust/web-session/tests/speed.rs: four tracks, 8 beats; dense: two notes every half beat, 1.5–2 beats
// long; light: a note a beat, 0.9 beats long.
function song(light, instruments) {
  const layers = [];
  for (let track = 0; track < 4; track++) {
    const notes = [];
    for (let k = 0; k < 16; k++) {
      const beat = k * 0.5;
      if (light && k % 2 === 1) continue;
      notes.push({beat, midi: 40 + track * 9 + (k * 5 % 12), duration: light ? 0.9 : 1.5, velocity: 0.75});
      if (k % 2 === 0 && !light) notes.push({beat, midi: 47 + track * 9 + (k * 7 % 12), duration: 2.0, velocity: 0.75});
    }
    layers.push({track, span: [0, 8], notes});
  }
  return {version: 2, length: 8, muted: [false, false, false, false], instruments, layers};
}
const MIX = ['note-piano', 'note-electric-piano', 'note-organ', 'note-bass'];
const BAND = ['note-electric-piano', 'note-strings', 'note-bass', 'note-synth'];
const RAMP = option('ramp', '4,8,12,16,24,32,40,48,56,64').split(',').map(Number), SEGMENT = Number(option('segment', 2));
const BREAK = 2, KEY_TIMES = args.includes('--keys');
const layer = (track, length, notes) => ({track, span: [0, length], notes});
// callback_cost.rs `band`: eight bars at 100 bpm.
function bandSong() {
  const chords = [[48, 55, 60, 64, 67, 72], [45, 52, 57, 60, 64, 69], [41, 48, 53, 57, 60, 65], [43, 50, 55, 59, 62, 67],
    [48, 55, 60, 64, 67, 76], [45, 52, 57, 60, 64, 72], [41, 48, 53, 57, 65, 69], [43, 50, 55, 59, 62, 71]];
  const ep = [], strings = [], bass = [], synth = [];
  chords.forEach((chord, bar) => {
    const b = bar * 4;
    for (let half = 0; half < 2; half++) chord.forEach((key, k) => ep.push({midi: key + 12, velocity: 0.6 + 0.03 * k, beat: b + 2 * half, duration: 1.8}));
    for (const key of chord) strings.push({midi: key, velocity: 0.75, beat: b, duration: 5});
    for (let e = 0; e < 8; e++) bass.push({midi: chord[0] - 12 + [0, 12, 7, 12, 0, 7, 10, 7][e], velocity: 0.8, beat: b + e * 0.5, duration: 0.45});
    for (let x = 0; x < 16; x++) synth.push({midi: chord[[3, 4, 5, 4][x % 4]] + 12, velocity: 0.7, beat: b + x * 0.25, duration: 0.2});
  });
  return {version: 2, length: 32, muted: [false, false, false, false], instruments: BAND,
    layers: [layer(0, 32, ep), layer(1, 32, strings), layer(2, 32, bass), layer(3, 32, synth)]};
}
// callback_cost.rs `pianos 4 stock` (PATTERN dense): four bars at 100 bpm, six notes on every beat, held 0.9 beats.
function pianosSong(instruments) {
  const voicings = [[0, 7, 12, 16, 19, 24], [-3, 4, 9, 12, 16, 21], [-7, 0, 5, 9, 12, 17], [-5, 2, 7, 11, 14, 19]];
  const layers = [36, 48, 60, 72].map((root, track) => {
    const notes = [];
    voicings.forEach((v, bar) => { for (let beat = 0; beat < 4; beat++) v.forEach((step, k) => notes.push({midi: root + step, velocity: 0.55 + 0.05 * k, beat: bar * 4 + beat, duration: 0.9})); });
    return layer(track, 16, notes);
  });
  return {version: 2, length: 16, muted: [false, false, false, false], instruments, layers};
}
// callback_cost.rs `drums()`: a kick, a hat and a snare.
const BAND_GROOVE = [[0, [0, 8]], [4, [2, 6, 10, 14]], [1, [4, 12]]];
// The player's heavy chord: eight keys, struck again every two seconds under the pedal (each strike retriggers).
const CHORD = [48, 52, 55, 59, 62, 64, 67, 71];
// The busy groove (one bar of sixteenths): voice and steps.
const GROOVE = [[0, [0, 3, 8, 10]], [2, [4, 12]], [4, [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 15]], [5, [7, 14]],
  [6, [13]], [7, [14]], [9, [0]]];

function run(name) {
  const [kind, instrument, ...flags] = name.split(':');
  const chord = flags.includes('chord'), drums = flags.includes('drums') || kind === 'drums', mixer = flags.includes('mixer');
  const change = flags.includes('change'), square = flags.includes('square');
  const session = new EngineSession(new WebAssembly.Instance(engine, {}), RATE, 0, 0x5eed);
  const ids = session.instruments.map(i => i.id);
  const tracks = kind === 'band' ? BAND :  instrument === 'mix' ? MIX
    : kind === 'chords' ? ['note-' + instrument] : Array(4).fill('note-' + instrument);
  for (const id of tracks) if (!ids.includes(id)) throw Error('no instrument ' + id);
  const control = createSongControl(core, {now: 0, selection: tracks[0]});
  const left = new Float32Array(QUANTUM), right = new Float32Array(QUANTUM);
  let frame = 0, quanta = 0;
  const queue = [];
  const now = () => frame / RATE;
  const settle = out => { if (out.ops && out.ops.length) queue.push({type: 'batch', call: frame, ops: out.ops}); return out; };
  const state = relief ? relief.createRelief(RATE) : null;
  const costs = [], levels = [], segOf = [], segVoices = [], late = [];
  let voices = 0, refused = 0, segment = 0;
  const quantum = (timed) => {
    const t0 = performance.now();
    while (queue.length) if (!session.apply(queue.shift())) refused++;
    if (session.render(left, right, QUANTUM)) throw Error(name + ': the engine stopped');
    const ms = (performance.now() - t0) * SLOW;
    if (state) relief.relieve(state, session, ms, quanta);
    if (timed) { costs.push(ms); segOf.push(segment); if (segment && ms > BUDGET) late[segment] = (late[segment] || 0) + 1; }
    frame += QUANTUM; quanta++;
    if (quanta % PUMP_QUANTA === 0) settle(control.pump(now()));
    if (kind === 'chords' && quanta % 4 === 0) { const v = session.state()[1]; segVoices[segment] = Math.max(segVoices[segment] || 0, v); voices = Math.max(voices, v); }
    if (quanta % 16 === 0) { voices = Math.max(voices, session.state()[1]); if (state) levels.push(state.level); }
  };
  if (KEY_TIMES) return keys(name, session, control, quantum, queue, tracks, ids, () => frame, left, right);
  // The engine binds its instruments in its first quanta.
  for (let k = 0; k < 120; k++) quantum(false);
  // idle1: only track 1 plays an instrument (the other tracks have none).
  tracks.forEach((id, track) => { if (kind !== 'idle1' || track === 0) queue.push({type: 'select', track, index: ids.indexOf(id)}); });
  queue.push({type: 'arm', track: 0});
  for (let k = 0; k < 40; k++) quantum(false);
  if (kind === 'light' || kind === 'dense' || kind === 'drums' || kind === 'band' || kind === 'pianos4') {
    const doc = kind === 'band' ? bandSong() : kind === 'pianos4' ? pianosSong(tracks) : kind === 'drums' ? null : song(kind === 'light', tracks);
    if (doc && !control.load(doc, now()).result) throw Error('the song did not load');
    if (drums || kind === 'band') {
      settle(control.message({type: 'drumKits', ids: (session.kits || []).map(k => k.id)}, now()));
      for (const [voice, steps] of kind === 'light' || kind === 'dense' || kind === 'drums' ? GROOVE : BAND_GROOVE)
        settle(control.message({type: 'drum', edit: {kind: 'paint', pattern: 0, voice, steps, on: true, velocity: null}, gesture: null}, now()));
    }
    settle(control.message({type: 'tempo', bpm: kind === 'band' || kind === 'pianos4' ? 100 : 120}, now()));
    settle(control.message({type: 'loop', action: 'loop', value: 1, ticket: 1}, now()));
    settle(control.message({type: 'loop', action: 'play', ticket: 2}, now()));
  }
  const held = /^held(\d+)$/.exec(kind);
  if (held) {
    // `n` keys held by the pedal on track 1 (a sustained chord): the voices' cost without a song.
    queue.push({type: 'pedal', track: 0, down: true});
    for (let k = 0; k < Number(held[1]); k++) queue.push({type: 'on', track: 0, key: 36 + k * 2, velocity: 0.7}, {type: 'off', track: 0, key: 36 + k * 2});
  }
  if (chord) queue.push({type: 'pedal', track: 0, down: true});
  if (mixer) settle(control.message({type: 'spectrum', strip: 4}, now()));
  const KEYS = ['level', 'pan', 'low', 'mid', 'high'];
  const segQ = Math.round(SEGMENT * RATE / QUANTUM), leadQ = Math.round(RATE / QUANTUM);
  const ramp = kind === 'chords';
  const total = Math.round(((ramp ? 1 + RAMP.length * SEGMENT : SECONDS) + SKIP) * RATE / QUANTUM);
  const start = Math.round(SKIP * RATE / QUANTUM);
  let heldKeys = [];
  for (let q = 0; q < total; q++) {
    if (ramp && q >= start + leadQ && (q - start - leadQ) % segQ === 0) {
      const k = (q - start - leadQ) / segQ + 1;
      // Two segments in a row broke up: the curve is known.
      if (k > 2 && (late[k - 1] || 0) >= BREAK && (late[k - 2] || 0) >= BREAK) break;
      // Sent 0.1 s ahead of their moment, as the song control sends a song's notes (TIMING[0]).
      const when = now() + 0.1;
      for (const midi of heldKeys) queue.push({type: 'noteOff', track: 0, midi, when});
      heldKeys = Array.from({length: RAMP[k - 1]}, (_, j) => 21 + (j * 13) % 88);
      for (const midi of heldKeys) queue.push({type: 'noteOn', track: 0, midi, velocity: 0.75, when});
      segment = k;
    }
    if (change && q === start) tracks.forEach((id, track) => queue.push({type: 'select', track, index: (ids.indexOf(id) + 1) % ids.length}));
    if (square && q === start) tracks.forEach((id, track) => queue.push({type: 'square', track, x: 0.8, y: 0.3}));
    if (chord && q % Math.round(2 * RATE / QUANTUM) === 0) for (const key of CHORD) queue.push({type: 'on', track: 0, key, velocity: 0.8});
    if (chord && q % Math.round(2 * RATE / QUANTUM) === 24) for (const key of CHORD) queue.push({type: 'off', track: 0, key});
    if (mixer && q % 12 === 0) {
      const n = q / 12, strip = n % 5, key = strip === 4 && n % 25 === 4 ? 'level' : KEYS[Math.floor(n / 5) % 5];
      settle(control.message({type: 'mixer', strip, key, value: key === 'pan' ? Math.sin(n / 7) : -3 + 3 * Math.sin(n / 5)}, now()));
    }
    quantum(q >= start);
  }
  session.free(); control.free();
  // Instances keep their memory reserved until collected: collect between cases (node --expose-gc).
  if (globalThis.gc) globalThis.gc();
  const sorted = [...costs].sort((a, b) => a - b), at = p => sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))];
  const mean = costs.reduce((a, b) => a + b, 0) / costs.length;
  const segments = [];
  if (ramp) for (let k = 1; k <= RAMP.length; k++) {
    const c = costs.filter((_, i) => segOf[i] === k).sort((a, b) => a - b);
    if (!c.length) continue;
    const pc = p => c[Math.min(c.length - 1, Math.floor(p * c.length))];
    segments.push({segment: k, played: RAMP[k - 1], voices: segVoices[k] || 0, quanta: c.length, over: c.filter(x => x > BUDGET).length,
      median: pc(0.5), p99: pc(0.99), p999: pc(0.999), worst: c[c.length - 1]});
  }
  const over = costs.filter(c => c > BUDGET).length;
  return {
    name, voices, refused, quanta: costs.length, mean, median: at(0.5), p95: at(0.95), p99: at(0.99), p999: at(0.999), worst: sorted[sorted.length - 1],
    over: over / costs.length, overPerMinute: over * 60 / (costs.length * QUANTUM / RATE), budget: BUDGET, slow: SLOW, skip: SKIP, segments, load: loadavg()[0],
    relief: state ? {engaged: state.engaged, shed: state.shed, level: Math.max(0, ...levels), levels: [1, 2, 3, 4].map(l => levels.filter(x => x === l).length)} : null,
  };
}

/** `--keys`: key to first sample on the case's first track's instrument (see the header). */
function keys(name, session, control, quantum, queue, tracks, ids, frameNow, left, right) {
  for (let k = 0; k < 120; k++) quantum(false);
  queue.push({type: 'select', track: 0, index: ids.indexOf(tracks[0])}, {type: 'arm', track: 0});
  for (let k = 0; k < 400; k++) quantum(false);
  const trials = [];
  const render = () => { quantum(false); return Math.max(...left.map(Math.abs), ...right.map(Math.abs)); };
  for (const key of [48, 60, 72]) {
    let floor = 0;
    for (let k = 0; k < Math.round(0.25 * RATE / QUANTUM); k++) floor = Math.max(floor, render());
    queue.push({type: 'on', track: 0, key, velocity: 0.8});
    const applied = frameNow();
    let first = null, m60 = null, m40 = null;
    const threshold = Math.max(floor * 4, 1e-7);
    for (let k = 0; k < Math.round(0.5 * RATE / QUANTUM); k++) {
      const base = frameNow();
      quantum(false);
      for (let i = 0; i < QUANTUM; i++) {
        const v = Math.max(Math.abs(left[i]), Math.abs(right[i])), ms = (base + i - applied) * 1000 / RATE;
        if (first === null && v > threshold) first = ms;
        if (m60 === null && v > 1e-3) m60 = ms;
        if (m40 === null && v > 1e-2) m40 = ms;
      }
    }
    queue.push({type: 'off', track: 0, key});
    for (let k = 0; k < Math.round(3 * RATE / QUANTUM); k++) quantum(false);
    trials.push({key, first, m60, m40, floor});
  }
  session.free(); control.free();
  if (globalThis.gc) globalThis.gc();
  return {name, instrument: tracks[0], keys: trials};
}

const CASES = option('cases', 'light:mix,dense:mix').split(',');
console.log('engine: ' + enginePath);
const results = [];
const f = x => x.toFixed(2);
console.log(`budget ${f(BUDGET)} ms per ${QUANTUM}-frame quantum; ${SECONDS} s each after ${SKIP} s; node ${process.version}; relief ${RELIEF ? 'on' : 'off'}${SLOW !== 1 ? '; costs x' + SLOW : ''}`);
console.log('| case | voices | mean | median | p95 | p99 | worst | over budget |' + (RELIEF ? ' relief (engaged, shed, top level) |' : ''));
for (const name of CASES) {
  const load = loadavg()[0];
  const r = run(name);
  results.push(r);
  if (KEY_TIMES) { console.log(`${r.name}: ` + r.keys.map(t => `key ${t.key}: first ${t.first?.toFixed(2)} ms, -60 dBFS ${t.m60?.toFixed(2)}, -40 dBFS ${t.m40?.toFixed(2)}`).join('; ')); continue; }
  r.loadBefore = load;
  for (const g of r.segments) console.log(`  segment ${g.segment}: ${g.played} keys, voices ${g.voices}, median ${f(g.median)}, p99.9 ${f(g.p999)}, worst ${f(g.worst)} ms, ${g.over} of ${g.quanta} over`);
  console.log(`| ${r.name} | ${r.voices} | ${f(r.mean)} | ${f(r.median)} | ${f(r.p95)} | ${f(r.p99)} | ${f(r.worst)} | ${(100 * r.over).toFixed(1)} % |` +
    (r.relief ? ` ${r.relief.engaged}, ${r.relief.shed}, ${r.relief.level} |` : '') + (r.refused ? ` (${r.refused} refused)` : ''));
}
const json = option('json', null);
if (json) writeFileSync(json, JSON.stringify(results, null, 1));
