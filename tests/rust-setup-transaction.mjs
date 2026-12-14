// The real compiled Rust controller must await a host transaction and never
// perform legacy incremental mutation/rollback in explicitly transactional mode.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustSetupBackend} from '../src/record/rust-setup.js';
const exports=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
const backend=createRustSetupBackend(exports),setup={version:1,muted:false,settings:{instrument:'piano'},accompaniment:{id:'rain'},loop:{version:2}};
assert.throws(()=>backend.createTransactional({},undefined),/transaction is required/);
assert.throws(()=>backend.createTransactional({},{apply:null}),/transaction is required/);
const deferred=()=>{let resolve,reject;const promise=new Promise((yes,no)=>{resolve=yes;reject=no;});return {promise,resolve,reject};};
function fixture(apply,recording=false){
 let api;const calls=[];
 const host=new Proxy({recording(){return recording;}},{get(target,key){if(key!=='recording')throw Error('Unexpected legacy setup effect: '+String(key));return target[key];}});
 const transaction={apply(value,open,signal){assert.equal(this,transaction,'Native transaction receiver');calls.push({value,open,signal});return apply(value,open,signal,()=>api);}};
 api=backend.createTransactional(host,transaction);return {api,calls};
}
function clean(){assert.equal(exports.note_setup_live(0),0,'Controller resources return');assert.equal(exports.note_setup_live(1),0,'Operation resources return');}
{
 const wait=deferred(),r=fixture(()=>wait.promise);let settled=false;
 const pending=r.api.restore(setup).then(()=>{settled=true;});assert.equal(r.calls.length,1);assert.equal(r.calls[0].value,setup);assert.equal(r.calls[0].open,true);
 await Promise.resolve();assert.equal(settled,false,'Admission cannot satisfy restore');wait.resolve(true);await pending;
 assert.equal(settled,true);assert.equal(r.calls[0].signal.aborted,false);r.api.dispose();assert.equal(r.calls[0].signal.aborted,false,'Completed transactions are not cancelled later');clean();
}
{
 const r=fixture(async()=>false);await assert.rejects(r.api.restore(setup),/current setup is unchanged/);
 assert.equal(r.calls.length,1,'Native refusal cannot start a stale frontend rollback');assert.equal(await r.api.apply(setup,false),false);assert.equal(r.calls.at(-1).open,false);r.api.dispose();clean();
}
for(const synchronous of [false,true]){
 const error={native:'specific rejection'},r=fixture(()=>{if(synchronous)throw error;return Promise.reject(error);});
 await assert.rejects(r.api.restore(setup),value=>value===error);assert.equal(r.calls.length,1);r.api.dispose();clean();
}
{
 const r=fixture(async()=>true);
 for(const value of [null,{}, {...setup,version:2},{...setup,settings:null}])await assert.rejects(r.api.restore(value),/cannot be opened/);
 assert.equal(r.calls.length,0);r.api.dispose();clean();
 const recording=fixture(async()=>true,true);await assert.rejects(recording.api.restore(setup),/Finish your recording/);assert.equal(recording.calls.length,0);recording.api.dispose();clean();
}
for(const receipt of ['admitted',{accepted:true},undefined]){
 const r=fixture(async()=>receipt);await assert.rejects(r.api.restore(setup),/invalid host reply/);r.api.dispose();clean();
}
{
 const wait=deferred();let aborts=0;
 const r=fixture((_value,_open,signal)=>{signal.addEventListener('abort',()=>{aborts++;wait.reject(Error('native preparation cancelled'));},{once:true});return wait.promise;});
 const pending=r.api.restore(setup);assert.equal(r.calls.length,1);r.api.dispose();assert.equal(aborts,1);assert(r.calls[0].signal.aborted);await assert.rejects(pending,/disposed/);clean();
}
{
 const failures=[],listener=error=>failures.push(error);process.on('unhandledRejection',listener);
 const r=fixture((_value,_open,signal,api)=>{api().dispose();assert(signal.aborted);return Promise.reject(Error('already abandoned native preparation'));});
 await assert.rejects(r.api.restore(setup),/disposed/);await new Promise(resolve=>setTimeout(resolve,20));assert.deepEqual(failures,[]);process.removeListener('unhandledRejection',listener);clean();
}
{
 const old=createRustSetupBackend({...exports,note_setup_new_transactional:undefined});
 const normal=old.create({});normal.dispose();assert.throws(()=>old.createTransactional({}, {apply:async()=>true}),/transactions are missing/);clean();
}
const facade=await import('../src/record/setup.js?transactional-composition');
assert.throws(()=>facade.createTransactionalSetups({},{}),/not initialized/);facade.installRustSetups(backend);
const integrated=facade.createTransactionalSetups({recording:()=>false},{apply:async()=>true});assert.equal(await integrated.apply(setup,true),true);integrated.dispose();clean();
// The desktop's setups (src/desktop/setups.ts): native recall is not connected, so restore and both apply modes refuse
// before any legacy incremental host effect, and the controller's resources return.
{
 const {installRustSetups}=await import('../src/record/setup.js');
 const {createDesktopSetups}=await import('../src/desktop/setups.js');
 const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
 installRustSetups(createRustSetupBackend(core));
 const host=new Proxy({recording:()=>false},{get(target,key){assert.equal(key,'recording','No incremental release, load, settings or presentation effect');return target[key];}});
 const setups=createDesktopSetups(host),guarded={version:1,muted:false,settings:{instrument:'organ'},loop:{version:2}};
 await assert.rejects(setups.restore(guarded),/Native setup recall is not connected yet/);
 for(const open of [true,false])await assert.rejects(setups.apply(guarded,open),/current setup is unchanged/);
 setups.dispose();
 assert.throws(()=>setups.capture(),/disposed/);
 assert.equal(core.note_setup_live(0),0);assert.equal(core.note_setup_live(1),0);
}
console.log('Shared Rust setup transactions: completed async receipts, strict booleans, refusal without rollback, errors, disposal cancellation and legacy ABI compatibility passed; the desktop unconnected recall refuses before legacy effects.');
