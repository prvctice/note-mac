import fs from 'node:fs';import path from 'node:path';import crypto from 'node:crypto';import {fileURLToPath} from 'node:url';
import {scanReferences,candidates,bootModules,RUST_CORE,PLAY_REQUIRED,PLAY_ENGINE,PLAY_DATA,PLAY_SONG_FILE,PLAY_LEAVE_OUT,versionedFile} from './build-release.mjs';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
// References that are deliberately absent from the package. Keep each entry explained; match is on file and literal.
// Absolute URLs (e.g. a Signal media host) are never scanned, so only relative literals need listing here.
export const KNOWN_ABSENT=[
 // Entry names written inside an exported Session zip, not files fetched from the site.
 {file:'src/record/note-session.js',spec:'README.txt'},
 {file:'src/record/note-session.js',spec:'session.json'},
];
export function knownAbsent(ref,kind){
 if(KNOWN_ABSENT.some(a=>a.spec===ref.spec&&a.file===ref.file))return true;
 if(kind==='desktop')return (ref.file==='src/web/host.js'&&ref.spec===PLAY_ENGINE)||(ref.file==='src/web/song-file-worker.js'&&candidates(ref)[0]===PLAY_SONG_FILE);
 return false;
}
// The old bank, archived score and Vintage reel stay outside both release formats. Match their
// established paths; developer reference data and user-provided sounds are independent.
export const RETIRED_CONTENT = /^(?:scenes\/shimmer\/vintage\/[^/]+\.(?:mp4|jpg)|src\/input\/shimmer-vintage\.js|assets\/audio\/piano\/(?:[A-G]b?\d+v(?:3|7|11|15)\.flac|manifest\.json|README\.md|LICENSE\.txt)|demos\/bach-prelude-c\.json)$/;
export function checkReleaseContent(paths,kind) {
 const files=new Set(paths);
 for (const file of files) {
  if (RETIRED_CONTENT.test(file)) throw Error('Retired content in release: ' + file);
  if (kind==='desktop'&&(file===PLAY_ENGINE||file===PLAY_DATA||file===PLAY_SONG_FILE))throw Error('Play asset in desktop release: '+file);
  if (kind==='play'&&PLAY_LEAVE_OUT.test(file))throw Error('Excluded asset in Play release: '+file);
 }
 const required=kind==='play'?PLAY_REQUIRED:kind==='desktop'?[RUST_CORE]:[];
 for(const file of required)if(!files.has(file))throw Error('Missing required '+kind+' asset: '+file);
}

