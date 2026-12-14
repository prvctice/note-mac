// Setup policy differential: the original emitted implementation is independent.
// No DOM, audio device, renderer or persisted user state is involved.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createSetups as reference} from './reference/setup.mjs';
import {createRustSetupBackend,readRustSetupCore} from '../src/record/rust-setup.js';
const module=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(module),[]);
const core=new WebAssembly.Instance(module).exports,backend=createRustSetupBackend(core),actual=backend.create;
const facade=await import('../src/record/setup.js?setup-differential-startup');
assert.throws(()=>facade.createSetups({}),/not initialized/);assert.throws(()=>facade.setupsBackend(),/not initialized/);
assert.throws(()=>facade.installRustSetups({create:reference}),/required/);
assert.throws(()=>readRustSetupCore({}),/missing/);
assert.throws(()=>readRustSetupCore({...core,note_setup_version:()=>9}),/unsupported/);
facade.installRustSetups(backend);assert.equal(facade.setupsBackend(),'rust');
let comparisons=0;
const clone=value=>JSON.parse(JSON.stringify(value));
const deferred=()=>{let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject};};
function rig(factory,options={}) {
  const r={log:[],hooks:new Map(),names:new WeakMap(),next:0,adoptions:0,selection:[],pending:[],tracks:options.tracks??['glass',null,'organ'],loop:options.loop??null,
    muted:options.muted??false,hardMuted:options.hardMuted??false,recording:options.recording??false,clicking:false,saves:0,mixers:0,selected:[],sound:[],error:{sentinel:'host failure'}};
  const name=value=>{
    if(value&&(['object','function'].includes(typeof value))){let label=r.names.get(value);if(!label){label='value'+(++r.next);r.names.set(value,label);}return '@'+label;}
    if(typeof value==='number'&&!Number.isFinite(value))return String(value);if(Object.is(value,-0))return '-0';if(typeof value==='bigint')return value+'n';if(typeof value==='symbol')return String(value);return value;
  };
  r.name=name;
  r.emit=(key,...values)=>{r.log.push([key,...values.map(name)]);return r.hooks.get(key)?.(...values);};
  r.watch=(label,target)=>{
    const proxy=new Proxy(target,{get(object,key,receiver){r.emit('get:'+label+'.'+String(key));return Reflect.get(object,key,receiver);},set(object,key,value,receiver){r.emit('set:'+label+'.'+String(key),value);return Reflect.set(object,key,value,receiver);}});
    r.names.set(proxy,label);return proxy;
  };
  const methods=(label,functions,extras={})=>{
    let receiver;const target={...extras};
    for(const [key,fn]of Object.entries(functions))target[key]=function(...values){assert.equal(this,receiver,label+'.'+key+' receiver');r.emit('call:'+label+'.'+key,...values);return fn(...values);};
    receiver=r.watch(label,target);r[label+'Raw']=target;return receiver;
  };
  r.rawSettings={instrument:'rhodes',metronomeOn:false,bpm:100,extra:{key:'retained',numbers:[1,null,3]}};
  r.settings=r.watch('settings0',r.rawSettings);
  r.looper=methods('looper',{
    load(value,message){r.loop=value;if(value?.instruments)r.tracks=[...value.instruments];r.loopMessage=message;},
    snapshot:()=>r.loop,clear(){r.loop=null;},instrument:track=>r.tracks[track],setInstrument(track,value){r.tracks[track]=value;},
  },{tracks:Object.hasOwn(options,'count')?options.count:r.tracks.length});
  r.click=methods('click',{stop(){r.clicking=false;},start(){r.clicking=true;},sync(){},showTempo(){}});
  r.instruments=methods('instruments',{
    keepTrackInstruments(outgoing){for(let i=1;i<r.tracks.length;i++)if(r.tracks[i]==null)r.tracks[i]=outgoing;},
    armedInstrument:()=>r.tracks[0],
    select(id){r.selected.push(id);if(r.selectResult)return r.selectResult(id);return Promise.resolve(!options.failing?.includes(id));},
  });
  r.host=methods('host',{
    settings:()=>r.settings,muted:()=>r.muted,hardMuted:()=>r.hardMuted,recording:()=>r.recording,
    looper:()=>options.noLooper?null:r.looper,
    releaseAll(){},
    adopt(saved){r.rawSettings=clone(saved);r.rawSettings.metronomeOn=false;r.settings=r.watch('settings'+(++r.adoptions),r.rawSettings);return r.settings;},
    setMuted(value){r.muted=value;},save(){r.saves++;r.saved=clone(r.settings);},applyGround(){},buildKeyboard(){},applyKeyboardMin(){},
    applySound(){r.sound.push(r.rawSettings.instrument);},publishMixer(){r.mixers++;},refreshControls(){},
  },{click:r.click,instruments:r.instruments});
  r.setup=(values={})=>{
    const input={version:1,muted:false,settings:r.watch('savedSettings',{instrument:'organ',metronomeOn:true,bpm:128,unknown:{nested:['a','b']}}),
      // A setup saved by an older version also carries its accompaniment: it is ignored (never read).
      accompaniment:r.watch('savedAccompaniment',{id:'imported',playing:true,score:{events:[[0,1,72,.8]],sourceRoot:0,unknown:'keep'},name:'Imported song'}),loop:null,...values};
    return r.watch('setup',input);
  };
  r.api=factory(r.host);
  r.state=()=>({settings:clone(r.settings),saved:r.saved,tracks:[...r.tracks],loop:clone(r.loop),muted:r.muted,clicking:r.clicking,saves:r.saves,mixers:r.mixers,selected:[...r.selected],sound:[...r.sound],loopMessage:r.loopMessage});
  return r;
}
function failure(error,r){if(error===r.error)return {sameHostError:true};if(error instanceof TypeError||error instanceof RangeError)return {name:error.name};if(error instanceof Error)return {name:error.name,message:error.message};return {thrown:r.name(error)};}
async function execute(factory,scenario,options){
  const r=rig(factory,options);let result,error;
  try{result=await scenario(r);}catch(e){error=failure(e,r);}
  r.hooks.clear();
  try{return {result,error,state:r.state(),log:r.log};}
  finally{r.api.dispose?.();}
}
async function compare(scenario,label,options={}){
  const expected=await execute(reference,scenario,options),received=await execute(actual,scenario,options);
  assert.deepEqual(received,expected,label);assert.equal(core.note_setup_live(0),0,label+' controller cleanup');assert.equal(core.note_setup_live(1),0,label+' operation cleanup');comparisons++;
  return expected;
}
const capture=r=>{const shot=r.api.capture();assert.deepEqual(Object.keys(shot),['version','muted','settings','loop']);
  assert.notEqual(shot.settings,r.settings);assert.equal(shot.loop,r.loop||null);return shot;};
