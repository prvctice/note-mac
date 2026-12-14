/* Browser object and callback host for the shared application store. Rust owns
   comparisons, stamps, subscriptions and delivery; this boundary owns JS object
   identity, object spread/JSON behavior, persistence and microtask scheduling. */
import type {AppState, SessionState, StoreOptions, SubscribeOptions, StatePath} from './store.js';
import type {Settings} from './settings.js';
import type {RustStore, StoreBackend} from './store-backend.js';
export interface RustStoreCore {
  memory: WebAssembly.Memory;
  note_store_version(): number; note_store_new(): number; note_store_free(id: number): void;
  note_store_request(owner: number): number; note_store_input(id: number, length: number): number; note_store_step(id: number): number;
  note_store_output(id: number): number; note_store_output_len(id: number): number; note_store_request_free(id: number): void;
}
const FUNCTIONS=['note_store_version','note_store_new','note_store_free','note_store_request','note_store_input','note_store_step','note_store_output','note_store_output_len','note_store_request_free'] as const;
export function readRustStoreCore(exports: WebAssembly.Exports): RustStoreCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust application store is missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust application store is missing its memory.');
  const core=exports as unknown as RustStoreCore;
  if(core.note_store_version()!==1)throw new Error('Rust application store has an unsupported ABI version; rebuild the website.');
  return core;
}
type Wire={kind:string;value?:unknown};
const none:Wire={kind:'none'},reply=(kind:string,value:unknown):Wire=>({kind,value});
function wireString(value:string):string {let out='';for(let i=0;i<value.length;i++){const unit=value.charCodeAt(i);if(unit===0xfdd0){out+='\ufdd0e';continue;}if(unit>=0xd800&&unit<=0xdbff&&i+1<value.length){const next=value.charCodeAt(i+1);if(next>=0xdc00&&next<=0xdfff){out+=value[i]+value[++i];continue;}}out+=unit>=0xd800&&unit<=0xdfff?'\ufdd0u'+unit.toString(16):value[i];}return out;}
const hostString=(value:string):string=>value.replace(/\ufdd0(e|u[0-9a-f]{4})/g,(_match,code:string)=>code==='e'?'\ufdd0':String.fromCharCode(parseInt(code.slice(1),16)));
// IDs remain stable for comparisons between batches. Objects/functions are weak
// keys; only currently executing commands and live store entries retain objects.
class Identities {
  private objects=new WeakMap<object,number>();
  private primitives=new Map<unknown,number>();
  private next=0;
  id(value:unknown):number {const map=(typeof value==='object'&&value!==null)||typeof value==='function'?this.objects:this.primitives;let id=map.get(value as object);if(id===undefined){id=++this.next;map.set(value as object,id);}return id;}
  clear():void{this.objects=new WeakMap();this.primitives.clear();}
}
class References {
  private readonly values=new Map<number,unknown>();
  constructor(private readonly identities:Identities){}
  encode(value:unknown):Wire {
    if(value===undefined)return {kind:'undefined'};if(value===null)return {kind:'null'};
    if(typeof value==='boolean')return reply('bool',value);
    if(typeof value==='number')return reply('number',Object.is(value,-0)?'-0':String(value));
    if(typeof value==='string')return reply('text',Array.from({length:value.length},(_,i)=>value.charCodeAt(i)));
    const id=this.identities.id(value);this.values.set(id,value);return reply('reference',{id,truthy:!!value});
  }
  decode(value:Wire):unknown {switch(value.kind){case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);case 'text':return(value.value as number[]).map(v=>String.fromCharCode(v)).join('');case 'reference':return this.values.get((value.value as {id:number}).id);case 'list':return(value.value as Wire[]).map(v=>this.decode(v));case 'object':return Object.fromEntries((value.value as [string,Wire][]).map(([k,v])=>[k,this.decode(v)]));default:throw new Error('Rust application store returned an unknown value.');}}
}
type Entry={kind:'keys';paths:readonly string[];fn:(state:AppState,changed:readonly string[])=>void;since:number}|{kind:'select';select:(state:AppState)=>unknown;fn:(value:unknown,previous:unknown)=>void;equals:(a:unknown,b:unknown)=>boolean;last:unknown};
interface Call {refs:References;entries:Map<number,Entry>;target?:readonly StatePath[]|((state:AppState)=>unknown);fn?:(...args:never[])=>void;options?:SubscribeOptions<unknown>}
export function createRustStoreBackend(exports:WebAssembly.Exports):StoreBackend {
  const core=readRustStoreCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  function run(id:number,command:Wire,c:Call,effect:(action:Wire,c:Call)=>Wire,check=():void=>{}):unknown {
    check();const request=core.note_store_request(id);if(!request)throw new Error('The Rust application store has been disposed.');let input:unknown={command};
    try{for(;;){check();const bytes=encoder.encode(JSON.stringify(input,(_key,v:unknown)=>typeof v==='string'?wireString(v):v)),pointer=core.note_store_input(request,bytes.length);new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);
      if(core.note_store_step(request)!==1)throw new Error('Rust application store could not decode a command or host reply.');
      const action=JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_store_output(request),core.note_store_output_len(request))),(_key,v:unknown)=>typeof v==='string'?hostString(v):v) as Wire;
      if(action.kind==='complete'){const out=action.value as Wire;return out.kind==='value'?c.refs.decode(out.value as Wire):out.value;}
      if(action.kind==='failed'){const error=action.value as Wire;if(error.kind==='host')throw c.refs.decode(error.value as Wire);if(error.kind==='disposed')throw new Error('The Rust application store has been disposed.');if(error.kind==='missingSnapshot')throw new TypeError("Cannot read properties of null (reading '"+error.value+"')");throw new Error('Rust application store received an invalid host reply.');}
      if(action.kind!=='effect')throw new Error('Rust application store did not produce an effect.');
      try{input={reply:effect(action.value as Wire,c)};}catch(error){input={reply:reply('thrown',c.refs.encode(error))};}
    }}finally{core.note_store_request_free(request);}
  }
  function initialSession():SessionState {const id=core.note_store_new(),c={refs:new References(new Identities()),entries:new Map<number,Entry>()};try{return run(id,{kind:'initialSession'},c,()=>{throw new Error('Unexpected initial session host effect.');}) as SessionState;}finally{core.note_store_free(id);}}
  function create(options:StoreOptions={}):RustStore {
    let settings=options.settings||{},session={...initialSession(),...options.session},state:AppState={settings,session};
    const identities=new Identities(),entries=new Map<number,Entry>();
    let schedule:((fn:()=>void)=>void)|undefined=options.schedule||(fn=>queueMicrotask(fn));
    let rethrow:((error:unknown)=>void)|undefined=options.rethrow||(error=>{if(typeof reportError==='function')reportError(error);else setTimeout(()=>{throw error;});});
    let sourceOptions:StoreOptions|undefined=options;options={};
    const id=core.note_store_new();let disposed=false;
    const check=():void=>{if(disposed)throw new Error('The Rust application store has been disposed.');};
    const call=():Call=>({refs:new References(identities),entries:new Map()});
    const entry=(c:Call,id:number):Entry=>c.entries.get(id)||entries.get(id)!;
    function effect(action:Wire,c:Call):Wire {
      const value=action.value,read=(v:Wire):unknown=>c.refs.decode(v),field=(v:unknown):Wire=>reply('value',c.refs.encode(v));
      switch(action.kind){
        case 'fetch':return field(value==='settings'?settings:value==='session'?session:state);
        case 'keys':return reply('keys',Object.keys(read(value as Wire) as object));
        case 'read':{const v=value as {object:Wire;key:string};return field((read(v.object) as Record<string,unknown>)[v.key]);}
        case 'hasOwn':{const v=value as {object:Wire;key:string};return reply('bool',Object.prototype.hasOwnProperty.call(read(v.object),v.key));}
        case 'isObject':{const v=read(value as Wire);return reply('bool',v!==null&&typeof v==='object');}
        case 'isArray':return reply('bool',Array.isArray(read(value as Wire)));
        case 'fingerprint':{let print:unknown;try{print=JSON.stringify(read(value as Wire));}catch(_){print=String(Math.random());}return field(print);}
        case 'assignSettings':{const v=value as {target:Wire;patch:Wire};Object.assign(read(v.target) as object,read(v.patch));return none;}
        case 'mergeSession':session={...session,...read(value as Wire) as Partial<SessionState>};state={settings,session};return none;
        case 'replaceSettings':settings=read(value as Wire) as Settings;state={settings,session};return none;
        case 'persist':sourceOptions!.persist?.(settings,read(value as Wire) as boolean);return none;
        case 'schedule':schedule!(notify);return none;
        case 'prepareKeys':{const e:Entry={kind:'keys',paths:[...c.target as readonly StatePath[]],fn:c.fn as Entry['fn'] as (state:AppState,changed:readonly string[])=>void,since:0};entries.set(value as number,e);return reply('keys',e.paths);}
        case 'prepareSelect':{const target=c.target as (state:AppState)=>unknown;const e:Entry={kind:'select',select:target,fn:c.fn as (value:unknown,previous:unknown)=>void,equals:c.options?.equals||Object.is,last:target(state)};entries.set(value as number,e);return none;}
        case 'setSince':{const v=value as {id:number;version:number};(entries.get(v.id) as Extract<Entry,{kind:'keys'}>).since=v.version;return none;}
        case 'remove':entries.delete(value as number);return none;
        case 'captureEntry':c.entries.set(value as number,entries.get(value as number)!);return none;
        case 'entryKind':return field(entry(c,value as number).kind);
        case 'entrySince':return field((entry(c,value as number) as Extract<Entry,{kind:'keys'}>).since);
        case 'entryPaths':return field((entry(c,value as number) as Extract<Entry,{kind:'keys'}>).paths);
        case 'pathLength':return field((read(value as Wire) as readonly string[]).length);
        case 'pathHas':{const v=value as {paths:Wire;index:number};return reply('bool',v.index in (read(v.paths) as readonly string[]));}
        case 'pathGet':{const v=value as {paths:Wire;index:number};return field((read(v.paths) as readonly string[])[v.index]);}
        case 'pathStarts':{const v=value as {path:Wire;prefix:string};return reply('bool',!!(read(v.path) as {startsWith(prefix:string):unknown}).startsWith(v.prefix));}
        case 'pathPrefix':{const v=value as {path:Wire;suffix:string};return field((read(v.path) as string)+v.suffix);}
        case 'select':return field((entry(c,value as number) as Extract<Entry,{kind:'select'}>).select(state));
        case 'last':return field((entry(c,value as number) as Extract<Entry,{kind:'select'}>).last);
        case 'equals':{const v=value as {id:number;last:Wire;value:Wire};return reply('bool',!!(entry(c,v.id) as Extract<Entry,{kind:'select'}>).equals(read(v.last),read(v.value)));}
        case 'setLast':{const v=value as {id:number;value:Wire};(entry(c,v.id) as Extract<Entry,{kind:'select'}>).last=read(v.value);return none;}
        case 'notifyKeys':{const v=value as {id:number;changed:string[]};(entry(c,v.id) as Extract<Entry,{kind:'keys'}>).fn(state,v.changed);return none;}
        case 'notifySelect':{const v=value as {id:number;value:Wire;previous:Wire};(entry(c,v.id) as Extract<Entry,{kind:'select'}>).fn(read(v.value),read(v.previous));return none;}
        case 'rethrow':rethrow!(read(value as Wire));return none;
        default:throw new Error('Rust application store returned an unknown host effect: '+action.kind);
      }
    }
    const execute=(command:Wire,c=call()):unknown=>run(id,command,c,effect,check);
    const withValue=(kind:string,value:unknown):unknown=>{const c=call();return execute({kind,value:c.refs.encode(value)},c);};
    // The scheduler receives the exact stable public notify function, as before.
    // A queued microtask becomes inert after explicit disposal.
    function notify():void {if(!disposed)execute({kind:'notify'});}
    const api:RustStore={
      get:()=>execute({kind:'get'}) as AppState,
      set:patch=>{withValue('set',patch);},
      setSession:patch=>{withValue('setSession',patch);},
      adoptSettings:<T extends Settings>(next:T):T=>withValue('adopt',next) as T,
      commitSettings:({now=false}={})=>{withValue('commit',now);},
      subscribe(target:readonly StatePath[]|((state:AppState)=>unknown),fn:(...args:never[])=>void,opts?:SubscribeOptions<unknown>){const c=call();c.target=target;c.fn=fn;c.options=opts;const subscription=execute({kind:typeof target==='function'?'subscribeSelect':'subscribeKeys'},c) as number;return ()=>{if(!disposed)execute({kind:'unsubscribe',value:subscription});};},
      notify,backend:'rust',
      dispose(){if(disposed)return;disposed=true;core.note_store_free(id);entries.clear();identities.clear();sourceOptions=undefined;schedule=undefined;rethrow=undefined;settings={};session=undefined as unknown as SessionState;state=undefined as unknown as AppState;},
    } as RustStore;
    return api;
  }
  return {initialSession,create};
}
