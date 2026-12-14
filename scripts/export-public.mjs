#!/usr/bin/env node
/* Make the public repo's tree from a commit of this one.

     node scripts/export-public.mjs --out=<dir> [<commit>]      (npm run export:public -- --out=<dir>)

   <commit> defaults to HEAD. It takes `git archive <commit>`, leaves out what EXCLUDE below lists (with the reason for
   each), checks what is left (SCAN: personal emails, local paths, hosting ids, films, archives, large files, macOS ._
   files) and, only if the check passes, makes a new Git repository in <dir> with one commit, "NOTE <version>", by
   NOTE contributors. It never adds a remote and never pushes: publishing is a separate, deliberate step.

   <dir> must not exist, or be empty, or be an earlier export (--force replaces an earlier export; nothing else).
   Put it on an APFS disk: an exFAT one adds ._ files. The export uses a project no-reply address. */
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const AUTHOR = {name: 'NOTE contributors', email: 'prvctice@users.noreply.github.com'};
const MAX_BYTES = 5 * 1024 * 1024;
const MARKER = 'note-public-export';   // in the export's .git folder (never committed), so --force knows the folder

// ===== What the public tree leaves out. A path ending in / is a folder; * matches within one path part, ** across.
const EXCLUDE = [
  ['artifacts/', 'agent QA captures (screenshots, films, audio checks); local only'],
  ['output/', 'local render and QA output'],
  ['share/', 'local share output'],
  ['dist/', 'release packages are built, not kept'],
  ['deployment/', "the owner's hosting: CloudFront and S3 ids, deploy log"],
  ['mocks/', 'design mocks; nothing in the build uses them'],
  ['RELEASE-QA.md', 'dated release verification notes (September 2026)'],
  ['DESIGN.md', 'original project brief and private art direction'],
  ['design-qa.md', 'dated UI verification notes'],
  ['**/*.blend', "Blender sources that record the owner's local paths; the meshes they made ship as JSON and GLB"],
  ['note', "the owner's checkout launcher; it needs a runtime zip the public repo does not hold"],
  ['scripts/package-clone-runtime.py', "builds that runtime zip for the owner's QA; not needed to build or run NOTE"],
  ['assets/dreams/', 'an AI-generated atlas that nothing loads any more'],
  ['docs/', 'working notes, plans, audits, mocks and screenshots (about 870 files); DOCS_KEPT below stay'],
];
// docs/menu-design/references/ (third-party product pictures) and every dated report, handoff, per-pass plan, audit,
// history and image dump go with docs/. These stay: architecture, systems, the instrument format, testing, the
// build guide, the web host, the stock instruments, and the piano's reference-set licence.
const DOCS_KEPT = [
  'docs/DAW-SETUP.md',
  'docs/architecture.md', 'docs/ARCHITECTURE-MAP.md', 'docs/NOTE-ARCHITECTURE.svg', 'docs/SYSTEMS.md', 'docs/data.md',
  'docs/gain-staging.md', 'docs/testing.md', 'docs/device-setup.md', 'docs/device-acceptance.md', 'docs/note-interface.md',
  'docs/release/BUILD.md', 'docs/engine/BUDGET.md', 'docs/engine/PERFORMANCE.md', 'docs/mixer-rack/PROTOCOL.md',
  'docs/library/LIVE-STATUS.md',
  'docs/web/',                  // the web host and engine
  'docs/instruments/',          // the stock instruments, one page each
  'docs/piano/reference-bank/', // the Salamander reference set's manifest and CC BY 3.0 licence (read by tests)
  ...['README', 'native-audio', 'native-window-dsp', 'rust-core', 'rust-recording', 'ts-ui', 'web-scenes']
    .map(f => `docs/state-machines/${f}.md`),
  ...['AUDIO-ASSETS', 'AUDIO-HOST', 'AUDIO-PREPARATION-SERVICES', 'AUDIO-TRACKS', 'BROWSER-AUDIO-BOUNDARY',
    'BROWSER-VOICE-SESSION', 'CLICK-DSP', 'COMPRESSOR-DSP', 'CYCLE-RECORDING', 'DESKTOP-DEPENDENCIES', 'FILTERS',
    'IMPLEMENTATION', 'INSTRUMENT-CATALOG', 'LIBRARY', 'LOOP-PERSISTENCE', 'MARQUEE', 'METERS',
    'MIXER-DSP', 'NATIVE', 'NATIVE-MIXER', 'NATIVE-TRACKS', 'NOTE-COMMANDS', 'ORGAN-CABINET', 'OUTPUT-GUARD',
    'PART-CLIPBOARD', 'PART-INTERIORS', 'PIANO-FELT', 'QA-BACKGROUND', 'REGION-COMMANDS', 'REGION-CONTEXT',
    'REGION-GESTURES', 'REGION-NOTE-PREVIEWS', 'REGION-SPANS', 'RHODES-CONTROL', 'RHODES-DSP', 'ROOM-DSP',
    'RUST-BUILD-OUTPUTS', 'SAMPLE-READINESS', 'SAMPLE-SOURCE', 'SAMPLED-OWNERSHIP', 'SHARED-RENDERER',
    'SIGNATURE-SOUNDS', 'STOCK-BELLS', 'STOCK-PIANO', 'STRIP-DSP', 'SUITE-KEYS', 'SUITE-ORGAN-WAVES', 'TIMELINE',
    'VOICE-CONTROL', 'VOICE-SESSION', 'WAVEFORMS', 'WAVESHAPER', 'WEB-NOTE-GESTURES'].map(f => `docs/rust/${f}.md`),
];

