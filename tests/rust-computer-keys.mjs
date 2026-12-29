// Full key-event traces against the independent original controller. DOM events
// and normalization are controlled; existing note-inputs.cjs covers the real bus.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {attachComputerKeys as reference,KEYMAP} from './reference/computer-keys.mjs';
import {createRustComputerKeysBackend} from '../src/input/rust-computer-keys.js';
const module=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(module),[]);
const {exports}=new WebAssembly.Instance(module),backend=createRustComputerKeysBackend(exports);
let comparisons=0;const exact=(a,e,label)=>{assert.deepEqual(a,e,label);comparisons++;};
const live=()=>[exports.note_computer_keys_live(0),exports.note_computer_keys_live(1)];
exact([...backend.keymap],[...KEYMAP],'single Rust binding catalog');
function rig(attach=backend.attach,configure){
  const r={log:[],listeners:new Map(),hooks:new Map(),base:48,notes:[],active:new Map(),next:0,api:null};
  const call=(name,...args)=>{r.log.push([name,...args]);return r.hooks.get(name)?.(...args);};r.call=call;
  const target={addEventListener(name,fn){assert.equal(this,target);call('listen',name);r.listeners.set(name,fn);},removeEventListener(name,fn){assert.equal(this,target);call('unlisten',name);if(r.listeners.get(name)===fn)r.listeners.delete(name);}};r.target=target;
  const bus={};r.bus=bus;
  const methods={normalize(raw){assert.equal(this,bus);call('normalize',raw);const note={id:++r.next,midi:r.base+raw.offset,source:'computer'};r.notes.push(note);r.hooks.get('note')?.(note);return note;},
    on(note){assert.equal(this,bus);assert(r.notes.includes(note),'normalizer note object forwarded unchanged');r.active.set(note.midi,note.id);call('on',note.id,note.midi);},
    off(note){assert.equal(this,bus);r.active.delete(note.midi);call('off',note);}};
  for(const[name,fn]of Object.entries(methods))Object.defineProperty(bus,name,{configurable:true,get(){call('get.'+name);return fn;}});
  const host={};r.host=host;
  for(const[name,fn]of Object.entries({ensureAudio(){call('audio');},escape(){call('escape');},octave(delta){call('octave',delta);r.base+=delta*12;}}))Object.defineProperty(host,name,{configurable:true,get(){call('get.'+name);return function(...args){assert.equal(this,host);return fn(...args);};}});
  r.event=(key,extra={})=>{
    const data={key,repeat:false,metaKey:false,ctrlKey:false,altKey:false,...extra};
    const closest={};Object.defineProperty(closest,'closest',{get(){call('target.closest.get');return function(selector){assert.equal(this,closest);call('target.closest',selector);return data.editable?{}:null;};}});
    if(!('target'in data))data.target=closest;
    const event={};for(const field of ['repeat','metaKey','ctrlKey','altKey','key','target'])Object.defineProperty(event,field,{configurable:true,get(){call('event.'+field);return data[field];}});
    return event;
  };
  r.fire=(type,key,extra)=>r.listeners.get(type)?.(r.event(key,extra));
  configure?.(r);r.api=attach(target,bus,host);r.held=r.api.held;return r;
}
function state(r){return {held:[...r.api.held],active:[...r.active],base:r.base,log:r.log};}
function pair(label,task,configure){
  const e=rig(reference,configure),a=rig(backend.attach,configure);
  try{let ae,ee,at=false,et=false;try{task(e);}catch(error){et=true;ee=error;}try{task(a);}catch(error){at=true;ae=error;}
    exact(at,et,label+' throw');exact(ae?.message,ee?.message,label+' error');exact(state(a),state(e),label);
    assert.equal(a.api.held,a.held);assert.equal(e.api.held,e.held);
  }finally{a.hooks.clear();a.api.dispose();exact(live(),[0,0],label+' cleanup');}
}
for(const key of [...KEYMAP.keys(),'A','W','K','K','z','Z','x','Escape','escape','q','Dead','', '\ud800'])pair('binding '+key,r=>{r.fire('keydown',key);r.fire('keyup',key);});
for(const field of ['repeat','metaKey','ctrlKey','altKey','editable'])for(const key of ['a','x','Escape'])pair('gate '+field+' '+key,r=>r.fire('keydown',key,{[field]:true}));
pair('captured pitch across octave and modified release',r=>{r.fire('keydown','a');r.fire('keydown','A');r.fire('keydown','g',{repeat:true});r.fire('keydown','x');r.fire('keydown','s');r.fire('keyup','A',{metaKey:true,ctrlKey:true,altKey:true,repeat:true,editable:true});r.fire('keyup','S');});
pair('reset forgets without note release',r=>{r.fire('keydown','a');r.api.reset();r.fire('keyup','a');});
pair('editable inspection precedes the second key read',r=>{
  let key='a';const event=r.event('a');Object.defineProperty(event,'key',{get(){r.call('custom.key');return key;}});
  r.hooks.set('target.closest',()=>{key='s';});r.listeners.get('keydown')(event);r.fire('keyup','s');
});
// The keys playing something else (the drums: host.plays, src/input/keys-target.ts): no note starts, a held one still
// ends on its release, and it plays again once they play the instrument. Read after the target, before closest.
const elsewhere=r=>{r.playing=true;Object.defineProperty(r.host,'plays',{configurable:true,get(){r.call('get.plays');return function(){assert.equal(this,r.host);r.call('plays');return r.playing;};}});};
pair('plays false starts nothing; a held note still ends',r=>{r.fire('keydown','a');r.playing=false;r.fire('keydown','s');r.fire('keydown','x');r.fire('keyup','a');r.fire('keyup','s');r.playing=true;r.fire('keydown','d');r.fire('keyup','d');},elsewhere);
pair('editable short-circuits plays',r=>{r.playing=false;r.fire('keydown','a',{editable:true});r.fire('keydown','Escape');},elsewhere);
pair('nested same key during ensureAudio',r=>r.fire('keydown','a'),r=>{let entered=false;r.hooks.set('audio',()=>{if(!entered){entered=true;r.fire('keydown','a');}});});
pair('reset during normalization preserves resumed commit',r=>r.fire('keydown','a'),r=>{r.hooks.set('normalize',()=>r.api.reset());});
pair('keyup during normalization cannot release uncommitted key',r=>r.fire('keydown','a'),r=>{r.hooks.set('normalize',()=>r.fire('keyup','a'));});
pair('held before on and delete before off',r=>{r.fire('keydown','a');r.fire('keyup','a');},r=>{
  r.hooks.set('on',()=>r.call('held.on',[...r.api.held]));r.hooks.set('off',()=>r.call('held.off',[...r.api.held]));
});
pair('keyup inside on property lookup',r=>r.fire('keydown','a'),r=>{let once=false;r.hooks.set('get.on',()=>{if(!once){once=true;r.fire('keyup','a');}});});
pair('missing normalized MIDI still suppresses duplicate',r=>{r.fire('keydown','a');r.fire('keydown','a');r.fire('keyup','a');},r=>{r.hooks.set('note',note=>{note.midi=undefined;});});
pair('MIDI getter may reset before commit',r=>r.fire('keydown','a'),r=>{r.hooks.set('note',note=>Object.defineProperty(note,'midi',{get(){r.call('note.midi');r.api.reset();return 60;}}));});
for(const failure of ['event.repeat','event.metaKey','event.ctrlKey','event.altKey','event.key','event.target','target.closest.get','target.closest','get.ensureAudio','audio','get.normalize','normalize','get.on','on'])pair('throw '+failure,r=>r.fire('keydown','a'),r=>r.hooks.set(failure,()=>{throw Error(failure);}));
pair('on failure keeps captured pitch for keyup',r=>{assert.throws(()=>r.fire('keydown','a'),/on broke/);r.hooks.delete('on');r.fire('keyup','a');},r=>r.hooks.set('on',()=>{throw Error('on broke');}));
pair('off failure already forgot the key',r=>{r.fire('keydown','a');assert.throws(()=>r.fire('keyup','a'),/off broke/);r.hooks.delete('off');r.fire('keyup','a');},r=>r.hooks.set('off',()=>{throw Error('off broke');}));
let seed=0x7621a;const rand=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
for(let trace=0;trace<12;trace++){
  const keys=[...KEYMAP.keys(),'A','x','z','Escape','q'];
  const actions=Array.from({length:140},()=>({type:rand()<.6?'keydown':'keyup',key:keys[Math.floor(rand()*keys.length)],reset:rand()<.04,extra:{repeat:rand()<.08,ctrlKey:rand()<.06,editable:rand()<.06}}));
  // A pitch of its own for every note: where two keys share one, the Rust keys differ from the original (below).
  pair('generated trace '+trace,r=>{for(const action of actions){if(action.reset)r.api.reset();else r.fire(action.type,action.key,action.extra);}},r=>{r.hooks.set('note',note=>{note.midi=note.id;});});
}

