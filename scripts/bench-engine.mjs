#!/usr/bin/env node
// NOTE's engine benchmark (docs/engine/PERFORMANCE.md): one entry point for the desktop engine's paced callback runs
// (rust/native-audio/examples/callback_cost.rs), the web engine in Node (tests/web/engine-speed.mjs), key to sound
// (both engines, plus the default output device's own figures: rust/native-audio/examples/device_latency.rs, read-only)
// and, with --browser, the web engine in a real AudioWorklet (tests/web/engine-stress.mjs: headless, muted test Chrome).
// Nothing plays aloud and no window opens. A measurement, not a test: it prints a plain report and writes JSON.
//
//   npm run bench:engine -- --quick                 # a few minutes: before/after checks
//   npm run bench:engine                            # the full baseline (about three hours)
//   npm run bench:engine -- --browser               # also the real-browser run (once; see the doc's browser rule)
//   npm run bench:engine -- --compare --a-bin=<callback_cost> --b-bin=<callback_cost> [--a-wasm=.. --b-wasm=..]
//   npm run bench:engine -- --compare --a-rev=<git rev> --b-rev=<git rev>   # builds each rev's engine first
//   npm run bench:engine -- --report=<out dir>      # print the report of an earlier run again
// Options: --out=<dir> (default $NOTE_SCRATCH/tmp-perf/bench-<time>, else artifacts/bench/<time>), --only=desktop,web,keys,device,browser,
// --build (build callback_cost, device_latency and both WebAssembly files first), --bin, --device-bin, --wasm, --core
// (override the built files), --rounds=<n> (compare: alternations, default 3), --max-load=<n> (default 4).
// Builds use CARGO_TARGET_DIR (default $NOTE_SCRATCH/note-rust/perf when NOTE_SCRATCH names a scratch disk) and TMPDIR beside it.
import {spawn, spawnSync} from 'node:child_process';
import {existsSync, mkdirSync, readFileSync, writeFileSync, rmSync} from 'node:fs';
import {loadavg, cpus, totalmem} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const argv = process.argv.slice(2);
const opt = (name, fallback) => { const a = argv.find(x => x.startsWith('--' + name + '=')); return a ? a.slice(name.length + 3) : fallback; };
const flag = name => argv.includes('--' + name);
const QUICK = flag('quick'), MAX_LOAD = Number(opt('max-load', 4));
const SCRATCH = process.env.NOTE_SCRATCH && existsSync(process.env.NOTE_SCRATCH) ? process.env.NOTE_SCRATCH : null;
const TARGET = process.env.CARGO_TARGET_DIR || (SCRATCH ? path.join(SCRATCH, 'note-rust/perf') : rustTarget);
const TMP = process.env.TMPDIR && !process.env.TMPDIR.startsWith('/var/') ? process.env.TMPDIR
  : SCRATCH ? path.join(SCRATCH, 'tmp-perf') : undefined;
const BIN = opt('bin', path.join(TARGET, 'release/examples/callback_cost'));
const DEVICE_BIN = opt('device-bin', path.join(TARGET, 'release/examples/device_latency'));
const WASM = opt('wasm', path.join(TARGET, 'wasm32-unknown-unknown/web/note_browser_audio.wasm'));
const CORE = opt('core', path.join(TARGET, 'wasm32-unknown-unknown/release/note_core.wasm'));
const stamp = new Date().toISOString().slice(0, 16).replace(/[:T]/g, '-');
const OUT = path.resolve(opt('out', SCRATCH ? path.join(SCRATCH, 'tmp-perf', 'bench-' + stamp) : path.join(root, 'artifacts/bench', stamp)));

const SUITE = [['note-overtone', 'Studio Piano'], ['note-piano', 'Piano'], ['note-phase-77', 'Phase 77'], ['note-electric-piano', 'Electric piano'], ['note-organ', 'Organ'], ['note-clav', 'Clav'],
  ['note-bells', 'Bells'], ['note-waves', 'Waves'], ['note-bass', 'Bass'], ['note-synth', 'Analog synth'], ['note-strings', 'Strings'],
  ['note-star-saw', 'Star Saw'], ['note-reed-71', 'Reed 71'], ['note-pocket-bass', 'Pocket Bass'], ['note-parlor-poly', 'Parlor Poly']];
const NAME = Object.fromEntries(SUITE);
const RATE = 48000;
const ms = frames => (frames * 1000 / RATE);
const fx = (v, d = 1) => v == null || !Number.isFinite(v) ? '–' : v.toFixed(d);
const median = xs => { const s = xs.filter(x => x != null && !Number.isNaN(x)).sort((a, b) => a - b); return s.length ? (s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2) : null; };
const sleep = s => new Promise(r => setTimeout(r, s * 1000));
const log = (...a) => console.log(...a);

