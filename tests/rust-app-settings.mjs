// Frozen application settings/scene switching against the shared Rust policy.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import * as reference from './reference/app-settings.mjs';
import {createRustSettingsBackend} from '../src/core/rust-settings.js';
import {installRustSettings} from '../src/core/settings.js';
import {createRustAppSettingsBackend,readRustAppSettingsCore} from '../src/core/rust-app-settings.js';
import {createRustSceneCatalogBackend,installRustSceneCatalog} from '../src/core/rust-scene-catalog.js';
import * as facade from '../src/core/app-settings.js';
const wasm=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(wasm),[]);
const {exports}=new WebAssembly.Instance(wasm);installRustSettings(createRustSettingsBackend(exports));
const actual=createRustAppSettingsBackend(exports),expected={instrumentDefaults:reference.INSTRUMENT_DEFAULTS,createModel:reference.createSettingsModel,createSwitch:reference.createSceneSwitch};
let comparisons=0;
function exact(a,e,label){assert.deepEqual(a,e,label);assert.equal(JSON.stringify(a),JSON.stringify(e),label+' serialized order');comparisons++;}
function attempt(fn){try{return {value:fn()};}catch(error){return {error:error.name,message:error.message};}}
function rig(backend,decorate){
  const r={backend,calls:[],hooks:new Map(),fixed:{fixed:'catalog'},baseKeys:['tone','accent','protected','ground'],defaultsTarget:{tone:.1,accent:'default',protected:'initial',worlds:{pool:{tone:.2}}},settings:{world:'cloud',ground:'dark',tone:.4,accent:'live',instrument:'organ',volume:.7,worlds:{}},visible:'cloud',writes:[]};
  const call=(name,...args)=>{r.calls.push([name,...args]);r.hooks.get(name)?.(...args);};
  r.catalog={settingDefaults(){call('defaults');return r.defaultsTarget;},settingKeys(){call('keys');return r.baseKeys;},fixedSettings(){call('fixed');return r.fixed;},migrateSettings(){call('migrate');},byId(id){call('byId',id);return ['cloud','pool','ink','overflow'].includes(id)?{id}:null;},settingSpec(key){call('spec',key);return key==='protected'?{world:'pool'}:undefined;},clampSetting(key,value){call('clamp',key,value);return typeof value==='number'?Math.max(0,Math.min(1,value)):value;}};
  r.modelHost={catalog:r.catalog,storage:{read(key){call('storage',key);return r.stored??{};}},normalizeMixer(mixer){call('normalizeMixer');return mixer;},applyMinimums(){call('minimums');}};
  decorate?.(r);
  r.model=backend.createModel(r.modelHost);
  r.welcome={stop(){call('stopWelcome');assert.equal(this,r.welcomeReceiver??r.welcome);}};
  r.host={catalog:r.catalog,model:r.model,settings(){call('settings');return r.settings;},visualWorld(){call('visualWorld');return r.visible;},welcome(){call('welcome');return r.welcome;},save(){call('save');r.writes.push(r.settings);},applyGround(){call('applyGround');r.visible=r.settings.world;},refreshControls(){call('refresh');},ensureDucks(){call('ensureDucks');}};
  r.switch=backend.createSwitch(r.host);return r;
}
function snapshot(r){return {settings:r.settings,visible:r.visible,defaults:r.model.defaults,keys:Array.from(r.model.visualKeys),calls:r.calls,writes:r.writes};}
function pair(run,decorate){const a=rig(actual,decorate),e=rig(expected,decorate);run(a,e);exact(snapshot(a),snapshot(e),'application state');assert.equal(exports.note_app_settings_live_requests(),0);}
function both(a,e,fn,label='operation'){const er=attempt(()=>fn(e)),ar=attempt(()=>fn(a));exact(ar,er,label);exact(snapshot(a),snapshot(e),label+' state');assert.equal(exports.note_app_settings_live_requests(),0);return [ar,er];}
exact(actual.instrumentDefaults,expected.instrumentDefaults,'ordered instrument defaults');
pair((a,e)=>{
  for(const r of[a,e]){assert.equal(r.model.defaults,r.defaultsTarget);assert.notEqual(r.model.visualKeys,r.baseKeys);assert.deepEqual(r.model.visualKeys,['tone','accent','protected','ground','ground']);const x=r.model.schema(),y=r.model.schema();assert.notEqual(x,y);assert.equal(x.defaults,r.defaultsTarget);for(const key of['migrateScenes','normalizeMixer','applyMinimums','isGround'])assert.notEqual(x[key],y[key]);assert.deepEqual(Object.keys(x),['defaults','migrateScenes','normalizeMixer','applyMinimums','isGround']);}
  for(const g of[undefined,null,false,0,'dark','light','cloud','pool','unknown','future\ud800',new String('dark')])both(a,e,r=>r.model.schema().isGround(g),'ground '+String(g));
  both(a,e,r=>r.model.snapshot({tone:.8,accent:'draft',protected:'kept',ground:'pool',audio:'ignored'}),'snapshot');
  for(const world of['cloud','pool','overflow','ink','unknown','cloud']){both(a,e,r=>r.switch.getSceneSettings(world),'get '+world);both(a,e,r=>r.switch.switchWorld(world),'switch '+world);}
  both(a,e,r=>r.switch.applySceneSettings('pool',{tone:9,accent:'new',protected:'forbidden',ground:'bad',instrument:'bad'}),'apply');
  for(const r of[a,e])assert.equal(r.settings.instrument,'organ');
});
for(const automatic of[undefined,false,true,0,1])pair((a,e)=>{
  both(a,e,r=>r.switch.switchWorld('cloud',automatic),'same scene still reads welcome');both(a,e,r=>r.switch.switchWorld('pool',automatic),'automatic');
});
for(const saved of[{}, {schemaVersion:5,world:'pool',ground:'pool',instrument:'organ'}, {instrument:'lofi',feltTapeV1:true,cloudRhodesV1:true,poolOpeningV1:true,attackMs:25}, [], [1,2], null, false, 0, '', 'text'])pair((a,e)=>{
  for(const r of[a,e])r.stored=structuredClone(saved);
  both(a,e,r=>r.model.load(),'storage load');both(a,e,r=>r.model.load(saved),'snapshot load');
});
// Real catalog inputs and old saves exercise the combined migrated policies.
// The expected side keeps the original independent classic scene policy.
{
  const source=readFileSync(new URL('../src/core/scene-catalog.js',import.meta.url),'utf8'),oldSource=readFileSync(new URL('./reference/scene-catalog.mjs',import.meta.url),'utf8'),golden=JSON.parse(readFileSync(new URL('./fixtures/settings-golden.json',import.meta.url),'utf8'));
  const catalogFactory=createRustSceneCatalogBackend(exports);
  function realModel(backend){const context=vm.createContext({});vm.runInContext(backend===actual?source:oldSource,context);if(backend===actual)installRustSceneCatalog(context.NoteScenes,catalogFactory);return backend.createModel({catalog:context.NoteScenes,storage:{read(){return {};}},normalizeMixer:m=>m,applyMinimums(){}});}
  const plain=value=>JSON.parse(JSON.stringify(value));
  for(const fixture of golden.fixtures){const a=realModel(actual),e=realModel(expected);exact(plain(a.load(fixture.saved)),plain(e.load(fixture.saved)),'real catalog '+fixture.name);exact(plain(a.snapshot(a.defaults)),plain(e.snapshot(e.defaults)),'real default scene projection');}
}
// Public model fields may be replaced; model methods retain their closed refs,
// whereas the scene-switch host reads the current public model properties.
pair((a,e)=>{
  for(const r of[a,e]){r.closedDefaults=r.model.defaults;r.closedKeys=r.model.visualKeys;r.model.defaults={tone:.9,accent:'replacement',newKey:'new'};r.model.visualKeys=['tone'];assert.equal(r.model.schema().defaults,r.closedDefaults);}
  both(a,e,r=>r.model.snapshot({tone:.2,accent:'old keys',protected:'retained'}),'closed projection keys');
  both(a,e,r=>r.switch.getSceneSettings('pool'),'public defaults');
  both(a,e,r=>r.switch.applySceneSettings('cloud',{tone:.8,accent:'ignored'}),'public apply keys');
});
// Catalog is captured once; model audio methods remain live host lookups, and
// the schema callbacks preserve each receiver rather than extracting methods.
pair((a,e)=>{
  for(const r of[a,e]){const original=r.catalog;r.modelHost.catalog=new Proxy({},{get(){throw new Error('replacement catalog');}});r.modelHost.normalizeMixer=function(v){assert.equal(this,r.modelHost);r.calls.push(['new mixer']);return {v};};r.modelHost.applyMinimums=function(){assert.equal(this,r.modelHost);r.calls.push(['new minimums']);};original.migrateSettings=function(){assert.equal(this,original);r.calls.push(['captured migrate']);};}
  both(a,e,r=>{const schema=r.model.schema();schema.migrateScenes({}, {}, {});schema.applyMinimums({});return schema.normalizeMixer(3);},'schema captures');
});
// getSceneSettings captures snapshot before any defaults/current-world getters.
pair((a,e)=>{
  for(const r of[a,e]){const original=r.model.snapshot;Object.defineProperty(r.model,'snapshot',{configurable:true,get(){r.calls.push(['snapshot getter']);return function(value){assert.equal(this,r.model);r.calls.push(['captured snapshot']);return original(value);};}});r.hooks.set('visualWorld',()=>{Object.defineProperty(r.model,'snapshot',{configurable:true,value(){throw new Error('replacement snapshot must not run');}});});}
  both(a,e,r=>r.switch.getSceneSettings('pool'),'snapshot method captured before current world');
});
// The fallback snapshot method is captured before model.defaults is read. The
// get-scene merge reads all source arguments before enumerating their properties.
pair((a,e)=>{
  for(const r of[a,e]){const defaults=r.model.defaults,original=r.model.snapshot;r.model.snapshot=function(source){r.calls.push(['old snapshot']);return original(source);};Object.defineProperty(r.model,'defaults',{configurable:true,get(){r.calls.push(['defaults getter']);r.model.snapshot=function(){throw new Error('new snapshot must not run');};return defaults;}});}
  both(a,e,r=>r.switch.switchWorld('ink'),'fallback snapshot capture');
});
pair((a,e)=>{
  for(const r of[a,e]){const defaults={get tone(){r.calls.push(['default tone']);return .25;},accent:'default'};r.model.defaults=defaults;r.hooks.set('visualWorld',()=>{r.calls.push(['before source enumeration']);});}
  both(a,e,r=>r.switch.getSceneSettings('pool'),'merge argument evaluation before default getters');
});
// Only undefined clamp results are omitted; falsy and nonfinite values retain
// their actual identity/value, and symbol projection keys stay host references.
for(const value of[undefined,null,false,0,-0,NaN,Infinity])pair((a,e)=>{
  for(const r of[a,e])r.catalog.clampSetting=function(){return value;};
  both(a,e,r=>r.switch.applySceneSettings('cloud',{}),'clamp result '+String(value));
  for(const r of[a,e])if(value!==undefined)assert.ok(Object.is(r.settings.tone,value));
});
{
  const key=Symbol('visual key'),inspect=backend=>{const r=rig(backend);r.model.visualKeys.push(key);const source={tone:1,[key]:{identity:true}},projected=r.model.snapshot(source);assert.equal(projected[key],source[key]);return {keys:Object.keys(projected),symbolValue:projected[key]};};exact(inspect(actual),inspect(expected),'symbol projection');
}
// Outgoing-look assignment retains its original worlds target even when the
// snapshot callback replaces settings.worlds before returning.
pair((a,e)=>{
  for(const r of[a,e]){r.oldWorlds=r.settings.worlds;r.newWorlds={pool:{tone:.85,accent:'new map'}};const original=r.model.snapshot;let first=true;r.model.snapshot=function(source){if(first){first=false;r.settings.worlds=r.newWorlds;}return original(source);};}
  both(a,e,r=>r.switch.switchWorld('pool'),'captured outgoing worlds');
  for(const r of[a,e]){assert.equal(r.settings.worlds,r.newWorlds);assert.equal(r.oldWorlds.cloud.tone,.4);assert.equal(r.newWorlds.cloud,undefined);assert.equal(r.settings.tone,.85);}
});
// Clamp's method getter precedes the draft getter, and protected fields never
// evaluate draft values. Ground still asks for its setting spec first.
pair((a,e)=>{
  for(const r of[a,e]){Object.defineProperty(r.catalog,'clampSetting',{configurable:true,get(){r.calls.push(['clamp getter']);return function(key,value){assert.equal(this,r.catalog);r.calls.push(['captured clamp',key,value]);return value;};}});const draft={};Object.defineProperty(draft,'tone',{get(){r.calls.push(['draft tone']);Object.defineProperty(r.catalog,'clampSetting',{configurable:true,value(key,value){r.calls.push(['replacement clamp',key,value]);return value;}});return .6;}});for(const key of['protected','ground'])Object.defineProperty(draft,key,{get(){throw new Error('forbidden draft '+key);}});r.draft=draft;}
  both(a,e,r=>r.switch.applySceneSettings('cloud',r.draft),'clamp capture and excluded fields');
});
// The actual forEach method/receiver is retained, including holes, inherited
// indexes, length snapshot, and array changes made by source getters.
{
  const inspect=backend=>{const r=rig(backend),keys=r.model.visualKeys;keys.length=4;delete keys[1];const prototype=Object.create(Array.prototype);prototype[1]='inherited';Object.setPrototypeOf(keys,prototype);keys[0]='tone';keys[2]='accent';keys[3]='ground';const source={get tone(){r.calls.push(['tone getter']);keys[2]='later';keys.push('appended');return 1;},inherited:2,later:3,ground:'pool',appended:4};const result=r.model.snapshot(source);return {result,calls:r.calls,keys:[...keys]};};
  exact(inspect(actual),inspect(expected),'forEach mutation and inheritance');
}
pair((a,e)=>{
  for(const r of[a,e]){const keys=r.model.visualKeys;keys.forEach=function(callback){assert.equal(this,keys);r.calls.push(['custom forEach']);callback('tone',0,keys);callback('accent',1,keys);};}
  both(a,e,r=>r.model.snapshot({tone:7,accent:'custom'}),'custom model iterator');both(a,e,r=>r.switch.applySceneSettings('cloud',{tone:.6,accent:'custom'}),'custom apply iterator');
});
// Same-state apply runs one effect sequence; changing scenes runs both switch
// and final draft sequences, preserving reentry and the post-switch settings read.
pair((a,e)=>{
  for(const r of[a,e]){let nested=false;r.hooks.set('save',()=>{if(!nested){nested=true;r.switch.switchWorld('ink',true);r.settings={...r.settings,marker:'replacement'};}});}
  both(a,e,r=>r.switch.applySceneSettings('pool',{tone:.7,accent:'outer'}),'reentrant scene transition');
});
for(const point of['welcome','stopWelcome','settings','visualWorld','fixed','spec','clamp','save','applyGround','ensureDucks','refresh']){
  const inspect=backend=>{const r=rig(backend),failure={point};r.hooks.set(point,()=>{throw failure;});assert.throws(()=>r.switch.applySceneSettings('pool',{tone:.5}),error=>error===failure);return {settings:r.settings,calls:r.calls,visible:r.visible};};
  exact(inspect(actual),inspect(expected),'propagated scene failure '+point);assert.equal(exports.note_app_settings_live_requests(),0);
}
// Only saved-value acquisition is caught. JSON/toJSON and storage errors use a
// fresh empty save; schema migrations/minimums errors retain their thrown object.
for(const mode of['storage','toJSON','migrate','minimums','byId']){
  const inspect=backend=>{const r=rig(backend),failure={mode};let snapshot;if(mode==='storage')r.hooks.set('storage',()=>{throw failure;});else if(mode==='toJSON')snapshot={toJSON(){throw failure;}};else r.hooks.set(mode,()=>{throw failure;});let out;if(['migrate','minimums','byId'].includes(mode)){assert.throws(()=>r.model.load({schemaVersion:5,ground:'unknown'}),error=>error===failure);}else out=r.model.load(snapshot);return {out,calls:r.calls};};
  exact(inspect(actual),inspect(expected),'load error scope '+mode);assert.equal(exports.note_app_settings_live_requests(),0);
}
// Mutable exported defaults are the actual object consulted at construction.
{
  function inspect(backend){const defaults=backend.instrumentDefaults,old=Object.getOwnPropertyDescriptor(defaults,'volume'),symbol=Symbol.for('instrument default symbol'),marker={retained:true};Object.defineProperty(defaults,'volume',{enumerable:true,configurable:true,get(){return .123;}});defaults[symbol]=marker;try{const r=rig(backend);assert.equal(r.model.defaults[symbol],marker);return {volume:r.model.defaults.volume,keys:Object.keys(r.model.defaults)};}finally{Object.defineProperty(defaults,'volume',old);delete defaults[symbol];}}
  exact(inspect(actual),inspect(expected),'mutable exported defaults');
}
let seed=0x6471a2b3;const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
for(let trace=0;trace<6;trace++)pair((a,e)=>{
  for(let i=0;i<50;i++){const world=['cloud','pool','ink','overflow','unknown'][Math.floor(random()*5)],choice=Math.floor(random()*3),tone=random()*3-1,automatic=random()<.5;both(a,e,r=>choice===0?r.switch.switchWorld(world,automatic):choice===1?r.switch.getSceneSettings(world):r.switch.applySceneSettings(world,{tone,accent:'draft'+i,ground:'forbidden',protected:99}),'generated scene trace');}
});
assert.throws(()=>readRustAppSettingsCore({}),/missing/);assert.throws(()=>readRustAppSettingsCore({...exports,note_app_settings_version:()=>9}),/unsupported/);
facade.installRustAppSettings(actual);facade.installRustAppSettings(actual);assert.equal(facade.INSTRUMENT_DEFAULTS,actual.instrumentDefaults);const installed=rig({createModel:facade.createSettingsModel,createSwitch:facade.createSceneSwitch});assert.equal(installed.model.backend,'rust');assert.equal(installed.switch.backend,'rust');assert.throws(()=>facade.installRustAppSettings(actual),/already in use/);
assert.equal(exports.note_app_settings_live_requests(),0);
assert.equal(exports.note_scene_catalog_live_requests(),0);
console.log(`PASS Rust application settings: ${comparisons} defaults, schema, scene-switch and draft checkpoints; exact references, callback order, reentry and failure scopes`);