// Explicit lifetime additions: source listener targets and bus objects can throw
// or reenter disposal; every cleanup is still attempted once, before state frees.
{
  const r=rig();r.fire('keydown','a');r.fire('keydown','s');
  const down=r.listeners.get('keydown');r.hooks.set('unlisten',()=>{throw Error('remove failed');});r.hooks.set('off',()=>{throw Error('off failed');});
  assert.throws(()=>r.api.dispose(),/remove failed/);exact(r.log.filter(x=>x[0]==='unlisten').map(x=>x[1]),['keydown','keyup'],'both removals attempted');
  exact(r.log.filter(x=>x[0]==='off').length,2,'all pitches released despite failures');exact([...r.api.held],[],'dispose clears held');
  const count=r.log.length;down(r.event('d'));r.api.dispose();assert.equal(r.log.length,count);exact(live(),[0,0],'dispose cleanup');
}
for(const callback of ['audio','get.normalize','normalize','get.on','on']){
  const r=rig();r.hooks.set(callback,()=>r.api.dispose());r.fire('keydown','a');assert.equal(r.active.size,0,callback+' cannot leave a voice');exact(live(),[0,0],callback+' disposed resume');
}
{
  const r=rig();r.fire('keydown','a');r.hooks.set('get.off',()=>r.api.dispose());r.fire('keyup','a');assert.equal(r.active.size,0);exact(r.log.filter(x=>x[0]==='off').length,1,'in-flight release completes once during disposal');exact(live(),[0,0],'release disposal');
}
{
  assert.throws(()=>rig(backend.attach,r=>{r.hooks.set('listen',name=>{if(name==='keyup')throw Error('attach failed');});r.hooks.set('unlisten',()=>{throw Error('cleanup failed');});}),/attach failed/);
  exact(live(),[0,0],'failed attach cleans native ownership');
}
// Unlike the original: two keys that snap to one pitch (In key) end it when the last one lets go.
{
  const r=rig(backend.attach,r=>{r.hooks.set('note',note=>{note.midi=62;});});
  const offs=()=>r.log.filter(x=>x[0]==='off').length;
  r.fire('keydown','a');r.fire('keydown','w');r.fire('keyup','a');exact(offs(),0,'still held by the other key');
  r.fire('keyup','w');exact(offs(),1,'the last key up ends it');r.api.dispose();
}
const startup=await import('../src/input/computer-keys.js?computer-keys-startup');
assert.throws(()=>startup.KEYMAP.size,/not been initialized/);assert.throws(()=>startup.attachComputerKeys({}, {}, {}),/not been initialized/);
const map=startup.KEYMAP;startup.installRustComputerKeys(backend);startup.installRustComputerKeys(backend);exact([...map],[...KEYMAP],'stable installed map');
assert.equal(startup.KEYMAP,map);let seen=0;map.forEach(function(value,key,receiver){assert.equal(this,backend);assert.equal(receiver,map);assert.equal(value,KEYMAP.get(key));seen++;},backend);assert.equal(seen,18);
assert.throws(()=>startup.installRustComputerKeys(backend),/already in use/);exact(live(),[0,0],'final ownership');
console.log('PASS Rust computer keys: '+comparisons+' exact catalog/event/reentry/lifetime checkpoints.');