// ===== Building (only with --build, or for --a-rev/--b-rev).
function cargoEnv(target) {
  const env = {...process.env, CARGO_TARGET_DIR: target, CARGO_INCREMENTAL: '0'};
  if (TMP) { mkdirSync(TMP, {recursive: true}); env.TMPDIR = TMP; }
  return env;
}
function build(source = root, target = TARGET) {
  const env = cargoEnv(target), run = (args, cwd = source) => {
    log('$ cargo ' + args.join(' '));
    const r = spawnSync('cargo', args, {cwd, env, stdio: 'inherit'});
    if (r.status !== 0) throw Error('cargo failed: ' + args.join(' '));
  };
  run(['build', '--release', '--locked', '--manifest-path', 'rust/native-audio/Cargo.toml', '--example', 'callback_cost']);
  if (existsSync(path.join(source, 'rust/native-audio/examples/device_latency.rs')))
    run(['build', '--release', '--locked', '--manifest-path', 'rust/native-audio/Cargo.toml', '--example', 'device_latency']);
  run(['rustc', '--lib', '--crate-type', 'cdylib', '--locked', '--release', '--target', 'wasm32-unknown-unknown'], path.join(source, 'rust'));
  run(['rustc', '--manifest-path', 'rust/browser-audio/Cargo.toml', '--profile', 'web', '--lib', '--target', 'wasm32-unknown-unknown',
    '--crate-type', 'cdylib', '--features', 'desktop', '--locked', '--config', 'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]']);
}

// ===== Running one measurement, with the machine's load around it.
function exec(cmd, args, env = {}, cwd = root) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, {cwd, env: {...process.env, ...env}});
    let out = '', err = '';
    child.stdout.on('data', d => { out += d; });
    child.stderr.on('data', d => { err += d; });
    child.on('error', reject);
    child.on('close', code => code === 0 ? resolve(out) : reject(Error(`${cmd} ${args.join(' ')} exited ${code}: ${err.slice(-2000)}`)));
  });
}
async function quiet() {
  for (let waited = 0; loadavg()[0] > MAX_LOAD && waited < 600; waited += 20) {
    if (waited === 0) log(`  (load ${fx(loadavg()[0], 2)} over ${MAX_LOAD}: waiting for a quiet machine)`);
    await sleep(20);
  }
}
/** Run `fn` (a measurement) on a quiet machine; a run whose 1-minute load ended over MAX_LOAD is flagged and taken
    again once after waiting (the retry kept, still flagged if it is loaded too). */
async function measured(fn) {
  await quiet();
  const before = loadavg()[0];
  let result = await fn(), after = loadavg()[0];
  if (after > MAX_LOAD) {
    log(`  (load ${fx(after, 2)} after the run: unreliable, taking it again)`);
    await sleep(30); await quiet();
    result = await fn(); after = loadavg()[0];
  }
  return {...result, loadBefore: before, loadAfter: after, unreliable: after > MAX_LOAD};
}
const jsonLine = text => { const line = text.split('\n').reverse().find(l => l.startsWith('json ')); return line ? JSON.parse(line.slice(5)) : null; };
/** One callback_cost run: `args`, environment `env`; paced as the app runs unless `unpaced`. */
async function desktop(args, env = {}, {unpaced = false, bin = BIN} = {}) {
  const e = {JSON: '1', ...env, ...(unpaced ? {} : {PACED: '1', RT: '1', WORKGROUP: '1'})};
  const text = await exec(bin, args, e);
  const json = jsonLine(text);
  // Older builds (a compare against a rev) have no JSON line: the classic line's mean.
  const mean = /mean ([\d.]+) ms/.exec(text);
  return {args, env, json, mean_ms: json?.mean_ms ?? (mean ? Number(mean[1]) : null)};
}
async function web(cases, extra = [], wasm = WASM) {
  const file = path.join(OUT, 'tmp-web.json');
  await exec(process.execPath, ['--expose-gc', 'tests/web/engine-speed.mjs', CORE, wasm, '--cases=' + cases.join(','), '--json=' + file, ...extra]);
  const json = JSON.parse(readFileSync(file, 'utf8'));
  rmSync(file);
  return {cases, extra, results: json};
}

// ===== The plan.
const BUFFERS = QUICK ? [128, 256] : [64, 128, 256, 512, 1024];
const REPS = QUICK ? 1 : 3;
const CAP_IDS = QUICK ? ['note-piano', 'note-electric-piano'] : SUITE.map(s => s[0]);
// The long buffers (512, 1024) once: nothing comes near their deadline.
const repsFor = frames => frames > 256 ? 1 : REPS;
const SECONDS = QUICK ? 8 : 12;
const only = opt('only', 'desktop,web,keys,device' + (flag('browser') ? ',browser' : '')).split(',');
const SONGS = {
  ordinary: {args: ['band'], env: {RACKS: 'typical'}, plain: 'an ordinary song: four tracks (Electric piano, Strings, Bass, Analog synth) and the drums at 100 bpm, a phaser on track 1 and tape glue on the master'},
  worst: {args: ['pianos', '4', 'stock'], env: {PATTERN: 'dense', DRUMS: '1', RACKS: 'max', CHORD: '1'}, plain: 'the worst case: four dense Piano tracks and the drums, every effects rack full, the player holding an eight-key pedal chord on top'},
  'reference: four Pianos repeated': {args: ['pianos', '4', 'stock'], env: {PATTERN: 'repeated'}, plain: 'BUDGET.md\'s four Pianos, repeated chords'},
  'reference: band racks max': {args: ['band'], env: {RACKS: 'max'}, plain: 'BUDGET.md\'s band with every rack full'},
};
const PLAYER_RAMP = '4,8,12,16,20,24,28,32';

