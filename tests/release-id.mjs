// The release id a take records (session.release, session.json's app.release, the zip README, batch exports), on the
// real page shape: index.html's one module tag (src/rust-app.js) and the modules it imports, stamped by the release
// builder's own rule (scripts/build-release.mjs stampVersions). Every module the page evaluates carries ?v=<id> in its
// URL, so src/core/release.ts reads the id from its own import.meta.url however deep in the graph it sits; a working
// copy (no ?v=, or a hand cache tag) reports 'dev'. tests/e2e-core.mjs --release checks the same on a built release.
import assert from 'node:assert/strict';
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import {fileURLToPath, pathToFileURL} from 'node:url';
import {stampVersions, scanReferences, candidates} from '../scripts/build-release.mjs';
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'), read = f => fs.readFileSync(path.join(repo, f), 'utf8');
const ID = '58cac035d4c845ab';

// The page: its module tags, stamped.
const html = stampVersions(read('index.html'), ID);
const tags = [...html.matchAll(/<script\b[^>]*\btype="module"[^>]*\bsrc="([^"]+)"/g)].map(m => m[1]);
assert.deepEqual(tags, ['src/rust-app.js?v=' + ID], 'one module tag, the Rust entry, versioned');
// Its boot graph: every specifier stamped, so every module URL names the release. The take log's host reads it
// from src/core/release.js, which must be in the graph.
const seen = new Map(), queue = [[tags[0].split('?')[0], tags[0]]];
while (queue.length) {
  const [file, url] = queue.shift(); if (seen.has(file)) continue; seen.set(file, url);
  assert.match(url, new RegExp('\\?v=' + ID + '$'), file + ' is loaded with the release id');
  const text = stampVersions(read(file), ID);
  for (const m of text.matchAll(/(?:\bfrom|^import)\s*(['"])(\.{1,2}\/[^'"]+)\1/gm)) {
    const target = candidates({file, kind: 'import', spec: m[2].split('?')[0]})[0];
    if (target && /\.js$/.test(target) && fs.existsSync(path.join(repo, target))) queue.push([target, m[2]]);
  }
  if (file === 'src/rust-app.js') for (const m of text.matchAll(/\bimport\(\s*(['"])(\.\/app\.js[^'"]*)\1\s*\)/g)) {
    queue.push(['src/app.js', m[2]]);
  }
}
assert(seen.has('src/core/main.js') && seen.has('src/core/release.js'), 'the instrument and its release module are in the entry\'s boot graph');
assert.equal(scanReferences('index.html', html).filter(r => r.spec === 'src/core/main.js').length, 0, 'index.html has no main.js tag (the old lookup found none)');

// The module itself, at a stamped URL and at an unbuilt one.
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'note-release-id-'));
try {
  fs.writeFileSync(path.join(dir, 'release.js'), stampVersions(read('src/core/release.js'), ID));
  const at = query => import(pathToFileURL(path.join(dir, 'release.js')).href + query);
  assert.equal((await at('?v=' + ID)).appRelease(), ID, 'a built release names its id');
  assert.equal((await at('')).appRelease(), 'dev', 'a working copy reports dev');
  assert.equal((await at('?v=147')).appRelease(), 'dev', 'a hand cache tag is not a release');
  const {releaseOf} = await at('?v=' + ID);
  assert.equal(releaseOf('https://note.test/note/src/core/release.js?v=' + ID), ID);
  assert.equal(releaseOf('https://note.test/note/src/core/release.js?v=' + ID + 'ff'), '', 'exactly 16 hex');
  assert.equal(releaseOf('https://note.test/note/src/core/release.js'), '');
} finally { fs.rmSync(dir, {recursive: true, force: true}); }
console.log('PASS release id: the entry and its ' + seen.size + ' boot modules carry ?v=<id>, appRelease() reads it from its own URL; unbuilt copies report dev');