for(const muted of [false,true])for(const noLooper of [false,true])await compare(capture,'capture identity '+[muted,noLooper],{muted,noLooper,loop:noLooper?null:{version:2,layers:[]}});
for(const open of [false,true])for(const failing of [[],['organ'],['piano']])for(const hardMuted of [false,true])for(const looped of [false,true]){
  const options={failing,hardMuted,tracks:['piano',null,'glass']};
  await compare(r=>r.api.apply(r.setup({loop:looped?{version:2,instruments:['piano','glass','organ'],layers:[]}:null}),open),'apply matrix '+JSON.stringify({open,...options,looped}),options);
  await compare(r=>r.api.restore(r.setup({loop:looped?{version:2,instruments:['piano','glass','organ'],layers:[]}:null})),'restore matrix '+JSON.stringify({...options,looped}),options);
}
for(const count of [undefined,null,0,-1,1,2,4,1.5,'4',NaN,Infinity])await compare(r=>r.api.restore(r.setup()),'track count '+String(count),{count,tracks:['glass',null,'organ','waves']});
for(const value of [undefined,null,false,0,NaN,'',{},[],{version:2,settings:{}},{version:'1',settings:{}},{version:1,settings:null}])await compare(r=>r.api.restore(value),'restore validation '+String(value));
await compare(r=>r.api.restore(r.setup()),'recording refusal',{recording:true});
for(const result of [undefined,null,false,true,0,NaN,'',{},0n,1n,Symbol.for('setup-selection')])await compare(r=>{r.selectResult=()=>Promise.resolve(result);return r.api.apply(r.setup(),true);},'only strict false rejects '+String(result));
for(const value of [undefined,null,false,0,NaN,'',true,1,'yes',{},[],0n,1n])await compare(r=>r.api.apply(r.setup({muted:value,settings:{instrument:'organ',metronomeOn:value}}),true),'truthiness '+String(value));
for(const open of [undefined,null,0,NaN,'','yes',{},0n,1n])await compare(r=>r.api.apply(r.setup(),open),'open truthiness '+String(open));