async function runDesktop(data) {
  const d = data.desktop = data.desktop || {};
  log('\n== Desktop engine (paced, real-time thread, audio workgroup), buffers ' + BUFFERS.join(', '));
  d.idle = [];
  for (const frames of QUICK ? [128, 256] : [128, 256]) for (const skip of [0, 35]) for (let r = 0; r < REPS; r++) {
    const x = await measured(() => desktop(['idle', '8'], {FRAMES: String(frames), SKIP: String(skip)}));
    d.idle.push({frames, skip, ...x}); log(`  idle ${frames} frames, ${skip ? 'after start-up' : 'start-up'}: median ${fx(x.json.median)} %, worst ${fx(x.json.worst)} %`);
  }
  d.capacity = [];
  for (let r = 0; r < REPS; r++) for (const frames of BUFFERS) for (const id of [...CAP_IDS, ...(QUICK ? [] : ['drums'])]) {
    if (r >= repsFor(frames)) continue;
    const x = await measured(() => id === 'drums'
      ? desktop(['drums', '30'], {FRAMES: String(frames), SEGMENT: '2', RAMP_DRUMS: '1', RAMP: '1,2,3,4,6,8,10,12'})
      : desktop(['chords', id, '60'], {FRAMES: String(frames), SEGMENT: '2'}));
    const c = capacity(x.json.segments, s => s.late);
    d.capacity.push({id, frames, rep: r, ...x, capacity: c});
    log(`  ${NAME[id] || 'Drums'} ${frames}: ${c.broke ? `breaks up after ${c.played} (${c.voices} voices)` : `keeps up to the end (${c.voices} voices, worst moments ${fx(c.lastP999)} %)`}`);
  }
  d.tracks = [];
  for (let r = 0; r < REPS; r++) for (const frames of BUFFERS) for (const id of [...CAP_IDS, 'drums']) {
    if (r >= repsFor(frames)) continue;
    const x = await measured(() => id === 'drums' ? desktop(['drums', String(SECONDS)], {FRAMES: String(frames)})
      : desktop(['pianos', '4', id === 'note-piano' ? 'stock' : 'solo:' + id, String(SECONDS)], {FRAMES: String(frames), PATTERN: 'dense'}));
    d.tracks.push({id, frames, rep: r, ...x});
    log(`  four dense tracks of ${NAME[id] || 'Drums (groove)'} at ${frames}: median ${fx(x.json.median)} %, 99.9 % ${fx(x.json.p999)} %, worst ${fx(x.json.worst)} %, late ${x.json.late}`);
  }
  d.songs = [];
  const songNames = QUICK ? ['ordinary', 'worst'] : Object.keys(SONGS);
  for (let r = 0; r < REPS; r++) for (const frames of BUFFERS) for (const name of songNames) {
    if ((name.startsWith('reference') && ![128, 256].includes(frames)) || r >= repsFor(frames)) continue;
    const s = SONGS[name];
    const x = await measured(() => desktop([...s.args, String(QUICK ? 8 : 15)], {...s.env, FRAMES: String(frames)}));
    d.songs.push({name, frames, rep: r, ...x});
    log(`  ${name} at ${frames}: median ${fx(x.json.median)} %, 99.9 % ${fx(x.json.p999)} %, worst ${fx(x.json.worst)} %, late ${x.json.late}`);
  }
  if (!QUICK) for (const frames of [128, 256]) for (const name of ['ordinary', 'worst']) {
    const s = SONGS[name];
    const x = await measured(() => desktop([...s.args, '15'], {...s.env, FRAMES: String(frames), SKIP: '30'}));
    d.songs.push({name: name + ' (after 30 s)', frames, rep: 0, ...x});
    log(`  ${name} after 30 s at ${frames}: median ${fx(x.json.median)} %, 99.9 % ${fx(x.json.p999)} %`);
  }
  // The headroom in voices: the player's chords growing on top of the song (the armed track: Electric piano in the
  // ordinary song, Piano in the worst case), up to 32 keys (the most one player's note bus holds).
  d.headroom = [];
  for (let r = 0; r < REPS; r++) for (const frames of QUICK ? [256] : [128, 256]) for (const name of QUICK ? ['worst'] : ['ordinary', 'worst']) {
    const s = SONGS[name];
    const x = await measured(() => desktop([...s.args, '18'], {...s.env, FRAMES: String(frames), RAMP: PLAYER_RAMP, SEGMENT: '2'}));
    const c = capacity(x.json.segments, g => g.late);
    d.headroom.push({name, frames, rep: r, ...x, capacity: c});
    log(`  ${name} + the player's chords at ${frames}: ${c.broke ? `breaks up after ${c.played} more keys` : `keeps up with ${c.played} more keys`}`);
  }
  // Misses per minute: a minute of each song at the app's default buffer (256) and at 128.
  d.minute = [];
  for (const frames of QUICK ? [] : [128, 256]) for (const name of ['ordinary', 'worst']) {
    const s = SONGS[name];
    const x = await measured(() => desktop([...s.args, '61'], {...s.env, FRAMES: String(frames)}));
    d.minute.push({name, frames, ...x});
    log(`  ${name}, ${fx(x.json.seconds, 0)} s at ${frames}: ${x.json.late} late callbacks (${fx(x.json.late_per_minute, 2)} a minute)`);
  }
  // The process's peak memory in the worst case (the engine's buffers, the piano's tables, the racks).
  const rss = spawnSync('/usr/bin/time', ['-l', BIN, ...SONGS.worst.args, '4'], {env: {...process.env, ...SONGS.worst.env, FRAMES: '256'}, encoding: 'utf8'});
  const peak = /(\d+)\s+maximum resident set size/.exec(rss.stderr || '');
  d.peakMemoryBytes = peak ? Number(peak[1]) : null;
}

