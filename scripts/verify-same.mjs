#!/usr/bin/env node
/* "Looks and sounds the same" gate, reproducible from the repo: the working tree against an earlier commit.

   npm run verify:same -- --against a03d6be                 UI shots (every surface, 1440 and 390) and the scene smoke
   npm run verify:same -- --against a03d6be --mobile        also the smoke at 390x844@3 with touch
   npm run verify:same -- --against a03d6be --only ui       just the UI shots (or --only smoke)
   npm run verify:same -- --against a03d6be --reuse         keep an earlier capture of that commit (same labels) if present
   npm run verify:same -- --against a03d6be --keep          leave the export in place afterwards
   npm run verify:same -- --against a03d6be --base-only     capture the commit only (then --reuse later compares to it)

   1. Exports the commit with `git archive` into dist/verify-same/<short> (gitignored, on the drive the repo is on), copies
      in the gitignored Signal footage (scenes/signal/assets/**.mp4) from the working tree and builds its TypeScript with
      this checkout's compiler (the export's own scripts/build-ts.mjs, NOTE_TYPESCRIPT). One export at a time: it stops
      if dist/verify-same already holds another.
   2. Builds the working tree (scripts/build-ts.mjs).
   3. Runs this checkout's harnesses on both, so both builds are measured the same way: scripts/ui-shots.mjs --root
      (artifacts/ui/same-<short> and same-work-<short>, --dom) and scripts/smoke.mjs --root (artifacts/smoke/…), each
      then --compare.
   4. Prints one summary: UI shots differing (zero tolerance; rect and a11y changes), smoke rows flagged outside the
      volatile Signal rows, and live WebGL contexts after the scene cycle.
   5. Deletes the export (also when a step fails or the run is interrupted), unless --keep.

   The harnesses drive the page through the `?test` facade (window.__vizi), so the commit must be from Phase 5b on; for
   an older one run that commit's own scripts (docs/testing.md). Exit code: 0 when nothing differs or is flagged, 1
   otherwise, 2 on a usage or setup error. Silent: Chrome runs with --mute-audio and every page gets ?mute=1. Sound has
   its own baseline (tests/fixtures/render-hashes.txt, checked by npm run test:quick), which needs no export. */
import {execFileSync, spawnSync} from 'node:child_process';
import {cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync} from 'node:fs';
import {dirname, join, relative} from 'node:path';
import {fileURLToPath} from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const argv = process.argv.slice(2), opt = {against: null, only: null, mobile: false, reuse: false, keep: false, baseOnly: false};
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (a === '--against') opt.against = argv[++i];
  else if (a === '--only') opt.only = argv[++i];
  else if (a === '--mobile') opt.mobile = true;
  else if (a === '--reuse') opt.reuse = true;
  else if (a === '--keep') opt.keep = true;
  else if (a === '--base-only') opt.baseOnly = true;
  else { console.error(`unknown option ${a}; see the header of scripts/verify-same.mjs`); process.exit(2); }
}
if (!opt.against || (opt.only && !['ui', 'smoke'].includes(opt.only))) { console.error('usage: npm run verify:same -- --against <commit> [--only ui|smoke] [--mobile] [--reuse] [--keep]'); process.exit(2); }

const git = (...args) => execFileSync('git', args, {cwd: ROOT, encoding: 'utf8'}).trim();
let sha;
try { sha = git('rev-parse', '--verify', opt.against + '^{commit}'); } catch { console.error('not a commit: ' + opt.against); process.exit(2); }
const short = sha.slice(0, 7), base = 'same-' + short, work = 'same-work-' + short;
const EXPORTS = join(ROOT, 'dist', 'verify-same'), dir = join(EXPORTS, short);
const node = (args, cwd = ROOT, env = {}) => spawnSync(process.execPath, args, {cwd, stdio: 'inherit', env: {...process.env, ...env}}).status;

// ---- the export: removed however the run ends
let exported = false;
const removeExport = () => {
  if (!exported || opt.keep) return;
  try { rmSync(dir, {recursive: true, force: true, maxRetries: 5}); } catch (_) {}
  try { if (!readdirSync(EXPORTS).filter(f => !f.startsWith('._')).length) rmSync(EXPORTS, {recursive: true, force: true}); } catch (_) {}
  exported = false;
};
process.on('exit', removeExport);
for (const [signal, code] of [['SIGINT', 130], ['SIGTERM', 143], ['SIGHUP', 129]]) process.on(signal, () => { removeExport(); process.exit(code); });

const wantUI = opt.only !== 'smoke', wantSmoke = opt.only !== 'ui';
const have = (kind, label) => existsSync(join(ROOT, 'artifacts', kind, label, 'report.json'));
const needBase = !opt.reuse || (wantUI && !have('ui', base)) || (wantSmoke && !have('smoke', base)) || (wantSmoke && opt.mobile && !have('smoke', base + '-phone'));

