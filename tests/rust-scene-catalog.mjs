// Differential scene policy: shipped classic data/loader plus shared Rust rules.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {createRustSceneCatalogBackend,readRustSceneCatalogCore,installRustSceneCatalog} from '../src/core/rust-scene-catalog.js';
const module=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(module),[]);
const {exports}=new WebAssembly.Instance(module),backend=createRustSceneCatalogBackend(exports);
const actualSource=readFileSync(new URL('../src/core/scene-catalog.js',import.meta.url),'utf8');
const oldSource=readFileSync(new URL('./reference/scene-catalog.mjs',import.meta.url),'utf8');
let comparisons=0;
function catalog(actual=true,install=true){const context=vm.createContext({});vm.runInContext(actual?actualSource:oldSource,context);if(actual&&install)installRustSceneCatalog(context.NoteScenes,backend);return context.NoteScenes;}
function plain(value){if(value===null||typeof value!=='object')return value;if(Array.isArray(value))return Array.from(value,plain);return Object.fromEntries(Object.keys(value).map(key=>[key,plain(value[key])]));}
function exact(actual,expected,label){assert.deepEqual(plain(actual),plain(expected),label);assert.equal(JSON.stringify(actual),JSON.stringify(expected),label+' key order');comparisons++;assert.equal(exports.note_scene_catalog_live_requests(),0);}
function attempt(fn){try{return {value:fn()};}catch(error){return {error:error.name,message:error.message};}}
function defaults(c){return Object.assign(c.settingDefaults(),{world:'constellation',ground:'constellation'});}
function pair(fn){fn(catalog(),catalog(false));assert.equal(exports.note_scene_catalog_live_requests(),0);}
// Classic metadata, parser-time names and build graph remain available without
// WASM. Every migrated policy refuses use until the hook is installed.
{
  const c=catalog(true,false),e=catalog(false);exact(c.list,e.list,'classic metadata');exact(c.groups,e.groups,'classic groups');
  for(const id of['constellation','galaxy','paper','nature','dark','unknown',null,undefined,'']){exact(c.resolve(id),e.resolve(id),'parser-time resolve');exact(c.byId(id),e.byId(id),'parser-time byId');}
  for(const [method,args]of[['clampSetting',['tone',.5]],['lookFor',['pool',{}]],['subjectFor',['pool',{}]],['forSceneLooks',[{},'pool',()=>{}]],['migrateSettings',[{},{},{}]]])assert.throws(()=>c[method](...args),/Rust/);
  installRustSceneCatalog(c,backend);installRustSceneCatalog(c,backend);assert.equal(c.backend,'rust');c.clampSetting('unknown',1);assert.throws(()=>installRustSceneCatalog(c,backend),/already in use/);
}
pair((a,e)=>{
  for(const key of a.settingKeys()){
    const spec=a.settingSpec(key),corpus=[undefined,null,false,true,'wrong','',-Infinity,Infinity,NaN,-0,0,.001,.3,1,100,...(spec.options||[])];
    if(typeof spec.min==='number')corpus.push(spec.min,spec.max,spec.min-1,spec.max+1);
    for(const value of corpus)exact(a.clampSetting(key,value),e.clampSetting(key,value),'clamp '+key+' '+String(value));
  }
  const shared={identity:true};assert.equal(a.clampSetting('unknown',shared),shared);assert.equal(e.clampSetting('unknown',shared),shared);
  for(const id of a.list.map(scene=>scene.id)){
    const as=a.byId(id),es=e.byId(id);exact(a.lookFor(id,defaults(a)),e.lookFor(id,defaults(e)),'default look '+id);
    for(let i=0;i<as.looks.length;i++){
      const av=Object.assign(defaults(a),as.looks[i].values),ev=Object.assign(defaults(e),es.looks[i].values);
      exact(a.lookFor(id,av),e.lookFor(id,ev),'look '+id+'/'+i);
      for(const key of Object.keys(as.looks[i].values))if(typeof av[key]==='number')for(const offset of[-.0011,-.0009,0,.0009,.0011]){const ap={...av,[key]:av[key]+offset},ep={...ev,[key]:ev[key]+offset};exact(a.lookFor(id,ap),e.lookFor(id,ep),'numeric look boundary '+key);}
      for(const option of as.subject?.options||[]){const patch=option.values||{[as.subject.key]:option.value};exact(a.subjectFor(id,Object.assign({},av,patch)),e.subjectFor(id,Object.assign({},ev,patch)),'subject '+id+'/'+option.value);}
    }
  }
  for(const id of['unknown',null,undefined,'',0,'toString','__proto__'])for(const value of[null,undefined,false,{},[]]){exact(attempt(()=>a.lookFor(id,value)),attempt(()=>e.lookFor(id,value)),'unknown look');exact(attempt(()=>a.subjectFor(id,value)),attempt(()=>e.subjectFor(id,value)),'unknown subject');}
});
// Eighteen ordered migration steps against the frozen original, including old
// golden saves and generated inactive looks. No input is serialized by policy.
const golden=JSON.parse(readFileSync(new URL('./fixtures/settings-golden.json',import.meta.url),'utf8'));
function migration(c,saved,extras={}){const d=defaults(c),s=structuredClone(saved),m=Object.assign({},d,s,structuredClone(extras)),beforeWorlds=m.worlds;const result=c.migrateSettings(m,s,d);assert.equal(result,m);if(beforeWorlds)assert.equal(m.worlds,beforeWorlds);return m;}
pair((a,e)=>{for(const fixture of golden.fixtures)exact(migration(a,fixture.saved),migration(e,fixture.saved),'golden migration '+fixture.name);});
for(const scene of['signal','spectrum','liquid','shapes','paper','sketch','daydream','skate','water','cloud','prism','constellation'])for(const flags of[false,true])pair((a,e)=>{
  const saved={ground:scene,world:scene,signalSource:'glass',overflowContent:'invalid',walkMode:'overflow',roomLight:1,pet:'invalid',trekCharacter:'invalid',preset:'flow',colorMode:'spectrum',prismObject:'logo',prismLighting:'daylight',prismMaterial:'invalid',constellationCenter:'tim',roomLightV2:flags,printV2:flags,printV3:flags,flowColorV1:flags,poolOpeningV1:flags,constellationLogoV1:flags,liquidMotion:1,spectrumSpread:2,daydreamFilm:3,worlds:{signal:{signalSource:'water'},pool:{roomLight:1},skate:{walkMode:'overflow',kept:7},prism:{prismObject:'invalid',prismLighting:'invalid',prismMaterial:'invalid'},cloud:{preset:'flow',colorMode:'spectrum'},constellation:{constellationCenter:'tim'},daydream:{},spectrum:{},liquid:{}}};
  exact(migration(a,saved),migration(e,saved),'retired and inactive migration '+scene+'/'+flags);
});
// Public method replacement does not alter the original closed-map operations;
// returned live specs and scene records continue to affect subsequent policy.
pair((a,e)=>{
  for(const c of[a,e]){const scene=c.byId('pool');scene.looks.unshift({id:'first custom',name:'Custom',values:{roomLight:.23}});c.settingSpec('roomLight').max=.25;c.byId=()=>{throw Error('public byId replacement');};c.settingSpec=()=>{throw Error('public settingSpec replacement');};}
  exact(a.lookFor('pool',{roomLight:.23}),e.lookFor('pool',{roomLight:.23}),'captured closed scene map');exact(a.clampSetting('roomLight',.9),e.clampSetting('roomLight',.9),'live closed spec');
});
// Getter traces prove numeric clamp's two min reads, captured max value, and
// IndexOf callee capture before a migrated property's getter.
for(const mode of['number','option','migration']){
  const inspect=actual=>{const c=catalog(actual),calls=[];if(mode==='number'){
      const spec=c.settingSpec('roomLight');
      Object.defineProperties(spec,{
        min:{get(){calls.push('min');return calls.filter(v=>v==='min').length===1?0:{valueOf(){calls.push('coerce min');return .1;}};}},
        max:{get(){calls.push('max');return {valueOf(){calls.push('coerce max');return .8;}};}},
      });
      return {value:c.clampSetting('roomLight',.5),calls};
    }
    const spec=c.settingSpec('pet'),options=spec.options;Object.defineProperty(options,'indexOf',{configurable:true,get(){calls.push('indexOf');return function(value){calls.push('call '+String(value));assert.equal(this,options);return Array.prototype.indexOf.call(this,value);};}});
    if(mode==='option')return {value:c.clampSetting('pet','ball'),calls};
    const m=defaults(c);Object.defineProperty(m,'pet',{configurable:true,enumerable:true,get(){calls.push('pet');Object.defineProperty(options,'indexOf',{configurable:true,value(){throw Error('replacement must not run');}});return 'ball';}});c.migrateSettings(m,{roomLightV2:true,printV2:true,printV3:true,flowColorV1:true,poolOpeningV1:true,constellationLogoV1:true},defaults(c));return calls;};
  exact(inspect(true),inspect(false),'callee/coercion '+mode);
}
// forSceneLooks captures both array elements before callbacks, preserves alias
// identity (same object is visited twice), and propagates callback errors.
for(const aliased of[false,true]){
  const inspect=actual=>{const c=catalog(actual),calls=[],m={worlds:{pool:{id:'old'}}};if(aliased)m.worlds.pool=m;const previous=m.worlds.pool;c.forSceneLooks(m,'pool',function(look){assert.equal(this,undefined);calls.push(look===m?'live':look.id);if(calls.length===1)m.worlds={pool:{id:'new'}};else assert.equal(look,previous);});return calls;};exact(inspect(true),inspect(false),'captured looks '+aliased);
}
for(const actual of[true,false]){const c=catalog(actual),error={sentinel:true};assert.throws(()=>c.forSceneLooks({worlds:{pool:{}}},'pool',()=>{throw error;}),v=>v===error);}
// Exact matching: first match wins; look keys exclude inherited fields while
// subject option matching includes them. Number tolerance is intentionally
// asymmetric by type and excludes NaN and infinities.
for(const value of[-Infinity,Infinity,NaN,-0,0,.001,1.001,1.0009999999999999,'1',null,undefined]){
  const inspect=actual=>{const c=catalog(actual),scene=c.byId('pool');scene.looks=[{id:'boundary',values:{tone:value}}];scene.subject={key:'subject',options:[{value:'selected',values:{tone:value}}]};return [c.lookFor('pool',{tone:value}),c.subjectFor('pool',{tone:value})];};exact(inspect(true),inspect(false),'nonfinite matching '+String(value));
}
{
  const inspect=actual=>{const c=catalog(actual),scene=c.byId('pool'),look=Object.assign(Object.create({inherited:'different'}),{roomLight:.5}),option=Object.assign(Object.create({inherited:'expected'}),{pet:'ball'});scene.looks=[{id:'own only',values:look}];scene.subject={key:'pet',options:[{value:'chosen',values:option}]};return [c.lookFor('pool',{roomLight:.5,pet:'ball'}),c.subjectFor('pool',{pet:'ball'}),c.subjectFor('pool',{pet:'ball',inherited:'expected'})];};exact(inspect(true),inspect(false),'inherited matching keys');
}
// A property's getter may mutate the remaining for-in keys or replace a later
// look; the browser iteration boundary must retain native enumeration behavior.
{
  const inspect=actual=>{const c=catalog(actual),scene=c.byId('pool'),calls=[],want={first:1,second:2};scene.subject=undefined;scene.looks=[{id:'old',values:want}];const values={get first(){calls.push('first');delete want.second;scene.looks[0]={id:'replacement',values:{}};return 1;},get second(){throw Error('deleted field must not read');}};return {value:c.lookFor('pool',values),calls};};exact(inspect(true),inspect(false),'live iterator and matched record');
}
{
  const inspect=actual=>{const c=catalog(actual),scene=c.byId('pool'),calls=[],subject={key:'pet',options:[]};scene.subject=subject;scene.looks=[{id:'empty',values:{extra:123}}];subject.options.forEach=function(fn){assert.equal(this,subject.options);calls.push('custom iterator');fn({values:{extra:true}});};return {value:c.lookFor('pool',{}),calls};};exact(inspect(true),inspect(false),'custom subject iteration');
}
// Dynamic length coercion uses relational semantics (including BigInt), and
// numeric clamps retain signed zero and NaN bounds exactly.
for(const length of[NaN,undefined,0,1,'1',1n]){
  const inspect=actual=>{const c=catalog(actual),scene=c.byId('pool');scene.subject=undefined;scene.looks={0:{id:'custom length',values:{}},length};return c.lookFor('pool',{});};exact(inspect(true),inspect(false),'custom length '+String(length));
}
for(const [min,max,value]of[[-1,-0,0],[-0,0,-0],[NaN,1,.5],[0,NaN,.5]]){
  const inspect=actual=>{const c=catalog(actual),spec=c.settingSpec('roomLight');spec.min=min;spec.max=max;return c.clampSetting('roomLight',value);};exact(inspect(true),inspect(false),'IEEE clamp bounds');
}
{
  const inspect=actual=>{const c=catalog(actual),calls=[],m=defaults(c),worlds={skate:{walkMode:'overflow',custom:5}};m.ground='skate';m.walkMode='overflow';Object.defineProperty(m,'worlds',{enumerable:true,get(){calls.push('worlds');return worlds;}});Object.defineProperty(m,'roomLight',{enumerable:true,configurable:true,get(){calls.push('roomLight');return .2;}});c.migrateSettings(m,{printV2:true,printV3:true,flowColorV1:true,poolOpeningV1:true,constellationLogoV1:true},defaults(c));return {calls,worlds,ground:m.ground};};exact(inspect(true),inspect(false),'migration repeated getter order');
}
// A failure after an early migration leaves those writes intact, and unrelated
// saved/default getters are evaluated only when the matching step needs them.
{
  const inspect=actual=>{const c=catalog(actual),calls=[],m={get worlds(){calls.push('worlds');return null;}},s={get roomLightV2(){calls.push('saved room');throw Error('saved failure');}};const result=attempt(()=>c.migrateSettings(m,s,{}));return {result,calls,keys:Object.keys(m),source:m.signalSource};};exact(inspect(true),inspect(false),'ordered failure state');
}
let seed=0x617ab2c1;const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
pair((a,e)=>{for(let i=0;i<160;i++){const ids=['pool','cloud','prism','constellation','skate','water','paper','shapes','daydream'],id=ids[Math.floor(random()*ids.length)];const saved={world:id,ground:id,roomLight:random()<.3?1:random(),print:random(),pet:random()<.5?'ball':'invalid',trekCharacter:random()<.5?'dog':'bad',walkMode:random()<.5?'overflow':'nature',preset:'flow',colorMode:random()<.5?'spectrum':'primary',prismObject:random()<.5?'logo':'invalid',prismLighting:random()<.5?'daylight':'invalid',constellationCenter:'tim',worlds:{pool:{roomLight:random()<.5?1:.2},cloud:{preset:'flow',colorMode:'spectrum'}}};for(const flag of['roomLightV2','printV2','printV3','flowColorV1','poolOpeningV1','constellationLogoV1'])saved[flag]=random()<.5;exact(migration(a,saved),migration(e,saved),'generated migration '+i);}});
assert.throws(()=>readRustSceneCatalogCore({}),/missing/);assert.throws(()=>readRustSceneCatalogCore({...exports,note_scene_catalog_version:()=>9}),/unsupported/);assert.throws(()=>installRustSceneCatalog({},backend),/hook/);
assert.equal(exports.note_scene_catalog_live_requests(),0);
console.log(`PASS Rust scene catalog: ${comparisons} clamp, migration, matching and parser-time metadata checkpoints; live references, callbacks and failure scopes`);
