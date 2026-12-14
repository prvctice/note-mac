// Frozen settings schema against the shared Rust pipeline. Host objects remain
// live: compare key order, nested identity, callback reads and exact thrown values.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import * as reference from './reference/settings.mjs';
import {createRustSettingsBackend,readRustSettingsCore} from '../src/core/rust-settings.js';
import * as facade from '../src/core/settings.js';
const wasm=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(wasm),[]);
const {exports}=new WebAssembly.Instance(wasm),actual=createRustSettingsBackend(exports);
let comparisons=0;
function exact(a,e,label){assert.deepEqual(a,e,label);assert.equal(JSON.stringify(a),JSON.stringify(e),label+' serialized order');comparisons++;}
function attempt(fn){try{return {value:fn()};}catch(error){return {error:error.name};}}
const defaults={world:'cloud',ground:'dark',root:0,scale:'minorPentatonic',scaleMode:'chromatic',instrument:'lofi',attackMs:17,releaseMs:444,brightness:5000,reverb:.2,worlds:{pool:{custom:'pool look',pet:'old',ducks:false}}};
function rig(backend,saved,decorate){
  const r={backend,saved:structuredClone(saved),defaults:structuredClone(defaults),calls:[]};
  r.deps={get defaults(){r.calls.push('defaults');return r.defaults;},migrateScenes(m,s,d){r.calls.push(['scenes',Object.keys(m),s===r.saved,d===r.defaults]);},isGround(g){r.calls.push(['ground',g]);return ['dark','pool','garden'].includes(g);},normalizeMixer(m){r.calls.push(['mixer',m]);return {normalized:m};},applyMinimums(m){r.calls.push(['minimums',m.instrument,m.attackMs]);if(m.attackMs<3)m.attackMs=3;}};
  decorate?.(r);return r;
}
function compareLoad(saved,decorate){const e=rig(reference,saved,decorate),a=rig(actual,saved,decorate);const er=attempt(()=>e.backend.loadSettings(e.saved,e.deps)),ar=attempt(()=>a.backend.loadSettings(a.saved,a.deps));exact(ar,er,'load result');exact(a.saved,e.saved,'stored mutations');exact(a.defaults,e.defaults,'default nested mutations');exact(a.calls,e.calls,'host effect order');assert.equal(exports.note_settings_live_requests(),0);return {a,e,ar,er};}
const textCases=[null,undefined,'','null','false','0','4','"hello"','[1,null,{"x":2}]','{}','{"schemaVersion":5,"legacyPrint":"abc"}','{broken','{"str":"\\ud800"}','{"legacyPrint":""}','{"legacyPrint":42}'];
for(const text of textCases){exact(actual.parseSettings(text),reference.parseSettings(text),'parse '+text);exact(actual.legacyPrintOf(text),reference.legacyPrintOf(text),'fingerprint '+text);}
assert.notEqual(actual.parseSettings(null),actual.parseSettings(null));
const values=[undefined,null,false,true,0,-0,1,2,3,-1,1.5,NaN,Infinity,-Infinity,'','2','dark',[],{},new Number(1),()=>1,0n,Symbol('field')];
for(const value of values){
  for(const property of['countIn','accompanimentVolume','organRegistration','organChorus']){
    const run=backend=>{const merged={[property]:value},context={merged,saved:{},defaults:{},deps:{}};backend.steps.find(s=>s.id===({countIn:'count-in',accompanimentVolume:'backing-volume',organRegistration:'organ',organChorus:'organ'})[property]).run(context);return merged;};
    // Functions/symbols/BigInts can survive only untouched fields; compare in-memory.
    const ar=run(actual),er=run({steps:reference.SETTINGS_STEPS});assert.deepEqual(ar,er,property);comparisons++;
  }
}
const versions=[undefined,null,false,0,-0,-1,.5,1,2,3,4,5,6,Number.MAX_SAFE_INTEGER,Number.MAX_SAFE_INTEGER+1,NaN,Infinity,'5',{},[]];
for(const version of versions){
  const saved={schemaVersion:version,legacyPrint:'old',custom:42};const e=reference.splitVersion(saved),a=actual.splitVersion(saved);exact(a,e,'split version');assert.equal(a.saved===saved,e.saved===saved);
  compareLoad(saved);
}
const array=[];array.schemaVersion=5;array.legacyPrint='untouched';array[0]={kept:true};assert.equal(actual.splitVersion(array).saved,array);exact(actual.splitVersion(array),reference.splitVersion(array),'array version ignored');compareLoad(array);
for(const version of[undefined,0,1,2,3,4,5,6])for(const flags of[{},Object.fromEntries(reference.SETTINGS_MIGRATIONS.map(s=>[s.flag,true])),{cloudRhodesV1:true,poolOpeningV1:true,feltTapeV1:true}])for(const instrument of['lofi','rhodes','ice'])compareLoad({schemaVersion:version,...flags,instrument,mixer:{track0:{level:2}},instrumentSounds:{lofi:{attackMs:9,custom:'retained'}}});
const golden=JSON.parse(readFileSync(new URL('./fixtures/settings-golden.json',import.meta.url),'utf8'));
for(const fixture of golden.fixtures){compareLoad(fixture.saved);compareLoad(fixture.loaded);}
// Deterministic mixed old/new save shapes exercise version gating independently
// from flags, including absent vs false flags and fresh defaults on each load.
let seed=0x4ce3a119;const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
const choose=values=>values[Math.floor(random()*values.length)];
for(let index=0;index<250;index++){
  const saved={};for(const migration of reference.SETTINGS_MIGRATIONS)if(random()<.7)saved[migration.flag]=choose([false,true,0,'set',null]);
  if(random()<.8)saved.schemaVersion=choose([0,1,2,3,4,5,6,'5',null]);
  for(const [key,options]of Object.entries({countIn:[0,1,2,3,null,'1'],accompanimentVolume:[-1,-0,0,.4,3,9,null,'2'],world:['cloud','pool','garden',null,''],ground:['dark','pool','garden','retired',null,''],instrument:['lofi','ice','rhodes'],organRegistration:['jazz','mellow','bad',null],organChorus:['wide','warm','bad',false],root:[0,3],scale:['minorPentatonic','chromatic'],scaleMode:['chromatic','diatonic']}))if(random()<.8)saved[key]=choose(options);
  if(random()<.5)saved.instrumentSounds={lofi:{attackMs:index,extra:'kept'},ice:{attackMs:-1}};
  if(random()<.5)saved.worlds={pool:{pet:'different',ducks:false,custom:index}};
  compareLoad(saved);
}
// Shallow merge and migrations preserve shared nested objects. Ice creates only
// the copied/new sound object, and does not replace the original sound map.
for(const instrument of['lofi','piano']){
  for(const backend of[reference,actual]){
    const sounds={lofi:{attackMs:18,releaseMs:500,custom:4}},old=sounds.lofi,pool={marker:1},saved={cloudRhodesV1:true,poolOpeningV1:true,feltTapeV1:true,instrument,instrumentSounds:sounds,worlds:{pool}};
    const r=rig(backend,{});r.saved=saved;const out=backend.loadSettings(saved,r.deps);
    assert.equal(out.instrumentSounds,sounds);assert.equal(out.worlds,saved.worlds);assert.equal(out.worlds.pool,pool);assert.notEqual(sounds.ice,old);assert.equal('lofi'in sounds,false);assert.equal(old.custom,4);comparisons++;
  }
}
// A valid envelope performs the first version read, then the destructuring read,
// fingerprint read and own enumerable rest reads. Invalid envelopes retain identity.
for(const first of[0,5]){
  const inspect=backend=>{const reads=[],symbol=Symbol.for('settings-test'),saved={};let versionReads=0;Object.defineProperties(saved,{schemaVersion:{enumerable:true,get(){reads.push('version');return versionReads++?9:first;}},legacyPrint:{enumerable:true,get(){reads.push('print');return 'fp';}},extra:{enumerable:true,get(){reads.push('extra');return {retained:true};}}});saved[symbol]=4;const out=backend.splitVersion(saved);return {reads,version:out.version,keys:Reflect.ownKeys(out.saved).map(String),same:out.saved===saved,symbol:out.saved[symbol]};};
  exact(inspect(actual),inspect(reference),'split getters');
}
// Defaults are read twice; the second value is the context supplied to scene
// migration and opening migrations, while only the first value is shallow-merged.
{
  const inspect=backend=>{const reads=[],first={world:'cloud',ground:'dark',first:1},second={world:'garden',ground:'garden',second:2};let n=0;const deps={get defaults(){reads.push('defaults');return n++===0?first:second;},migrateScenes(m,s,d){reads.push(['scenes',d===second,m.first,m.second]);},applyMinimums(){},normalizeMixer:m=>m};return {out:backend.loadSettings({},deps),reads};};
  exact(inspect(actual),inspect(reference),'defaults read order');
}
// Direct step execution exposes the same field access and callback timing as
// loading; version-gated calls remain available for migration diagnostics.
function direct(backend,id,build){const step=(backend.steps??backend.SETTINGS_STEPS).find(s=>s.id===id),reads=[],merged={},saved={},defaults={},deps={};const c={merged,saved,defaults,deps};build(c,reads);const out=attempt(()=>step.run(c));return {out,reads,merged,saved};}
for(const id of['count-in','mixer','known-ground','cloud-rhodes','ice-voice']){
  const build=(c,reads)=>{
    if(id==='count-in'){let n=0;Object.defineProperty(c.merged,'countIn',{enumerable:true,configurable:true,get(){reads.push('countIn');return n++===0?2:7;},set(v){reads.push(['set countIn',v]);}});}
    if(id==='mixer'){let n=0;Object.defineProperty(c.merged,'mixer',{enumerable:true,get(){reads.push('mixer');return ++n;},set(v){reads.push(['set mixer',v]);}});Object.defineProperty(c.deps,'normalizeMixer',{get(){reads.push('normalize lookup');return value=>{reads.push(['normalize',value]);return value+1;};}});}
    if(id==='known-ground'){c.merged.ground='old';Object.defineProperty(c.deps,'isGround',{get(){reads.push('isGround lookup');return ground=>{reads.push(['isGround',ground]);return false;};}});}
    if(id==='cloud-rhodes'){let n=0;Object.defineProperty(c.merged,'worlds',{get(){reads.push('worlds');return n++===0?{}:null;}});c.defaults.world='cloud';c.defaults.ground='dark';}
    if(id==='ice-voice'){let n=0;const sounds={};Object.defineProperty(sounds,'lofi',{configurable:true,get(){reads.push('lofi');return {copy:++n};}});c.merged.instrumentSounds=sounds;c.saved.feltTapeV1=true;}
  };
  // Exclude accessor-backed merged values from result serialization, which would
  // itself cause extra reads after the command under test.
  const inspect=backend=>{const result=direct(backend,id,build);return {out:result.out,reads:result.reads,keys:Object.keys(result.merged),saved:result.saved};};
  exact(inspect(actual),inspect(reference),'direct step '+id);
}
// Public step contexts can themselves expose getters. Read only the properties
// used by that step, and retain local m/s captures across later field callbacks.
for(const descriptor of reference.SETTINGS_STEPS){
  const inspect=backend=>{
    const reads=[],rawA={countIn:2,accompanimentVolume:-0,organRegistration:'bad',organChorus:'bad',mixer:{old:1},root:0,scale:'minorPentatonic',scaleMode:'chromatic',world:'cloud',ground:'dark',instrument:'lofi',attackMs:10,releaseMs:20,brightness:30,reverb:.4,instrumentSounds:{lofi:{attackMs:50}},worlds:{pool:{custom:7}}},rawB=structuredClone(rawA);
    const proxy=(name,object)=>new Proxy(object,{get(target,key,receiver){reads.push('get '+name+'.'+String(key));return Reflect.get(target,key,receiver);},set(target,key,value,receiver){reads.push('set '+name+'.'+String(key));return Reflect.set(target,key,value,receiver);},deleteProperty(target,key){reads.push('delete '+name+'.'+String(key));return Reflect.deleteProperty(target,key);}});
    const a=proxy('a',rawA),b=proxy('b',rawB),saved=proxy('saved',{feltTapeV1:true}),defaults=proxy('defaults',{world:'cloud',ground:'dark'});
    const deps=proxy('deps',{migrateScenes(m,s,d){reads.push(['scenes call',m===a,m===b,s===saved,d===defaults,this===deps]);},isGround(g){reads.push(['ground call',g,this===deps]);return false;},normalizeMixer(m){reads.push(['mixer call',m.old,this===deps]);return {normalized:true};},applyMinimums(m){reads.push(['minimums call',m===a,m===b,this===deps]);}});
    let n=0;const c={get merged(){reads.push('context.merged');return ++n%2?a:b;},get saved(){reads.push('context.saved');return saved;},get defaults(){reads.push('context.defaults');return defaults;},get deps(){reads.push('context.deps');return deps;}};
    (backend.steps??backend.SETTINGS_STEPS).find(step=>step.id===descriptor.id).run(c);
    return {reads,a:rawA,b:rawB};
  };
  exact(inspect(actual),inspect(reference),'context access '+descriptor.id);
}
for(const descriptor of reference.SETTINGS_MIGRATIONS){
  for(const backend of[actual,reference]){
    const step=(backend.migrations??backend.SETTINGS_MIGRATIONS).find(s=>s.id===descriptor.id),needed=['felt-tape','ice-voice'].includes(descriptor.id)?'merged':'saved',reads=[],error={unrelated:true},c={};
    for(const key of['merged','saved','defaults','deps'])Object.defineProperty(c,key,{get(){reads.push(key);if(key!==needed)throw error;return {[descriptor.flag]:false};}});
    assert.equal(step.pending(c),true);exact(reads,[needed],'pending reads one context field');
  }
}
for(const backend of[actual,reference]){
  const merged={},c={get merged(){return merged;}};for(const key of['saved','defaults','deps'])Object.defineProperty(c,key,{get(){throw new Error('unrelated '+key);}});
  (backend.steps??backend.SETTINGS_STEPS).find(s=>s.id==='metronome-off').run(c);assert.equal(merged.metronomeOn,false);
}
// Every dependency failure preserves the original thrown value and aborts before
// later steps; reentrant loads own independent handles and reference tables.
for(const point of['migrateScenes','isGround','normalizeMixer','applyMinimums']){
  const inspect=backend=>{const r=rig(backend,{mixer:{}}),error={point};const original=r.deps[point];r.deps[point]=function(...args){original.apply(this,args);throw error;};assert.throws(()=>backend.loadSettings(r.saved,r.deps),e=>e===error);return r.calls;};
  exact(inspect(actual),inspect(reference),'callback error '+point);assert.equal(exports.note_settings_live_requests(),0);
}
{
  const inspect=backend=>{const r=rig(backend,{mixer:{}}),original=r.deps.migrateScenes;let entered=false,nested;r.deps.migrateScenes=function(...args){original.apply(this,args);if(!entered){entered=true;nested=backend.loadSettings({schemaVersion:5,countIn:2},r.deps);}};return {out:backend.loadSettings(r.saved,r.deps),nested,calls:r.calls};};
  exact(inspect(actual),inspect(reference),'reentrant load');assert.equal(exports.note_settings_live_requests(),0);
}
for(const legacyPrint of[undefined,'','hash','future\ud800'])for(const settings of[{}, {b:1,a:2}, {schemaVersion:99,legacyPrint:'override',custom:true}, {'3':'three','1':'one',a:1}, {bad:NaN,inf:Infinity,missing:undefined,text:'future\ud800'}, {toJSON(){return {custom:'toJSON'};}}]){
  exact(actual.encodeSettings(settings,legacyPrint),reference.encodeSettings(settings,legacyPrint),'versioned encode');exact(actual.encodeLegacySettings(settings),reference.encodeLegacySettings(settings),'legacy encode');
}
{
  const symbol=Symbol('hidden'),nested={value:3},settings={[symbol]:nested,keep:nested};const out=actual.splitVersion({schemaVersion:5,...settings});assert.equal(out.saved[symbol],nested);assert.equal(out.saved.keep,nested);
  const circular={};circular.self=circular;for(const method of['encodeSettings','encodeLegacySettings'])assert.throws(()=>actual[method](circular),TypeError);assert.equal(exports.note_settings_live_requests(),0);
  const error={json:true},settings2={toJSON(){throw error;}};for(const method of['encodeSettings','encodeLegacySettings'])assert.throws(()=>actual[method](settings2),e=>e===error);assert.equal(exports.note_settings_live_requests(),0);
}
exact(actual.steps.map(({run,pending,...metadata})=>metadata),reference.SETTINGS_STEPS.map(({run,pending,...metadata})=>metadata),'metadata');
assert.equal(actual.schemaVersion,reference.SETTINGS_SCHEMA_VERSION);
for(let i=0;i<actual.steps.length;i++){exact(Object.keys(actual.steps[i]),Object.keys(reference.SETTINGS_STEPS[i]),'step key order');assert.equal(actual.isMigration(actual.steps[i]),reference.isMigration(reference.SETTINGS_STEPS[i]));}
for(const migration of actual.migrations)for(const value of[undefined,false,true,0,1,'',{},[]]){const c={saved:{[migration.flag]:value},merged:{[migration.flag]:value},defaults:{},deps:{}};assert.equal(migration.pending(c),reference.SETTINGS_MIGRATIONS.find(s=>s.id===migration.id).pending(c));comparisons++;}
for(const version of[undefined,null,'1',0,NaN,Infinity])assert.equal(actual.isMigration({version}),reference.isMigration({version}));
assert.throws(()=>readRustSettingsCore({}),/missing/);assert.throws(()=>readRustSettingsCore({...exports,note_settings_version:()=>9}),/unsupported/);
// Fresh process has no preloader: the actual static looper -> autosave -> storage
// import graph is safe before Rust installation; schema metadata is never cached
// as undefined and all wrappers require installation before use.
const eagerSource=`import assert from 'node:assert/strict';import {readFileSync} from 'node:fs';
await import(${JSON.stringify(new URL('../src/record/note-looper.js',import.meta.url).href)});
const s=await import(${JSON.stringify(new URL('../src/core/settings.js',import.meta.url).href)}),storage=await import(${JSON.stringify(new URL('../src/core/storage.js',import.meta.url).href)});
assert.throws(()=>storage.STORAGE_KEYS.settings.version,/initialized/);assert.throws(()=>s.parseSettings('{}'),/initialized/);
const {createRustSettingsBackend}=await import(${JSON.stringify(new URL('../src/core/rust-settings.js',import.meta.url).href)});
const {exports}=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL(${JSON.stringify(new URL('../assets/wasm/note_core.wasm',import.meta.url).href)}))));
const backend=createRustSettingsBackend(exports);s.installRustSettings(backend);s.installRustSettings(backend);assert.equal(storage.STORAGE_KEYS.settings.version,backend.schemaVersion);assert.equal(s.SETTINGS_SCHEMA_VERSION,backend.schemaVersion);assert.throws(()=>s.installRustSettings(backend),/already in use/);`;
const env={...process.env};delete env.NODE_OPTIONS;
const eager=spawnSync(process.execPath,['--input-type=module','-e',eagerSource],{encoding:'utf8',env});assert.equal(eager.status,0,eager.stderr||eager.stdout);
// The standard preloader may already install this module, but it has not invoked
// any settings operation in this test process yet.
facade.installRustSettings(actual);facade.installRustSettings(actual);exact(facade.loadSettings({},rig(actual,{}).deps),actual.loadSettings({},rig(actual,{}).deps),'installed facade');assert.throws(()=>facade.installRustSettings(actual),/already in use/);
assert.equal(exports.note_settings_live_requests(),0);
console.log(`PASS Rust settings: ${comparisons} schema/migration checkpoints, exact key and callback order, nested identity, reentry, eager import and failure cleanup`);
