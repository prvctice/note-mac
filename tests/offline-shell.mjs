// Installable app + offline shell: the worker's precache rule, its unbuilt defaults, and the entry page's device tags.
import fs from 'node:fs';import path from 'node:path';import assert from 'node:assert/strict';import {fileURLToPath} from 'node:url';
import crypto from 'node:crypto';import vm from 'node:vm';
import {precacheList,PRECACHE_ENTRIES,stampWorker,bootModules,stampVersions,scanReferences} from '../scripts/build-release.mjs';
const repo=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..'),read=f=>fs.readFileSync(path.join(repo,f),'utf8');

// Precache: shell files, the entry's static graph and the opening scene's module graph; never media, other scenes, or
// anything over the limit. The page is the real index.html (its one module tag, src/app.js, imports the instrument).
const out=new Map(Object.entries({
 'index.html':read('index.html'),'src/rust-app.js':"await import('./app.js');",'assets/wasm/note_core.wasm':'wasm','src/app.js':"import './core/main.js';",'src/core/main.js':"import {r} from './release.js';import('../../scenes/aquarium/app-scene.js')",'src/core/release.js':'','styles/kit.css':'a{}','sw.js':'','scenes/ink/ink-shapes.js':'x',
 'manifest.webmanifest':'{}','assets/icons/icon-192.png':'png','assets/scenes/pool.jpg':'jpg','assets/note-logo.svg':'<svg/>','media/test-signal.flac':'flac',
 [PRECACHE_ENTRIES[0]]:"import {a} from './a.js';const t=new URL('./t.png',import.meta.url);",'scenes/constellation/a.js':"export const a=import('./late.js');",
 'scenes/constellation/late.js':'','scenes/constellation/t.png':'png','scenes/constellation/study.html':'<p>',
 [PRECACHE_ENTRIES[1]]:"const v=new URL('./big.json',import.meta.url);",'scenes/shared-pool/big.json':'x'.repeat(1e6+1),
 'scenes/aquarium/app-scene.js':'','scenes/signal/assets/a.mp4':'mp4',
 // Galaxy is imported by main.js (the shell), with its simple Pool view's toys.
 'scenes/galaxy/app-scene.js':"import('./pool-ducks.js')",'scenes/galaxy/pool-ducks.js':''
}).map(([k,v])=>[k,Buffer.from(v)]));
const list=precacheList(out,1e6);
assert.deepEqual(list,['assets/icons/icon-192.png','assets/note-logo.svg','assets/scenes/pool.jpg','assets/wasm/note_core.wasm','index.html','manifest.webmanifest','scenes/constellation/a.js',
 'scenes/constellation/app-scene.js','scenes/constellation/late.js','scenes/constellation/t.png','scenes/galaxy/app-scene.js','scenes/galaxy/pool-ducks.js',
 'scenes/shared-pool/scene.js','src/app.js','src/core/main.js','src/core/release.js','src/rust-app.js','styles/kit.css']);
// The real page: everything index.html's module tag reaches by static import (the emitted modules, stamped as the
// builder stamps them) is precached, the entry first of all, so a reload after the first visit boots offline.
const real=new Map(),walk=[...read('index.html').matchAll(/<script\b[^>]*\btype="module"[^>]*\bsrc="([^"?]+)/g)].map(m=>m[1]);
assert.deepEqual(walk,['src/rust-app.js'],'index.html loads one Rust module entry');
real.set('index.html',Buffer.from(stampVersions(read('index.html'),'0123456789abcdef')));
while(walk.length){const f=walk.shift();if(real.has(f))continue;const t=stampVersions(read(f),'0123456789abcdef');real.set(f,Buffer.from(t));
 for(const ref of scanReferences(f,t)){
  if(ref.kind==='import'||(f==='src/rust-app.js'&&ref.kind==='dynamic'&&ref.spec.split('?')[0]==='./app.js'))walk.push(path.posix.normalize(path.posix.join(path.posix.dirname(f),ref.spec.split('?')[0])));
 }}
