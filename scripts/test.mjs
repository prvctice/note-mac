#!/usr/bin/env node
/* Every Node test: the files scripts/test-files.mjs finds (no browser). It is step 1 of `npm test`.

   node scripts/test.mjs                 run them all except those listed in SLOW
   node scripts/test.mjs --slow          also run the slow ones
   node scripts/test.mjs ink note-       only tests whose path under tests/ contains any of the words
   node scripts/test.mjs --jobs 4        concurrency cap (default: min(cpus, 6))
   node scripts/test.mjs --timeout 90    per-test timeout in seconds (default 60; SLOW tests get 300)
   node scripts/test.mjs --list          print the classification and exit
   node scripts/test.mjs --verbose       print every test's output, not just failures

   The Rust website build runs once first, so tests use the compiled WASM and emitted browser adapters.
   Each file runs as `node <file>` from the repo root and passes when it exits 0. Files directly in tests/ load the Rust
   core first (tests/lib/rust-test-backend.cjs). Exit code is 1 when any test fails or times out. */
import {spawn, spawnSync} from 'node:child_process';
import {cpus} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {nodeTests} from './test-files.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

// Never run automatically: one-line reason each.
const SKIP = {};
// Run only with --slow.
const SLOW = {
  'cumulus-long-run.mjs': 'Cumulus through two simulated hours on four formations (builds its cloud templates when the bake is missing, ~2 min)',
};
// Slow tests that need longer than the slow default (300 s), in seconds.
const TIMEOUTS = {};
// Arguments of the tests that need them: web-control takes the interface core and the web engine.
const ARGS = {'web/web-control.mjs': ['assets/wasm/note_core.wasm', 'assets/wasm/note_engine.wasm']};

const argv = process.argv.slice(2), opt = {slow: false, list: false, verbose: false, jobs: Math.min(cpus().length, 6), timeout: 60, only: []};
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (a === '--slow') opt.slow = true;
  else if (a === '--list') opt.list = true;
  else if (a === '--verbose' || a === '-v') opt.verbose = true;
  else if (a === '--jobs' || a === '-j') opt.jobs = Math.max(1, Number(argv[++i]) || 1);
  else if (a === '--timeout') opt.timeout = Math.max(1, Number(argv[++i]) || 60);
  else if (a === '--help' || a === '-h') { console.log('usage: node scripts/test.mjs [--slow] [--jobs N] [--timeout s] [--list] [--verbose] [name ...]'); process.exit(0); }
  else opt.only.push(a);
}

const files = nodeTests();
const plan = files.map(f => ({file: f, state: SKIP[f] ? 'skip' : SLOW[f] && !opt.slow ? 'slow' : 'run', why: SKIP[f] || SLOW[f] || ''}))
  .filter(t => !opt.only.length || opt.only.some(w => t.file.includes(w)));
for (const k of [...Object.keys(SKIP), ...Object.keys(SLOW)]) if (!files.includes(k)) console.warn(`warning: ${k} is classified but missing from tests/`);

if (opt.list) {
  for (const t of plan) console.log(`${t.state.padEnd(5)} ${t.file}${t.why ? '  - ' + t.why : ''}`);
  process.exit(0);
}

function run(t) {
  return new Promise(resolve => {
    const start = performance.now(), limit = (SLOW[t.file] ? Math.max(opt.timeout, TIMEOUTS[t.file] || 300) : opt.timeout) * 1000;
    const preload = t.file.includes('/') ? [] : ['-r', './tests/lib/rust-test-backend.cjs'];
    const child = spawn(process.execPath, [...preload, join('tests', t.file), ...(ARGS[t.file] || [])], {cwd: ROOT, env: {...process.env, NOTE_TEST_CORE: 'rust', FORCE_COLOR: '0'}});
    let out = '', timedOut = false;
    child.stdout.on('data', d => out += d); child.stderr.on('data', d => out += d);
    // Out of time: SIGTERM first, so a harness can kill its Chrome and remove its profile (tests/lib/chrome-profile.mjs),
    // then SIGKILL if it is still there 5 s later.
    let kill = null;
    const timer = setTimeout(() => { timedOut = true; child.kill('SIGTERM'); kill = setTimeout(() => child.kill('SIGKILL'), 5000); }, limit);
    child.on('close', code => {
      clearTimeout(timer); clearTimeout(kill);
      Object.assign(t, {ms: performance.now() - start, out, state: timedOut ? 'timeout' : code === 0 ? 'pass' : 'fail', code});
      resolve(t);
    });
  });
}

// The emitted .js of every .ts file must exist before any test loads it.
const build = spawnSync(process.execPath, [join(ROOT, 'scripts/build-rust.mjs')], {cwd: ROOT, encoding: 'utf8'});
if (build.status === 2 && /not installed/.test(build.stderr)) { console.error('TypeScript is not installed: run npm install'); process.exit(1); }
if (build.status !== 0) { process.stderr.write(build.stdout + build.stderr); console.error('Rust website build failed; no tests run.'); process.exit(1); }
console.log(build.stdout.trim());

const queue = plan.filter(t => t.state === 'run'), started = performance.now();
let next = 0;
async function worker() {
  while (next < queue.length) {
    const t = queue[next++]; await run(t);
    process.stdout.write(`${t.state === 'pass' ? '.' : 'F'}`);
  }
}
await Promise.all(Array.from({length: Math.min(opt.jobs, queue.length || 1)}, worker));
process.stdout.write('\n\n');

const bad = plan.filter(t => t.state === 'fail' || t.state === 'timeout');
for (const t of plan) if (opt.verbose ? t.out : bad.includes(t)) {
  const lines = t.out.trimEnd().split('\n');
  console.log(`---- ${t.file} (${t.state}${t.state === 'fail' ? ', exit ' + t.code : ''}) ----`);
  console.log((opt.verbose ? lines : lines.slice(-25)).join('\n') + '\n');
}
const w = Math.max(...plan.map(t => t.file.length), 4);
console.log(`${'test'.padEnd(w)}  result   time`);
for (const t of plan) {
  const time = t.ms == null ? '' : (t.ms / 1000).toFixed(1).padStart(5) + ' s';
  console.log(`${t.file.padEnd(w)}  ${t.state.toUpperCase().padEnd(7)}  ${time}${t.why && t.ms == null ? '  ' + t.why : ''}`);
}
const n = s => plan.filter(t => t.state === s).length;
console.log(`\n${n('pass')} passed, ${n('fail')} failed, ${n('timeout')} timed out, ${n('skip') + n('slow')} skipped${n('slow') ? ' (' + n('slow') + ' slow; use --slow)' : ''} · ${((performance.now() - started) / 1000).toFixed(1)} s`);
process.exit(bad.length ? 1 : 0);