/** The ramp's verdict: the last segment before the first that broke up (`late(s)` >= 2), or the last if none did. */
function capacity(segments, late) {
  if (!segments || !segments.length) return {broke: false, played: null, voices: null};
  const i = segments.findIndex(s => late(s) >= 2);
  const last = i < 0 ? segments[segments.length - 1] : i > 0 ? segments[i - 1] : null;
  return {broke: i >= 0, played: last ? last.played : 0, voices: last ? last.voices : 0, brokeAt: i >= 0 ? segments[i].played : null,
    brokeVoices: i >= 0 ? segments[i].voices : null, lastP999: last ? last.p999 : null,
    maxVoices: Math.max(...segments.map(s => s.voices))};
}

async function runWeb(data) {
  const w = data.web = data.web || {};
  log('\n== Web engine in Node (128-frame quanta; budget 2.67 ms)');
  w.runs = [];
  const speeds = QUICK ? [1] : [1, 2];
  for (let r = 0; r < REPS; r++) for (const slow of speeds) {
    const extra = ['--slow=' + slow];
    const idle = await measured(() => web(['idle:mix'], [...extra, '--skip=0', '--seconds=2']));
    const steadyIdle = await measured(() => web(['idle:mix'], [...extra, '--skip=30', '--seconds=6']));
    w.runs.push({what: 'idle start', slow, rep: r, ...idle}, {what: 'idle steady', slow, rep: r, ...steadyIdle});
    log(`  ${slow === 2 ? 'half speed' : 'full speed'}: nothing playing, first 2 s ${fx(idle.results[0].median, 2)} ms, after 30 s ${fx(steadyIdle.results[0].median, 2)} ms`);
    for (const id of CAP_IDS) {
      const inst = id.replace('note-', '');
      const x = await measured(() => web(['chords:' + inst], [...extra, '--skip=30', '--segment=2']));
      const c = capacity(x.results[0].segments, s => s.over);
      w.runs.push({what: 'capacity', id, slow, rep: r, ...x, capacity: c});
      log(`  ${slow === 2 ? 'half speed' : 'full speed'} ${NAME[id]}: ${c.broke ? `breaks up after ${c.played} (${c.voices} voices)` : `keeps up (${c.voices} voices)`}`);
    }
    for (const id of CAP_IDS) {
      const inst = id.replace('note-', '');
      const x = await measured(() => web(['pianos4:' + inst], [...extra, '--skip=30', '--seconds=' + (QUICK ? 6 : 10)]));
      w.runs.push({what: 'tracks', id, slow, rep: r, ...x});
      log(`  ${slow === 2 ? 'half speed' : 'full speed'} four dense ${NAME[id]} tracks: median ${fx(x.results[0].median, 2)} ms, over ${fx(100 * x.results[0].over)} %`);
    }
    for (const [what, c, skip] of [['ordinary', 'band:band', 30], ['ordinary start', 'band:band', 2], ['worst', 'pianos4:piano:drums:chord', 30], ['drums', 'drums:mix', 30]]) {
      const x = await measured(() => web([c], [...extra, '--skip=' + skip, '--seconds=' + (QUICK ? 6 : 20)]));
      w.runs.push({what, slow, rep: r, ...x});
      log(`  ${slow === 2 ? 'half speed' : 'full speed'} ${what}: median ${fx(x.results[0].median, 2)} ms, p99.9 ${fx(x.results[0].p999, 2)} ms, ${fx(x.results[0].overPerMinute, 1)} quanta over a minute`);
    }
  }
}

