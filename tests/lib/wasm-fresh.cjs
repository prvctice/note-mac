// The .wasm files in assets/wasm are built from the Rust sources and ignored by Git, as the .js beside each .ts is. A
// source changed since the build, by an edit or a merge, would have a test judge the old engine, so tests refuse it.
// A folder without the crates (a release) is used as it is.
const fs = require('node:fs');
const path = require('node:path');

const CRATES = {'note_core.wasm': 'rust', 'note_engine.wasm': 'rust/browser-audio', 'note_song_file.wasm': 'rust/note-file'};
// The folders of a crate that are built into it (code, and the data it includes). Its tests and examples are not.
const BUILT = ['src', 'assets', 'characters', 'definitions', 'kits', 'schema', 'signature', 'suite', 'tables'];

// The newest source of the crate in `dir` and of every crate it depends on by path: {file, time}.
function newest(dir, seen = new Set()) {
  let found = {file: null, time: 0};
  const manifest = path.join(dir, 'Cargo.toml');
  if (seen.has(dir) || !fs.existsSync(manifest)) return found;
  seen.add(dir);
  const see = (file, time = fs.statSync(file).mtimeMs) => { if (time > found.time) found = {file, time}; };
  see(manifest);
  for (const folder of BUILT) {
    if (!fs.existsSync(path.join(dir, folder))) continue;
    for (const name of fs.readdirSync(path.join(dir, folder), {recursive: true})) {
      const file = path.join(dir, folder, name), stat = fs.statSync(file);
      if (stat.isFile() && !path.basename(file).startsWith('.') && !file.endsWith('.md')) see(file, stat.mtimeMs);
    }
  }
  // Development dependencies are not built into the engine.
  const dependencies = fs.readFileSync(manifest, 'utf8').split(/^(?=\[)/m).filter(s => !s.startsWith('[dev-dependencies'));
  for (const match of dependencies.join('').matchAll(/\bpath *= *"([^"]+)"/g)) {
    const next = newest(path.resolve(dir, match[1]), seen);
    if (next.file) see(next.file, next.time);
  }
  return found;
}

// Throws when a built .wasm under `root` is older than its sources. `names`: which to check (all of them).
function freshWasm(root, names = Object.keys(CRATES)) {
  for (const name of names) {
    const built = fs.statSync(path.join(root, 'assets/wasm', name), {throwIfNoEntry: false});
    if (!built) continue;
    const source = newest(path.resolve(root, CRATES[name]));
    if (source.time > built.mtimeMs) {
      throw Error(path.relative(root, source.file) + ' is newer than assets/wasm/' + name + '. Run npm run build first.');
    }
  }
}

module.exports = {freshWasm};