// Callback/getter failures must stop at the original boundary and retain the
// thrown identity. The model must not turn a throw into false-triggered rollback.
const ordinary=await compare(r=>r.api.restore(r.setup({loop:{version:2,instruments:['organ',null,'glass'],layers:[]}})),'reference trace for fault injection');
const points=[...new Set(ordinary.log.map(row=>row[0]))].filter(key=>/^(get|call|set):/.test(key));
for(const point of points)await compare(r=>{r.hooks.set(point,()=>{r.hooks.delete(point);throw r.error;});return r.api.restore(r.setup({loop:{version:2,instruments:['organ',null,'glass'],layers:[]}}));},'throw at '+point);

// Captured callees precede argument getters; later calls still reread live
// host members. Reentry uses an independent operation rather than a busy flag.
for(const point of ['get:setup.loop','get:setup.settings','call:host.save','get:savedSettings.metronomeOn','get:instruments.select','call:host.hardMuted'])await compare(r=>{
  r.hooks.set(point,()=>{r.hooks.delete(point);const shot=r.api.capture();r.emit('nested capture',shot.loop);});return r.api.restore(r.setup());
},'synchronous capture reentry '+point);
await compare(r=>{
  const setup=r.setup();let calls=0;const raw=r.hostRaw;
  r.hooks.set('get:setup.settings',()=>{if(++calls===1)raw.adopt=function(){throw Error('Replacement adopt must not be recaptured');};});
  return r.api.apply(setup,true);
},'adopt method captured before saved settings getter');
await compare(r=>{
  const setup=r.setup();let reads=0;
  r.hooks.set('get:setup.loop',()=>{if(++reads===1)r.instrumentsRaw.select=function(){return Promise.resolve(false);};});
  return r.api.apply(setup,true);
},'later selection reads the changed method');
await compare(r=>{
  const setup=r.setup();let reads=0;
  r.hooks.set('get:setup.loop',()=>{if(++reads===2)r.instrumentsRaw.select=function(){throw Error('Select must remain captured while its argument is read');};});
  return r.api.apply(setup,true);
},'selection method captured before its loop argument');

// Preserve opaque metadata and JSON-copy semantics, including UTF-16.
await compare(r=>{
  r.rawSettings.extra={unknown:'\ud800🦆\udfff',finite:NaN,missing:undefined,values:[undefined,-0,Infinity],date:new Date(0)};
  return capture(r);
},'capture JSON and lossless UTF-16 metadata');
for(const special of ['cycle','bigint','toJSON'])await compare(r=>{
  const before=r.rawSettings.extra;
  if(special==='cycle'){const circular={};circular.self=circular;r.rawSettings.extra=circular;}
  else if(special==='bigint')r.rawSettings.extra={value:1n};
  else r.rawSettings.extra={toJSON(){throw r.error;}};
  try{return r.api.capture();}finally{r.rawSettings.extra=before;}
},'capture clone failure '+special);
// A setup saved with an accompaniment (an older version's) opens as any other: the accompaniment is not read, and
// the next capture has none.
{
  const r=rig(actual);await r.api.restore(r.setup());
  assert.equal(r.settings.instrument,'organ','the older setup opened');
  assert(!r.log.some(([key])=>key.startsWith('get:savedAccompaniment')),'its accompaniment is never read');
  assert.equal('accompaniment' in r.api.capture(),false,'a capture has no accompaniment');
  comparisons++;r.api.dispose?.();
}

for(const rejection of [false,true])await compare(async r=>{
  const selection=deferred();r.selectResult=()=>selection.promise;const setup=r.setup(),task=r.api.restore(setup);
  r.emit('returned restore');queueMicrotask(()=>r.emit('caller microtask'));
  selection[rejection?'reject':'resolve'](rejection?r.error:false);
  try{await task;}finally{r.emit('caller after await');}
},'selection Promise ordering '+rejection);
await compare(async r=>{
  r.selectResult=()=>({get then(){r.emit('then getter');return(resolve)=>{r.emit('then invocation');queueMicrotask(()=>{r.emit('then resolution');resolve(true);});};}});
  const task=r.api.apply(r.setup(),true);r.emit('apply returned');queueMicrotask(()=>r.emit('caller microtask'));const value=await task;r.emit('caller completion');return value;
},'thenable assimilation order');
// A restore is one transaction (rust-core #5): a second one while the first applies is refused with a reason, and
// none starts its effects; the first then commits or rolls back alone, and the next restore is admitted. (The frozen
// controller ran both at once, so a rollback could capture the other's half-applied setup.)
for(const resultA of [true,false]) {
  const r=rig(actual),a=deferred();let calls=0;r.selectResult=()=>++calls===1?a.promise:Promise.resolve(true);
  const first=r.api.restore(r.setup({settings:{instrument:'organ',metronomeOn:true}}));
  const firstResult=first.then(()=>({ok:true}),error=>({error:error.message}));
  await new Promise(resolve=>setTimeout(resolve,0));
  const before=r.log.length;
  await assert.rejects(r.api.restore(r.setup({settings:{instrument:'glass',metronomeOn:false}})),/Another setup is still opening/);
  // It read the setup and asked whether a recording runs, and changed nothing.
  assert.deepEqual(r.log.slice(before).filter(([key])=>!key.startsWith('get:')).map(([key])=>key),['call:host.recording'],'the refused restore changed nothing');
  a.resolve(resultA);
  assert.deepEqual(await firstResult,resultA?{ok:true}:{error:'This setup could not open because the piano samples did not load. Your current setup is unchanged; try again.'});
  await r.api.restore(r.setup({settings:{instrument:'glass',metronomeOn:false}}));
  assert.equal(r.settings.instrument,'glass','the next restore is admitted');
  comparisons++;r.api.dispose?.();
}