async function runKeys(data) {
  const k = data.keys = data.keys || {};
  log('\n== Key to first sample');
  k.desktop = [];
  for (const frames of BUFFERS) {
    const x = await desktop(['keys', ...(QUICK ? ['note-piano', 'note-organ'] : [])], {FRAMES: String(frames)}, {unpaced: true});
    k.desktop.push({frames, ...x.json});
    for (const row of x.json.keys.filter(r => r.path === 'computer'))
      log(`  desktop ${frames}: ${NAME[row.id]} first sound ${fx(median(row.trials.map(t => t.first_ms)), 2)} ms`);
  }
  const ids = QUICK ? ['note-piano', 'note-organ'] : SUITE.map(s => s[0]);
  const x = await web(ids.map(id => 'light:' + id.replace('note-', '')), ['--keys']);
  k.web = x.results;
  for (const row of x.results) log(`  web: ${NAME[row.instrument]} first sound ${fx(median(row.keys.map(t => t.first)), 2)} ms`);
}

async function runDevice(data) {
  log('\n== The default output device (read-only property queries; nothing opened)');
  data.device = jsonLine(await exec(DEVICE_BIN, []));
  log('  ' + JSON.stringify(data.device));
}

async function runBrowser(data) {
  log('\n== The web engine in a real AudioWorklet (headless, muted test Chrome)');
  const dir = path.join(OUT, 'browser');
  const out = await exec(process.execPath, ['tests/web/engine-stress.mjs', WASM, dir, '--seconds=' + (QUICK ? 8 : 15), '--hints=interactive']);
  data.browser = JSON.parse(readFileSync(path.join(dir, 'report.json'), 'utf8'));
  log(out.trim().split('\n').map(l => '  ' + l).join('\n'));
}

// ===== Compare two builds: unpaced back to back, alternating (docs/engine/BUDGET.md), the mean per callback.
const COMPARE_DESKTOP = [
  {name: 'band, 256', args: ['band', '8'], env: {FRAMES: '256'}},
  {name: 'band racks max, 256', args: ['band', '8'], env: {FRAMES: '256', RACKS: 'max'}},
  {name: 'four Pianos repeated, 128', args: ['pianos', '4', 'stock', '8'], env: {FRAMES: '128', PATTERN: 'repeated'}},
  {name: 'four Pianos dense, 256', args: ['pianos', '4', 'stock', '8'], env: {FRAMES: '256', PATTERN: 'dense'}},
  {name: 'four Waves dense, 128', args: ['pianos', '4', 'solo:note-waves', '8'], env: {FRAMES: '128', PATTERN: 'dense'}},
  {name: 'four Waves dense, 256', args: ['pianos', '4', 'solo:note-waves', '8'], env: {FRAMES: '256', PATTERN: 'dense'}},
  {name: 'Electric piano dense, 256', args: ['pianos', '1', 'solo:note-electric-piano', '8'], env: {FRAMES: '256', PATTERN: 'dense'}},
];
const COMPARE_WEB = ['dense:mix', 'idle:mix', 'held32:electric-piano', 'held16:piano'];
function revBuild(rev) {
  const sha = spawnSync('git', ['rev-parse', '--short', rev], {cwd: root, encoding: 'utf8'}).stdout.trim();
  if (!sha) throw Error('no such rev ' + rev);
  const base = SCRATCH ? path.join(SCRATCH, 'tmp-perf') : path.join(root, 'artifacts/bench');
  const source = path.join(base, 'rev-' + sha), target = path.join(path.dirname(TARGET), 'perf-rev');
  if (!existsSync(path.join(source, 'rust'))) {
    mkdirSync(source, {recursive: true});
    const tar = spawnSync('sh', ['-c', `git archive ${sha} rust scripts package.json | tar -x -C "${source}"`], {cwd: root, stdio: 'inherit'});
    if (tar.status !== 0) throw Error('git archive failed');
  }
  build(source, target);
  const keep = path.join(source, 'built');
  mkdirSync(keep, {recursive: true});
  for (const [from, to] of [['release/examples/callback_cost', 'callback_cost'], ['wasm32-unknown-unknown/web/note_browser_audio.wasm', 'engine.wasm']])
    spawnSync('cp', [path.join(target, from), path.join(keep, to)]);
  return {bin: path.join(keep, 'callback_cost'), wasm: path.join(keep, 'engine.wasm'), label: sha};
}
async function compare() {
  let a = {bin: opt('a-bin'), wasm: opt('a-wasm'), label: opt('a-label', 'A')}, b = {bin: opt('b-bin'), wasm: opt('b-wasm'), label: opt('b-label', 'B')};
  if (opt('a-rev')) a = revBuild(opt('a-rev'));
  if (opt('b-rev')) b = revBuild(opt('b-rev'));
  const rounds = Number(opt('rounds', 3)), rows = [];
  mkdirSync(OUT, {recursive: true});
  if (a.bin && b.bin) for (const c of COMPARE_DESKTOP) {
    const ra = [], rb = [];
    for (let k = 0; k < rounds; k++) {
      ra.push((await measured(() => desktop(c.args, c.env, {unpaced: true, bin: a.bin}))).mean_ms);
      rb.push((await measured(() => desktop(c.args, c.env, {unpaced: true, bin: b.bin}))).mean_ms);
    }
    rows.push({engine: 'desktop', case: c.name, unit: 'ms per callback (mean)', a: ra, b: rb});
    log(`  ${c.name}: ${a.label} ${fx(median(ra), 3)}  ${b.label} ${fx(median(rb), 3)}`);
  }
  if (a.wasm && b.wasm) for (const c of COMPARE_WEB) {
    const ra = [], rb = [];
    for (let k = 0; k < rounds; k++) {
      ra.push((await measured(() => web([c], ['--skip=30', '--seconds=6'], a.wasm))).results[0].median);
      rb.push((await measured(() => web([c], ['--skip=30', '--seconds=6'], b.wasm))).results[0].median);
    }
    rows.push({engine: 'web (Node)', case: c, unit: 'ms per quantum (median)', a: ra, b: rb});
    log(`  ${c}: ${a.label} ${fx(median(ra), 3)}  ${b.label} ${fx(median(rb), 3)}`);
  }
  const report = {a, b, rounds, rows, machine: machine()};
  writeFileSync(path.join(OUT, 'compare.json'), JSON.stringify(report, null, 1));
  log(`\nCompare (${rounds} rounds each, alternating, unpaced; median of the rounds; lower is faster)\n`);
  log(`| engine | case | ${a.label} | ${b.label} | change |`);
  log('|---|---|---|---|---|');
  for (const r of rows) { const ma = median(r.a), mb = median(r.b); log(`| ${r.engine} | ${r.case} (${r.unit}) | ${fx(ma, 3)} | ${fx(mb, 3)} | ${fx(100 * (mb - ma) / ma)} % |`); }
  log('\nJSON: ' + path.join(OUT, 'compare.json'));
}

