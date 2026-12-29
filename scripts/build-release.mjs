import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {knownAbsent, RETIRED_CONTENT, checkReleaseContent} from './verify-release.mjs';
import vm from 'node:vm';
import {spawnSync} from 'node:child_process';
import os from 'node:os';
import zlib from 'node:zlib';
import {promisify} from 'node:util';
import {buildSongFile,buildWebEngine} from './build-web-engine.mjs';
const STREET_HOSTS = 'https://cctv.klcg.gov.tw https://tcnvr1.taichung.gov.tw https://tcnvr3.taichung.gov.tw https://tcnvr6.taichung.gov.tw https://tcnvr7.taichung.gov.tw https://tcnvr8.taichung.gov.tw';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');

// Runtime reference scanner, shared with verify-release.mjs and tests/release-references.mjs.
// Kinds: import (static), dynamic (import('lit')), url (new URL('lit',import.meta.url)), fetch (fetch('lit')),
// literal (any other quoted relative asset path), dir (a literal path prefix completed at runtime, e.g. 'assets/scenes/'+id).
// import/dynamic/url resolve against the module; other literals resolve against the page (the release root), then the file.
export const ASSET_EXT=/\.(?:glb|gltf|bin|ktx2|png|jpe?g|webp|svg|json|wav|mp3|m4a|mp4|webm|flac|wasm|m?js|css|html|md|txt|webmanifest)$/i;
const PLAIN=/^(?:\.{1,2}\/)*[\w@~%+-][\w.@~%+\/-]*$/,ASSET_DIR=/^(?:\.{1,2}\/)*(?:assets|scenes)\//;
// Never auto-publish development material, even when something shipped mentions it.
export const NEVER_SHIP=/^(?:tests|artifacts|docs|scripts|output|dist|deployment|node_modules|impression-art|\.dream-loop|\.claude|demos\/local)\/|^demos\/blue-in-green\.json$|(?:^|\/)\._|\.ts$/;
// String literals in source order, each {q,body,index,end}. Lexing (rather than pairing quotes with a regex) keeps a phrase
// with spaces ('Night Passage') from pairing its closing quote with the next literal's opening one. JS skips comments and
// regex literals and descends into template ${} holes; CSS skips comments; HTML blanks comments, lexes <script>/<style>
// bodies, and elsewhere reads quoted attribute values (and literals inside them, e.g. style="url('x.png')").
const KEYWORD_BEFORE_REGEX=new Set(['return','typeof','case','do','else','in','of','new','delete','void','throw','yield','await','instanceof']);
function lexScript(text,from,to,out,css,hole){
 let i=from,last='',word='',depth=0;
 while(i<to){
  const c=text[i];
  if(/\s/.test(c)){i++;continue;}
  if(c==='/'&&text[i+1]==='*'){const e=text.indexOf('*/',i+2);i=e<0||e>=to?to:e+2;continue;}
  if(!css&&c==='/'&&text[i+1]==='/'){const e=text.indexOf('\n',i);i=e<0||e>=to?to:e;continue;}
  if(c==="'"||c==='"'){
   let j=i+1;while(j<to&&text[j]!==c&&text[j]!=='\n')j+=text[j]==='\\'?2:1;
   if(text[j]===c)out.push({q:c,body:text.slice(i+1,j),index:i,end:j+1});
   i=j+1;last=c;continue;
  }
  if(!css&&c==='`'){
   let j=i+1;while(j<to&&text[j]!=='`')j=text[j]==='\\'?j+2:text[j]==='$'&&text[j+1]==='{'?lexScript(text,j+2,to,out,false,true):j+1;
   out.push({q:'`',body:text.slice(i+1,j),index:i,end:j+1});i=j+1;last='`';continue;
  }
  if(!css&&c==='/'&&(last===''||(last==='w'?KEYWORD_BEFORE_REGEX.has(word):!/[)\]'"`]/.test(last)))){
   let j=i+1,cls=false;
   for(;j<to&&text[j]!=='\n';j++){const d=text[j];if(d==='\\')j++;else if(d==='[')cls=true;else if(d===']')cls=false;else if(d==='/'&&!cls)break;}
   if(text[j]==='/'){i=j+1;last=')';continue;}
  }
  if(/[\w$]/.test(c)){let j=i;while(j<to&&/[\w$]/.test(text[j]))j++;word=text.slice(i,j);last='w';i=j;continue;}
  if(hole&&c==='{')depth++;
  if(hole&&c==='}'&&!depth--)return i+1;
  last=c;word='';i++;
 }
 return to;
}
const blank=s=>s.replace(/[^\n]/g,' ');
// Markup or selectors inside a string ('<img src="a.svg">', 'script[src*="main.js"]') carry their own quoted values.
function nested(out){
 const seen=new Set(out.map(s=>s.index));
 for(const s of [...out])if(/["'`]/.test(s.body))for(const m of s.body.matchAll(/(["'`])([^"'`\n]*?)\1/g)){
  const index=s.index+1+m.index;if(!seen.has(index)){seen.add(index);out.push({q:m[1],body:m[2],index,end:index+m[0].length});}
 }
 return out.sort((a,b)=>a.index-b.index);
}
export function literals(text,ext){
 const out=[];
 if(ext!=='.html'){lexScript(text,0,text.length,out,ext==='.css',false);return nested(out);}
 text=text.replace(/<!--[\s\S]*?-->/g,blank);
 const blocks=[...text.matchAll(/<(script|style)\b[^>]*>([\s\S]*?)<\/\1>/gi)].map(m=>{const from=m.index+m[0].indexOf('>')+1;return {from,to:from+m[2].length,css:m[1].toLowerCase()==='style'};});
 for(const b of blocks)lexScript(text,b.from,b.to,out,b.css,false);
 for(const m of text.matchAll(/=\s*(["'])([^"'\n]*?)\1/g)){
  const index=m.index+m[0].length-m[2].length-2;if(blocks.some(b=>index>=b.from&&index<b.to))continue;
  out.push({q:m[1],body:m[2],index,end:index+m[2].length+2});lexScript(text,index+1,index+1+m[2].length,out,false,false);
 }
 return nested(out);
}
// The web app manifest's icons (and any screenshots or shortcut icons) are page-relative literals.
function manifestReferences(file,text){
 let json;try{json=JSON.parse(text);}catch{return [];}
 const srcs=[...(json.icons||[]),...(json.screenshots||[]),...(json.shortcuts||[]).flatMap(s=>s.icons||[])].map(i=>i?.src).filter(s=>typeof s==='string');
 return srcs.map(spec=>{const i=text.indexOf(JSON.stringify(spec));return {file,kind:'literal',spec:spec.split(/[?#]/)[0],line:text.slice(0,i<0?0:i).split('\n').length};})
  .filter(r=>PLAIN.test(r.spec)&&!/^[a-z][\w+.-]*:/i.test(r.spec));
}
export function scanReferences(file,text){
 const ext=path.extname(file).toLowerCase(),found=[];
 if(ext==='.webmanifest')return manifestReferences(file,text);
 if(!/^\.(?:m?js|css|html)$/.test(ext))return found;
 const lineAt=i=>{let n=1;for(let j=text.indexOf('\n');j!==-1&&j<i;j=text.indexOf('\n',j+1))n++;return n;};
 const add=(kind,spec,index)=>found.push({file,kind,spec,line:lineAt(index)});
 for(const m of literals(text,ext)){
  let spec=m.body;const before=text.slice(Math.max(0,m.index-40),m.index),after=text.slice(m.end,m.end+240);
  const template=m.q==='`'&&spec.includes('${');if(template)spec=spec.slice(0,spec.indexOf('${'));
  if(!spec||/[\s'"`]/.test(spec))continue;
  const joined=template||/^\s*\+/.test(after),suffix=/\+\s*$/.test(before);
  if(/^[a-z][\w+.-]*:|^\/|^#|^\?/i.test(spec)||suffix)continue;
  const bare=spec.split(/[?#]/)[0];if(!bare||!PLAIN.test(bare))continue;
  const inURL=/new\s+URL\s*\(\s*$/.test(before),moduleURL=inURL&&/^[^;]*?import\.meta\.url/.test(after);
  if(joined){const dir=bare.slice(0,bare.lastIndexOf('/')+1);if(dir&&(ASSET_DIR.test(dir)||/^\.{1,2}\//.test(dir)))add(moduleURL?'url-dir':'dir',dir,m.index);continue;}
  if(/\bimport\s*\(\s*$/.test(before)){if(/^\.{1,2}\//.test(bare))add('dynamic',bare,m.index);continue;}
  if(ext==='.js'||ext==='.mjs'){if(/(?:\bfrom|(?:^|[;{}\s])import)\s*$/.test(before)){if(/^\.{1,2}\//.test(bare))add('import',bare,m.index);continue;}}
  // A module-relative folder (new URL('../x/', import.meta.url): Shimmer's footage folder) is reported as a folder.
  if(moduleURL){add(bare.endsWith('/')?'url-dir':'url',bare,m.index);continue;}
  if(/\bfetch\s*\(\s*$/.test(before)){add('fetch',bare,m.index);continue;}
  const name=bare.slice(bare.lastIndexOf('/')+1);
  if(ASSET_DIR.test(bare)||(ASSET_EXT.test(name)&&!name.startsWith('.')))add(bare.endsWith('/')?'dir':'literal',bare,m.index);
 }
 if(ext==='.css')for(const m of text.matchAll(/url\(\s*([^'"()\s]+)\s*\)/g)){const bare=m[1].split(/[?#]/)[0];if(PLAIN.test(bare)&&!/^[a-z][\w+.-]*:/i.test(bare))found.push({file,kind:'url',spec:bare,line:lineAt(m.index)});}
 return found;
}
// Candidate release paths for a reference, most likely first; null marks an escape from the release root.
export function candidates(ref){
 const dir=path.posix.dirname(ref.file),norm=p=>{const n=path.posix.normalize(p);return n.startsWith('../')||n==='..'?null:n.replace(/^\.\//,'');};
 const fileRel=norm(path.posix.join(dir,ref.spec)),rootRel=norm(ref.spec);
 if(['import','dynamic','url','url-dir'].includes(ref.kind)||/\.css$/.test(ref.file))return [fileRel];
 return /^\.{1,2}\//.test(ref.spec)?[fileRel,rootRel]:[rootRel,fileRel];
}
const TEXT=/\.(?:m?js|css|html|webmanifest)$/i;
// Publish what shipped files reference, rather than whole folders. Returns references that were reported, not followed.
export function followReferences(base,files,read=f=>fs.readFileSync(path.join(base,f),'utf8'),never=NEVER_SHIP,omit=()=>false){
 const dirs=new Map(),unresolved=[],excluded=[],queue=[...files].filter(f=>TEXT.test(f)),scanned=new Set();
 const isFile=f=>{try{return fs.lstatSync(path.join(base,f)).isFile();}catch{return false;}};
 while(queue.length){
  const file=queue.shift();if(scanned.has(file))continue;scanned.add(file);
  for(const ref of scanReferences(file,read(file))){
   if(omit(ref))continue;
   const options=candidates(ref);
   if(ref.kind.endsWith('dir')){const d=options.find(o=>o&&fs.existsSync(path.join(base,o)))??options[0];if(!dirs.has(d))dirs.set(d,[]);dirs.get(d).push(ref);continue;}
   if(options[0]===null&&['import','dynamic'].includes(ref.kind))throw Error('Import escapes release root: '+ref.file+':'+ref.line+' '+ref.spec);
   const hit=options.find(o=>o&&(files.has(o)||isFile(o)));
   if(!hit){unresolved.push(ref);continue;}
   if(never.test(hit)){excluded.push({...ref,target:hit});continue;}
   if(!files.has(hit)){files.add(hit);if(TEXT.test(hit))queue.push(hit);}
  }
 }
 // Bare names ('duck-v2-mesh.json') are often joined to a folder elsewhere; accept a published file of that name.
 const names=new Set([...files].map(f=>path.posix.basename(f)));
 return {dirs,excluded,unresolved:unresolved.filter(r=>r.spec.includes('/')||!names.has(r.spec))};
}
export function transformSource(file,data,basePath='/',rust=false){
 if(file==='index.html'&&basePath!=='/')data=Buffer.from(data.toString().replace('<head>', '<head>\n<base href="'+basePath+'">'));
 if(file==='index.html'&&rust){
  const html=data.toString(),next=html.replace(/(<script\b[^>]*\bsrc=['"])src\/app\.js(?=[?'"])/,'$1src/rust-app.js');
  if(next===html&&!/<script\b[^>]*\bsrc=['"]src\/rust-app\.js(?=[?'"])/.test(html))throw Error('Rust release needs the Rust module entry in index.html');
  data=Buffer.from(next);
 }
 return data;
}

// One content-derived release version for every script, stylesheet and WASM URL in shipped JS, CSS and HTML: tags,
// import specifiers, dynamic imports and loaded CSS alike (a hand ?v= tag is replaced). src/core/release.ts reads it back from a
// module's own import.meta.url (the take's release id).
export const stampVersions=(text,id)=>text.replace(/(\.m?js|\.css|\.wasm)(?:\?v=[\w.-]+)?(?=['"])/g,'$1?v='+id);

// Offline shell for sw.js: entry pages, top-level scripts and stylesheets, tray posters, icons, the opening scene
// (scene-catalog ORDER[0], Constellation) and Pool, following module imports only. Pool now loads only when it shows,
// but the worker still installs it (after the page has loaded), so it opens offline as before. Media and
// ordinary assets over 2 MiB are left to the runtime cache. Each required Rust module has its own budget.
export const PRECACHE_ENTRIES=['scenes/constellation/app-scene.js','scenes/shared-pool/scene.js'];
// The app's scripts (src/, the entry src/app.js included), stylesheets (styles/), the scenes the entry imports with the
// shared water system, and Galaxy (main.js imports it). bootModules() below covers the entry's graph whatever this says.
const PRECACHE_FILE=/^(?:[\w.-]+\.(?:html|m?js|webmanifest)|src\/(?:[\w-]+\/)*[\w.-]+\.m?js|styles\/[\w.-]+\.css|scenes\/(?:prism|walk|overflow|galaxy)\/[\w.-]+\.js|scenes\/systems\/[\w.-]+\.js|assets\/(?:icons|scenes)\/[\w.-]+\.(?:png|jpe?g)|assets\/note-(?:logo|favicon)\.svg|assets\/ducks\/[\w.-]+\.json|assets\/wasm\/[\w.-]+\.wasm)$/;
// The page's boot graph: index.html's module tags and every module they import statically, i.e. everything the page
// evaluates before it plays. All of it is precached, so the reload after a first (uncontrolled) visit boots offline
// from the worker alone. Dynamic imports (scenes loaded when shown) are not part of it.
export function bootModules(output){
 const html=output.get('index.html')?.toString()||'',seen=new Set();
 const queue=[...html.matchAll(/<script\b([^>]*)>/gi)].map(m=>m[1]).filter(a=>/\btype\s*=\s*["']module["']/i.test(a))
  .map(a=>(/\bsrc\s*=\s*["']([^"'?#]+)/i.exec(a)||[])[1]).filter(Boolean);
 while(queue.length){
  const file=queue.shift();if(seen.has(file)||!output.has(file))continue;seen.add(file);
  for(const ref of scanReferences(file,output.get(file).toString())){
   const hit=candidates(ref)[0],boot=ref.kind==='import'||(file==='src/rust-app.js'&&ref.kind==='dynamic'&&hit==='src/app.js');
   if(boot&&hit&&!seen.has(hit))queue.push(hit);
  }
 }
 return [...seen].sort();
}
export const RUST_CORE_PRECACHE_LIMIT=4*1048576;
export const RUST_CORE='assets/wasm/note_core.wasm', PLAY_ENGINE='assets/wasm/note_engine.wasm', PLAY_DATA='src/web/host-data.json', PLAY_SONG_FILE='assets/wasm/note_song_file.wasm';
export const PLAY_REQUIRED=[RUST_CORE,PLAY_ENGINE,PLAY_SONG_FILE,PLAY_DATA,'src/web/host.js','src/web/engine-session.js','src/web/engine-processor.js'];
const precacheLimits=new Map([[RUST_CORE,RUST_CORE_PRECACHE_LIMIT],[PLAY_ENGINE,16*1048576],[PLAY_SONG_FILE,4*1048576]]);
// host.js requests its bundled instrument definitions with the same ?v= as the module itself.
export const versionedFile=file=>/\.(?:m?js|css|wasm)$/.test(file)||file===PLAY_DATA;
export function precacheList(output,limit=2*1048576){
 const list=new Set([...output.keys()].filter(f=>PRECACHE_FILE.test(f)&&f!=='sw.js')),queue=[...PRECACHE_ENTRIES];
 if(output.has(PLAY_DATA))list.add(PLAY_DATA);
 for(const file of bootModules(output))list.add(file);
 while(queue.length){
  const file=queue.shift();if(list.has(file)||!output.has(file))continue;list.add(file);
  for(const ref of scanReferences(file,output.get(file).toString()))if(['import','dynamic','url'].includes(ref.kind)){
   const hit=candidates(ref)[0];if(hit&&output.has(hit)&&!list.has(hit)){if(TEXT.test(hit))queue.push(hit);else list.add(hit);}
  }
 }
 return [...list].filter(f=>output.get(f).length<=(precacheLimits.get(f)??limit)&&!/\.(?:mp4|webm|flac|wav|mp3|m4a)$/i.test(f)).sort();
}

// The worker carries this release's id, its shell with subresource integrity (so a half-uploaded deploy cannot install),
// and the integrity of every versioned script, stylesheet and WASM module (so a page never receives another release's copy).
const integrity=data=>'sha256-'+crypto.createHash('sha256').update(data).digest('base64');
export function stampWorker(source,id,output,precache){
 const versioned=[...output.keys()].filter(f=>versionedFile(f)&&f!=='sw.js').sort();
 return source.replace("'__NOTE_RELEASE__'","'"+id+"'")
  .replace('/*__NOTE_PRECACHE__*/',precache.map(f=>JSON.stringify([f+(versionedFile(f)?'?v='+id:''),integrity(output.get(f))])).join(','))
  .replace('/*__NOTE_VERSIONED__*/',versioned.map(f=>JSON.stringify(f)+':'+JSON.stringify(integrity(output.get(f)))).join(','));
}
// Hash the generated worker as well as the app, so changing the offline policy creates a fresh cache.
// A fixed-width placeholder breaks the circular dependency between the files and their release id.
const sha=data=>crypto.createHash('sha256').update(data).digest('hex');
export function releaseOutput(sources){
 function stamp(id){
  const output=new Map();
  for(const [file,data] of sources)output.set(file,/\.(js|css|html)$/.test(file)?Buffer.from(stampVersions(data.toString(),id)):data);
  const precache=precacheList(output);
  output.set('sw.js',Buffer.from(stampWorker(output.get('sw.js').toString(),id,output,precache)));
  return {id,output,precache};
 }
 const canonical=stamp('0000000000000000').output;
 const id=sha([...canonical.keys()].sort().map(file=>file+':'+sha(canonical.get(file))).join('\n')).slice(0,16);
 return stamp(id);
}
// The ES module of every scene in scene-catalog.js, without its ?v= cache key. The hand list it
// replaced must stay covered.
const HAND_LISTED_SCENE_MODULES=['scenes/shared-pool/scene.js','scenes/living-garden/app-scene.js','scenes/aquarium/app-scene.js',
 'scenes/night-passage/app-scene.js','scenes/constellation/app-scene.js','scenes/signal/app-scene.js','scenes/shimmer/app-scene.js','scenes/static/app-scene.js','scenes/halation/app-scene.js','scenes/phosphor-cat/app-scene.js','scenes/clouds/sky-scene.js','scenes/murmuration/app-scene.js','scenes/blue-hour/app-scene.js'];
export function sceneModules(){
 const context=vm.createContext({});vm.runInContext(fs.readFileSync(path.join(root,'src/core/scene-catalog.js'),'utf8'),context);
 const modules=context.NoteScenes.list.filter(s=>s.module).map(s=>s.module.split('?')[0]);
 const missing=HAND_LISTED_SCENE_MODULES.filter(f=>!modules.includes(f));
 if(missing.length)throw Error('Scene modules missing from src/core/scene-catalog.js: '+missing.join(', '));
 return modules;
}

// The release's own files: the entry pages, scripts, styles and the assets runtime code composes paths to (the scanner
// follows everything else from these).
function releaseSeeds(COLLECTION){
const files=new Set([
 'index.html','help.html','styles/help.css','styles/release.css','src/core/startup.js','src/core/case.js','sw.js','manifest.webmanifest',
 'assets/icons/icon-192.png','assets/icons/icon-512.png','assets/icons/icon-maskable-512.png','assets/icons/apple-touch-icon.png','src/ui/release-ui.js','src/ui/note-intro.js',
 'src/ui/welcome-scenes.js','src/input/note-expression.js','src/record/note-looper.js','src/record/note-library.js','src/record/note-zip.js','src/record/note-session.js','src/core/scene-registry.js','src/core/main.js','src/input/device-setup.js','src/audio/audio-suite.js','src/audio/pcm-recorder.js','scenes/prism/prism-scene.js','scenes/systems/water.js','scenes/walk/skate-scene.js','scenes/overflow/overflow-scene.js','scenes/overflow/overflow-balls.js','scenes/overflow/overflow-disco.js','scenes/overflow/overflow-physics.js',
 'styles/instrument-console.css',
 'src/ui/design-system.js','styles/design-system.css','styles/instrument-frame.css','styles/instrument-menus.css',
 'styles/instrument-tokens.css','src/core/scene-catalog.js','src/ui/note-knob.js','src/ui/scene-shell.js','styles/scene-shell.css',
 'src/record/note-share.js','src/ui/scene-notice.js',
 'src/record/note-take.js',
 'src/record/note-wav.js',
 'src/record/note-export.js',
 'src/record/note-library-batch.js',
 'src/audio/audio-instruments.js',
 'src/audio/rhodes-voice.js',
 'src/audio/rust-rhodes-control.js',
 'src/audio/audio-transport.js',
 'src/audio/audio-engine.js',
 'src/audio/metronome.js',
 'styles/base.css','styles/keyboard.css','src/ui/note-ui.js','styles/note-ui.css',
 'src/ui/palette.js','src/ui/note-deal.js','src/ui/note-display.js','styles/note-display.css','src/ui/note-timeline.js','styles/note-timeline.css','src/ui/transport-ui.js','styles/transport-ui.css','src/ui/side-panel.js','src/ui/drums-panel.js','styles/side-panel.css','src/ui/kit.js','styles/kit.css','styles/panels.css','src/ui/panels/play-panel.js','src/ui/panels/sound-panel.js','src/ui/panels/mixer-panel.js','src/ui/panels/library-panel.js','src/ui/panels/recordings-panel.js','src/ui/panels/audio-midi-panel.js','src/ui/takes-shelf.js','src/ui/panel-registry.js','src/ui/panel-doors.js','panel.html','src/panel-app.js','video-out.html','src/video-screen.js','src/desktop/panels.js',
 'assets/walk/cast/human.glb','assets/walk/cast/artist.glb','assets/walk/cast/business.glb','assets/walk/cast/cat.glb','assets/walk/cast/strong.glb',
 'assets/walk/vendor/LICENSE','assets/note-logo.svg','assets/note-favicon.svg','assets/ducks/duck-v2-mesh.json','assets/ducks/beach-ball-mesh.json',
 'scenes/shared-pool/vendor/LICENSE',
 'assets/walk/vendor/GLTFLoader.js',
 'assets/scenes/passage.jpg','assets/scenes/constellation.jpg','assets/scenes/signal.jpg','assets/scenes/shimmer.jpg','assets/scenes/static.jpg','assets/scenes/halation.jpg','assets/scenes/phosphor-cat.jpg','assets/scenes/cumulus.jpg','assets/scenes/murmuration.jpg','assets/scenes/aquarium.jpg','assets/scenes/garden.png',
 'assets/scenes/blue-hour.jpg',
 'scenes/living-garden/assets/poppy-tissue.png'
]);
// Scene entry modules come from the scene catalog; their imports, dynamic imports and new URL assets are followed below.
for(const file of sceneModules())files.add(file);
// Runtime-composed paths the scanner can only report as folders: Signal footage (Git-ignored, copied from the working tree;
// Shimmer plays its clips from the same folder, and every one of them is in COLLECTION),
// Aquarium textures and scene thumbnails.
for(const source of Object.values(COLLECTION).map(s=>s.file)){
 files.add('scenes/signal/assets/'+source+'.mp4');
 files.add('scenes/signal/assets/'+source+'.jpg');
}
for(const clip of ['01','02','03','04','05','06','07','08'])files.add('scenes/blue-hour/assets/'+clip+'.mp4');
// Cumulus's four cloud templates (Git-ignored, baked into the working tree by scenes/clouds/sky-bake.mjs; ~90 MB): the
// scene fetches each by a composed name (sky-scene.ts requestTemplate). A missing bake fails the build here.
for(const formation of ['massifs','mackerel','rollers','street'])files.add('scenes/clouds/sky-data/'+formation+'.bin');
for(const asset of ['fish-atlas.png','anatomy.json','tank-photo.png','glass-surface.png','room-reflection.png'])files.add('scenes/aquarium/assets/'+asset);
for(const file of ['pool','cloud','prism','overflow'])files.add('assets/scenes/'+file+'.jpg');
return files;
}
// Signal's and Blue Hour's footage is Git-ignored (npm run fetch:media downloads it). Without it a build stops, unless
// --without-media says to leave the clips out: Signal and Shimmer then show their stills (tracked posters) in place of
// the films, and Blue Hour does not open.
function leaveOutMissingFootage(files){
 const missing=[...files].filter(f=>/^scenes\/(?:signal|blue-hour)\/assets\/.+\.mp4$/.test(f)&&!fs.existsSync(path.join(root,f)));
 if(!missing.length)return;
 if(!process.argv.includes('--without-media'))throw Error(missing.length+' clips are missing from scenes/signal/assets and scenes/blue-hour/assets. Download them with npm run fetch:media, or build without them with --without-media (Signal and Shimmer then show their stills, and Blue Hour does not open).');
 for(const f of missing)files.delete(f);
 console.error('--without-media: left out '+missing.length+' missing clips; Signal and Shimmer show their stills, and Blue Hour does not open.');
}
function build(COLLECTION){
const basePath=process.argv.find(arg=>arg.startsWith('--base='))?.slice(7)||'/';
const rust=true;
if(!/^\/(?:[a-zA-Z0-9_-]+\/)*$/.test(basePath))throw Error('Base must be an absolute directory path ending in /');
if(rust&&!fs.existsSync(path.join(root,'assets/wasm/note_core.wasm')))throw Error('Rust release needs assets/wasm/note_core.wasm; run npm run build:rust first');
const files=releaseSeeds(COLLECTION);
leaveOutMissingFootage(files);
const source=f=>{const data=transformSource(f,fs.readFileSync(path.join(root,f)),basePath,rust);return f==='help.html'?helpWithout('web',data):data;};
const report=followReleaseReferences(root,files,f=>source(f).toString());
checkReleaseContent(files,'desktop');
const where=r=>r.file+':'+r.line+' '+r.kind+" '"+r.spec+"'";
const inDir=d=>[...files].filter(f=>f.startsWith(d)).length;
for(const [d,refs] of [...report.dirs].sort())console.error('folder '+d+' ('+inDir(d)+' published files) referenced at '+refs.map(r=>r.file+':'+r.line).join(', '));
for(const r of report.excluded)console.error('NOT PUBLISHED (development path) '+where(r)+' -> '+r.target);
const missing=report.unresolved;
if(missing.length)throw Error('Runtime references with no source file (fix the reference, or list it in KNOWN_ABSENT in verify-release.mjs):\n  '+missing.map(where).join('\n  '));
if(process.argv.includes('--list')){console.log([...files].sort().join('\n'));return;}
const sources=new Map();
for(const file of [...files].sort()){
 const sourcePath=path.join(root,file);
 if(!fs.lstatSync(sourcePath).isFile())throw Error('Release inputs must be regular files: '+file);
 sources.set(file,source(file));
}
const {id,output,precache}=releaseOutput(sources);
const destination=path.join(root,'artifacts/desktop-frontend'),site=path.join(destination,'site');
fs.mkdirSync(site,{recursive:true});
if(rust&&!precache.includes('assets/wasm/note_core.wasm'))throw Error('Rust core must be published and fit its 4 MiB offline precache budget');
const entries=[];
for(const [file,data] of output){
 const target=path.join(site,file);fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,data);
 entries.push({path:file,bytes:data.length,sha256:sha(data)});
}
const precacheBytes=precache.reduce((n,f)=>n+output.get(f).length,0);
const html=fs.readFileSync(path.join(site,'index.html'),'utf8');
const hashes=[...html.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/g)].filter(m=>m[1].trim()).map(m=>"'sha256-"+crypto.createHash('sha256').update(m[1]).digest('base64')+"'");
const headers={
 'Content-Security-Policy':"default-src 'self'; script-src 'self' "+hashes.join(' ')+(rust?" 'wasm-unsafe-eval'":"")+"; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data: " + STREET_HOSTS + "; media-src 'self' blob: https://kamera.vegvesen.no; connect-src 'self' blob:; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'; form-action 'none'",
 'X-Content-Type-Options':'nosniff','Referrer-Policy':'strict-origin-when-cross-origin',
 'Permissions-Policy':'camera=(self), geolocation=(), microphone=(self), midi=(self)',
 'Cache-Control':'public, max-age=0, must-revalidate'
};
fs.writeFileSync(path.join(destination,'manifest.json'),JSON.stringify({id,basePath,files:entries,totalBytes:entries.reduce((n,f)=>n+f.bytes,0),precache:{files:precache.length,bytes:precacheBytes}},null,2)+'\n');
fs.writeFileSync(path.join(destination,'headers.json'),JSON.stringify(headers,null,2)+'\n');
cleanStagedFiles(site);
console.log(JSON.stringify({id,directory:destination,files:entries.length,MiB:(entries.reduce((n,f)=>n+f.bytes,0)/1048576).toFixed(1),precache:{files:precache.length,MiB:(precacheBytes/1048576).toFixed(2)}},null,2));
}
// Build Rust/WASM and browser adapters on this copy (the clean archive when releasing). The scanner follows their
// output like any other file. The .ts sources themselves never ship (NEVER_SHIP). TypeScript comes from
// --typescript=<node_modules/typescript>, $NOTE_TYPESCRIPT, or the nearest node_modules above this copy.
function buildRuntime(){
 const protocol=spawnSync(process.execPath,[path.join(root,'scripts/generate-desktop-protocol.mjs'),'--check'],{stdio:'inherit'});
 if(protocol.status!==0)throw Error('Desktop protocol declarations do not match Rust. Run npm run generate:protocol.');
 const typescript=process.argv.find(arg=>arg.startsWith('--typescript='))?.slice(13);
 const result=spawnSync(process.execPath,[path.join(root,'scripts/build-rust.mjs'),'--core-only',...(typescript?['--typescript='+typescript]:[])],{stdio:'inherit'});
 if(result.status!==0)throw Error('Rust website build failed (exit '+result.status+')');
}
// ===== The play build (docs/web/WEB-HOST.md, "The play build"): the desktop interface on the web host, as a
// self-contained static folder for any static server at any base path (every URL in it is relative). The web engine is
// the page's own (index.html carries <meta name="note-engine" content="web">), built here (rust/browser-audio, feature
// desktop, simd128) into assets/wasm/note_engine.wasm; what the host lists comes bundled (src/web/host-data.json, read
// from the Rust sources by src/web/host-data.js now, not by the page). Every scene ships, Signal and its footage
// included, and the help page (help.html: how to play, keeping your song, privacy; the Help panel's Credits link opens
// it). Left out: the pop-out panel page. Never published, never uploaded: it is written to --out (default: the temp folder).
// The desktop app's address for the page's "Get the app" key (src/ui/web-about.ts) comes from --download=<url> (http or
// https), written as <meta name="note-download">; without it the key reads "Mac app: coming soon".
//   node scripts/build-release.mjs --play [--out=<folder>] [--download=<url>] [--base=/note/]
export const PLAY_LEAVE_OUT=/^assets\/audio\/piano\/|^(?:panel|video-out)\.html$|^src\/(?:panel-app|video-screen)\.js$/;
const PLAY_NEVER=new RegExp(NEVER_SHIP.source+'|'+PLAY_LEAVE_OUT.source);
export function followReleaseReferences(base,files,read,play=false){
 // Generated at packaging time. Resolve the host's references identically in fresh and development checkouts.
 if(play){files.add(PLAY_ENGINE);files.add(PLAY_DATA);files.add(PLAY_SONG_FILE);}
 return followReferences(base,files,read,play?PLAY_NEVER:NEVER_SHIP,ref=>knownAbsent(ref,play?'play':'desktop'));
}
const FILE_CLASS=[['script',/\.m?js$/],['wasm',/\.wasm$/],['style',/\.css$/],['page',/\.html$/],['data',/\.(?:json|webmanifest)$/],
 ['image',/\.(?:png|jpe?g|webp|svg)$/],['model',/\.(?:glb|gltf|bin|ktx2)$/],['media',/\.(?:mp4|webm|mp3|m4a|wav|flac)$/]];
export const fileClass=f=>(FILE_CLASS.find(([,re])=>re.test(f))||['other'])[0];
const compressBrotli=promisify(zlib.brotliCompress);
async function brotliSize(data){
 const params={[zlib.constants.BROTLI_PARAM_QUALITY]:11,[zlib.constants.BROTLI_PARAM_SIZE_HINT]:data.length};
 return (await compressBrotli(data,{params})).length;
}
export async function measurePlay(output,measure=brotliSize){
 // Start the largest clips first so a long compression doesn't leave the other workers idle at the end.
 const files=[...output.keys()].sort((a,b)=>output.get(b).length-output.get(a).length);
 const entries=[];
 let next=0;
 async function worker(){
  while(next<files.length){
   const file=files[next++],data=output.get(file);
   const brotli=await measure(data);
   entries.push({path:file,bytes:data.length,brotli,sha256:sha(data)});
  }
 }
 // Keep at most four native compression jobs in flight.
 try{await Promise.all(Array.from({length:Math.min(4,files.length)},worker));}
 catch(error){next=files.length;throw error;}
 // Preserve the old [path,Buffer] sort's comma separator without converting the media to strings.
 entries.sort(({path:a},{path:b})=>a===b?0:a+','<b+','?-1:1);
 const classes={};
 for(const entry of entries){
  const stats=classes[fileClass(entry.path)]??={files:0,bytes:0,brotli:0};
  stats.files++;stats.bytes+=entry.bytes;stats.brotli+=entry.brotli;
 }
 const total={files:entries.length,bytes:entries.reduce((n,e)=>n+e.bytes,0),brotli:entries.reduce((n,e)=>n+e.brotli,0)};
 return {entries,total,classes};
}
async function buildPlay(COLLECTION){
 const out=path.resolve(process.argv.find(arg=>arg.startsWith('--out='))?.slice(6)||path.join(os.tmpdir(),'note-play-build')),site=path.join(out,'site');
 if(!fs.existsSync(path.join(root,'assets/wasm/note_core.wasm')))throw Error('The play build needs assets/wasm/note_core.wasm');
 const files=releaseSeeds(COLLECTION);
 leaveOutMissingFootage(files);
 for(const f of [...files])if(PLAY_LEAVE_OUT.test(f))files.delete(f);
 for(const f of ['src/web/host-hook.js','src/web/host.js','src/web/host-data.js','src/web/engine-processor.js','src/web/engine-session.js','src/rust-app.js'])files.add(f);
 const read=f=>playSource(f,fs.readFileSync(path.join(root,f))).toString();
 const report=followReleaseReferences(root,files,read,true);
 checkReleaseContent(files,'play');
 const where=r=>r.file+':'+r.line+' '+r.kind+" '"+r.spec+"'";
 const missing=report.unresolved;
 if(missing.length)throw Error('Runtime references with no source file:\n  '+missing.map(where).join('\n  '));
 for(const r of report.excluded)console.error('left out '+where(r)+' -> '+r.target);
 const {readHostData}=await import('../src/web/host-data.js');
 const data=await readHostData(async(p,kind)=>{const text=fs.readFileSync(path.join(root,p),'utf8');return kind==='json'?JSON.parse(text):text;});
 const sources=new Map([[PLAY_ENGINE,buildWebEngine()],[PLAY_SONG_FILE,buildSongFile()],[PLAY_DATA,Buffer.from(JSON.stringify(data))]]);
 for(const file of [...files].sort()){
  if(sources.has(file))continue;
  if(!fs.lstatSync(path.join(root,file)).isFile())throw Error('Play inputs must be regular files: '+file);
  sources.set(file,playSource(file,fs.readFileSync(path.join(root,file))));
 }
 const {id,output,precache}=releaseOutput(sources);
 for(const file of PLAY_REQUIRED)if(!precache.includes(file))throw Error('Play assets must fit the offline precache budget: '+file);
 const {entries,total,classes}=await measurePlay(output);
 fs.rmSync(site,{recursive:true,force:true});
 for(const {path:file} of entries){
  const data=output.get(file);
  const target=path.join(site,file);fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,data);
 }
 const html=output.get('index.html').toString();
 const hashes=[...html.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/g)].filter(m=>m[1].trim()).map(m=>"'sha256-"+crypto.createHash('sha256').update(m[1]).digest('base64')+"'");
 const headers={
  'Content-Security-Policy':"default-src 'self'; script-src 'self' "+hashes.join(' ')+" 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:" + (playLive ? ' ' + STREET_HOSTS : '') + "; media-src 'self' blob:" + (playLive ? ' https://kamera.vegvesen.no' : '') + "; connect-src 'self' blob:; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'; form-action 'none'",
  'X-Content-Type-Options':'nosniff','Referrer-Policy':'strict-origin-when-cross-origin','Permissions-Policy':'camera=(self), geolocation=(), microphone=(), midi=(self)','Cache-Control':'public, max-age=0, must-revalidate'};
 fs.writeFileSync(path.join(out,'manifest.json'),JSON.stringify({id,kind:'play',download:playDownload?new URL(process.argv.find(arg=>arg.startsWith('--download=')).slice(11)).href:null,files:entries,total,classes},null,2)+'\n');
 fs.writeFileSync(path.join(out,'headers.json'),JSON.stringify(headers,null,2)+'\n');
 cleanStagedFiles(site,'play');
 const mib=n=>(n/1048576).toFixed(2)+' MiB';
 console.log('Play build '+id+' in '+site+(playDownload?' (Get the app: '+playDownload+')':' (no download address: "Mac app: coming soon")'));
 for(const [c,v] of Object.entries(classes).sort((a,b)=>b[1].bytes-a[1].bytes))console.log('  '+c.padEnd(7)+String(v.files).padStart(5)+' files  '+mib(v.bytes).padStart(11)+' raw  '+mib(v.brotli).padStart(11)+' brotli');
 console.log('  total  '+String(total.files).padStart(5)+' files  '+mib(total.bytes).padStart(11)+' raw  '+mib(total.brotli).padStart(11)+' brotli');
}
// The play build's sources: index.html makes the web engine the page's own.
const playDownload=(()=>{
 const v=process.argv.find(arg=>arg.startsWith('--download='))?.slice(11);
 if(v==null)return null;
 let url;try{url=new URL(v);}catch{throw Error('--download needs an http or https address: '+v);}
 if(!/^https?:$/.test(url.protocol))throw Error('--download needs an http or https address: '+v);
 return url.href.replace(/&/g,'&amp;').replace(/"/g,'&quot;').replace(/</g,'&lt;');
})();
// --base=<path> (as the release build): the page's <base>, for a host that serves the one page at two addresses
// (prvctice.com/ and /note/ both answer with /note/index.html). Without it every URL stays relative.
const playBase=(()=>{const v=process.argv.find(arg=>arg.startsWith('--base='))?.slice(7)||'/';if(!/^\/(?:[a-zA-Z0-9_-]+\/)*$/.test(v))throw Error('Base must be an absolute directory path ending in /');return v;})();
// --no-live-cameras: a website without Signal and Shimmer's Live source, for a host whose policy blocks its providers.
const playLive=!process.argv.includes('--no-live-cameras');
// help.html ships in both. A paragraph true of one says which: data-web-only or data-desktop-only.
function helpWithout(kind,data){return Buffer.from(data.toString().replace(new RegExp('<p data-'+kind+'-only>[^]*?</p>\\n?','g'),''));}
function playSource(file,data){
 data=transformSource(file,data,playBase,true);
 if(file==='help.html'){
  data=helpWithout('desktop',data);
  if(!playLive)data=Buffer.from(data.toString().replace(/<(p|span) data-live-only>[^]*?<\/\1>\n?/g,''));
 }
 if(file==='index.html'){
  const download=playDownload?'\n<meta name="note-download" content="'+playDownload+'">':'';
  const live=playLive?'':'\n<meta name="note-live-cameras" content="off">';
  const html=data.toString(),next=html.replace('<head>','<head>\n<meta name="note-engine" content="web">'+download+live);
  if(next===html)throw Error('index.html has no <head>');
  data=Buffer.from(next);
 }
 return data;
}
// Clean AppleDouble metadata and retired assets left by an earlier build in the generated site.
export function cleanStagedFiles(site, kind='desktop') {
 function clean(dir) {
  for (const name of fs.readdirSync(dir)) {
   const file = path.join(dir, name);
   const relative=path.relative(site,file).split(path.sep).join('/');
   if (name.startsWith('._') || RETIRED_CONTENT.test(relative) || (kind==='desktop' && (relative===PLAY_ENGINE || relative===PLAY_DATA || relative===PLAY_SONG_FILE))) fs.unlinkSync(file);
   else if (fs.lstatSync(file).isDirectory()) clean(file);
  }
 }
 clean(site);
}

// Build only when run directly; verify-release.mjs and tests import the scanner.
if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 // Two builds ship: the desktop app's front end (--desktop, into artifacts/desktop-frontend) and the web's play build
 // (--play).
 if(!process.argv.includes('--play')&&!process.argv.includes('--desktop'))
  throw Error('Build --desktop (the app\'s front end) or --play (the web). The old website release is retired.');
 buildRuntime();
 // Cumulus's cloud templates are Git-ignored and baked here from the TypeScript just built (deterministic; ~25 MB each).
 const unbaked=['massifs','mackerel','rollers','street'].filter(f=>!fs.existsSync(path.join(root,'scenes/clouds/sky-data',f+'.bin')));
 if(unbaked.length){
  console.error('Baking the Cumulus cloud templates: '+unbaked.join(', '));
  const bake=spawnSync(process.execPath,[path.join(root,'scenes/clouds/sky-bake.mjs'),...unbaked],{cwd:root,stdio:'inherit'});
  if(bake.status!==0)throw Error('Baking the Cumulus cloud templates failed (scenes/clouds/sky-bake.mjs)');
 }
 const {COLLECTION}=await import('../scenes/signal/collection.js');
 if(process.argv.includes('--play'))await buildPlay(COLLECTION);else build(COLLECTION);
}
