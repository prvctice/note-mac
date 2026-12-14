// Compare the actual Rust/WASM catalog and host reads with the frozen original API.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import * as reference from './reference/audio-instruments.mjs';
import {createRustInstrumentCatalogBackend, readRustInstrumentCatalogCore} from '../src/audio/rust-instrument-catalog.js';
const module = new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const {exports:core} = new WebAssembly.Instance(module), actual = createRustInstrumentCatalogBackend(core);
let comparisons = 0;
function exact(a, b, label) { assert.deepEqual(a, b, label); comparisons++; }
function outcome(fn) {
  try { return {value:fn()}; } catch (error) { return {error:error.name, message:error.message}; }
}
const metadata = api => api.list.map(record => Object.fromEntries(Object.entries(record).filter(([,v]) => typeof v !== 'function')));
exact(metadata(actual), metadata(reference), 'authored metadata and menu order');
exact(actual.ids, reference.ids, 'IDs'); exact(actual.FALLBACK, reference.FALLBACK, 'fallback');
assert(Object.isFrozen(actual.list));
assert.equal(actual.byId('lofi').soundDefaults, actual.byId('ice').soundDefaults, 'shared mutable SOFT object identity');
assert.notEqual(actual.byId('piano').controls, actual.byId('glass').controls, 'each controls array remains separate');
const numbers = [-Infinity,-2000,-1,-.1,-0,0,.001,.05,.2,.4,.7,1.2,1.6,2,700,3000,Infinity,NaN];
for (const id of reference.ids) {
  const a=actual.byId(id), e=reference.byId(id);
  assert.equal(actual.resolve(id),a); assert(Object.isFrozen(a)); assert(Object.isFrozen(a.controls));
  exact(Object.keys(a), Object.keys(e), id+' record property order');
  for (const n of numbers) {
    exact(a.releaseSeconds(n),e.releaseSeconds(n),id+' release seconds '+n);
    exact(a.releaseFromDisplay(n),e.releaseFromDisplay(n),id+' release inverse '+n);
    exact(actual.releaseTime(id,n),reference.releaseTime(id,n),id+' clamped release '+n);
  }
  for (const n of [undefined,null,false,true,'',' .7 ','0x10',{},[],[.7],1n,Symbol('value')]) {
    exact(outcome(()=>a.releaseSeconds(n)),outcome(()=>e.releaseSeconds(n)),id+' release coercion');
    exact(outcome(()=>a.releaseFromDisplay(n)),outcome(()=>e.releaseFromDisplay(n)),id+' inverse coercion');
    exact(outcome(()=>actual.releaseTime(id,n)),outcome(()=>reference.releaseTime(id,n)),id+' setting coercion');
  }
  for (const attack of [undefined,null,false,true,-0,0,16,120,400,NaN,Infinity,-Infinity,'8',8n,200n,Symbol('attack')]) {
    function minimum(api) { const settings={instrument:id,attackMs:attack}; return outcome(()=>{assert.equal(api.applyMinimums(settings),settings);return settings;}); }
    exact(minimum(actual),minimum(reference),id+' minimum and original object');
  }
}
const oldWarn=console.warn;
try {
  console.warn=()=>{};
  const live={attackMs:16,releaseMs:700,brightness:8500,organRegistration:'jazz'};
  for (const instrument of [...reference.ids,'future']) for (const id of reference.ids)
    for (const stored of [undefined,null,{}, {attackMs:300,releaseMs:900,brightness:6200},
      {attackMs:null,releaseMs:undefined,brightness:0}, {attackMs:NaN,releaseMs:-0,brightness:Infinity},
      {attackMs:'250',releaseMs:{opaque:true},brightness:null}, false,0,1,'']) {
      const settings={instrument,...live,instrumentSounds:{[id]:stored}};
      exact(actual.sound(settings,id),reference.sound(settings,id),'live/stashed/default/missing sound');
    }
} finally { console.warn=oldWarn; }

