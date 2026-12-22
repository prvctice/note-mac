#!/usr/bin/env node
/* The Mac release (npm run release:mac), described in docs/release/BUILD.md.

   --universal builds both Apple silicon and Intel into dist/release-universal with a matching install.sh.
   By default builds NOTE for Apple silicon in release mode, signs it inside out, checks it, and writes to dist/release/:
     NOTE-mac-arm64.zip          the app (a version-free name, so releases/latest/download/ always finds it)
     NOTE-mac-arm64.zip.sha256   its checksum, in `shasum -a 256 -c` form (scripts/install.sh checks it)
     version.json                version, date, minimum macOS, size and checksum (for the in-app update notice)
   Nothing is uploaded or published.

   Local ad hoc builds do not select a developer identity or read a maintainer
   key. Official packages are prepared separately.

     node scripts/release-mac.mjs               build everything, then package, sign, check and zip
     node scripts/release-mac.mjs --no-build    package what the last build left (front end and note-desktop)
     node scripts/release-mac.mjs --keep        keep the signed NOTE.app in the staging folder afterwards
     node scripts/release-mac.mjs --without-media   build without Signal's footage (when npm run fetch:media has not run)

   The app is staged in $NOTE_RELEASE_STAGE, else <temp folder>/note-release: it must be an APFS or HFS+ disk, since
   an exFAT disk adds ._ files that break the signature. Rust builds go to $CARGO_TARGET_DIR (scripts/rust-target.mjs). */
import crypto from 'node:crypto';
import fs from 'node:fs';
import {homedir, tmpdir} from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {buildUniversal, requireTargets, universalInstaller, universalZip, verifyMacBinary} from './universal-mac.mjs';
import {rustTarget} from './rust-target.mjs';
import {releases} from '../src/ui/home/releases.js';

const root = fileURLToPath(new URL('../', import.meta.url));
const universal = process.argv.includes('--universal');
const ZIP = universal ? universalZip : 'NOTE-mac-arm64.zip';
const BUNDLE_ID = 'com.prvctice.note';
const out = path.join(root, universal ? 'dist/release-universal' : 'dist/release');
const stage = path.resolve(process.env.NOTE_RELEASE_STAGE || path.join(tmpdir(), universal ? 'note-release-universal' : 'note-release'));
const app = path.join(stage, 'NOTE.app');
const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0', PATH: cargoBin + path.delimiter + (process.env.PATH || '')};

const fail = message => { console.error('\nrelease:mac: ' + message); process.exit(1); };
function run(command, args, options = {}) {
  const r = spawnSync(command, args, {cwd: root, env, encoding: 'utf8', maxBuffer: 1 << 28, stdio: options.show ? 'inherit' : 'pipe'});
  if (r.error || r.status !== 0) fail(`${command} ${args.join(' ')} failed${r.stderr ? ':\n' + r.stderr.trim() : r.error ? ': ' + r.error.message : ''}`);
  return options.show ? '' : (r.stdout || '') + (r.stderr || '');
}
const step = name => console.log('\n== ' + name);
const sha256 = file => {
  const hash = crypto.createHash('sha256'), fd = fs.openSync(file, 'r'), buffer = Buffer.alloc(1 << 20);
  for (let n; (n = fs.readSync(fd, buffer)) > 0;) hash.update(buffer.subarray(0, n));
  fs.closeSync(fd);
  return hash.digest('hex');
};

// ===== Preflight before writing the shared frontend.
if (process.platform !== 'darwin') fail('the Mac release is built on a Mac.');
if (universal) {
  if (process.argv.includes('--no-build')) fail('A universal release rebuilds both slices from the same source.');
  env.MACOSX_DEPLOYMENT_TARGET = '11.0';
  try { requireTargets(run); } catch (e) { fail(e.message); }
} else if (run('/usr/sbin/sysctl', ['-n', 'hw.optional.arm64']).trim() !== '1') fail('the Mac release is built on Apple silicon.');
// ===== 1. Build: the front end (with the portable core), then the app.
if (!process.argv.includes('--no-build')) {
  step('Front end (scripts/build-release.mjs --desktop)');
  run(process.execPath, ['scripts/build-release.mjs', '--desktop', '--base=/', ...(process.argv.includes('--without-media') ? ['--without-media'] : [])], {show: true});
  step('NOTE (src-tauri, release)');
  if (universal) buildUniversal(run, rustTarget, path.join(rustTarget,'universal-mac','release'));
  else run('cargo', ['build', '--release', '--locked', '--manifest-path', 'src-tauri/Cargo.toml'], {show: true});
}