const boot=bootModules(real),realList=precacheList(real);
assert(boot.includes('src/app.js')&&boot.includes('src/core/main.js')&&boot.includes('src/core/release.js'),'the boot graph holds the entry, the instrument and its core');
for(const f of boot)assert(realList.includes(f),'precached boot module '+f);

// Unbuilt worker: placeholders intact, so it runs as the network-first dev worker and precaches nothing.
const sw=read('sw.js');
assert(sw.includes("const RELEASE='__NOTE_RELEASE__',PRECACHE=[/*__NOTE_PRECACHE__*/]"),'sw.js keeps the builder placeholders');
assert(/request\.headers\.has\('range'\)/.test(sw)&&/api\|__checks/.test(sw),'range requests and api/ are never cached');
// Registration lives in an external script (no new inline-script CSP hash) and is gated on a versioned URL or ?sw=1.
const startup=read('src/core/startup.js');
assert(startup.includes("const worker = 'sw.js'")&&startup.includes("choice !== '1'"),'startup.js registers sw.js only for releases or ?sw=1');

const html=read('index.html'),manifest=JSON.parse(read('manifest.webmanifest'));
for(const tag of ['viewport-fit=cover','rel="manifest" href="manifest.webmanifest"','rel="apple-touch-icon" href="assets/icons/apple-touch-icon.png"','apple-mobile-web-app-status-bar-style" content="black-translucent"'])assert(html.includes(tag),'index.html has '+tag);
for(const icon of manifest.icons)assert(fs.existsSync(path.join(repo,icon.src)),'manifest icon exists: '+icon.src);
assert(manifest.icons.some(i=>i.purpose==='maskable')&&manifest.start_url==='./'&&manifest.scope==='./','maskable icon, relative start and scope');
const casing=/--note-casing:\s*(#[0-9a-f]{6})/i.exec(read('styles/instrument-tokens.css'))[1];
assert.equal(manifest.background_color,casing);assert.equal(manifest.theme_color,casing);
console.log('PASS offline shell: precache rule ('+list.length+' of '+out.size+' fixture files; the real entry\'s '+boot.length+' boot modules all precached), unbuilt worker defaults, registration gate, manifest and device tags');

// Two releases through the real sw.js in a simulated browser: a page only ever receives its own release's versioned files.
const SCOPE='https://note.test/note/',A='aaaaaaaaaaaaaaaa',B='bbbbbbbbbbbbbbbb';
const integrity=b=>'sha256-'+crypto.createHash('sha256').update(b).digest('base64');
class BasicResponse extends Response{get type(){return 'basic';}clone(){return Object.setPrototypeOf(super.clone(),BasicResponse.prototype);}}
const release=(id,extra={})=>new Map(Object.entries({'index.html':`<p>${id} page</p>`,'main.js':`${id} main`,'scene.js':`${id} scene`,'late.js':`${id} late`,'other.js':`${id} other`,'assets/logo.png':`${id} logo`,'assets/wasm/core.wasm':`${id} core`,'assets/wasm/later.wasm':`${id} later`,...extra}).map(([k,v])=>[k,Buffer.from(v)]));
const browser={server:new Map(),online:true,caches:new Map(),windows:[],fetched:[],posted:[]};
const fetchFake=async input=>{
 const url=new URL(input.url),file=url.pathname.slice(new URL(SCOPE).pathname.length)||'index.html';browser.fetched.push(file+url.search);
 if(!browser.online)throw TypeError('offline');
 const body=browser.server.get(file);if(!body)return new BasicResponse('missing',{status:404});
 if(input.integrity&&integrity(body)!==input.integrity)throw TypeError('integrity mismatch: '+file+url.search);
 return new BasicResponse(body,{status:200});
};
const cachesFake={
 async open(name){if(!browser.caches.has(name))browser.caches.set(name,new Map());const m=browser.caches.get(name),k=r=>typeof r==='string'?r:r.url;
  return {async put(r,res){m.set(k(r),Buffer.from(await res.arrayBuffer()));},async match(r){const b=m.get(k(r));return b&&new BasicResponse(b,{status:200});}};},
 async has(name){return browser.caches.has(name);},async keys(){return [...browser.caches.keys()];},async delete(name){return browser.caches.delete(name);}
};
function startWorker(id,output,precache){
 const on={},w={skipped:false,claimed:false};
 const self={registration:{scope:SCOPE},addEventListener:(type,f)=>on[type]=f,skipWaiting:async()=>{w.skipped=true;},
  clients:{matchAll:async()=>{const list=browser.windows.map(c=>({id:c}));browser.afterMatch?.();return list;},claim:async()=>{w.claimed=true;},
   get:async id=>browser.windows.includes(id)?{id,postMessage:m=>browser.posted.push([id,m])}:undefined}};
 vm.runInNewContext(stampWorker(read('sw.js'),id,output,precache),{self,caches:cachesFake,fetch:fetchFake,Request,Response:BasicResponse,URL,Error,TypeError,Promise,JSON,setTimeout:f=>setImmediate(f)});
 const run=async(type,event)=>{const waits=[];on[type]({...event,waitUntil:p=>waits.push(p)});await Promise.all(waits);};
 w.install=()=>run('install',{});w.activate=()=>run('activate',{});
 w.message=(data,source)=>run('message',{data,source:{id:source}});
 // What a page gets for a URL: the worker's response, or the network when the worker does not respond.
 w.respond=async(path,mode='cors',clientId=browser.windows[0])=>{
  const request={url:new URL(path,SCOPE).href,method:'GET',headers:new Headers(),mode,destination:mode==='navigate'?'document':'script',cache:'default'};
  let answer;const waits=[];on.fetch({request,clientId,respondWith:p=>answer=p,waitUntil:p=>waits.push(p)});
  const res=await(answer||fetchFake(request));await Promise.all(waits);return res;
 };
 w.get=async(path,mode)=>{try{const res=await w.respond(path,mode);return res.type==='error'?'ERROR':res.status===409?'STALE':(await res.text());}catch(_){return 'ERROR';}};
 return w;
}
const playData = 'src/web/host-data.json';
const outA=release(A,{[playData]: A+' instruments'}),outB=release(B,{[playData]: B+' instruments','next.js':`${B} next`});
const shell=['index.html','main.js','scene.js','assets/logo.png','assets/wasm/core.wasm',playData];
browser.server=outA;
const wA=startWorker(A,outA,shell);await wA.install();await wA.activate();browser.windows=['a1'];
assert.equal(wA.claimed,false,'a release worker never claims open pages');
assert.equal(await wA.get('main.js?v='+A),A+' main');assert.equal(await wA.get('late.js?v='+A),A+' late','fetched once, cached under its version');
browser.online=false;
assert.equal(await wA.get('./','navigate'),`<p>${A} page</p>`,'offline boot: cached entry page');
for(const f of ['main.js','scene.js','late.js'])assert.equal(await wA.get(f+'?v='+A),A+' '+f.split('.')[0],'offline boot: '+f);
assert.equal(await wA.get('assets/wasm/core.wasm?v='+A),A+' core','Rust core boots offline from the versioned precache');
assert.equal(await wA.get(playData+'?v='+A),A+' instruments','first offline boot reads the instrument catalog at the versioned URL requested by the Play host');
browser.online=true;
assert([...browser.caches.get('note-shell-'+A).keys()].every(k=>!/\.js$/.test(k)),'script cache keys keep their ?v= query');

// Deploy B: same paths, new bytes. B installs beside A and waits; A's page keeps getting A or nothing, never B.
browser.server=outB;
const wB=startWorker(B,outB,shell);await wB.install();
assert.equal(wB.skipped,false,'a new release does not skip waiting on install');
assert(browser.caches.has('note-shell-'+A)&&browser.caches.has('note-shell-'+B),'installing B keeps A\'s cache');
assert.equal(await wA.get('main.js?v='+A),A+' main');assert.equal(await wA.get('late.js?v='+A),A+' late');
browser.online=false;assert.equal(await wA.get('other.js?v='+A),'ERROR','offline, an uncached file is a plain network failure, not stale');browser.online=true;
assert.equal(browser.posted.length,0,'no stale signal for a network failure');
// An uncached file already replaced on the server fails integrity instead of arriving as B, and the page is told it is stale.
const stale=await wA.respond('other.js?v='+A);
assert.equal(stale.status,409);assert.equal(stale.headers.get('X-Note-Stale'),'1');assert(!(await stale.text()).includes(B),'the stale answer carries none of B');
assert.equal(JSON.stringify(browser.posted),JSON.stringify([['a1',{type:'note-stale'}]]),'the worker tells the page (scene-notice.js) it is stale');
assert(!browser.caches.get('note-shell-'+A).has(SCOPE+'other.js?v='+A),'the refused file is not cached');
const staleWasm=await wA.respond('assets/wasm/later.wasm?v='+A);
assert.equal(staleWasm.status,409,'replaced WASM is rejected by integrity like a replaced script');
assert.equal(staleWasm.headers.get('X-Note-Stale'),'1');
assert(!browser.caches.get('note-shell-'+A).has(SCOPE+'assets/wasm/later.wasm?v='+A),'WASM from a later release never enters the old cache');
// A fresh page loads B's HTML through A's worker; its versioned files come from B's cache (even offline) or the network.
browser.windows=['a1','b1'];
assert.equal(await wA.get('./','navigate'),`<p>${B} page</p>`);
browser.online=false;assert.equal(await wA.get('main.js?v='+B),B+' main','B page under A worker: B\'s cache');browser.online=true;
browser.online=false;
assert.equal(await wA.get('assets/wasm/core.wasm?v='+A),A+' core','old page keeps its own Rust core after deployment');
assert.equal(await wA.get('assets/wasm/core.wasm?v='+B),B+' core','new page under old worker gets the new Rust core offline');
assert.equal(await wA.get(playData+'?v='+B),B+' instruments','new page under old worker gets its own instrument catalog offline');
browser.online=true;
assert.equal(await wA.get('next.js?v='+B),B+' next','B page under A worker: B file from the network');
assert(!browser.caches.get('note-shell-'+A).has(SCOPE+'next.js?v='+B),'another release\'s file is never written to this release\'s cache');
// Activation: only a fresh page of B that is the only page open may hand B the controls.
await wB.message({type:'note-activate',release:A},'a1');assert.equal(wB.skipped,false,'an old page cannot activate the new worker');
await wB.message({type:'note-activate',release:B},'b1');assert.equal(wB.skipped,false,'not while a page of A is still open');
browser.windows=['b1'];
await wB.message({type:'note-activate',release:A},'b1');assert.equal(wB.skipped,false,'release must match');
// The old tab is still listed for a moment after closing; the worker looks again before declining.
browser.windows=['a1','b1'];browser.afterMatch=()=>{browser.windows=['b1'];browser.afterMatch=null;};
await wB.message({type:'note-activate',release:B},'b1');assert.equal(wB.skipped,true,'B takes over once its page is alone');
await wB.activate();
assert.deepEqual([...browser.caches.keys()],['note-shell-'+B],'A\'s cache goes only when B activates');
browser.online=false;
assert.equal(await wB.get('./','navigate'),`<p>${B} page</p>`);assert.equal(await wB.get('main.js?v='+B),B+' main');assert.equal(await wB.get('main.js?v='+A),'ERROR');
assert.equal(await wB.get('assets/wasm/core.wasm?v='+B),B+' core');assert.equal(await wB.get('assets/wasm/core.wasm?v='+A),'ERROR');
console.log('PASS two releases: versioned entries keep ?v=, no cross-release script or WASM, stale page told (409 + note-stale), waiting until the old pages close, old cache removed on activate, offline boot');