// ===== What the scan refuses. Paths under these placeholder names are examples in tests and docs, not anyone's disk.
const PLACEHOLDER_USERS = /^\/Users\/(?:you|me|x|yours|name|Shared)(?![\w-])/;
const PLACEHOLDER_VOLUMES = /^\/Volumes\/(?:My Drive|Music|External)(?![\w-])/;
const PERSONAL_MAIL = /[A-Za-z0-9._%+-]+@(?:gmail|googlemail|icloud|me|mac|hotmail|outlook|live|yahoo|proton|protonmail|aol)\.(?:com|me)\b/gi;
const HOSTING = [
  [/\/private\/tmp\/(?:claude-\d+|[^\s/]*\/[-]?(?:Users|Volumes)-)|\/private\/var\/folders\//, 'a private scratch path'],
  [/\bAKIA[0-9A-Z]{16}\b|\bASIA[0-9A-Z]{16}\b/, 'an AWS access key id'],
  [/arn:aws:[a-z0-9-]+:/, 'an AWS resource name'],
  [/\b[a-z0-9]{13,14}\.cloudfront\.net\b/, 'a CloudFront domain'],
  [/\bE(?=[0-9A-Z]{12,13}\b)(?=[A-Z]*[0-9])(?=[0-9]*[A-Z])[0-9A-Z]{12,13}\b/, 'a CloudFront distribution id'],
  [/\bI(?=[0-9A-Z]{13,25}\b)(?=(?:[A-Z]*[0-9]){3})(?=(?:[0-9]*[A-Z]){3})[0-9A-Z]{13,25}\b/, 'a CloudFront invalidation id'],
  [/\baws_secret_access_key\b|-----BEGIN [A-Z ]*PRIVATE KEY-----/, 'a secret key'],
];
const BANNED_EXT = /\.(?:mp4|mov|zip|p8|p12|pfx|cer|mobileprovision|provisionprofile|key|keychain|keychain-db|dmg|pkg)$/i;

// ===== Arguments.
const args = process.argv.slice(2);
const outArg = args.find(a => a.startsWith('--out='))?.slice(6);
const force = args.includes('--force');
const rev = args.find(a => !a.startsWith('--')) || 'HEAD';
const fail = message => { console.error('export-public: ' + message); process.exit(1); };
if (!outArg) fail('name the folder: --out=<dir>');
const out = path.resolve(outArg);
if ((out + path.sep).startsWith(path.resolve(root) + path.sep)) fail('the export goes outside this repo');
const git = (cwd, gitArgs, options = {}) => {
  const r = spawnSync('git', gitArgs, {cwd, encoding: 'utf8', maxBuffer: 1 << 28, ...options});
  if (r.status !== 0) fail('git ' + gitArgs.join(' ') + ' failed: ' + (r.stderr || '').trim());
  return r.stdout;
};
const sha = git(root, ['rev-parse', '--verify', rev + '^{commit}']).trim();

// ===== 1. The folder.
if (fs.existsSync(out) && fs.readdirSync(out).length) {
  if (!force) fail(out + ' is not empty (use --force to replace an earlier export)');
  if (!fs.existsSync(path.join(out, '.git', MARKER))) fail(out + ' is not an earlier export; it is left as it is');
  fs.rmSync(out, {recursive: true, force: true});
}
fs.mkdirSync(out, {recursive: true});

// ===== 2. The commit's files, then the leaving out.
const unpack = spawnSync('sh', ['-c', 'git -C "$1" archive --format=tar "$2" | tar -x -C "$3"', 'sh', root, sha, out], {stdio: 'inherit'});
if (unpack.status !== 0) fail('git archive | tar failed');
const glob = pattern => new RegExp('^' + pattern.split('**/').map(p => p.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '[^/]*')).join('(?:.*/)?') + '$');
const matches = (entry, file) => entry.endsWith('/') ? file.startsWith(entry) : entry.includes('*') ? glob(entry).test(file) : file === entry;
const keptDoc = file => DOCS_KEPT.some(k => matches(k, file));
const walk = (dir, rel = '') => fs.readdirSync(dir, {withFileTypes: true}).flatMap(d => {
  const r = rel ? rel + '/' + d.name : d.name;
  return d.isDirectory() ? walk(path.join(dir, d.name), r) : [r];
});
const left = new Map(EXCLUDE.map(([entry]) => [entry, 0]));
for (const file of walk(out).filter(f => !f.startsWith('.git/'))) {
  const entry = EXCLUDE.find(([e]) => matches(e, file) && !(e === 'docs/' && keptDoc(file)));
  if (!entry) continue;
  fs.rmSync(path.join(out, file));
  left.set(entry[0], left.get(entry[0]) + 1);
}
const prune = dir => { for (const d of fs.readdirSync(dir, {withFileTypes: true})) if (d.isDirectory()) prune(path.join(dir, d.name)); if (dir !== out && !fs.readdirSync(dir).length) fs.rmdirSync(dir); };
prune(out);
for (const k of DOCS_KEPT) if (!walk(out).some(f => matches(k, f))) console.warn('note: kept doc not in this commit: ' + k);

