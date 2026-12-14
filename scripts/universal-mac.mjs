// Build both slices before packaging. They share the frontend, samples and footage.
import fs from 'node:fs';
import path from 'node:path';

export const targets = {arm64:'aarch64-apple-darwin', x86_64:'x86_64-apple-darwin'};
export const universalZip = 'NOTE-mac-universal.zip';
const components = [
  ['note-desktop', 'src-tauri/Cargo.toml'],
  ['note-mcp', 'rust/note-mcp/Cargo.toml'],
  ['libnote_mp3.dylib', 'rust/note-mp3/Cargo.toml'],
];

export function universalInstaller(source) {
  const script = source.replace(/^ZIP=NOTE-mac-arm64\.zip$/m, 'ZIP=' + universalZip);
  if (script === source) throw Error('Cannot locate the installer archive name.');
  return script;
}

export function requireTargets(run) {
  for (const target of Object.values(targets)) {
    const lib = run('rustc', ['--print','target-libdir','--target',target]).trim();
    if (!fs.existsSync(lib) || !fs.readdirSync(lib).some(f => /^libstd-.*\.rlib$/.test(f))) {
      throw Error('Missing Rust standard library. Install it with rustup target add ' + target);
    }
  }
}

export function buildUniversal(run, cache, output) {
  for (const target of Object.values(targets)) {
    for (const [,manifest] of components)
      run('cargo', ['build','--locked','--release','--target',target,'--manifest-path',manifest], {show:true});
  }
  fs.mkdirSync(output, {recursive:true});
  for (const [name] of components) {
    const slices = Object.entries(targets).map(([arch,target]) => {
      const file = path.join(cache,target,'release',name);
      const actual = run('/usr/bin/lipo',['-archs',file]).trim();
      if (actual !== arch) throw Error(name + ' expected ' + arch + ', got ' + actual);
      return file;
    });
    run('/usr/bin/lipo',['-create',...slices,'-output',path.join(output,name)]);
  }
}

export function verifyMacBinary(run, file, universal, minimumMacOS) {
  const expected = universal ? Object.keys(targets) : ['arm64'];
  const actual = run('/usr/bin/lipo',['-archs',file]).trim().split(/\s+/);
  if (actual.length !== expected.length || !expected.every(arch => actual.includes(arch)))
    throw Error(path.basename(file) + ' needs ' + expected.join(' + ') + ', got ' + actual.join(' + '));
  for (const arch of expected) {
    const load = run('/usr/bin/otool',['-arch',arch,'-l',file]);
    // Older Intel targets use LC_VERSION_MIN_MACOSX instead of LC_BUILD_VERSION.
    const min = load.match(/\bminos\s+([\d.]+)/)?.[1]
      ?? load.match(/\bcmd LC_VERSION_MIN_MACOSX\s+cmdsize \d+\s+version ([\d.]+)/)?.[1];
    const version = s => s.split('.').map(Number).concat(0,0).slice(0,3).reduce((a,b)=>a*1000+b,0);
    if (!min || version(min) > version(minimumMacOS)) throw Error(file + ' ' + arch + ' needs macOS ' + (min || 'unknown'));
    const links = run('/usr/bin/otool',['-arch',arch,'-L',file]).trim().split('\n').slice(1);
    if (path.basename(file) === 'libnote_mp3.dylib') {
      if (!links.shift()?.trim().startsWith('@rpath/libnote_mp3.dylib ')) throw Error(arch + ' MP3 install name mismatch');
      const symbols = run('/usr/bin/nm',['-arch',arch,'-gU',file]);
      for (const f of ['abi','version','open','encode_float','flush','lametag','close'])
        if (!symbols.includes(' _note_mp3_' + f + '\n')) throw Error(arch + ' missing MP3 export ' + f);
    }
    if (path.basename(file) === 'note-desktop' && !load.includes('path @executable_path/../Frameworks '))
      throw Error(arch + ' missing NOTE Frameworks run-path');
    for (const line of links) if (!/^\s+(\/usr\/lib\/|\/System\/Library\/)/.test(line))
      throw Error(file + ' ' + arch + ' unexpected dependency ' + line.trim());
  }
  return actual.join(' + ');
}
