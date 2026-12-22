#!/usr/bin/env node
// One reusable development bundle; --freeze produces the final checkpoint;
// --without-mcp omits the local MCP server. Every bundle carries the MP3
// add-on (rust/note-mp3) in Contents/Frameworks and its open-source notices.
// --release --stage=<folder> (scripts/release-mac.mjs) builds a fresh release
// bundle (development:false) in that folder, for release-mac.mjs to sign.
import fs from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import './check-desktop-dependencies.mjs';
import {cleanStagedFiles} from './build-release.mjs';
import {checkReleaseContent} from './verify-release.mjs';
import {cargo, nativeWindowExecutable,rustTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const universal=process.argv.includes('--universal');
if(universal&&!process.argv.includes('--release'))throw Error('--universal requires a staged release.');
const components=universal?path.join(rustTarget,'universal-mac','release'):path.dirname(nativeWindowExecutable);
const binary=path.join(components,'note-desktop');
const frontend=path.join(root,'artifacts/desktop-frontend');
const manifest=JSON.parse(fs.readFileSync(path.join(frontend,'manifest.json')));
checkReleaseContent(manifest.files.map(entry => entry.path),'desktop');
if(manifest.basePath!=='/')throw Error('Desktop assets must be built at the root path: run node scripts/build-release.mjs --desktop without the website base path.');
const nativeBytes=fs.readFileSync(binary);
if(!nativeBytes.includes(Buffer.from('NOTE-DESKTOP-PROTOCOL:')))throw Error('Rebuild note-desktop before packaging: this binary has no protocol inspection command.');
const inspected=spawnSync(binary,['--bridge-version'],{encoding:'utf8',timeout:5000});
const protocol=Number(inspected.stdout?.trim().match(/^NOTE-DESKTOP-PROTOCOL:(\d+)$/)?.[1]);
const frontendProtocol=Number(fs.readFileSync(path.join(frontend,'site/src/platform/protocol.generated.js'),'utf8').match(/DESKTOP_BRIDGE_VERSION\s*=\s*(\d+)/)?.[1]);
if(inspected.error||inspected.status!==0||!Number.isInteger(protocol)||protocol!==frontendProtocol)throw Error('Native/frontend protocol mismatch. Finish both builds before packaging.');
const sha=b=>crypto.createHash('sha256').update(b).digest('hex');
const binaryHash=sha(nativeBytes);
const release=process.argv.includes('--release');
const stage=process.argv.find(arg=>arg.startsWith('--stage='))?.slice(8);
if(release&&(!stage||!path.isAbsolute(stage)))throw Error('--release needs --stage=<absolute folder> (scripts/release-mac.mjs).');
if(!release&&stage)throw Error('--stage is for --release builds only.');
if(release&&['--qa','--freeze','--without-mcp'].some(f=>process.argv.includes(f)))throw Error('A release bundle is NOTE.app with its MCP server: no --qa, --freeze or --without-mcp.');
const output=process.argv.find(arg=>arg.startsWith('--out='))?.slice(6)||'artifacts/desktop';
const parent=release?stage:path.resolve(root,output);
if(!release&&!parent.startsWith(path.join(root,'artifacts')+path.sep))throw Error('Desktop bundles belong under this checkout\'s artifacts directory.');
const qa=process.argv.includes('--qa');
const bundle=path.join(parent,qa?'NOTE QA.app':'NOTE.app');
// A release bundle starts empty, so nothing left over from an earlier build ships.
if(release)fs.rmSync(bundle,{recursive:true,force:true});
// NOTE's version, from its one source of truth (src-tauri/Cargo.toml's package version, which Tauri reads too).
const VERSION=fs.readFileSync(path.join(root,'src-tauri/Cargo.toml'),'utf8').match(/^\[package\][^[]*?^version = "([^"]+)"/m)?.[1];
if(!/^\d+\.\d+\.\d+$/.test(VERSION||''))throw Error('src-tauri/Cargo.toml has no plain x.y.z package version.');
// The oldest macOS NOTE runs on (Info.plist LSMinimumSystemVersion); scripts/install.sh checks the same number.
// The interface needs WebKit 16.4 (lookbehind, @property, OffscreenCanvas, VideoEncoder), which came with 13.3.
const MIN_MACOS='13.3';
const put=(source,target,hash)=>{
  if(fs.existsSync(target)&&sha(fs.readFileSync(target))===(hash||sha(fs.readFileSync(source))))return;
  fs.mkdirSync(path.dirname(target),{recursive:true});fs.copyFileSync(source,target);
};
put(binary,path.join(bundle,'Contents/MacOS/note-desktop'),binaryHash);
// ===== The MP3 add-on: LAME (LGPL) behind a small C ABI, a separate and replaceable libnote_mp3.dylib in
// Contents/Frameworks. note-desktop opens it at run time (rust/native-audio/src/bounce/mp3.rs) and never links it:
// checked here (no LAME in the binary; its run-path is the Frameworks folder). Built with this checkout's shared target.
const tool=(command,args)=>{
  const r=spawnSync(command,args,{encoding:'utf8',maxBuffer:1<<28});
  if(r.error||r.status!==0)throw Error(command+' '+args.join(' ')+': '+(r.stderr||r.error?.message));
  return r.stdout;
};
const mp3Crate=path.join(root,'rust/note-mp3');
if(!universal){
  const mp3Build=spawnSync(cargo,['build','--release','--locked','--manifest-path',path.join(mp3Crate,'Cargo.toml')],
    {cwd:root,env:{...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0'},stdio:'inherit'});
  if(mp3Build.status!==0)throw Error('The MP3 add-on (rust/note-mp3) did not build.');
}
const mp3=path.join(components,'libnote_mp3.dylib');
if(/(^|\s)_?(lame_|get_lame_)/m.test(tool('nm',['-a',binary]))||nativeBytes.includes(Buffer.from('lame.sourceforge')))
  throw Error('note-desktop holds LAME: it must open the MP3 add-on at run time, never link it.');
if(!/path @executable_path\/\.\.\/Frameworks /.test(tool('otool',['-l',binary])))throw Error('note-desktop has no run-path @executable_path/../Frameworks (src-tauri/build.rs): rebuild it.');
if(tool('otool',['-D',mp3]).trim().split('\n').at(-1)!=='@rpath/libnote_mp3.dylib')throw Error('libnote_mp3.dylib must be named @rpath/libnote_mp3.dylib (rust/note-mp3/build.rs).');
const exported=tool('nm',['-gU',mp3]);
for(const f of ['abi','version','open','encode_float','flush','lametag','close'])if(!exported.includes(' _note_mp3_'+f+'\n'))throw Error('libnote_mp3.dylib does not export note_mp3_'+f+'.');
const mp3Bytes=fs.readFileSync(mp3),mp3Hash=sha(mp3Bytes);
put(mp3,path.join(bundle,'Contents/Frameworks/libnote_mp3.dylib'),mp3Hash);
// Its notices and the exact sources it was built from (LGPL): the crates.io crate holding LAME's C source, as
// published, and NOTE's interface crate. Versions and the crate's checksum come from rust/note-mp3/Cargo.lock.
const lock=fs.readFileSync(path.join(mp3Crate,'Cargo.lock'),'utf8');
const locked=name=>{
  const m=lock.match(new RegExp('name = "'+name+'"\\nversion = "([^"]+)"\\nsource = "[^"]+"(?:\\nchecksum = "([0-9a-f]+)")?'));
  if(!m)throw Error('rust/note-mp3/Cargo.lock has no '+name+'.');
  return {version:m[1],checksum:m[2]};
};
const sys=locked('mp3lame-sys'),cc=locked('cc');
const noteMp3Version=fs.readFileSync(path.join(mp3Crate,'Cargo.toml'),'utf8').match(/^version = "([^"]+)"/m)[1];
const registry=path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'registry');
const inRegistry=(kind,name)=>fs.readdirSync(path.join(registry,kind)).map(d=>path.join(registry,kind,d,name)).find(p=>fs.existsSync(p));
const crateFile=inRegistry('cache','mp3lame-sys-'+sys.version+'.crate');
if(!crateFile||sha(fs.readFileSync(crateFile))!==sys.checksum)throw Error('mp3lame-sys '+sys.version+'.crate is missing from Cargo\'s cache or is not the locked one.');
const lameDir=fs.readdirSync(inRegistry('src','mp3lame-sys-'+sys.version)).find(d=>/^lame-[\d.]+$/.test(d));
const lameVersion=lameDir?.slice(5);
// The official tarballs the crate's LAME sources were compared with, byte for byte.
const LAME_TARBALLS={'4.0':'3df5124d5ad3a98312ffd7ba6a9b36230e4f8a3e66d3ce0f425e336c32d216eb'};
if(!LAME_TARBALLS[lameVersion])throw Error('mp3lame-sys '+sys.version+' holds LAME '+lameVersion+', not a vetted release: vet it and add its tarball to LAME_TARBALLS.');
const fill=text=>text.replace(/\{\{(\w+)\}\}/g,(_,k)=>({LAME_VERSION:lameVersion,SYS_VERSION:sys.version,NOTE_MP3_VERSION:noteMp3Version,CC_VERSION:cc.version,
  LAME_TARBALL_SHA256:LAME_TARBALLS[lameVersion],SYS_SHA256:sys.checksum})[k]??(()=>{throw Error('NOTICES.txt: unknown {{'+k+'}}');})());
const licence=(title,file)=>'\n\n'+'='.repeat(78)+'\n'+title+'\n'+'='.repeat(78)+'\n\n'+fs.readFileSync(path.join(mp3Crate,'licenses',file),'utf8');
// The Link SDK and Asio headers are part of the locked source crate.
const linkLock=fs.readFileSync(path.join(root,'src-tauri/Cargo.lock'),'utf8')
  .match(/name = "rusty_link"\nversion = "([^"]+)"\nsource = "[^"]+"\nchecksum = "([0-9a-f]+)"/);
if(!linkLock)throw Error('Missing locked Ableton Link binding');
const linkName='rusty_link-'+linkLock[1],linkSource=inRegistry('cache',linkName+'.crate');
if(!linkSource||sha(fs.readFileSync(linkSource))!==linkLock[2])throw Error('Link source does not match Cargo.lock');
const linkNotice=file=>'\n\n'+fs.readFileSync(path.join(inRegistry('src',linkName),'link',file),'utf8');
const notices=fill(fs.readFileSync(path.join(mp3Crate,'NOTICES.txt'),'utf8'))
  +'\n\nAbleton Link via '+linkName+' (GPL-2.0-or-later). Source in Open-source/'+linkName+'.crate.'
  +linkNotice('LICENSE.md')
  +linkNotice('modules/asio-standalone/asio/COPYING')
  +linkNotice('modules/asio-standalone/asio/LICENSE_1_0.txt')
  // The time stretcher compiled into NOTE (rust/native-audio/vendor).
  +['stretch','linear'].map(part=>'\n\nSignalsmith '+part[0].toUpperCase()+part.slice(1)+' (MIT)\n\n'
    +fs.readFileSync(path.join(root,'rust/native-audio/vendor/signalsmith-'+part,'LICENSE.txt'),'utf8')).join('')
  +licence('LAME\'s licence: GNU Library General Public License, version 2 (LAME\'s COPYING)','LAME-COPYING-LGPL-2.txt')
  +licence('GNU Lesser General Public License, version 3 (mp3lame-sys, note-mp3)','LGPL-3.0.txt')
  +licence('GNU General Public License, version 3 (which the LGPL-3.0 adds to)','GPL-3.0.txt');
const openSource=path.join(bundle,'Contents/Resources/Open-source');
fs.rmSync(openSource,{recursive:true,force:true});
fs.mkdirSync(path.join(openSource,'note-mp3/src'),{recursive:true});
fs.writeFileSync(path.join(bundle,'Contents/Resources/Open-source notices.txt'),notices);
fs.copyFileSync(linkSource,path.join(openSource,linkName+'.crate'));
fs.copyFileSync(crateFile,path.join(openSource,'mp3lame-sys-'+sys.version+'.crate'));
for(const f of ['Cargo.toml','Cargo.lock','build.rs','src/lib.rs','NOTICES.txt'])fs.copyFileSync(path.join(mp3Crate,f),path.join(openSource,'note-mp3',f));
// Bundle the stdio server from the same source as the desktop app.
const mcpArg=process.argv.find(arg=>arg==='--with-mcp'||arg.startsWith('--with-mcp='));
const mcpTarget=path.join(bundle,'Contents/MacOS/note-mcp');
let mcpHash=null;
if(!process.argv.includes('--without-mcp')){
  let mcp=path.join(components,'note-mcp');
  if(mcpArg?.startsWith('--with-mcp=')){
    mcp=path.resolve(mcpArg.slice('--with-mcp='.length));
  }else if(!universal){
    const build=spawnSync(cargo,['build','--release','--locked','--manifest-path','rust/note-mcp/Cargo.toml'],
      {cwd:root,env:{...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0'},stdio:'inherit'});
    if(build.status!==0)throw Error('The NOTE MCP server did not build.');
  }
  const mcpBytes=fs.readFileSync(mcp);
  const version=spawnSync(mcp,['--version'],{encoding:'utf8',timeout:5000});
  if(version.error||version.status!==0||!/^note-mcp \S+/.test(version.stdout))throw Error(`--with-mcp: ${mcp} is not a note-mcp binary.`);
  mcpHash=sha(mcpBytes);
  put(mcp,mcpTarget,mcpHash);
  fs.chmodSync(mcpTarget,0o755);
}else if(fs.existsSync(mcpTarget))fs.rmSync(mcpTarget);
// The bundle's identity covers everything it ships: the app, its frontend, the MP3 add-on and, when included, the MCP server.
const id=sha(binaryHash+manifest.id+(mcpHash||'')+mp3Hash).slice(0,16);
const resources=path.join(bundle,'Contents/Resources');
const site = path.join(resources, 'frontend/site');
for(const entry of manifest.files)put(path.join(frontend,'site',entry.path),path.join(site,entry.path),entry.sha256);
cleanStagedFiles(site);
put(path.join(frontend,'manifest.json'),path.join(resources,'frontend/manifest.json'));
put(path.join(root,'src-tauri/icons/icon.png'),path.join(resources,'note.png'));
// The Dock and Finder icon: src-tauri/icons/NOTE.icns, made from assets/note-logo.svg by src-tauri/icons/macos-icon.html.
put(path.join(root,'src-tauri/icons/NOTE.icns'),path.join(resources,'NOTE.icns'));
// A release bundle says so, naming its version (src-tauri/src/settings.rs release_build: only then does the page check for
// updates, src/ui/update-notice.ts). Every other bundle, development or QA, goes without it.
const releaseFile=path.join(resources,'release.json');
if(release)fs.writeFileSync(releaseFile,JSON.stringify({version:VERSION})+'\n');else fs.rmSync(releaseFile,{force:true});
// The QA bundle is an agent app (LSUIElement): no Dock tile, no menu bar and
// no activation at launch, so the drivers' many launches stay behind the user's work (src-tauri/src/background.rs,
// docs/rust/QA-BACKGROUND.md).
// NOTE.app stays a normal foreground app.
// Song files (.notesong: rust/note-file, opened by src-tauri/src/song_file/) and instrument files (.noteinstrument:
// imported by src-tauri/src/instrument_file.rs): NOTE owns both types, so a double-click in Finder or a drop on the
// Dock icon takes one in NOTE (tauri::RunEvent::Opened). The files are ZIPs any unzip tool reads, so their types
// conform to public.zip-archive. Drum kit files (.notekit, a ZIP too) and saved effects chains (.notechain, plain
// JSON: public.json) join the library the same way (src-tauri/src/library_files.rs). Character files
// (.notecharacter) are not claimed: characters live in the hidden pro view. The QA bundle only imports the types and
// never claims the files.
const NOTE_FILE_TYPES=[
  {uti:'com.prvctice.note.song',name:'NOTE song',extension:'notesong',mime:'application/vnd.note.song'},
  {uti:'com.prvctice.note.instrument',name:'NOTE instrument',extension:'noteinstrument',mime:'application/vnd.note.instrument'},
  {uti:'com.prvctice.note.kit',name:'NOTE drum kit',extension:'notekit',mime:'application/vnd.note.kit'},
  {uti:'com.prvctice.note.chain',name:'NOTE effects chain',extension:'notechain',mime:'application/json',conforms:'public.json'},
];
function songFileTypes(qa){
  const doc=t=>`<dict>
<key>CFBundleTypeName</key><string>${t.name}</string><key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>${qa?'None':'Owner'}</string>
<key>LSItemContentTypes</key><array><string>${t.uti}</string></array>
</dict>`;
  const declared=t=>`<dict>
<key>UTTypeIdentifier</key><string>${t.uti}</string><key>UTTypeDescription</key><string>${t.name}</string>
<key>UTTypeConformsTo</key><array><string>public.data</string><string>${t.conforms||'public.zip-archive'}</string></array>
<key>UTTypeTagSpecification</key><dict>
<key>public.filename-extension</key><array><string>${t.extension}</string></array>
<key>public.mime-type</key><array><string>${t.mime}</string></array>
</dict></dict>`;
  return `<key>CFBundleDocumentTypes</key><array>${NOTE_FILE_TYPES.map(doc).join('')}</array>
<key>${qa?'UTImportedTypeDeclarations':'UTExportedTypeDeclarations'}</key><array>${NOTE_FILE_TYPES.map(declared).join('')}</array>`;
}
const plist=`<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>${qa?'NOTE QA':'NOTE'}</string><key>CFBundleDisplayName</key><string>${qa?'NOTE QA':'NOTE'}</string>
<key>CFBundleIdentifier</key><string>com.prvctice.note${qa?'.qa':''}</string><key>CFBundleExecutable</key><string>note-desktop</string>
<key>CFBundlePackageType</key><string>APPL</string><key>CFBundleIconFile</key><string>NOTE</string><key>CFBundleVersion</key><string>${VERSION}</string>
<key>CFBundleShortVersionString</key><string>${VERSION}</string><key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>${MIN_MACOS}</string>${qa?'<key>LSUIElement</key><true/>':''}
<key>NSLocalNetworkUsageDescription</key><string>Ableton Link finds nearby music apps to sync tempo and playback. Turning on Link Audio also shares your stereo mix and monitored inputs with peers on this network.</string>
<key>NSCameraUsageDescription</key><string>Signal and Shimmer use your camera for live visuals while you play. Choose Clips or another visual to stop the camera.</string>
<key>NSMicrophoneUsageDescription</key><string>NOTE opens your microphone or audio interface only while an audio track is armed or recording, so you can sing or play along with your music.</string>
${songFileTypes(qa)}
</dict></plist>`;
fs.writeFileSync(path.join(bundle,'Contents/Info.plist'),plist);
const identity={id,bundle,version:VERSION,minimumMacOS:MIN_MACOS,binaryHash,frontend:manifest.id,protocol,files:manifest.files.length,development:!release,mp3Hash,lame:lameVersion,...(mcpHash?{mcpHash}:{})};
if(process.argv.includes('--freeze')){
  const dest=path.join(parent,'checkpoints',id,'NOTE.app');fs.mkdirSync(path.dirname(dest),{recursive:true});
  if(fs.existsSync(dest))throw Error('Checkpoint already exists; preserved it.');
  fs.renameSync(bundle,dest);identity.bundle=dest;
}
fs.writeFileSync(path.join(parent,qa?'package-qa.json':'package.json'),JSON.stringify(identity,null,2)+'\n');
console.log(identity.bundle);
