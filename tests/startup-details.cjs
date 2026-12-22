const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
function make(early=false){
 const handlers={},nodes=[];
 class El{constructor(){this.children=[];this.style={};}append(...x){this.children.push(...x);}replaceChildren(){this.children=[];}focus(){}setAttribute(){}}
 class Script extends El{hasAttribute(name){return name==='data-note-script'&&this.owned;}}
 const overlay=new El(),doc={body:early?null:new El(),documentElement:{classList:{remove(){}}},createElement:()=>{const n=new El();nodes.push(n);return n;},querySelectorAll:()=>[{src:'https://prvctice.com/note/main.js?v=123'}],getElementById:()=>overlay,addEventListener:(k,f)=>handlers[k]=f};
 const w={document:doc,navigator:{userAgent:'iPhone Instagram test'},location:{origin:'https://prvctice.com',href:'https://prvctice.com/',reload(){}},HTMLScriptElement:Script,URL,Event:class{},CustomEvent:class{constructor(type,init){this.type=type;this.detail=init&&init.detail;}},setTimeout:()=>1,clearTimeout(){},dispatchEvent(){},addEventListener:(k,f)=>handlers[k]=f};w.window=w;
 vm.createContext(w);vm.runInContext(fs.readFileSync('src/core/startup.js','utf8'),w);
 return{w,doc,nodes,handlers,Script,El,details:()=>nodes.find(n=>n.id==='startup-error-details')?.textContent};
}
let t=make();t.handlers.error({filename:'https://prvctice.com/note/main.js?v=123',message:'WebGL test error',lineno:42,colno:8});assert.match(t.details(),/WebGL test error\nAt: \/note\/main.js:42:8/);assert.match(t.details(),/iPhone Instagram test/);assert(t.w.NoteRecovery.active);
t=make(true);const script=new t.Script();script.src='https://prvctice.com/note/main.js?v=123';script.owned=true;t.handlers.error({target:script});assert.equal(t.details(),undefined);t.doc.body=new t.El();t.handlers.DOMContentLoaded();assert.match(t.details(),/Script could not load: \/note\/main.js/);assert(!t.details().includes('?v='));
t=make();t.handlers.error({filename:'https://other.test/script.js',message:'External error'});assert.equal(t.details(),undefined);assert.equal(t.w.NoteRecovery.active,false);
console.log('PASS runtime details, early script failure, source path sanitization and existing error scope');

for(const src of ['https://connect.facebook.net/en_US/pcm.js','https://prvctice.com/en_US/pcm.js']){
 t=make();const injected=new t.Script();injected.src=src;t.handlers.error({target:injected});
 assert.equal(t.w.NoteRecovery.active,false,'injected script failure must not interrupt NOTE');
 t.handlers.error({filename:src,message:'Injected script failed'});assert.equal(t.w.NoteRecovery.active,false);
 // Ignoring the unrelated failure does not disable genuine error recovery.
 t.handlers.error({filename:'https://prvctice.com/note/main.js',message:'Real app failure',lineno:12});
 assert.equal(t.w.NoteRecovery.active,true);assert.match(t.details(),/Real app failure/);
}
console.log('PASS Instagram pcm.js failures ignored; subsequent NOTE errors still recover');

// Unmarked scripts and failures outside the app must not interrupt startup.
for(const src of ['https://other.test/widget.js','https://prvctice.com/note/optional.js?v=123']){
 t=make();const tag=new t.Script();tag.src=src;t.handlers.error({target:tag});
 assert.equal(t.w.NoteRecovery.active,false,'optional scripts load failure must not interrupt NOTE');
 t.handlers.error({filename:src,message:'Optional script failed'});assert.equal(t.w.NoteRecovery.active,false);
}
t=make();t.handlers.error({filename:'',message:'Script error.',lineno:0,colno:0});assert.equal(t.w.NoteRecovery.active,false);
console.log('PASS optional scripts failures ignored');

