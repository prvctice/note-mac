// Release builder follows runtime references (dynamic import, new URL, literal fetch/texture paths) and verify fails on a missing one.
import fs from 'node:fs';import os from 'node:os';import path from 'node:path';import crypto from 'node:crypto';
import zlib from 'node:zlib';
import assert from 'node:assert/strict';import {spawnSync} from 'node:child_process';import {fileURLToPath} from 'node:url';
import {followReferences,followReleaseReferences,scanReferences,transformSource,stampVersions,precacheList,stampWorker,releaseOutput,fileClass,measurePlay,cleanStagedFiles} from '../scripts/build-release.mjs';
import {runtimeReferenceProblems, checkReleaseContent} from '../scripts/verify-release.mjs';
const repo=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const oldBank = JSON.parse(fs.readFileSync(path.join(repo, 'docs/piano/reference-bank/manifest.json'), 'utf8'));
const retiredMusic = ['demos/bach-prelude-c.json', ...oldBank.samples.map(({file}) => 'assets/audio/piano/' + file)];
const excluded = [...retiredMusic, 'scenes/shimmer/vintage/clip.mp4', 'scenes/shimmer/vintage/clip.jpg', 'src/input/shimmer-vintage.js'];
for (const file of excluded) {
 assert.throws(() => checkReleaseContent([file]), /Retired content/);
}
for (const file of retiredMusic) {
 assert(!fs.existsSync(path.join(repo, file)), 'Source release contains retired content: ' + file);
}
checkReleaseContent(['rust/audio-assets/tests/fixtures/stereo24-4097.flac']);
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),'note-release-refs-'));
const write=(base,file,text)=>{const p=path.join(base,file);fs.mkdirSync(path.dirname(p),{recursive:true});fs.writeFileSync(p,text);};
try{
 const reused = path.join(tmp, 'existing-release');
 for (const file of [...excluded, 'assets/audio/current.flac']) write(reused, file, 'fixture');
 cleanStagedFiles(reused);
 for (const file of excluded) assert(!fs.existsSync(path.join(reused, file)), 'Stale release copy: ' + file);
 assert(fs.existsSync(path.join(reused, 'assets/audio/current.flac')));
 const src=path.join(tmp,'src');
 const fixture={
  'index.html':'<!doctype html><link rel="icon" href="assets/icon.svg"><script src="main.js?v=1"></script>',
  'help.html':'<a href="tests/harness.html">checks</a>',
  'main.js':"(function(){var scene=null;\n// fetch('assets/commented-out.json') is documentation, not a reference\nasync function open(){scene=await import('./scenes/lake/app-scene.js?v=3');}\nfetch('assets/song.json').then(r=>r.json());\nvar thumb='assets/thumbs/'+name+'.jpg';\n})();",
  'scenes/lake/app-scene.js':"import {wave} from './wave.js';\nconst tex=new URL('./assets/ripple.png',import.meta.url);\nconst mesh=fetch(new URL('../../assets/boat.glb',import.meta.url));\nconst clip=(id)=>new URL('./assets/'+id+'.mp4',import.meta.url);\nexport async function late(){const {fog}=await import('./fog.js');return fog;}\nloader.load('assets/sky.webp');",
  'scenes/lake/wave.js':'export const wave=1;','scenes/lake/fog.js':'export const fog=1;',
  'scenes/lake/assets/ripple.png':'png','scenes/lake/assets/a.mp4':'mp4','scenes/lake/lab.html':'<p>lab harness, never referenced</p>',
  'assets/boat.glb':'glb','assets/sky.webp':'webp','assets/icon.svg':'<svg/>','assets/thumbs/x.jpg':'jpg','assets/song.json':'{}','tests/harness.html':'<p>test</p>'
 };
 for(const [f,t] of Object.entries(fixture))write(src,f,t);
 const refs=scanReferences('main.js',fixture['main.js']);
 assert.deepEqual(refs.map(r=>[r.kind,r.spec,r.line]),[['dynamic','./scenes/lake/app-scene.js',3],['fetch','assets/song.json',4],['dir','assets/thumbs/',5]],'comments skipped, query stripped, line numbers kept');
 const files=new Set(['index.html','help.html']),report=followReferences(src,files);
 for(const f of ['main.js','assets/icon.svg','scenes/lake/app-scene.js','scenes/lake/wave.js','scenes/lake/fog.js','scenes/lake/assets/ripple.png','assets/boat.glb','assets/sky.webp','assets/song.json'])assert(files.has(f),'followed '+f);
 for(const f of ['scenes/lake/lab.html','tests/harness.html','scenes/lake/assets/a.mp4','assets/thumbs/x.jpg','assets/commented-out.json'])assert(!files.has(f),'not published '+f);
 assert.deepEqual([...report.dirs.keys()].sort(),['assets/thumbs/','scenes/lake/assets/'],'runtime-composed folders are reported, not included');
 assert.deepEqual(report.excluded.map(r=>r.target),['tests/harness.html'],'development paths are reported, never published');
 assert.deepEqual(report.unresolved,[]);
 console.log('PASS builder follows dynamic import, new URL and literal fetch/loader paths; folders and development paths reported; '+files.size+' files, no harnesses');

 // Quote pairing: a quoted phrase with spaces, an apostrophe in a trailing comment, a regex literal holding quotes and markup
 // inside a string must not hide the literals after them (the Night Passage and Living Garden scene modules once were).
 const paired=scanReferences('main.js',[
  "host.define({id:'passage',label:'Night Passage',load:scene('./experiments/night-passage/app-scene.js')});",
  "host.define({id:'garden',label:'Living Garden',ready:'loaded',load:scene('./experiments/living-garden/app-scene.js?v=2')}); // don't pair",
  String.raw`var quote=/['"]/g,tip='it\'s fine',half=n/2;fetch('assets/after.json');`,
  "el.innerHTML='<img src=\"assets/logo.svg\" alt=\"\">';var t=`${a?'assets/a.png':'assets/b.png'} and more`;"].join('\n'));
 assert.deepEqual(paired.map(r=>[r.kind,r.spec,r.line]),[['literal','./experiments/night-passage/app-scene.js',1],['literal','./experiments/living-garden/app-scene.js',2],
  ['fetch','assets/after.json',3],['literal','assets/logo.svg',4],['literal','assets/a.png',4],['literal','assets/b.png',4]],'every literal after a spaced phrase is found');
 const manifestRefs=scanReferences('manifest.webmanifest','{"name":"x",\n"icons":[{"src":"assets/icon-192.png"},\n{"src":"https://cdn.example/x.png"}],"start_url":"./"}');
 assert.deepEqual(manifestRefs.map(r=>[r.kind,r.spec,r.line]),[['literal','assets/icon-192.png',2]],'web app manifest icons are page-relative references');
 const app=path.join(tmp,'app');write(app,'index.html','<link rel="manifest" href="manifest.webmanifest">');write(app,'manifest.webmanifest','{"icons":[{"src":"assets/icon-192.png"}]}');write(app,'assets/icon-192.png','png');
 const appFiles=new Set(['index.html']);followReferences(app,appFiles);
 assert.deepEqual([...appFiles].sort(),['assets/icon-192.png','index.html','manifest.webmanifest'],'manifest icons are followed');
 console.log('PASS spaced phrases, comments, regex literals and nested markup do not hide later literals; manifest icons followed');

 // A release whose scene module points at an unpublished texture must fail verification with file:line.
 const release=path.join(tmp,'release'),site=path.join(release,'site'),published=[...files].filter(f=>!['scenes/lake/assets/ripple.png','help.html'].includes(f));
 for(const f of published)write(site,f,fs.readFileSync(path.join(src,f)));
 write(site,'assets/thumbs/x.jpg','jpg');write(site,'scenes/lake/assets/a.mp4','mp4');published.push('assets/thumbs/x.jpg','scenes/lake/assets/a.mp4');
 const manifest=()=>write(release,'manifest.json',JSON.stringify({id:'fixture',files:published.map(p=>{const d=fs.readFileSync(path.join(site,p));return {path:p,bytes:d.length,sha256:crypto.createHash('sha256').update(d).digest('hex')};})}));
 manifest();
 assert.deepEqual(runtimeReferenceProblems(site,new Set(published)),["scenes/lake/app-scene.js:2 url './assets/ripple.png' (not published)"]);
 const run=()=>spawnSync(process.execPath,[path.join(repo,'scripts/verify-release.mjs'),release],{encoding:'utf8'});
 let result=run();
 assert.notEqual(result.status,0,'verify must fail');
 assert.match(result.stderr,/Runtime references missing from release \(1\)[\s\S]*scenes\/lake\/app-scene\.js:2 url '\.\/assets\/ripple\.png'/);
 write(site,'scenes/lake/assets/ripple.png','png');published.push('scenes/lake/assets/ripple.png');manifest();
 result=run();
 assert.equal(result.status,0,result.stderr);assert.match(result.stdout,/all runtime references present/);
 console.log('PASS verify fails on a missing runtime asset with file:line, passes once it is published');

 // The transformer also accepts an older source entry. Its Rust output must include the binary and dynamic app
 // entry with versioned integrity. The current real index.html already uses the required Rust entry.
 const rust=path.join(tmp,'rust'),rustSource=path.join(rust,'source');
 const binary=Buffer.from([0,97,115,109,1,0,0,0]); // valid empty WebAssembly module
 const rustFixture={
  'index.html':'<!doctype html><head></head><script type="module" src="src/app.js"></script>',
  'src/app.js':'export const app=true;',
  'src/rust-app.js':"const core=new URL('../assets/wasm/note_core.wasm',import.meta.url);await WebAssembly.instantiateStreaming(fetch(core));await import('./app.js');",
  'assets/wasm/note_core.wasm':binary,
  'manifest.webmanifest':'{"icons":[]}',
  'sw.js':fs.readFileSync(path.join(repo,'sw.js')),
 };
 for(const [file,data] of Object.entries(rustFixture))write(rustSource,file,data);
 const normalFiles=new Set(['index.html']);followReferences(rustSource,normalFiles);
 assert.deepEqual([...normalFiles].sort(),['index.html','src/app.js'],'default release excludes Rust entry and binary');
 assert.equal(transformSource('index.html',Buffer.from(rustFixture['index.html'])).toString(),rustFixture['index.html'],'default entry unchanged');
 const rustFiles=new Set(['index.html','sw.js','manifest.webmanifest']);
 const readRust=f=>transformSource(f,fs.readFileSync(path.join(rustSource,f)),'/note/',true).toString();
 assert.deepEqual(followReferences(rustSource,rustFiles,readRust).unresolved,[]);
 for(const f of ['src/rust-app.js','src/app.js','assets/wasm/note_core.wasm'])assert(rustFiles.has(f),'Rust release includes '+f);
 const rustId='0123456789abcdef',rustOutput=new Map([...rustFiles].map(f=>[f,/\.(js|html)$/.test(f)?Buffer.from(stampVersions(readRust(f),rustId)):fs.readFileSync(path.join(rustSource,f))]));
 assert.match(rustOutput.get('index.html').toString(),/src="src\/rust-app\.js\?v=0123456789abcdef"/);
 assert.match(rustOutput.get('src/rust-app.js').toString(),/note_core\.wasm\?v=0123456789abcdef/);
 const rustPrecache=precacheList(rustOutput);
 assert(rustPrecache.includes('assets/wasm/note_core.wasm'),'WASM available after an offline reload');
 const largerCore=new Map(rustOutput);largerCore.set('assets/wasm/note_core.wasm',Buffer.alloc(2*1048576+1));
 largerCore.set('assets/scenes/large.png',Buffer.alloc(2*1048576+1));
 assert(precacheList(largerCore).includes('assets/wasm/note_core.wasm'),'Required core above the ordinary asset cutoff stays available offline');
 assert(!precacheList(largerCore).includes('assets/scenes/large.png'),'Large optional assets retain the existing cutoff');
 largerCore.set('assets/wasm/note_core.wasm',Buffer.alloc(4*1048576));
 assert(precacheList(largerCore).includes('assets/wasm/note_core.wasm'),'Core budget includes its boundary');
 largerCore.set('assets/wasm/note_core.wasm',Buffer.alloc(4*1048576+1));
 assert(!precacheList(largerCore).includes('assets/wasm/note_core.wasm'),'Core budget remains bounded');
 rustOutput.set('sw.js',Buffer.from(stampWorker(rustOutput.get('sw.js').toString(),rustId,rustOutput,rustPrecache)));
 const rustRelease=path.join(rust,'release'),rustSite=path.join(rustRelease,'site');
 const writeRustManifest=()=>write(rustRelease,'manifest.json',JSON.stringify({id:rustId,files:[...rustOutput].map(([p,d])=>({path:p,bytes:d.length,sha256:crypto.createHash('sha256').update(d).digest('hex')}))}));
 for(const [f,data] of rustOutput)write(rustSite,f,data);
 writeRustManifest();
 write(rustRelease,'headers.json',JSON.stringify({'Content-Security-Policy':"script-src 'self' 'wasm-unsafe-eval'"}));
 const verifyRust=()=>spawnSync(process.execPath,[path.join(repo,'scripts/verify-release.mjs'),rustRelease],{encoding:'utf8'});
 result=verifyRust();assert.equal(result.status,0,result.stderr);
 fs.unlinkSync(path.join(rustSource,'assets/wasm/note_core.wasm'));
 assert(followReferences(rustSource,new Set(['index.html']),readRust).unresolved.some(r=>r.spec==='../assets/wasm/note_core.wasm'),'missing Rust binary stops a build');
 write(rustRelease,'headers.json',JSON.stringify({'Content-Security-Policy':"script-src 'self'"}));
 result=verifyRust();assert.notEqual(result.status,0);assert.match(result.stderr,/CSP must allow wasm-unsafe-eval/);
 console.log('PASS Rust release follows and versions WASM, precaches it with integrity, and requires the binary and WASM CSP');

 const engine = 'assets/wasm/note_engine.wasm', hostData = 'src/web/host-data.json', codec = 'assets/wasm/note_song_file.wasm';
 const playSource = path.join(tmp, 'play-source');
 const playFiles = {
  ...rustFixture,
  'src/web/host.js': "import './engine-processor.js'; import('./song-file.js'); fetch('assets/wasm/note_engine.wasm');",
  'src/web/engine-processor.js': "import './engine-session.js';",
  'src/web/engine-session.js': '',
  'src/web/song-file.js': "new Worker(new URL('./song-file-worker.js',import.meta.url));",
  'src/web/song-file-worker.js': "fetch(new URL('../../assets/wasm/note_song_file.wasm',import.meta.url));",
 };
 for (const [file, data] of Object.entries(playFiles)) write(playSource, file, data);
 const scan = play => {
  const files = new Set(['src/web/host.js']);
  const report = followReleaseReferences(playSource, files, file => fs.readFileSync(path.join(playSource, file), 'utf8'), play);
  assert.deepEqual(report.unresolved, []);
  return [...files].sort();
 };
 const desktopFiles = scan(false), browserFiles = scan(true);
 for(const file of [engine,codec]) write(playSource, file, 'stale development binary');
 assert.deepEqual(scan(false), desktopFiles);
 assert.deepEqual(scan(true), browserFiles);
 assert(!desktopFiles.includes(engine) && !desktopFiles.includes(codec));
 assert(browserFiles.includes(engine) && browserFiles.includes(codec) && browserFiles.includes(hostData));
 cleanStagedFiles(playSource, 'desktop');
 assert([codec,engine].every(file=>!fs.existsSync(path.join(playSource,file))), 'reusing a desktop output removes stale Play WASM');

 const playInputs = new Map(Object.entries({...playFiles, [engine]: binary, [codec]: binary, [hostData]: '{}'}).map(([file, data]) => [file, Buffer.from(data)]));
 const play = releaseOutput(playInputs);
 assert.equal(releaseOutput(new Map([...playInputs].reverse())).id, play.id, 'source traversal order leaves the release ID stable');
 // Match the original serial manifest exactly, including class insertion order and path prefixes.
 const sample = new Map([...play.output, ['clip.mp4', Buffer.from([0, 255, 0])], ['clip.mp4+cover.jpg', Buffer.from([255, 1])]].reverse());
 const expected = {entries: [], total: {files: sample.size, bytes: 0, brotli: 0}, classes: {}};
 for (const [file, data] of [...sample].sort()) {
  const bytes = data.length;
  const params = {[zlib.constants.BROTLI_PARAM_QUALITY]: 11, [zlib.constants.BROTLI_PARAM_SIZE_HINT]: bytes};
  const brotli = zlib.brotliCompressSync(data, {params}).length;
  expected.entries.push({path: file, bytes, brotli, sha256: crypto.createHash('sha256').update(data).digest('hex')});
  const stats = expected.classes[fileClass(file)] ??= {files: 0, bytes: 0, brotli: 0};
  stats.files++; stats.bytes += bytes; stats.brotli += brotli;
  expected.total.bytes += bytes; expected.total.brotli += brotli;
 }
 assert.equal(JSON.stringify(await measurePlay(sample)), JSON.stringify(expected));
 let active = 0, peak = 0, calls = 0;
 const shuffled = await measurePlay(sample, async data => {
  peak = Math.max(peak, ++active);
  if (++calls === 1) await new Promise(resolve => setImmediate(resolve));
  else await Promise.resolve();
  active--;
  return data.length;
 });
 assert.equal(peak, 4);
 assert.equal(calls, sample.size);
 assert.deepEqual(shuffled.entries.map(e => e.path), expected.entries.map(e => e.path));
 assert.deepEqual(Object.keys(shuffled.classes), Object.keys(expected.classes));
 await assert.rejects(measurePlay(sample, async () => { throw Error('compression failed'); }), /compression failed/);
 const largeEngine = new Map(play.output);
 largeEngine.set(engine, Buffer.alloc(10 * 1048576));
 assert(precacheList(largeEngine).includes(engine), 'a production-sized Play engine is installed for offline use');
 largeEngine.set(engine, Buffer.alloc(16 * 1048576 + 1));
 assert(!precacheList(largeEngine).includes(engine), 'the Play engine has a bounded precache budget');
 const playFolder = path.join(tmp, 'play-release'), playSite = path.join(playFolder, 'site');
 write(playFolder, 'headers.json', JSON.stringify({'Content-Security-Policy': "script-src 'self' 'wasm-unsafe-eval'"}));
 function verifyPlay({omit, uncache, broken} = {}) {
  const output = new Map(play.output);
  if (omit) output.delete(omit);
  if (broken) output.set('src/web/host.js', Buffer.from("fetch('assets/missing.json');"));
  const precache = play.precache.filter(file => file !== omit && file !== uncache);
  output.set('sw.js', Buffer.from(stampWorker(rustFixture['sw.js'].toString(), play.id, output, precache)));
  fs.rmSync(playSite, {recursive: true, force: true});
  const files = [];
  for (const [file, data] of output) {
   write(playSite, file, data);
   files.push({path: file, bytes: data.length, sha256: crypto.createHash('sha256').update(data).digest('hex')});
  }
  write(playFolder, 'manifest.json', JSON.stringify({kind: 'play', id: play.id, files}));
  return spawnSync(process.execPath, [path.join(repo, 'scripts/verify-release.mjs'), playFolder], {encoding: 'utf8'});
 }
 result = verifyPlay();
 assert.equal(result.status, 0, result.stderr);
 for (const file of [engine, hostData, codec]) {
  for (const change of [{omit: file}, {uncache: file}]) {
   result = verifyPlay(change);
   assert.notEqual(result.status, 0, 'Play requires ' + file + ' in the package and precache');
   assert(result.stderr.includes(file), result.stderr);
  }
 }
 result = verifyPlay({broken: true});
 assert.notEqual(result.status, 0, 'Play checks every runtime dependency');
 assert.match(result.stderr, /assets\/missing\.json/);
 console.log('PASS Play and desktop select stable inputs, and Play verifies its audio assets, offline cache, and runtime dependencies');
}finally{fs.rmSync(tmp,{recursive:true,force:true});}
