#!/usr/bin/env node
// Read-only. Only --live contacts the public server. Never follow a manifest URL.
import {createHash, verify} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import {closeSync, createReadStream, mkdtempSync, openSync, readFileSync, rmSync, statSync} from 'node:fs';
import {sha256 as fileSha256, videoPath} from './small-update.mjs';
import {tmpdir} from 'node:os';
import {universalInstaller, universalZip} from './universal-mac.mjs';
import {basename, join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const source = name => readFileSync(join(root, name), 'utf8');
const universalRequested = process.argv.includes('--universal');
const args = process.argv.slice(2).filter(arg => arg !== '--universal');
const live = args[0] === '--live';
if (args.length > 1 || (!live && args[0]?.startsWith('-'))) {
  console.error('Usage: node scripts/verify-desktop-release.mjs [--universal] [release-directory | --live]');
  process.exit(2);
}
const dir = resolve(args[0] || join(root, universalRequested ? 'dist/release-universal' : 'dist/release'));
const base = 'https://prvctice.com/note/';
const origin = 'tauri://localhost';
const key = source('scripts/update-public.pem');
const baseInstaller = source('scripts/install.sh');
const expected = source('src-tauri/Cargo.toml').match(/^version = "([\d.]+)"/m)[1];
console.log('Checking NOTE ' + expected + ' at ' + (live ? base : dir));

function check(ok, detail) {
  if (!ok) process.exitCode = 1;
  console.log((ok ? 'PASS ' : 'FAIL ') + detail);
}
async function request(name, method = 'GET') {
  const headers = name === 'version.json' ? {Origin: origin} : {};
  const response = await fetch(base + name, {method, headers, redirect: 'manual', signal: AbortSignal.timeout(20000)});
  if (response.status !== 200) throw Error('HTTP ' + response.status);
  if (name === 'version.json') {
    const allow = response.headers.get('access-control-allow-origin');
    check(allow === '*' || allow === origin, 'Older clients GET from ' + origin + ', Access-Control-Allow-Origin ' + (allow || 'missing'));
  }
  return response;
}
async function read(name, limit) {
  try {
    if (!live) return readFileSync(join(dir, basename(name)));
    const r = await request(name);
    const chunks = [];
    let bytes = 0;
    for await (const chunk of r.body) {
      if ((bytes += chunk.length) > limit) throw Error('oversized response');
      chunks.push(chunk);
    }
    return Buffer.concat(chunks);
  } catch (e) { check(false, name + ' ' + (e.cause?.message || e.message)); }
}
const [raw, signature, script] = await Promise.all([
  read('version.json', 65536), read('version.json.sig', 2048), read('install.sh', 262144)
]);
const signed = raw && signature && verify('RSA-SHA256', raw, key, signature);
check(signed, 'version.json signature against pinned public key');
let m;
try { m = JSON.parse(raw); } catch { check(false, 'Missing or malformed version.json'); }
// Only the two pinned archive names are valid. A universal candidate cannot
// accidentally pass with the Apple silicon archive and installer.
const universal = universalRequested || (!live && basename(dir) === 'release-universal') || m?.architecture === 'universal';
const architecture = universal ? 'universal' : 'arm64';
const installer = universal ? universalInstaller(baseInstaller) : baseInstaller;
const zip = universal ? universalZip : 'NOTE-mac-arm64.zip';
const checksum = await read('download/' + zip + '.sha256', 4096);
check(script?.equals(Buffer.from(installer)) && installer.includes(key.trim()), 'install.sh matches source and pinned public key');
check(m?.version === expected, 'Manifest version ' + (m?.version ?? 'missing') + ', expected ' + expected);
check(m?.name === 'NOTE' && m.architecture === architecture && m.file === zip &&
      !m.uncommittedChanges && m.minimumMacOS === installer.match(/^MIN_MACOS=(.+)$/m)[1] &&
      Number.isSafeInteger(m.bytes) && m.bytes > 0 && m.bytes <= 2_000_000_000 &&
      typeof m.notes === 'string' && m.notes.trim() && m.notes.length <= 650, architecture + ' release metadata and notes');
check(/^[a-f0-9]{64}$/.test(m?.sha256) && checksum?.toString().trim() === m.sha256 + '  ' + zip,
      'SHA-256 file agrees with manifest');
try {
  let bytes = 0;
  if (live) {
    const head = await request('download/' + zip, 'HEAD');
    bytes = Number(head.headers.get('content-length'));
  } else {
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(join(dir, zip))) {
      hash.update(chunk);
      bytes += chunk.length;
    }
    const matches = hash.digest('hex') === m?.sha256;
    check(matches, 'Local ZIP SHA-256 agrees with manifest');
    if (signed && matches && !process.exitCode && bytes === m?.bytes && process.platform === 'darwin') {
      // Verify the signed ZIP itself, even after its build staging app is gone.
      const temp = mkdtempSync(join(tmpdir(), 'note-slices-'));
      try {
        const binary = join(temp, 'binary');
        for (const name of ['MacOS/note-desktop','MacOS/note-mcp','Frameworks/libnote_mp3.dylib']) {
          const fd = openSync(binary, 'w', 0o600);
          try {
            execFileSync('/usr/bin/unzip', ['-p',join(dir, zip),'NOTE.app/Contents/' + name],
              {stdio:['ignore',fd,'pipe'],timeout:30000});
          } finally { closeSync(fd); }
          const archs = execFileSync('/usr/bin/lipo',['-archs',binary],{encoding:'utf8'}).trim().split(/\s+/).sort();
          check(archs.join(' ') === (universal ? 'arm64 x86_64' : 'arm64'), name + ' slices ' + archs.join(' + '));
        }
      } finally { rmSync(temp,{recursive:true,force:true}); }
    }
  }
  check(bytes > 0 && bytes === m?.bytes, zip + ' ' + bytes + ' bytes, expected ' + m?.bytes);
} catch (e) { check(false, zip + ' ' + (e.cause?.message || e.message)); }
// The small update archive (scripts/small-update.mjs), when the manifest names one.
if (m?.small) {
  const name = zip.replace('.zip', '-small.zip');
  try {
    const {file, bytes, sha256: digest, videos} = m.small;
    check(file === name && Number.isSafeInteger(bytes) && bytes > 0 && bytes < m.bytes && /^[a-f0-9]{64}$/.test(digest) &&
      digest !== m.sha256 && Array.isArray(videos) && videos.length >= 1 && videos.length <= 500 &&
      videos.every(v => videoPath(v.path) && Number.isSafeInteger(v.bytes) && v.bytes > 0 && /^[a-f0-9]{64}$/.test(v.sha256)),
    'small update metadata');
    if (live) {
      const found = Number((await request('download/' + name, 'HEAD')).headers.get('content-length'));
      check(found === bytes, name + ' ' + found + ' bytes, expected ' + bytes);
    } else check(statSync(join(dir, name)).size === bytes && fileSha256(join(dir, name)) === digest, name + ' size and SHA-256 agree with manifest');
  } catch (e) { check(false, name + ' ' + (e.cause?.message || e.message)); }
}