if (needBase) {
  if (existsSync(EXPORTS)) {
    const others = readdirSync(EXPORTS).filter(f => !f.startsWith('._') && f !== short);
    if (others.length) { console.error(`dist/verify-same already holds ${others.join(', ')}: one export at a time (delete it first).`); process.exit(2); }
  }
  rmSync(dir, {recursive: true, force: true});
  mkdirSync(dir, {recursive: true}); exported = true;
  console.log(`exporting ${short} to ${relative(ROOT, dir)}`);
  execFileSync('sh', ['-c', `git archive --format=tar ${sha} | tar -x -C "$0"`, dir], {cwd: ROOT, stdio: 'inherit'});
  // The Signal footage is gitignored: copy the working tree's.
  const footage = join(ROOT, 'scenes', 'signal', 'assets');
  let copied = 0;
  if (existsSync(footage)) for (const f of readdirSync(footage, {recursive: true})) {
    if (!/\.mp4$/.test(f) || /(^|\/)\._/.test(f)) continue;
    const to = join(dir, 'scenes', 'signal', 'assets', f); mkdirSync(dirname(to), {recursive: true}); cpSync(join(footage, f), to); copied++;
  }
  console.log(`copied ${copied} Signal footage files`);
  if (existsSync(join(dir, 'scripts', 'build-ts.mjs'))) {
    const status = node(['scripts/build-ts.mjs', '--no-ignore'], dir, {NOTE_TYPESCRIPT: join(ROOT, 'node_modules', 'typescript')});
    if (status !== 0) { console.error('the export did not build'); process.exit(2); }
  }
}
if (!opt.baseOnly && node(['scripts/build-ts.mjs']) !== 0) { console.error('the working tree did not build'); process.exit(2); }

const summary = [];
let bad = false;
if (wantUI) {
  const shots = label => ['scripts/ui-shots.mjs', '--out', 'artifacts/ui', '--label', label, '--viewports', '1440,390', '--dom'];
  if (needBase && node([...shots(base), '--root', dir]) !== 0) { console.error('UI shots of ' + short + ' failed'); process.exit(2); }
  if (opt.baseOnly) summary.push('UI shots of ' + short + ': artifacts/ui/' + base);
  else {
    if (node(shots(work)) !== 0) { console.error('UI shots of the working tree failed'); process.exit(2); }
    node(['scripts/ui-shots.mjs', '--out', 'artifacts/ui', '--compare', base, work]);
    const rows = JSON.parse(readFileSync(join(ROOT, 'artifacts', 'ui', `compare-${base}-vs-${work}`, 'compare.json'), 'utf8'));
    const differ = rows.filter(r => r.error || (r.pixels && !r.noise));
    summary.push(`UI shots: ${differ.length}/${rows.length} differ (${differ.map(r => r.name).join(', ') || 'none'}); ${rows.filter(r => r.rects.length).length} with rect changes, ${rows.filter(r => r.ax.length).length} with a11y changes, ${rows.filter(r => r.dom).length} with DOM lines`);
    bad ||= differ.length > 0;
  }
}
if (wantSmoke) {
  for (const [suffix, flags] of [['', []], ...(opt.mobile ? [['-phone', ['--mobile']]] : [])]) {
    const run = label => ['scripts/smoke.mjs', '--label', label + suffix, ...flags];
    if (needBase && node([...run(base), '--root', dir]) !== 0) { console.error('smoke of ' + short + ' failed'); process.exit(2); }
    if (opt.baseOnly) { summary.push('smoke' + suffix + ' of ' + short + ': artifacts/smoke/' + base + suffix); continue; }
    if (node(run(work)) !== 0) { console.error('smoke of the working tree failed'); process.exit(2); }
    node(['scripts/smoke.mjs', '--compare', base + suffix, work + suffix]);
    const c = JSON.parse(readFileSync(join(ROOT, 'artifacts', 'smoke', `compare-${base + suffix}-vs-${work + suffix}`, 'compare.json'), 'utf8'));
    const flagged = c.rows.filter(r => r.flag), volatile = c.rows.filter(r => r.volatile), max = Math.max(0, ...c.rows.filter(r => !r.error && !r.volatile && r.scene !== 'signal').map(r => r.mad));
    summary.push(`smoke${suffix}: ${flagged.length}/${c.rows.length} flagged outside Signal (${flagged.map(r => `${r.scene}-${r.look}-${r.phase}`).join(', ') || 'none'}), ${volatile.length} Signal rows to judge by eye; non-Signal max diff ${max.toFixed(3)}; live WebGL contexts after the cycle ${c.contextsAfterCycle.a} → ${c.contextsAfterCycle.b}`);
    bad ||= flagged.length > 0 || c.contextsAfterCycle.a !== c.contextsAfterCycle.b;
  }
}
removeExport();
console.log(`\nverify:same, working tree vs ${short}\n` + summary.map(s => '  ' + s).join('\n'));
process.exit(bad ? 1 : 0);
