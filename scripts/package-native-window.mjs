#!/usr/bin/env node
// Assemble a local macOS development bundle. No compilation, launch or device access.
import {createHash} from 'node:crypto';
import {copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {nativeWindowExecutable} from './rust-target.mjs';

if (process.platform !== 'darwin') throw Error('This development bundle is for macOS; use the native executable on other platforms.');
const root = fileURLToPath(new URL('../', import.meta.url));
const binary = readFileSync(nativeWindowExecutable);
const hash = createHash('sha256').update(binary).digest('hex');
const resources = [
  [path.join(root, 'rust/audio-assets/THIRD-PARTY.md'), 'licenses/audio-preparation.md'],
  [path.join(root, 'rust/audio-assets/licenses/claxon-0.4.3.txt'), 'licenses/claxon-0.4.3.txt'],
  ...readdirSync(path.join(root, 'rust/dsp/licenses')).filter(name => !name.startsWith('.') && name.endsWith('.txt')).sort()
    .map(name => [path.join(root, 'rust/dsp/licenses', name), 'licenses/' + name]),
].map(([source, target]) => ({source, target, sha256: createHash('sha256').update(readFileSync(source)).digest('hex')}));
const manifest = JSON.stringify({binarySha256: hash, resources: resources.map(({target, sha256}) => ({path: target, sha256}))}, null, 2) + '\n';
const packageHash = createHash('sha256').update(manifest).digest('hex');
const bundle = path.join(root, 'artifacts/native-window/bundles', packageHash.slice(0, 16), 'NOTE Native Preview.app');
const executable = path.join(bundle, 'Contents/MacOS/note-native-window');
const plist = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>NOTE Native Preview</string>
<key>CFBundleDisplayName</key><string>NOTE Native Preview</string>
<key>CFBundleIdentifier</key><string>org.note.native-preview</string>
<key>CFBundleExecutable</key><string>note-native-window</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
`;
if (existsSync(bundle)) {
  if (createHash('sha256').update(readFileSync(executable)).digest('hex') !== hash
    || readFileSync(path.join(bundle, 'Contents/Info.plist'), 'utf8') !== plist
    || readFileSync(path.join(bundle, 'Contents/Resources/manifest.json'), 'utf8') !== manifest
    || resources.some(({target, sha256}) => createHash('sha256').update(readFileSync(path.join(bundle, 'Contents/Resources', target))).digest('hex') !== sha256)) {
    throw Error('An existing development bundle differs; it was preserved.');
  }
} else {
  mkdirSync(path.dirname(executable), {recursive: true});
  copyFileSync(nativeWindowExecutable, executable);
  writeFileSync(path.join(bundle, 'Contents/Info.plist'), plist, {flag: 'wx'});
  for (const {source, target} of resources) {
    const destination = path.join(bundle, 'Contents/Resources', target);
    mkdirSync(path.dirname(destination), {recursive: true});
    copyFileSync(source, destination);
  }
  writeFileSync(path.join(bundle, 'Contents/Resources/manifest.json'), manifest, {flag: 'wx'});
}
console.log(bundle);
console.log('Development native preview. Open the app with no arguments; Sound starts off. Full instruments, scenes and desktop workflows remain in development.');