// Every relative module/asset literal in a published JS/CSS/HTML file must resolve to a published file.
export function runtimeReferenceProblems(site,published,kind){
 const names=new Set([...published].map(f=>path.posix.basename(f))),problems=new Set();
 for(const file of [...published].filter(f=>/\.(?:m?js|css|html|webmanifest)$/.test(f)).sort())for(const ref of scanReferences(file,fs.readFileSync(path.join(site,file),'utf8'))){
  if(knownAbsent(ref,kind))continue;
  const options=candidates(ref).filter(Boolean);
  const ok=ref.kind.endsWith('dir')?options.some(d=>[...published].some(f=>f.startsWith(d))):options.some(o=>published.has(o))||(!ref.spec.includes('/')&&names.has(ref.spec));
  if(!ok)problems.add(ref.file+':'+ref.line+' '+ref.kind+" '"+ref.spec+"'"+(ref.kind.endsWith('dir')?' (no published files in folder)':' (not published)'));
 }
 return [...problems];
}
// The worker must carry this release's id and a precache whose every entry is published with matching integrity;
// the web app manifest's icons must be published.
function offlineProblems(site,id,published,kind){
 if(!published.has('sw.js')){
  if(kind)throw Error('Missing service worker in '+kind+' release');
  return; // standalone reference-check fixtures
 }
 const sw=fs.readFileSync(path.join(site,'sw.js'),'utf8'),release=/const RELEASE='([^']*)'/.exec(sw)?.[1];
 if(release!==id)throw Error('sw.js is not stamped with release '+id+' (found '+release+')');
 const list=JSON.parse('['+/PRECACHE=\[([\s\S]*?)\];/.exec(sw)[1]+']');
 if(!list.length)throw Error('sw.js precache is empty');
 for(const [url,integrity] of list){
  const file=url.split('?')[0];
  if(!published.has(file))throw Error('sw.js precaches an unpublished file: '+url);
  if(integrity!=='sha256-'+crypto.createHash('sha256').update(fs.readFileSync(path.join(site,file))).digest('base64'))throw Error('sw.js integrity mismatch: '+url);
  if(versionedFile(file)&&url!==file+'?v='+id)throw Error('sw.js precache entry is not versioned: '+url);
 }
 // The entry and every module it imports statically are precached: the reload after a first visit boots offline.
 const precached=new Set(list.map(([url])=>url.split('?')[0]));
 const text=new Map([...published].filter(f=>/\.(?:m?js|html)$/.test(f)).map(f=>[f,fs.readFileSync(path.join(site,f))]));
 const boot=bootModules(text);
 if(!boot.length)throw Error('index.html loads no module');
 for(const file of boot)if(!precached.has(file))throw Error('sw.js does not precache the boot module '+file+' (an offline reload after the first visit would fail)');
 for(const file of [...published].filter(f=>/\.wasm$/.test(f)))if(!precached.has(file))throw Error('sw.js does not precache the Rust module '+file+' (an offline reload after the first visit would fail)');
 if(kind==='play')for(const file of PLAY_REQUIRED)if(!precached.has(file))throw Error('sw.js does not precache required Play asset: '+file);
 // Every versioned script, stylesheet and WASM module carries integrity, so the worker never mixes releases.
 const versioned=JSON.parse('{'+/VERSIONED=\{([\s\S]*?)\};/.exec(sw)[1]+'}');
 for(const file of [...published].filter(f=>versionedFile(f)&&f!=='sw.js'))if(!versioned[file])throw Error('sw.js has no integrity for versioned file: '+file);
 for(const [file,integrity] of Object.entries(versioned)){
  if(!published.has(file))throw Error('sw.js lists an unpublished versioned file: '+file);
  if(integrity!=='sha256-'+crypto.createHash('sha256').update(fs.readFileSync(path.join(site,file))).digest('base64'))throw Error('sw.js versioned integrity mismatch: '+file);
 }
 if(!published.has('manifest.webmanifest'))throw Error('manifest.webmanifest is not published');
 for(const icon of JSON.parse(fs.readFileSync(path.join(site,'manifest.webmanifest'),'utf8')).icons)if(!published.has(icon.src))throw Error('manifest.webmanifest icon not published: '+icon.src);
}
function verify(folder){
 const manifest=JSON.parse(fs.readFileSync(path.join(folder,'manifest.json'))),site=path.join(folder,'site');
 const expected=new Set(manifest.files.map(f=>f.path));
 const kind=manifest.kind||(manifest.basePath?'desktop':undefined);
 checkReleaseContent(expected,kind);
 function walk(dir){for(const name of fs.readdirSync(dir)){const file=path.join(dir,name),s=fs.lstatSync(file);if(s.isDirectory())walk(file);else if(!s.isFile()||!expected.has(path.relative(site,file).split(path.sep).join('/')))throw Error('Unexpected published file: '+file);}}
 walk(site);
 for(const file of manifest.files){const data=fs.readFileSync(path.join(site,file.path));if(data.length!==file.bytes||crypto.createHash('sha256').update(data).digest('hex')!==file.sha256)throw Error('Hash mismatch: '+file.path);}
 const wasm=[...expected].filter(f=>/\.wasm$/.test(f));
 for(const file of wasm)if(!WebAssembly.validate(fs.readFileSync(path.join(site,file))))throw Error('Invalid WebAssembly module: '+file);
 if(wasm.length&&!JSON.parse(fs.readFileSync(path.join(folder,'headers.json')))['Content-Security-Policy']?.includes("'wasm-unsafe-eval'"))throw Error('Rust release CSP must allow wasm-unsafe-eval');
 for(const file of [...expected].filter(f=>/\.m?js$/.test(f)))if(fs.readFileSync(path.join(site,file),'utf8').includes('demos/blue-in-green.json'))throw Error('Personal demo leaked into release: '+file);
 offlineProblems(site,manifest.id,expected,kind);
 const problems=runtimeReferenceProblems(site,expected,kind);
 if(problems.length)throw Error('Runtime references missing from release ('+problems.length+'):\n  '+problems.join('\n  '));
 console.log('PASS '+manifest.id+': '+manifest.files.length+' allowed files, verified hashes, no extra published files, all runtime references present');
}
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url))
 {
 // A built release folder (manifest.json beside site/): the play build's --out, or artifacts/desktop-frontend.
 if(!process.argv[2]){console.error('usage: node scripts/verify-release.mjs <release folder>');process.exit(2);}
 verify(path.resolve(process.argv[2]));
}