// ===== 2. Assemble a fresh release bundle (package-desktop.mjs builds and checks the MP3 add-on and note-mcp).
step('Assemble NOTE.app');
fs.mkdirSync(stage, {recursive: true});
run(process.execPath, ['scripts/package-desktop.mjs', '--release', '--stage=' + stage, ...(universal ? ['--universal'] : [])], {show: true});
const packaged = JSON.parse(fs.readFileSync(path.join(stage, 'package.json'), 'utf8'));
if (packaged.development !== false || !packaged.mcpHash) fail('package-desktop.mjs did not make a release bundle with note-mcp.');
const plist = key => run('/usr/bin/plutil', ['-extract', key, 'raw', '-o', '-', path.join(app, 'Contents/Info.plist')]).trim();
const version = plist('CFBundleShortVersionString'), minimumMacOS = plist('LSMinimumSystemVersion');
if (plist('CFBundleIdentifier') !== BUNDLE_ID) fail('Info.plist does not name ' + BUNDLE_ID + '.');
if (version !== packaged.version) fail('Info.plist and package-desktop.mjs disagree on the version.');
if (releases[0]?.version !== version) fail('Add NOTE ' + version + ' first in src/ui/home/releases.js.');
const notes = releases[0].notes.trim();
if (!notes || notes.length > 650) fail('Write 1 to 650 characters of release notes in src/ui/home/releases.js.');
// The release file that makes the app check for updates (src-tauri/src/settings.rs release_build) names this version.
const releaseFile = path.join(app, 'Contents/Resources/release.json');
if (!fs.existsSync(releaseFile) || JSON.parse(fs.readFileSync(releaseFile, 'utf8')).version !== version) fail('NOTE.app has no release file naming ' + version + ': the update notice would stay off.');
const installMin = fs.readFileSync(path.join(root, 'scripts/install.sh'), 'utf8').match(/^MIN_MACOS=([\d.]+)$/m)?.[1];
if (installMin !== minimumMacOS) fail(`scripts/install.sh checks for macOS ${installMin}, but NOTE needs ${minimumMacOS}: make them match.`);

// ===== 3. Sign inside out: the MP3 add-on, then note-mcp, then the app (which seals everything inside it).
step('Apply local ad hoc signature');
const dylib = path.join(app, 'Contents/Frameworks/libnote_mp3.dylib');
const mcp = path.join(app, 'Contents/MacOS/note-mcp');
const main = path.join(app, 'Contents/MacOS/note-desktop');
// Finder details and quarantine marks picked up on the way would break a strict signature check.
run('/usr/bin/xattr', ['-cr', app]);
const sign = (target, id) => run('/usr/bin/codesign', ['--force', '--sign', '-', '--timestamp=none', ...(id ? ['--identifier', id] : []), target]);
sign(dylib, BUNDLE_ID + '.mp3');
sign(mcp, BUNDLE_ID + '.mcp');
sign(app);

