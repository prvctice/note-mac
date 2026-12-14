// Share availability and outcomes (note-share.js); scene-load failure wording and its event (scene-notice.js);
// both loaded before main.js, in the release allowlist, and wired to their callers.
const assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm'),{runPageScript}=require('./lib/page-script.cjs');
const {createSceneNotice}=require('../src/ui/scene-notice.js'); // src/ui/scene-notice.ts, made for each stand-in page
(async()=>{
const events=[];
const context=vm.createContext({File,CustomEvent:class{constructor(type,init){this.type=type;this.detail=init.detail;}},dispatchEvent:e=>events.push(e)});
const {NoteShare} = require('./lib/audio-record.cjs').run(['src/record/note-share.js'],context);
context.NoteSceneNotice=createSceneNotice(context);
const Share=NoteShare,Notice=context.NoteSceneNotice;

// Type: the media's own type without codecs, else the container extension decides.
assert.equal(Share.typeFor({media:{type:'video/mp4;codecs=avc1.42E01E,mp4a.40.2'},containerExt:'.mp4',mode:'video'}),'video/mp4');
assert.equal(Share.typeFor({media:null,containerExt:'.m4a',mode:'audio'}),'audio/mp4');
assert.equal(Share.typeFor({containerExt:'.mp4',mode:'video'}),'video/mp4');
assert.equal(Share.typeFor({containerExt:'.webm',mode:'video'}),'video/webm');
assert.equal(Share.typeFor({containerExt:'.webm',mode:'audio'}),'audio/webm');

// Availability: only with share + canShare that accepts a file of this type. No API, no button.
const film={id:1,mode:'video',containerExt:'.mp4',media:null},probes=[];
const phone={share:async()=>{},canShare:data=>{probes.push(data.files[0]);return data.files.length===1&&['video/mp4','audio/mp4'].includes(data.files[0].type);}};
assert.equal(Share.canShareTake(phone,film,'Blue hour.mp4'),true);
assert.equal(probes[0].name,'Blue hour.mp4');assert.equal(probes[0].type,'video/mp4');assert.equal(probes[0].size,0);
assert.equal(Share.canShareTake(phone,{mode:'video',containerExt:'.webm'}),false,'a type the sheet refuses is not offered');
assert.equal(Share.canShareTake({share:async()=>{}},film),false,'Level 1 share (no canShare) cannot send files');
assert.equal(Share.canShareTake({canShare:()=>true},film),false,'canShare without share');
assert.equal(Share.canShareTake({},film),false);assert.equal(Share.canShareTake(undefined,film),false);
assert.equal(Share.canShareTake({share(){},canShare(){throw new TypeError('no files');}},film),false,'a throwing canShare hides it');

// Outcomes: cancel is silent, a stale tap keeps the file for the next one, the rest fail plainly.
const named=name=>Object.assign(new Error(name),{name});
assert.equal(Share.outcome(null),'shared');assert.equal(Share.outcome(named('AbortError')),'cancelled');
assert.equal(Share.outcome(named('NotAllowedError')),'again');assert.equal(Share.outcome(named('DataError')),'failed');
function ui(){const attrs={};return {control:{disabled:false},status:{textContent:''},row:{getAttribute:k=>attrs[k],setAttribute:(k,v)=>{attrs[k]=v;}}};}
async function run(take,shareImpl,content=async()=>({media:new Blob(['x'],{type:'video/mp4'})})){
 const shared=[],u=ui();const nav={share:async data=>{shared.push(data);return shareImpl(data);}};
 const result=await Share.shareTake(nav,take,{...u,name:'Blue hour.mp4',content});return {result,shared,...u};
}
let r=await run({...film},()=>{});
assert.equal(r.result,'shared');assert.equal(r.status.textContent,'');assert.equal(r.control.disabled,false);assert.equal(r.row.getAttribute('aria-busy'),'false');
assert.equal(r.shared[0].files[0].name,'Blue hour.mp4');assert.equal(r.shared[0].files[0].type,'video/mp4');assert.equal(r.shared[0].files[0].size,1);
assert.deepEqual(Object.keys(r.shared[0]),['files'],'files only: no title or text rides along');
r=await run({...film},()=>{throw named('AbortError');});assert.equal(r.result,'cancelled');assert.equal(r.status.textContent,'');
const stale={...film};r=await run(stale,()=>{throw named('NotAllowedError');});
assert.equal(r.result,'again');assert.equal(r.status.textContent,Share.messages.again);assert.ok(stale.shareFile);
let reads=0;r=await run(stale,()=>{},async()=>{reads++;return {media:new Blob([])};});
assert.equal(r.result,'shared');assert.equal(reads,0,'the second tap shares the prepared file at once');assert.equal(stale.shareFile,null);
r=await run({...film},()=>{throw named('DataError');});assert.equal(r.result,'failed');assert.equal(r.status.textContent,Share.messages.failed);
r=await run({...film},()=>{},async()=>{throw new Error('This recording is no longer in browser storage.');});
assert.equal(r.result,'failed');assert.equal(r.status.textContent,'This recording is no longer in browser storage.');assert.equal(r.shared.length,0);
const busy=ui();busy.row.setAttribute('aria-busy','true');
assert.equal(await Share.shareTake({share:()=>assert.fail('busy row')},{...film},{...busy,name:'x',content:async()=>({})}),'busy');

// Scene failures: offline (or unreachable) asks for a connection; anything else suggests another scene.
assert.equal(Notice.message({online:false}),'This scene needs a connection the first time.');
assert.equal(Notice.message({online:true,reachable:false}),Notice.OFFLINE,'onLine can be true with no route out');
assert.equal(Notice.message({online:true,reachable:true}),'This scene could not load. Try another.');
assert.equal(Notice.message(),Notice.FAILED);
// A tab older than the served release: Reload, not "try another". Offline still wins (a reload would not help).
assert.equal(Notice.message({online:true,reachable:true,stale:true}),'NOTE has been updated. Reload to open this scene.');
assert.equal(Notice.message({online:false,stale:true}),Notice.OFFLINE);assert.equal(Notice.message({online:true,reachable:true,stale:false}),Notice.FAILED);
for(const text of [Notice.OFFLINE,Notice.FAILED,Notice.STALE])assert.ok(/^[A-Z][^A-Z]*\.(?: [A-Z][^A-Z]*\.)?$/.test(text.replace(/^NOTE /,'Note '))&&!/[’']/.test(text),'sentence case, plain: '+text);
assert.equal(await Notice.reachable(async()=>({ok:true}),'/'),true);assert.equal(await Notice.reachable(async()=>{throw new TypeError('Failed to fetch');},'/'),false);
// failed(): network probe bypasses the worker cache; offline skips it; the event names the scene(s).
const requests=[];context.location={href:'https://example.test/note/?mute=1'};
context.navigator={onLine:true};context.fetch=async(url,init)=>{requests.push([url,init]);throw new TypeError('Failed to fetch');};
assert.equal(await Notice.failed('aquarium',new TypeError('Failed to fetch dynamically imported module')),Notice.OFFLINE);
assert.equal(JSON.stringify(requests[0]),JSON.stringify(['https://example.test/note/?mute=1',{method:'HEAD',cache:'no-store'}]));
assert.equal(events[0].type,'note-scene-notice');assert.deepEqual([...events[0].detail.scenes],['aquarium']);assert.equal(events[0].detail.text,Notice.OFFLINE);
context.fetch=async()=>({ok:true});assert.equal(await Notice.failed(['passage','overflow'],new Error('boom')),Notice.FAILED);assert.deepEqual([...events[1].detail.scenes],['passage','overflow']);
context.navigator={onLine:false};context.fetch=()=>assert.fail('no probe when the browser knows it is offline');assert.equal(await Notice.failed('signal'),Notice.OFFLINE);
// Staleness: the worker's note-stale, or the live index naming another release than this page's. Unbuilt pages never are.
const A='aaaaaaaaaaaaaaaa',B='bbbbbbbbbbbbbbbb',index=id=>async()=>({ok:true,text:async()=>'<script data-note-script src="src/core/startup.js?v='+id+'"></script>'});
assert.equal(await Notice.served(index(B),'/'),B);assert.equal(await Notice.served(async()=>{throw new TypeError('x');},'/'),'');
assert.equal(await Notice.stale(index(B),'/',A,false),true,'live index names another release');
assert.equal(await Notice.stale(index(A),'/',A,false),false,'same release: a real failure');
assert.equal(await Notice.stale(index(A),'/',A,true),true,'the worker reported it');
assert.equal(await Notice.stale(index(B),'/','',true),false,'unbuilt copy');
// failed() in a built page: the stale line, flagged so the shell can make Reload a word to press.
const page=vm.createContext({CustomEvent:context.CustomEvent,dispatchEvent:e=>events.push(e),
 navigator:{onLine:true,serviceWorker:{listeners:[],addEventListener(t,f){this.listeners.push([t,f]);}}},location:{href:'https://example.test/note/'},fetch:index(B)});
page.NoteSceneNotice=createSceneNotice(page,'https://example.test/note/src/ui/scene-notice.js?v='+A);
assert.equal(await page.NoteSceneNotice.failed('aquarium',new TypeError('Failed to fetch dynamically imported module')),Notice.STALE);
assert.equal(events.at(-1).detail.stale,true);assert.equal(events.at(-1).detail.text,Notice.STALE);
page.fetch=index(A);assert.equal(await page.NoteSceneNotice.failed('aquarium',new Error('missing')),Notice.FAILED,'same release, no report: generic line');
page.navigator.serviceWorker.listeners.find(([t])=>t==='message')[1]({data:{type:'note-stale'}});
assert.equal(await page.NoteSceneNotice.failed('aquarium'),Notice.STALE,'the worker\'s note-stale message marks the page stale');
// Reload asks the served release's waiting worker to take over (startup.js's activation message), then reloads.
let reloaded=0;const posted=[];page.location.reload=()=>reloaded++;
page.fetch=index(B);await page.NoteSceneNotice.failed('aquarium');
page.navigator.serviceWorker.getRegistration=async()=>({waiting:{postMessage:m=>posted.push(m)}});
page.NoteSceneNotice.reload();await new Promise(r=>setTimeout(r,20));
// The waiting worker takes over (controllerchange); the 1.5 s fallback timer would reload too, but only once.
for(const [t,f] of page.navigator.serviceWorker.listeners)if(t==='controllerchange')f();
assert.equal(JSON.stringify(posted),JSON.stringify([{type:'note-activate',release:B}]));assert.equal(reloaded,1,'reloads once');

// Wiring: loaded before main.js (src/app.ts's order), in the release, called from the scene registry's load-failure hook, and shown by the scene shell.
const app=fs.readFileSync('src/app.ts','utf8'),main=fs.readFileSync('src/core/main.js','utf8'),shell=fs.readFileSync('src/ui/scene-shell.js','utf8') /* emitted from scene-shell.ts by the build */,build=fs.readFileSync('scripts/build-release.mjs','utf8');
for(const file of ['src/record/note-share.js','src/ui/scene-notice.js']){
 const at=f=>app.indexOf("'./"+f.replace(/^src\//,'')+"';"); // the specifier, as a side-effect or a named import
 assert.ok(at(file)>0&&at(file)<at('src/core/main.js'),file+' loads before src/core/main.js (src/app.ts)');
 assert.ok(build.includes("'"+file+"'"),file+' is in the release allowlist');
}
// Scene load failures reach the notice through the scene table's one registry hook (src/core/scenes.ts): a module
// scene whose import fails reports once, with its grounds (tests/scene-registry.cjs covers the hook itself).
{
 const failed=[],table=require('./lib/scene-table.cjs')({settings:{ground:'signal'},notice:{failed:(grounds,error)=>failed.push([grounds,error.message])},
  importScene:()=>Promise.reject(new TypeError('Failed to fetch dynamically imported module'))});
 table.mount();table.sync();await new Promise(r=>setTimeout(r,5));table.sync();await new Promise(r=>setTimeout(r,5));
 assert.deepEqual(failed,[[['signal'],'Failed to fetch dynamically imported module']],'the registry hook calls the notice once');
}
const skate=fs.readFileSync('scenes/walk/skate-scene.ts','utf8');
assert.ok(!skate.includes('NoteSceneNotice')&&!skate.includes('NoteRecovery')&&/return \{ready,/.test(skate),'the Dance Floor\'s walk renderer reports through its ready promise, not its own overlay');
const exporters=fs.readFileSync('src/record/note-export.ts','utf8');
// (The take row offering the registry's Share, in the page's navigator, is a behaviour check in tests/note-export.cjs.)
assert.ok(exporters.includes("kind:'share',label:()=>'Share'")&&exporters.includes('canShareTake(env.navigator,take,'),'Share is in the export registry');
assert.ok(shell.includes("'note-scene-notice'")&&shell.includes('howtoLine.textContent = detail.text'),'scene shell shows the notice on the how-to line');
assert.ok(/detail\.stale \? detail\.text\.indexOf\('Reload'\)/.test(shell)&&shell.includes('NoteSceneNotice.reload()'),'a stale notice makes Reload a word that reloads');
console.log('PASS share and scene notice: share availability, outcomes and file naming; offline/failed/stale wording, probe, staleness, reload and event; wiring');
})().catch(error=>{console.error(error);process.exit(1);});