// ===== 3. A new repository with every file staged (also ones the tree's .gitignore names: the archive is the truth).
git(out, ['init', '-q', '--template=', '-b', 'main']);
fs.writeFileSync(path.join(out, '.git', MARKER), `exported from ${sha}\n`);
git(out, ['add', '-A', '-f', '.']);
const files = git(out, ['ls-files', '-z']).split('\0').filter(Boolean);

// ===== 4. The scan, before anything is committed.
const problems = [];
const blendText = file => {
  const r = spawnSync('zstd', ['-dc', file], {maxBuffer: 1 << 30});
  return r.status === 0 ? r.stdout.toString('latin1') : null;
};
let bytes = 0;
for (const file of files) {
  const full = path.join(out, file), size = fs.statSync(full).size;
  bytes += size;
  const name = path.basename(file);
  if ((/\.pem$/i.test(file) && file !== 'scripts/update-public.pem') || /^\.env(?:\.|$)/.test(name) || /\.app\//i.test(file))
    problems.push([file, 'credential or distribution file']);
  if (name.startsWith('._')) problems.push([file, 'a macOS ._ file']);
  if (BANNED_EXT.test(file)) problems.push([file, 'a restricted file type (' + path.extname(file) + ')']);
  if (size > MAX_BYTES) problems.push([file, `larger than 5 MB (${(size / 1048576).toFixed(1)} MB)`]);
  let text = fs.readFileSync(full).toString('latin1');
  if (/\.blend$/i.test(file) && text.startsWith('\x28\xb5\x2f\xfd')) text += blendText(full) ?? '';
  for (const m of text.matchAll(/\/(?:Users|Volumes)\/[^\s'"`)\]}<>,;]{0,60}/g)) {
    const at = text.slice(m.index, m.index + 40);   // the match stops at a space; a placeholder may hold one
    if (PLACEHOLDER_USERS.test(at) || PLACEHOLDER_VOLUMES.test(at)) continue;
    problems.push([file, 'a local path']);
  }
  for (const m of text.matchAll(PERSONAL_MAIL)) problems.push([file, 'a personal email address']);
  // Ids are looked for in text only: binary data (models, images) is full of id-shaped runs of letters.
  if (!text.slice(0, 8192).includes('\0')) for (const [re, what] of HOSTING) { const m = re.exec(text); if (m) problems.push([file, what]); }
}
if (problems.length) {
  const seen = new Set();
  for (const [file, what] of problems) { const line = file + ': ' + what; if (!seen.has(line)) { seen.add(line); console.error('  ' + line); } }
  fail(`${seen.size} problem(s) in the tree; nothing was committed. Fix them in the source (or EXCLUDE them here) and export again.`);
}

// ===== 5. The one commit.
const version = fs.readFileSync(path.join(out, 'src-tauri/Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)?.[1];
if (!version) fail('no version in src-tauri/Cargo.toml');
const who = `${AUTHOR.name} <${AUTHOR.email}>`;
git(out, ['-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', '-c', 'user.name=' + AUTHOR.name, '-c', 'user.email=' + AUTHOR.email,
  'commit', '-q', '--author=' + who, '-m', 'NOTE ' + version]);
if (git(out, ['remote']).trim()) fail('the export has a remote; it must not');

const mb = n => (n / 1048576).toFixed(1) + ' MB';
const gitBytes = walk(path.join(out, '.git')).reduce((n, f) => n + fs.statSync(path.join(out, '.git', f)).size, 0);
console.log(`Exported ${sha.slice(0, 12)} to ${out}`);
console.log(`  commit ${git(out, ['rev-parse', '--short=12', 'HEAD']).trim()} "NOTE ${version}" by ${who}, no remote`);
console.log(`  ${files.length} files, ${mb(bytes)} (the .git folder: ${mb(gitBytes)})`);
console.log('  left out:');
for (const [entry, reason] of EXCLUDE) console.log(`    ${String(left.get(entry)).padStart(5)}  ${entry}  (${reason})`);
console.log('  scan: no personal emails, local paths, hosting ids, films, archives, ._ files or files over 5 MB');