// ===== 4. Check the signed app.
step('Check');
const verify = target => run('/usr/bin/codesign', ['--verify', '--all-architectures', '--deep', '--strict', '--verbose=2', target]);
console.log(verify(app).trim());
for (const [file, id] of [[dylib, BUNDLE_ID + '.mp3'], [mcp, BUNDLE_ID + '.mcp'], [main, BUNDLE_ID]]) {
  const shown = run('/usr/bin/codesign', ['-d', '--verbose=2', file]);
  const flags = shown.match(/flags=0x[0-9a-f]+\(([^)]*)\)/)?.[1] ?? '';
  if (!shown.includes('Identifier=' + id + '\n')) fail(`${path.basename(file)} is not signed as ${id}.`);
  if (flags.includes('runtime')) fail(`${path.basename(file)} has the hardened runtime.`);
  if (!shown.includes('Signature=adhoc')) fail(`${path.basename(file)} is not signed by ad hoc.`);
  const archs = verifyMacBinary(run, file, universal, minimumMacOS);
  console.log(`${path.basename(file)}: ${id}, ${archs}, ad hoc, flags ${flags || 'none'}`);
}
// Both programs start from the signed bundle (each prints and exits; no window, no sound, no files).
const protocol = run(main, ['--bridge-version']).trim();
if (!/^NOTE-DESKTOP-PROTOCOL:\d+$/.test(protocol)) fail('the signed note-desktop did not start: ' + protocol);
const mcpVersion = run(mcp, ['--version']).trim();
if (universal && process.arch === 'arm64') {
  // Compare slices when Rosetta is already available. A native Intel run still needs hardware.
  const translated = spawnSync('/usr/bin/arch', ['-x86_64', '/usr/bin/true'], {stdio:'ignore'});
  if (translated.status === 0) {
    if (run('/usr/bin/arch', ['-x86_64', main, '--bridge-version']).trim() !== protocol ||
        run('/usr/bin/arch', ['-x86_64', mcp, '--version']).trim() !== mcpVersion)
      fail('The Intel and Apple silicon programs reported different versions.');
  } else console.log('Rosetta unavailable. Intel startup remains untested.');
}
console.log(`starts: ${protocol}, ${mcpVersion}`);

// ===== 5. Zip, then prove the zip unpacks to an app that still verifies.
step('Zip');
fs.mkdirSync(out, {recursive: true});
// The small archive belongs to one signed version.json: scripts/small-update.mjs makes it again for the final app.
for (const name of [ZIP, ZIP + '.sha256', ZIP.replace('.zip', '-small.zip'), 'version.json','version.json.sig','install.sh']) fs.rmSync(path.join(out, name), {force: true});
const zip = path.join(out, ZIP);
run('/usr/bin/ditto', ['-c', '-k', '--keepParent', '--norsrc', '--noextattr', '--noqtn', '--noacl', app, zip]);
const unpacked = fs.mkdtempSync(path.join(tmpdir(), 'note-release-check-'));
try {
  run('/usr/bin/ditto', ['-x', '-k', zip, unpacked]);
  if (fs.readdirSync(unpacked).join() !== 'NOTE.app') fail('the zip does not hold exactly NOTE.app.');
  verify(path.join(unpacked, 'NOTE.app'));
} finally {
  fs.rmSync(unpacked, {recursive: true, force: true});
}
const checksum = sha256(zip), bytes = fs.statSync(zip).size;
fs.writeFileSync(zip + '.sha256', `${checksum}  ${ZIP}\n`);
const commit = spawnSync('git', ['rev-parse', 'HEAD'], {cwd: root, encoding: 'utf8'}).stdout?.trim() || null;
const dirty = spawnSync('git', ['status', '--porcelain', '--untracked-files=no'], {cwd: root, encoding: 'utf8'}).stdout?.trim();
const info = {notes, name: 'NOTE', version, date: new Date().toISOString(), minimumMacOS, architecture: universal ? 'universal' : 'arm64', file: ZIP, bytes, sha256: checksum,
  signature: 'ad hoc', commit, ...(dirty ? {uncommittedChanges: true} : {})};
if (universal) fs.writeFileSync(path.join(out, 'install.sh'), universalInstaller(fs.readFileSync(path.join(root,'scripts/install.sh'),'utf8')), {mode:0o755});
fs.writeFileSync(path.join(out, 'version.json'), JSON.stringify(info, null, 2) + '\n');
if (!universal) fs.copyFileSync(path.join(root,'scripts/install.sh'),path.join(out,'install.sh'));
console.log('Local build complete. The installer and updater accept only official releases.');
if (!process.argv.includes('--keep')) fs.rmSync(app, {recursive: true, force: true});

console.log(`\nNOTE ${version} for ${universal ? 'Apple silicon and Intel' : 'Apple silicon'} (macOS ${minimumMacOS} or later), ${(bytes / 1048576).toFixed(1)} MB, sha256 ${checksum}`);
for (const name of [ZIP, ZIP + '.sha256', 'version.json']) console.log('  ' + path.join(out, name));
if (dirty) console.log('Built with uncommitted changes: commit them before a real release.');
