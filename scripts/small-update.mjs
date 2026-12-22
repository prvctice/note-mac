#!/usr/bin/env node
/* The small update archive (docs/release/BUILD.md): the finished release without the video files the previous public
   release already had, unchanged. NOTE takes those from the copy it is replacing, checks each against the signed list,
   then checks the whole app's signature as for a full download.

     node scripts/small-update.mjs <release folder> <previous release zip>

   Run it on the final app (signed for release and stapled), after its zip and version.json are written and before
   version.json is signed. It adds NOTE-mac-…-small.zip to the folder and "small" to version.json. It uploads nothing.
   The stage is $NOTE_RELEASE_STAGE, else the temp folder: an APFS or HFS+ disk. */
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

// The limits of src-tauri/src/update/feed.rs. NOTE 0.9.30 reads no more than 64 KiB of version.json.
const ZIPS = {universal: ['NOTE-mac-universal.zip', 'NOTE-mac-universal-small.zip'], arm64: ['NOTE-mac-arm64.zip', 'NOTE-mac-arm64-small.zip']};
const MOST_VIDEOS = 500, MOST_MANIFEST = 65536;
const VIDEO = /\.(mp4|webm|mov)$/;
export const videoPath = p => p.length <= 200 && VIDEO.test(p) && /^[A-Za-z0-9/._ -]+$/.test(p) && p.split('/').every(part => part && !part.startsWith('.'));

function run(command, args) {
  const r = spawnSync(command, args, {encoding: 'utf8', maxBuffer: 1 << 26});
  if (r.error || r.status !== 0) throw Error(`${command} ${args.join(' ')} failed: ${(r.stderr || r.error?.message || '').trim()}`);
}
export function sha256(file) {
  const hash = createHash('sha256'), fd = fs.openSync(file, 'r'), buffer = Buffer.alloc(1 << 20);
  try { for (let n; (n = fs.readSync(fd, buffer)) > 0;) hash.update(buffer.subarray(0, n)); }
  finally { fs.closeSync(fd); }
  return hash.digest('hex');
}
// Regular files only, relative to Contents/Resources.
function videos(app) {
  const root = path.join(app, 'Contents/Resources');
  return fs.readdirSync(root, {recursive: true, withFileTypes: true}).filter(e => e.isFile())
    .map(e => path.relative(root, path.join(e.parentPath, e.name))).filter(videoPath).sort();
}
function unzip(zip, into) {
  run('/usr/bin/ditto', ['-x', '-k', zip, into]);
  if (fs.readdirSync(into).join() !== 'NOTE.app') throw Error(zip + ' does not hold exactly NOTE.app.');
  return path.join(into, 'NOTE.app');
}
const verify = app => run('/usr/bin/codesign', ['--verify', '--all-architectures', '--deep', '--strict', app]);

export function smallUpdate(dir, previousZip, {log = console.log} = {}) {
  const manifestFile = path.join(dir, 'version.json');
  if (fs.existsSync(manifestFile + '.sig')) throw Error('version.json is already signed. Remove the signature, run this, then sign.');
  const manifest = JSON.parse(fs.readFileSync(manifestFile, 'utf8'));
  delete manifest.small;
  const [fullName, smallName] = ZIPS[manifest.architecture] ?? [];
  const full = fullName && path.join(dir, fullName);
  if (!full || manifest.file !== fullName) throw Error('version.json does not name a release zip.');
  if (fs.statSync(full).size !== manifest.bytes || sha256(full) !== manifest.sha256) throw Error(fullName + ' does not match version.json.');
  const small = path.join(dir, smallName);
  fs.rmSync(small, {force: true});

  const base = process.env.NOTE_RELEASE_STAGE || tmpdir();
  fs.mkdirSync(base, {recursive: true});
  const stage = fs.mkdtempSync(path.join(base, 'note-small-'));
  try {
    const app = unzip(full, path.join(stage, 'new')), previous = unzip(previousZip, path.join(stage, 'previous'));
    verify(app);
    const resources = bundle => path.join(bundle, 'Contents/Resources');
    const had = new Set(videos(previous));
    const reused = [];
    for (const film of videos(app)) {
      if (!had.has(film)) continue;
      const file = path.join(resources(app), film), bytes = fs.statSync(file).size, digest = sha256(file);
      if (bytes > 0 && fs.statSync(path.join(resources(previous), film)).size === bytes && sha256(path.join(resources(previous), film)) === digest)
        reused.push({path: film, bytes, sha256: digest});
    }
    if (!reused.length) { log('No video is unchanged since the previous release: no small archive.'); return null; }
    if (reused.length > MOST_VIDEOS) throw Error(`More than ${MOST_VIDEOS} videos to list.`);
    for (const film of reused) fs.rmSync(path.join(resources(app), film.path));
    run('/usr/bin/ditto', ['-c', '-k', '--keepParent', '--norsrc', '--noextattr', '--noqtn', '--noacl', app, small]);

    // Put it together as NOTE will, and check the signature still holds.
    const built = unzip(small, path.join(stage, 'check'));
    for (const film of reused) {
      const to = path.join(resources(built), film.path);
      fs.mkdirSync(path.dirname(to), {recursive: true});
      fs.copyFileSync(path.join(resources(previous), film.path), to, fs.constants.COPYFILE_FICLONE);
    }
    verify(built);

    manifest.small = {file: smallName, bytes: fs.statSync(small).size, sha256: sha256(small), videos: reused};
    if (manifest.small.bytes >= manifest.bytes) throw Error('The small archive is not smaller.');
    const text = JSON.stringify(manifest) + '\n';
    if (Buffer.byteLength(text) > MOST_MANIFEST) throw Error('version.json would be over 64 KiB, which NOTE 0.9.30 cannot read.');
    fs.writeFileSync(manifestFile, text);
    log(`${smallName}: ${(manifest.small.bytes / 1048576).toFixed(1)} MB instead of ${(manifest.bytes / 1048576).toFixed(1)} MB, ` +
      `${reused.length} videos taken from the installed app. version.json is ${Buffer.byteLength(text)} bytes: sign it now.`);
    return manifest.small;
  } catch (error) {
    fs.rmSync(small, {force: true});
    throw error;
  } finally {
    fs.rmSync(stage, {recursive: true, force: true});
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.length !== 2) { console.error('Usage: node scripts/small-update.mjs <release folder> <previous release zip>'); process.exit(2); }
  try { smallUpdate(path.resolve(args[0]), path.resolve(args[1])); }
  catch (error) { console.error('small-update: ' + error.message); process.exit(1); }
}
