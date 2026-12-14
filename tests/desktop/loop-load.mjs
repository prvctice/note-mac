// Async load admission must not block gestures, independent cancellation or close.
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION as version} from '../../src/platform/protocol.generated.js';
const realTimer=globalThis.setTimeout,timers=new Map(),lifecycle=new Map(),commands=[],cancellations=[],loads=[];
let releaseCount=0,panics=0;
globalThis.setTimeout=(fn,ms,...args)=>[25,50,100].includes(ms)?(timers.set(ms,fn),0):realTimer(fn,ms,...args);
globalThis.window={addEventListener:(name,fn)=>lifecycle.set(name,fn)};
globalThis.document={body:{inert:false},getElementById:()=>null,addEventListener(){}};
const health={phase:'ready',ready:true,done:false,error:null,monitor:false,hardMuted:true};
globalThis.__TAURI__={core:{async invoke(name,args){
 if(name==='desktop_events')return {version,closeRequest:null,health,clock:null,events:[],receipts:{received:0,fault:null}};
 if(name==='desktop_state')return {version,revision:1,baseRevision:args.afterRevision,full:false,changes:[]};
 if(name==='desktop_meters')return {version,rms:0,peak:0,strips:[]};
 if(name==='desktop_release'){releaseCount++;return;}
 if(name==='desktop_panic'){panics++;return;}
 if(name==='desktop_cancel_loop_load'){cancellations.push(args.requestId);return true;}
 if(name==='desktop_command'){
  commands.push(args.message);
  if(args.message.type==='loadLoop')return new Promise((resolve,reject)=>loads.push({message:args.message,resolve,reject}));
 }
}}};
const client=await import('../../src/desktop/client.js');
const settle=async()=>{for(let n=0;n<20;n++)await Promise.resolve();};await settle();
Object.assign(client.snapshot,{...health,storage:{loading:false}});client.snapshot.audio={initialized:true};
const guard={revision:4,settingsRevision:7},document={version:2,length:4};
const outcome=promise=>promise.then(value=>({value}),error=>({error}));
const a=outcome(client.desktopLoadLoop(document,137,guard));await settle();assert.equal(loads.length,1);
await client.desktopSend({type:'tempo',bpm:151});assert.equal(commands.at(-1).type,'tempo','Gestures proceed while resources prepare');
const b=outcome(client.desktopLoadLoop(document,149,guard));await settle();assert.equal(loads.length,2);
assert(cancellations.includes(loads[0].message.requestId),'Replacement cancels the older request independently');
loads[0].reject(Error('superseded'));assert.match(String((await a).error),/superseded/);
loads[1].resolve({requestId:loads[1].message.requestId,revision:5,settingsRevision:8,tempo:149});assert.equal((await b).value.revision,5);
const abort=new AbortController(),c=outcome(client.desktopLoadLoop(document,137,guard,abort.signal));await settle();
abort.abort();await settle();assert(cancellations.includes(loads[2].message.requestId));loads[2].reject(Error('cancelled'));assert.match(String((await c).error),/cancelled/);
const d=outcome(client.desktopLoadLoop(document,137,guard));await settle();lifecycle.get('pagehide')();await settle();
assert.equal(releaseCount,1);assert(cancellations.includes(loads[3].message.requestId));loads[3].reject(Error('page hidden'));await d;
const e=outcome(client.desktopLoadLoop(document,137,guard));await settle();loads[4].resolve({requestId:'wrong',revision:5});assert.match(String((await e).error),/unrelated receipt/);
const early=new AbortController();early.abort();const before=loads.length;const cancelled=await outcome(client.desktopLoadLoop(document,137,guard,early.signal));
assert.equal(cancelled.error.name,'AbortError');assert.equal(loads.length,before,'Already aborted load cannot reach native admission');
assert.equal(panics,0,'Expected cancellation and load failures never panic the session');
assert.equal(client.desktopDiagnostics().pendingCommands,0,'A pending load does not consume a gesture command slot');
console.log('Native loop load adapter: independent edits, supersession, AbortSignal, pagehide release/cancel and matched completion receipts passed.');