function machine() {
  const git = spawnSync('git', ['rev-parse', '--short', 'HEAD'], {cwd: root, encoding: 'utf8'}).stdout.trim();
  const dirty = spawnSync('git', ['status', '--porcelain'], {cwd: root, encoding: 'utf8'}).stdout.trim() !== '';
  return {date: new Date().toISOString(), commit: git + (dirty ? ' (with uncommitted changes)' : ''), cpu: cpus()[0]?.model, cores: cpus().length,
    memoryGB: Math.round(totalmem() / 2 ** 30), node: process.version, quick: QUICK, bin: BIN, wasm: WASM, core: CORE};
}

// ===== The plain report.
function report(data) {
  const lines = [], p = s => lines.push(s);
  const d = data.desktop, w = data.web, k = data.keys, dev = data.device;
  p(`# NOTE engine benchmark, ${data.machine.date.slice(0, 10)} (${data.machine.commit}; ${data.machine.cpu}${data.machine.quick ? '; quick' : ''})`);
  const bufferMs = f => `${f} (${fx(ms(f), 1)} ms)`;
  if (d) {
    p('\n## Desktop: how much before it breaks up');
    p('Most voices one instrument plays at once (song chords on one track, a new chord every 2 s) before callbacks miss their deadline. "keeps up" = it never broke up: the engine\'s 96-voice limit came first; the share is the busiest moments (99.9 %) with every voice sounding.\n');
    const ids = [...new Set(d.capacity.map(c => c.id))];
    const fr = [...new Set(d.capacity.map(c => c.frames))];
    p('| instrument | ' + fr.map(bufferMs).join(' | ') + ' |');
    p('|---|' + fr.map(() => '---|').join(''));
    for (const id of ids) p(`| ${NAME[id] || 'Drums (voices of the kit on every 16th)'} | ` + fr.map(f => capCell(d.capacity.filter(c => c.id === id && c.frames === f), id === 'drums')).join(' | ') + ' |');
    p('\n## Desktop: four dense tracks of each instrument (share of the deadline: typical / busiest 0.1 % / worst; late callbacks a minute)\n');
    const tf = [...new Set(d.tracks.map(c => c.frames))];
    p('| four tracks of | ' + tf.map(bufferMs).join(' | ') + ' |');
    p('|---|' + tf.map(() => '---|').join(''));
    for (const id of [...new Set(d.tracks.map(c => c.id))]) p(`| ${NAME[id] || 'Drums (groove)'} | ` + tf.map(f => shareCell(d.tracks.filter(c => c.id === id && c.frames === f))).join(' | ') + ' |');
    p('\n## Desktop: songs (typical / busiest 0.1 % / worst; late callbacks a minute)\n');
    const sf = [...new Set(d.songs.map(c => c.frames))];
    p('| song | ' + sf.map(bufferMs).join(' | ') + ' |');
    p('|---|' + sf.map(() => '---|').join(''));
    for (const n of [...new Set(d.songs.map(c => c.name))]) p(`| ${n} | ` + sf.map(f => shareCell(d.songs.filter(c => c.name === n && c.frames === f))).join(' | ') + ' |');
    p('\n## Desktop: headroom in voices (the player\'s chords added on top, up to 32 keys)\n');
    for (const n of ['ordinary', 'worst']) for (const f of [...new Set(d.headroom.map(h => h.frames))]) {
      const hs = d.headroom.filter(h => h.name === n && h.frames === f);
      if (!hs.length) continue;
      const broke = hs.filter(h => h.capacity.broke).length;
      p(`- ${n}, ${bufferMs(f)}: ${broke ? `breaks up in ${broke} of ${hs.length} runs, after about ${median(hs.map(h => h.capacity.played))} more keys` : `keeps up with ${median(hs.map(h => h.capacity.played))} more keys held (${median(hs.map(h => h.capacity.maxVoices))} voices sounding)`}; busiest moments then ${fx(median(hs.map(h => h.capacity.lastP999)))} %`);
    }
    p('\n## Desktop: misses a minute\n');
    if (!d.minute.length) p('(a minute-long run per song in the full mode only; the songs above give late callbacks a minute too)');
    for (const m of d.minute) p(`- ${m.name}, ${bufferMs(m.frames)}: ${m.json.late} late callbacks in ${fx(m.json.seconds, 0)} s (${fx(m.json.late_per_minute, 2)} a minute)${m.unreliable ? ' (machine busy: unreliable)' : ''}`);
    p('\n## Desktop: nothing playing\n');
    for (const f of [...new Set(d.idle.map(i => i.frames))]) for (const s of [0, 35]) {
      const xs = d.idle.filter(i => i.frames === f && i.skip === s);
      if (xs.length) p(`- ${bufferMs(f)}, ${s ? 'after start-up (35 s)' : 'just started'}: ${fx(median(xs.map(x => x.json.median)))} % typical, ${fx(median(xs.map(x => x.json.worst)))} % worst`);
    }
    if (d.peakMemoryBytes) p(`\nPeak memory of the engine process in the worst case: ${fx(d.peakMemoryBytes / 2 ** 20, 0)} MB.`);
  }
  if (w) {
    p('\n## Web (the engine WebAssembly in Node, 128-frame quanta, 2.67 ms each; "half speed" = every cost doubled, a simulation of an older laptop)\n');
    for (const slow of [1, 2]) {
      if (!w.runs.some(r => r.slow === slow)) continue;
      const label = slow === 2 ? 'half speed' : 'full speed';
      const caps = w.runs.filter(r => r.what === 'capacity' && r.slow === slow);
      p(`### ${label}`);
      p('| instrument | most voices before it breaks up | four dense tracks (typical ms, share of quanta over) |');
      p('|---|---|---|');
      for (const id of [...new Set(caps.map(c => c.id))]) {
        const cs = caps.filter(c => c.id === id), ts = w.runs.filter(r => r.what === 'tracks' && r.slow === slow && r.id === id);
        // The web's segments are in ms: the busiest moments as a share of the quantum.
        p(`| ${NAME[id]} | ${capCell(cs.map(c => ({...c, capacity: {...c.capacity, lastP999: c.capacity.lastP999 == null ? null : 100 * c.capacity.lastP999 / c.results[0].budget}})), false)} | ${fx(median(ts.map(t => t.results[0].median)), 2)} ms, ${fx(median(ts.map(t => 100 * t.results[0].over)))} % over |`);
      }
      for (const what of ['idle start', 'idle steady', 'ordinary start', 'ordinary', 'worst', 'drums']) {
        const xs = w.runs.filter(r => r.what === what && r.slow === slow);
        if (xs.length) p(`- ${what}: ${fx(median(xs.map(x => x.results[0].median)), 2)} ms typical, ${fx(median(xs.map(x => x.results[0].p999)), 2)} ms busiest 0.1 %, ${fx(median(xs.map(x => 100 * x.results[0].median / x.results[0].budget)))} % of the time used, ${fx(median(xs.map(x => x.results[0].overPerMinute)), 1)} quanta over a minute`);
      }
      p('');
    }
  }
  if (k) {
    p('\n## Key to sound inside the engine (ms from the key reaching the engine to its first sample in the output it renders / to -40 dBFS; desktop with the app\'s lead at each buffer; the buffer and the device come on top)\n');
    if (k.desktop?.length) {
      p('| instrument | ' + k.desktop.map(x => 'desktop ' + x.frames).join(' | ') + ' | web |');
      p('|---|' + k.desktop.map(() => '---|').join('') + '---|');
      for (const [id, name] of SUITE) {
        // The run had no device, so its lead was 12 ms; the app's lead at this buffer (control::start_lead) is added.
        // First sound: key 48, the only one struck after true silence (the later keys follow the last one's tail). Clearly
        // heard: the median time to -40 dBFS of the three keys.
        const cell = (first, m40) => `${fx(first, 1)} / ${fx(m40, 1)}`;
        const cells = k.desktop.map(x => { const r = x.keys.find(r => r.id === id && r.path === 'computer'), add = (x.app_lead_ms ?? 12) - (x.test_lead_ms ?? 12);
          return r ? cell(r.trials[0].first_ms + add, median(r.trials.map(t => t.m40_ms)) + add) : '–'; });
        const wr = (k.web || []).find(r => r.instrument === id);
        if (cells.some(c => c !== '–') || wr) p(`| ${name} | ${cells.join(' | ')} | ${wr ? cell(wr.keys[0].first, median(wr.keys.map(t => t.m40))) : '–'} |`);
      }
    }
  }
  if (dev) p(`\nDefault output device: ${dev.name} (${dev.transport}), ${dev.rate} Hz, its buffer now ${dev.buffer_frames} frames; device latency ${dev.latency_frames} frames (${fx(ms(dev.latency_frames), 2)} ms), safety offset ${dev.safety_frames} (${fx(ms(dev.safety_frames), 2)} ms), stream latency ${dev.stream_latency_frames?.join(', ')} (${fx(ms(dev.stream_latency_frames?.[0] || 0), 2)} ms).`);
  if (data.browser) {
    p('\n## Real browser (headless test Chrome, AudioWorklet, latencyHint interactive)\n');
    for (const r of data.browser.runs) p(`- ${r.name}: ${r.maxVoices} voices, median ${fx(r.medianMs, 2)} ms, p99 ${fx(r.p99Ms, 2)}, worst ${fx(r.worstMs, 2)}; quanta over ${r.overruns}/${r.quanta}; device callbacks over ${r.callbacksOver}/${r.callbacks}; half speed callbacks over ${r.halfSpeed?.callbacksOver}; base latency ${fx(1000 * r.baseLatency, 1)} ms, output latency ${fx(1000 * r.outputLatency, 1)} ms, ${r.sampleRate} Hz`);
  }
  return lines.join('\n');
}
function capCell(runs, drums) {
  if (!runs.length) return '–';
  const broke = runs.filter(r => r.capacity.broke);
  if (broke.length * 2 > runs.length) {
    const played = median(broke.map(r => r.capacity.played)), voices = median(broke.map(r => r.capacity.voices));
    return `${drums ? played + ' drums' : played + ' keys'} (${voices} voices)` + (broke.length < runs.length ? ` (${broke.length}/${runs.length} runs broke)` : '');
  }
  const p999 = median(runs.map(r => r.capacity.lastP999));
  return `keeps up: ${median(runs.map(r => r.capacity.maxVoices))} voices` + (p999 != null && !drums ? `, ${fx(p999, 0)} %` : '') + (broke.length ? ` (${broke.length}/${runs.length} broke)` : '');
}
function shareCell(runs) {
  if (!runs.length) return '–';
  const j = runs.map(r => r.json), m = k => median(j.map(x => x[k]));
  const unreliable = runs.some(r => r.unreliable) ? '*' : '';
  return `${fx(m('median'), 0)} / ${fx(m('p999'), 0)} / ${fx(m('worst'), 0)} %, ${fx(m('late_per_minute'), 1)}${unreliable}`;
}