// Modules a page script imports (src/core/storage.js, store.js, settings.js) have no tag of their own: an app file under
// src/ (startup.js's folder's parent) opens recovery too, naming itself; a tag without data-note-script (optional.js)
// still never does, nor does anything outside src/ or on another origin. A module tag that fails to load names the
// import the browser answered with an error status (Resource Timing), else the tag.
function app(tags,entries=[]){
 const handlers={},nodes=[];
 class El{constructor(){this.children=[];this.style={};}append(...x){this.children.push(...x);}replaceChildren(){this.children=[];}focus(){}setAttribute(){}}
 class Script extends El{constructor(src,note,type){super();this.src=src;this.note=note;this.type=type||'';}hasAttribute(n){return n==='data-note-script'&&this.note;}}
 const list=tags.map(([src,note,type])=>new Script(src,note,type));
 const doc={body:new El(),currentScript:{src:'https://prvctice.com/note/src/core/startup.js?v=abc'},documentElement:{classList:{remove(){}}},createElement:()=>{const n=new El();nodes.push(n);return n;},
  querySelectorAll:sel=>list.filter(s=>sel==='script[data-note-script]'?s.note:sel==='script:not([data-note-script])'?!s.note:true),getElementById:()=>new El(),addEventListener:(k,f)=>handlers[k]=f};
 const w={document:doc,navigator:{userAgent:'test'},location:{origin:'https://prvctice.com',href:'https://prvctice.com/note/',reload(){}},HTMLScriptElement:Script,URL,Event:class{},CustomEvent:class{constructor(type,init){this.type=type;this.detail=init&&init.detail;}},
  performance:{getEntriesByType:()=>entries},setTimeout:()=>1,clearTimeout(){},dispatchEvent(){},addEventListener:(k,f)=>handlers[k]=f};w.window=w;
 vm.createContext(w);vm.runInContext(fs.readFileSync('src/core/startup.js','utf8'),w);
 return{w,handlers,list,details:()=>nodes.find(n=>n.id==='startup-error-details')?.textContent};
}
// NOTE's inline boot tag makes index.html an owned script. WebKit also names that
// page when it defers a panel resize. Only an actual failure should stop a take.
{
 const filename='tauri://localhost/index.html?desktop=1&strip=1';
 const notice={filename,lineno:0,colno:0,error:null,message:'ResizeObserver loop completed with undelivered notifications.'};
 const page=()=>{const test=app([['',true]]);test.w.location.href=filename;return test;};
 t=page();
 const calls=[];
 t.w.NoteRecovery.instrument={releaseAllNotes(){calls.push('release');},stopRecording(){calls.push('stop');}};
 for(const message of [notice.message,'ResizeObserver loop limit exceeded']){
  t.handlers.error({...notice,message});
  assert.equal(t.w.NoteRecovery.active,false);assert.equal(t.details(),undefined);assert.deepEqual(calls,[]);
 }
 t.handlers.error({...notice,message:'Panel drawing failed'});
 assert(t.w.NoteRecovery.active);assert.deepEqual(calls,['release','stop']);
 for(const extra of [{error:new Error(notice.message)},{lineno:7},{colno:1},{message:'ResizeObserver loop failed'}]){
  t=page();t.handlers.error({...notice,...extra});assert(t.w.NoteRecovery.active,'an exception or unrelated error still opens recovery');
 }
}
console.log('PASS deferred panel resizes preserve held notes and recording while genuine errors still recover');

const TAGS=[['https://prvctice.com/note/src/core/main.js?v=abc',true,'module'],['https://prvctice.com/note/src/core/optional.js?v=abc',false]];
t=app(TAGS);t.handlers.error({filename:'https://prvctice.com/note/src/core/storage.js?v=abc',message:'Storage boom',lineno:3,colno:1});
assert(t.w.NoteRecovery.active,'an imported core module that throws opens recovery');assert.match(t.details(),/Storage boom\nAt: \/note\/src\/core\/storage.js:3:1/);
for(const filename of ['https://prvctice.com/note/src/core/optional.js?v=abc','https://prvctice.com/note/scenes/signal/app-scene.js','https://prvctice.com/en_US/pcm.js','https://other.test/note/src/core/storage.js']){
 t=app(TAGS);t.handlers.error({filename,message:'not ours'});assert.equal(t.w.NoteRecovery.active,false,filename+' does not open recovery');}
t=app(TAGS,[{name:'https://prvctice.com/note/src/core/store.js?v=abc',responseStatus:404},{name:'https://prvctice.com/api/song-import',responseStatus:404}]);
t.handlers.error({target:t.list[0]});assert.match(t.details(),/Script could not load: \/note\/src\/core\/store.js$/m,'a missing import is named');
t=app(TAGS,[]);t.handlers.error({target:t.list[0]});assert.match(t.details(),/Script could not load: \/note\/src\/core\/main.js$/m,'else the tag');
console.log('PASS imported app modules open recovery naming themselves; optional scripts, scenes, other paths and origins do not; a missing import is named');

// A lost WebGL context: always preventDefault (so the browser can restore it); a canvas the app already took off the
// page (a scene it retired and released itself) or one the app recovers by itself (NoteRecovery.graphics, set by
// main.ts: Galaxy's surface, the scene host's canvases) is not an interruption; any other canvas, or a loss before
// main.ts is up, opens recovery.
{
 const lose=target=>{let prevented=false;t.handlers.webglcontextlost({target,preventDefault(){prevented=true;}});return prevented;};
 t=make();assert.ok(lose({isConnected:false}));assert.equal(t.w.NoteRecovery.active,false,'a released, detached canvas is ignored');
 t=make();const surface={isConnected:true},scene={isConnected:true},other={isConnected:true};
 assert.ok(lose(surface));assert.equal(t.w.NoteRecovery.active,true,'before main.ts says otherwise, any loss is recovery');
 t=make();t.w.NoteRecovery.graphics=target=>target===surface||target===scene;
 assert.ok(lose(surface));assert.ok(lose(scene));assert.equal(t.w.NoteRecovery.active,false,'canvases the app recovers itself are left to it');
 assert.equal(t.w.NoteRecovery.recovers(scene),true);assert.equal(t.w.NoteRecovery.recovers(other),false);assert.equal(t.w.NoteRecovery.recovers(null),false);
 assert.ok(lose(other));assert.equal(t.w.NoteRecovery.active,true,'any other canvas is still recovery');
 t=make();t.w.NoteRecovery.graphics=()=>{throw new Error('hook boom');};lose(surface);assert.equal(t.w.NoteRecovery.active,true,'a failing hook falls back to recovery');
}
console.log('PASS lost contexts: released canvases and the app\'s own self-recovering canvases skip recovery; others still open it');