// Read counts are observable. Probes can change between reads; coercing attack
// can mutate later fields or reenter sound resolution. No request is retained.
function observed(api,{selected='glass',id='waves',first=12,second=12,fail,reenter=false}={}) {
  const calls=[], failure={marker:'original thrown object'}; let count=0, release=700;
  const stored={
    get attackMs(){calls.push('stored attack '+count);if(fail==='attack'+count++)throw failure;return count===1?first:count===2?second:{valueOf(){calls.push('attack number');release=1234;if(fail==='number')throw failure;if(reenter)api.sound({instrument:'glass',attackMs:16,releaseMs:700,brightness:8500},'glass');return 300;}};},
    get releaseMs(){calls.push('stored release');if(fail==='release')throw failure;return release;},
    get brightness(){calls.push('stored brightness');if(fail==='brightness')throw failure;return {opaque:true};},
  };
  const sounds=new Proxy({[id]:stored},{get(target,key){calls.push('stored lookup '+String(key));if(fail==='lookup')throw failure;return target[key];}});
  const settings={
    get instrument(){calls.push('selected');if(fail==='selected')throw failure;return selected;},
    get instrumentSounds(){calls.push('sounds');if(fail==='sounds')throw failure;return sounds;},
    get attackMs(){calls.push('live attack');return 16;},
    get releaseMs(){calls.push('live release');return 700;},
    get brightness(){calls.push('live brightness');return 8500;},
    get organRegistration(){calls.push('registration');if(fail==='registration')throw failure;return 'jazz';},
  };
  let result;
  try { result=api.sound(settings,id); } catch(error) { assert.equal(error,failure);result='original failure'; }
  return {calls,result};
}
for(const selected of ['glass','waves'])for(const first of [undefined,null,0,12])for(const second of [undefined,null,12])
  for(const fail of [undefined,'selected','sounds','lookup','attack0','attack1','attack2','number','release','brightness','registration'])
    exact(observed(actual,{selected,first,second,fail,reenter:true}),observed(reference,{selected,first,second,fail,reenter:true}),'ordered property/coercion/failure/reentry');

// Warning identity and exceptions remain host behavior, including symbols and
// hostile conversion/console callbacks. The fallback record itself stays stable.
function warnings(api) {
  const calls=[],warn=console.warn,object={toString(){calls.push('toString');return 'unknown';}},symbol=Symbol('unknown');
  console.warn=message=>calls.push(message);
  try { for(const id of [undefined,undefined,null,NaN,NaN,'future','future',object,object,symbol,symbol])assert.equal(api.resolve(id),api.byId('rhodes')); }
  finally {console.warn=warn;}
  return calls;
}
// Fresh modules keep the two warning sets equally unobserved.
const freshReference=await import('./reference/audio-instruments.mjs?warning-set');
exact(warnings(createRustInstrumentCatalogBackend(core)),warnings(freshReference),'unknown warning identity and coercion');
for(const id of [undefined,null,'future',{},Symbol('unknown')]) {
  exact(actual.has(id),reference.has(id),'strict ID membership');
  exact(outcome(()=>actual.byId(id)),outcome(()=>reference.byId(id)),'strict lookup failure');
}
const defaults={marker:true};assert.equal(actual.soundDefaults('piano',defaults),defaults);
const oldSoft=actual.byId('lofi').soundDefaults.releaseMs;
actual.byId('lofi').soundDefaults.releaseMs=1234;
assert.equal(actual.soundDefaults('ice',defaults).releaseMs,1234);
assert.equal(actual.sound({instrument:'glass',attackMs:16,releaseMs:700,brightness:8500},'ice').releaseMs,1234);
actual.byId('lofi').soundDefaults.releaseMs=oldSoft;
assert.throws(()=>readRustInstrumentCatalogCore({}),/missing/);
assert.throws(()=>readRustInstrumentCatalogCore({...core,note_catalog_version:()=>9}),/unsupported/);
const startup=await import('../src/audio/audio-instruments.js?catalog-startup');
const list=startup.list,ids=startup.ids;
assert.throws(()=>startup.resolve('piano'),/not been initialized/);
assert.throws(()=>list.length,/not been initialized/);
assert.throws(()=>Object.keys(ids),/not been initialized/);
startup.installRustInstrumentCatalog(actual);
assert.equal(startup.list,list);assert.equal(startup.ids,ids);assert(Object.isFrozen(list));
exact(metadata(startup),metadata(reference),'installed catalog');
assert.equal(startup.byId('glass'),actual.byId('glass'));
assert.throws(()=>startup.installRustInstrumentCatalog(actual),/already initialized/);
assert.equal(core.note_catalog_sound_next(0,999,0),-1);
console.log(`PASS Rust instrument catalog: ${comparisons} exact metadata, release, resolution and property-order comparisons`);