// ===== Main.
if (opt('report')) {
  log(report(JSON.parse(readFileSync(path.join(opt('report'), 'baseline.json'), 'utf8'))));
} else if (flag('compare')) {
  await compare();
} else {
  if (flag('build')) build();
  for (const f of [BIN, CORE, WASM]) if (!existsSync(f)) throw Error(`missing ${f}: run with --build (or pass --bin/--wasm/--core)`);
  mkdirSync(OUT, {recursive: true});
  // --only=<steps> into an earlier run's folder adds to its baseline.json (e.g. the browser run after the rest).
  const earlier = path.join(OUT, 'baseline.json');
  const data = opt('only') && existsSync(earlier) ? {...JSON.parse(readFileSync(earlier, 'utf8')), added: {machine: machine(), only}} : {machine: machine(), only};
  const save = () => writeFileSync(path.join(OUT, 'baseline.json'), JSON.stringify(data, null, 1));
  log(`NOTE engine benchmark → ${OUT}${QUICK ? ' (quick)' : ''}; load ${loadavg().map(x => fx(x, 2)).join(' ')}`);
  const steps = {device: runDevice, keys: runKeys, desktop: runDesktop, web: runWeb, browser: runBrowser};
  for (const name of ['device', 'keys', 'desktop', 'web', 'browser']) if (only.includes(name)) { await steps[name](data); save(); }
  data.finished = new Date().toISOString();
  save();
  const text = report(data);
  writeFileSync(path.join(OUT, 'report.md'), text + '\n');
  log('\n' + text + '\n\nJSON: ' + path.join(OUT, 'baseline.json') + '\nReport: ' + path.join(OUT, 'report.md'));
}