// Lifecycle is explicit and affects only pending controller continuations.
const unhandled=[];
const onUnhandled=reason=>unhandled.push(reason);
process.on('unhandledRejection',onUnhandled);
try {
for(const point of ['get:host.click','get:instruments.select','get:host.setMuted','get:looper.load']){
  const r=rig(actual),setup=r.setup({loop:{version:2,instruments:['organ',null,'glass'],layers:[]}});
  r.hooks.set(point,()=>{r.hooks.delete(point);r.api.dispose();r.emit('disposed marker');});
  await assert.rejects(r.api.restore(setup),/disposed/);
  assert.equal(r.log.at(-1)[0],'disposed marker',point+' performs no further host callback');
  assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);r.api.dispose();
}
{
  const r=rig(actual),selection=deferred();r.selectResult=()=>selection.promise;
  const pending=r.api.restore(r.setup());assert(core.note_setup_live(1)>=2,'outer restore and pending apply remain owned');
  r.api.dispose();const calls=r.log.length;selection.resolve(true);await assert.rejects(pending,/disposed/);
  assert.equal(r.log.length,calls,'late completion cannot mutate shared state');assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);
  assert.throws(()=>r.api.capture(),/disposed/);await assert.rejects(r.api.apply(r.setup(),true),/disposed/);
}
for(const method of ['apply','restore'])for(const source of ['select'])for(const kind of ['promise','thenable','getter throws','then throws']){
  // These two host results are await sources. A synchronous disposal cannot
  // cancel their work, but must observe eventual rejection without resuming
  // any setup effect. Thenable assimilation is cleanup only, once per source.
  const r=rig(actual),completion=deferred(),cleanup=[];
  const value=kind==='promise'?completion.promise:{get then(){
    cleanup.push('get');if(kind==='getter throws')throw r.error;
    return function(resolve,reject){
      assert.equal(this,value);cleanup.push('call');if(kind==='then throws')throw r.error;
      completion.promise.then(resolve,reject);
    };
  }};
  r.selectResult=()=>{r.api.dispose();r.emit('disposed marker');return value;};
  await assert.rejects(r.api[method](r.setup(),true),/disposed/);
  const calls=r.log.length;
  if(kind==='promise'||kind==='thenable')completion.reject(r.error);
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(r.log.length,calls,source+' disposal cannot resume setup callbacks');
  assert.deepEqual(cleanup,kind==='promise'?[]:kind==='getter throws'?['get']:['get','call'],source+' abandoned await source is observed once');
  assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);
}
{
  const r=rig(actual);let reads=0;
  r.hostRaw.save=function(){assert.equal(this,r.host);r.api.dispose();return {get then(){reads++;throw r.error;}};};
  await assert.rejects(r.api.restore(r.setup()),/disposed/);
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(reads,0,'disposal does not consume unrelated non-awaited host returns');
  assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);
}
// Give Node a host event-loop turn to report unhandled rejections, including
// already-rejected nested operations abandoned before their explicit Await.
await new Promise(resolve=>setImmediate(resolve));
assert.deepEqual(unhandled,[],'disposal observes every abandoned internal Promise');
} finally {process.removeListener('unhandledRejection',onUnhandled);}
{
  const r=rig(actual);for(let i=0;i<100;i++){r.api.capture();assert.equal(core.note_setup_live(1),0);}
  core.memory.grow(1);const snapshot=r.api.capture();assert.equal(snapshot.settings.instrument,'rhodes');r.api.dispose();
}
assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);
console.log(`PASS Rust setups: ${comparisons} exact capture/apply/restore traces plus pending/reentrant disposal and memory growth.`);
