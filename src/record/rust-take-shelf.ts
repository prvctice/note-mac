/* Rust directs shelf policy; this adapter retains the one mutable take array,
   storage/media identity, actual collection traversal and explicit await points. */
import type {TakeShelfBackend,TakeShelfHost,TakeShelf,Take,TakeContent,PCM,PCMStats} from './takes.js';
type Wire={kind:string;value?:unknown};
type ObjectLike=Record<PropertyKey,unknown>;
type Scope={id:number;refs:unknown[];done:boolean};
type Captured={receiver:unknown;method:unknown;awaitResult:boolean};
const wire=(kind:string,value?:unknown):Wire=>({kind,value});
export interface RustTakeShelfCore {
  memory:WebAssembly.Memory;
  note_take_shelf_version():number;note_take_shelf_new():number;note_take_shelf_free(id:number):void;
  note_take_shelf_request(owner:number):number;note_take_shelf_request_free(id:number):void;
  note_take_shelf_input(id:number,length:number):number;note_take_shelf_step(id:number):number;
  note_take_shelf_output(id:number):number;note_take_shelf_output_len(id:number):number;note_take_shelf_live(kind:number):number;
  note_take_stats_new():number;note_take_stats_free(id:number):void;note_take_stats_capacity():number;
  note_take_stats_input(id:number):number;note_take_stats_frames(id:number,frames:number):number;
  note_take_stats_push(id:number,count:number):number;note_take_stats_finish(id:number,rate:number,secondsRate:number):number;
  note_take_stats_value(id:number,field:number):number;
}
const FUNCTIONS=['note_take_shelf_version','note_take_shelf_new','note_take_shelf_free','note_take_shelf_request','note_take_shelf_request_free',
  'note_take_shelf_input','note_take_shelf_step','note_take_shelf_output','note_take_shelf_output_len','note_take_shelf_live',
  'note_take_stats_new','note_take_stats_free','note_take_stats_capacity','note_take_stats_input','note_take_stats_frames','note_take_stats_push','note_take_stats_finish','note_take_stats_value'] as const;
export function readRustTakeShelfCore(exports:WebAssembly.Exports):RustTakeShelfCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust take shelf is missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust take shelf is missing its memory.');
  const core=exports as unknown as RustTakeShelfCore;if(core.note_take_shelf_version()!==1)throw new Error('Rust take shelf has an unsupported ABI; rebuild the website.');return core;
}
const MESSAGES:Record<string,string>={disposed:'The Rust take shelf has been disposed.',invalidReply:'Rust take shelf received an invalid host reply.',missingContent:'This recording is no longer in browser storage.',recording:'Finish your recording before deleting recordings.',saving:'Wait until these recordings finish saving.',deleteFailed:'Could not delete these recordings. Nothing was deleted; try again.'};
async function observeAbandoned(value:unknown):Promise<void>{try{await value;}catch{}}
export function createRustTakeShelfBackend(exports:WebAssembly.Exports):TakeShelfBackend {
  const core=readRustTakeShelfCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  function statistics(pcm:PCM,check:()=>void=()=>{}):PCMStats {
    check();const id=core.note_take_stats_new();if(!id)throw new Error('Rust take statistics could not allocate their accumulator.');
    try {
      const capacity=core.note_take_stats_capacity(),scratch=new Float64Array(capacity*6);let count=0;
      const flush=():void=>{if(!count)return;check();const pointer=core.note_take_stats_input(id);new Float64Array(core.memory.buffer,pointer,count*6).set(scratch.subarray(0,count*6));if(core.note_take_stats_push(id,count)!==1)throw new Error('Rust take statistics rejected sample data.');count=0;};
      const left=pcm.l;check();const each=left.forEach;check();Reflect.apply(each,left,[(l:Float32Array,c:number)=>{
        check();const frames=l.length;check();if(core.note_take_stats_frames(id,frames)!==1)throw new Error('Rust take statistics lost their accumulator.');
        for(let i=0;i<l.length;i++){
          check();const offset=count*6;
          // These six reads retain the original expression order. Only bounded
          // scratch samples cross the ABI; the recording buffers never move.
          scratch[offset]=l[i];check();scratch[offset+1]=pcm.r[c][i];check();
          scratch[offset+2]=l[i];check();scratch[offset+3]=l[i];check();
          scratch[offset+4]=pcm.r[c][i];check();scratch[offset+5]=pcm.r[c][i];check();
          if(++count===capacity)flush();
        }
      }]);check();flush();
      const rate=pcm.rate;check();const secondsRate=pcm.rate;check();
      if(core.note_take_stats_finish(id,rate,secondsRate)!==1)throw new Error('Rust take statistics lost their result.');
      return {frames:core.note_take_stats_value(id,0),rate:core.note_take_stats_value(id,1),seconds:core.note_take_stats_value(id,2),peak:core.note_take_stats_value(id,3),rms:core.note_take_stats_value(id,4)};
    }finally{core.note_take_stats_free(id);}
  }
  function create(host:TakeShelfHost,initialize=true):TakeShelf {
    const owner=core.note_take_shelf_new();if(!owner)throw new Error('Rust take shelf could not allocate its state.');
    const takes:Take[]=[],scopes=new Set<Scope>(),warningWindows=new Set<TakeShelfHost['window']>(),initialSources=new Set<unknown>();let disposed=false;
    const check=():void=>{if(disposed)throw new Error(MESSAGES.disposed);};
    const warnBeforeLeaving=(event:BeforeUnloadEvent):void=>{if(disposed)return;event.preventDefault();event.returnValue='';};
    function encode(value:unknown,scope:Scope):Wire {
      check();if(value===undefined)return wire('undefined');if(value===null)return wire('null');
      if(typeof value==='boolean')return wire('bool',value);if(typeof value==='number')return wire('number',Object.is(value,-0)?'-0':String(value));
      if(typeof value==='string')return wire('text',Array.from({length:value.length},(_,i)=>value.charCodeAt(i)));
      const id=scope.refs.push(value)-1;return wire('reference',{id,truthy:!!value});
    }
    function decode(value:Wire,scope:Scope):unknown {
      check();switch(value.kind){case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);
        case 'text':return(value.value as number[]).map(n=>String.fromCharCode(n)).join('');
        case 'reference':{const id=(value.value as {id:number}).id;if(!Number.isInteger(id)||id<0||id>=scope.refs.length)throw new Error('Rust take shelf referenced an unowned value.');return scope.refs[id];}
        case 'list':return(value.value as Wire[]).map(v=>decode(v,scope));
        case 'object':return Object.fromEntries((value.value as [string,Wire][]).map(([key,v])=>[key,decode(v,scope)]));
        default:throw new Error('Rust take shelf returned an invalid value.');}
    }
    function get(object:unknown,key:PropertyKey):unknown{check();const value=(object as ObjectLike)[key];check();return value;}
    function capture(receiver:unknown,key:PropertyKey,awaitResult=false):Captured{return{receiver,method:get(receiver,key),awaitResult};}
    function invoke(call:Captured,args:unknown[]):unknown{check();const result=Reflect.apply(call.method as Function,call.receiver,args);if(disposed&&call.awaitResult)void observeAbandoned(result);return result;}
    function hostMethod(kind:string):Captured {
      switch(kind){case 'confirm':return capture(get(host,'window'),'confirm');
        case 'batchSave':return capture(get(host,'Batch'),'save',true);
        case 'batchDeleteText':return capture(get(host,'Batch'),'deleteText');
        default:return capture(host,kind);}
    }
    function warning(add:boolean):void {
      const window=get(host,'window') as TakeShelfHost['window'];
      const method=capture(window,add?'addEventListener':'removeEventListener');
      if(add)warningWindows.add(window);
      try{invoke(method,['beforeunload',warnBeforeLeaving]);}finally{
        // A listener may be attached after a reentrant disposal returns.
        if(add&&disposed){try{window.removeEventListener('beforeunload',warnBeforeLeaving);}finally{warningWindows.delete(window);}}
      }
      if(!add)warningWindows.delete(window);
    }
    function traverse(kind:string,collection:unknown,extra:unknown):unknown {
      const item=(value:unknown):unknown=>runSync('item',{kind,item:value,extra},true);
      switch(kind){
        case 'ids':return invoke(capture(collection,'map'),[item]);
        case 'persistent':case 'pick':return invoke(capture(collection,'filter'),[item]);
        case 'saving':case 'deleting':case 'needsWarning':return invoke(capture(collection,'some'),[item]);
        case 'sumBytes':case 'sumChunks':return invoke(capture(collection,'reduce'),[(sum:unknown,value:unknown)=>runSync('item',{kind,item:value,extra:sum},true),0]);
        case 'markDownloaded':return invoke(capture(collection,'forEach'),[markDownloaded]);
        default:return invoke(capture(collection,'forEach'),[item]);
      }
    }
    function observeInitial(value:unknown):void {
      let latest=value;initialSources.add(latest);
      try {
        const then=capture(latest,'then'),prior=latest;latest=invoke(then,[(saved:unknown)=>{if(!disposed)runSync('mergeSaved',saved);}]);
        initialSources.delete(prior);if(disposed)void observeAbandoned(latest);else initialSources.add(latest);
        const catcher=capture(latest,'catch'),priorChain=latest;latest=invoke(catcher,[()=>{if(!disposed)runSync('initialFailed');}]);
        initialSources.delete(priorChain);if(disposed)void observeAbandoned(latest);else initialSources.add(latest);
        // Retain this one final chain until explicit disposal. Attaching a normal
        // observer would change the original status-error rejection semantics;
        // terminal cleanup alone must observe a status callback that disposes.
      }catch(error){throw error;}
    }
    function effect(action:Wire,scope:Scope):unknown {
      const body=action.value as Record<string,unknown>,read=(v:unknown):unknown=>decode(v as Wire,scope);
      switch(action.kind){
        case 'capture':return hostMethod(action.value as string);
        case 'captureMember':{const object=read(body.object),field=body.field as string;return capture(object,field,['saveTake','updateTake','getTake','deleteTakes','listTakes'].includes(field));}
        case 'invoke':{const method=read(body.method) as Captured,args=(body.args as Wire[]).map(read);return invoke(method,args);}
        case 'get':return get(read(body.object),body.field as string);
        case 'set':{const object=read(body.object) as ObjectLike,field=body.field as string,value=read(body.value);check();object[field]=value;return undefined;}
        case 'shelf':return takes;case 'navigator':return get(host,'navigator');
        case 'traverse':return traverse(body.kind as string,read(body.collection),read(body.extra));
        case 'makeSet':return new Set(read(action.value) as Iterable<unknown>);
        case 'sortSaved':{const value=read(action.value);return invoke(capture(value,'sort'),[(a:unknown,b:unknown)=>runSync('compare',{a,b},true)]);}
        case 'index':return get(read(body.collection),body.index as number);
        case 'appendPersistent':{const take=read(action.value),push=capture(takes,'push'),merged=Object.assign(take as object,{persistent:true});return invoke(push,[merged]);}
        case 'removeWarning':return warning(false);case 'addWarning':return warning(true);
        case 'observeInitial':return observeInitial(read(action.value));
        case 'ignoreRejection':{const value=read(action.value);try{const pending=invoke(capture(value,'catch'),[()=>{}]);if(disposed)void observeAbandoned(pending);return pending;}catch(error){if(disposed)void observeAbandoned(value);throw error;}}
        case 'statistics':return statistics(read(action.value) as PCM,check);
        case 'saveOptions':return {content,release:read(body.release),navigator:read(body.navigator),progress:read(body.progress)};
        case 'saved':return {count:read(body.count),name:read(body.name)};
        case 'downloadedPatch':return {downloaded:true};
        case 'delete':{const pending=runAsync<void>('delete',read(action.value));if(disposed)void pending.catch(()=>{});return pending;}
        default:throw new Error('Rust take shelf requested an invalid host effect.');
      }
    }
    function request(command:string,value:unknown,structured=false):{scope:Scope;input:unknown} {
      check();const id=core.note_take_shelf_request(owner);if(!id)throw new Error('Rust take shelf could not allocate an operation.');
      const scope={id,refs:[],done:false};scopes.add(scope);
      try {
        let encoded:unknown;
        if(structured){const v=value as Record<string,unknown>;encoded=command==='item'?{kind:v.kind,item:encode(v.item,scope),extra:encode(v.extra,scope)}:command==='compare'?{a:encode(v.a,scope),b:encode(v.b,scope)}:{ids:encode(v.ids,scope),progress:encode(v.progress,scope)};}
        else encoded=encode(value,scope);
        const unit=['initialize','initialFailed','render','warning','needsWarning','bytes','lastStats'].includes(command);
        return {scope,input:{command:unit?wire(command):wire(command,encoded)}};
      }catch(error){finish(scope);throw error;}
    }
    function finish(scope:Scope):void{if(scope.done)return;scope.done=true;scopes.delete(scope);scope.refs.length=0;core.note_take_shelf_request_free(scope.id);}
    function step(scope:Scope,input:unknown):Wire {
      check();const bytes=encoder.encode(JSON.stringify(input)),pointer=core.note_take_shelf_input(scope.id,bytes.length);
      if(!pointer)throw new Error('Rust take shelf could not allocate its command boundary.');new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);
      if(core.note_take_shelf_step(scope.id)!==1)throw new Error('Rust take shelf rejected a host reply.');
      return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_take_shelf_output(scope.id),core.note_take_shelf_output_len(scope.id)))) as Wire;
    }
    function result(action:Wire,scope:Scope):unknown {
      if(action.kind==='complete')return decode(action.value as Wire,scope);
      if(action.kind==='failed'){const failed=action.value as Wire;if(failed.kind==='host')throw decode(failed.value as Wire,scope);throw new Error(MESSAGES[failed.kind]||'Rust take shelf failed.');}
      throw new Error('Rust take shelf returned an invalid operation state.');
    }
    function runSync<T>(command:string,value?:unknown,structured=false):T {
      const {scope,input:first}=request(command,value,structured);let input=first;
      try{for(;;){const action=step(scope,input);if(action.kind!=='effect')return result(action,scope) as T;const next=action.value as Wire;
        if(next.kind==='await')throw new Error('Rust take shelf requested an await from a synchronous operation.');
        try{input={reply:wire('value',encode(effect(next,scope),scope))};}catch(error){check();input={reply:wire('thrown',encode(error,scope))};}
      }}finally{finish(scope);}
    }
    async function runAsync<T>(command:string,value?:unknown,structured=false):Promise<T> {
      const {scope,input:first}=request(command,value,structured);let input=first;
      try{for(;;){const action=step(scope,input);if(action.kind!=='effect')return result(action,scope) as T;const next=action.value as Wire;
        try{const value=next.kind==='await'?await decode(next.value as Wire,scope):effect(next,scope);check();input={reply:wire('value',encode(value,scope))};}
        catch(error){check();input={reply:wire('thrown',encode(error,scope))};}
      }}finally{finish(scope);}
    }
    function markDownloaded(take:Take):void{runSync('markDownloaded',take);}
    function content(take:Take):Promise<TakeContent>{return runAsync('content',take);}
    const api:TakeShelf={backend:'rust',takes,persist:take=>runAsync('persist',take),markDownloaded,content,deleteTakes:list=>runAsync('delete',list),syncWarning:()=>runSync('warning'),render:()=>runSync('render'),bytes:()=>runSync('bytes'),lastStats:()=>runSync('lastStats'),
      api:{save:(ids,progress)=>runAsync('save',{ids,progress},true),remove:ids=>runAsync('remove',ids)},
      dispose(){if(disposed)return;disposed=true;core.note_take_shelf_free(owner);for(const scope of scopes){scope.done=true;scope.refs.length=0;}scopes.clear();for(const pending of initialSources)void observeAbandoned(pending);initialSources.clear();let failed=false,first:unknown;
        for(const window of warningWindows)try{window.removeEventListener('beforeunload',warnBeforeLeaving);}catch(error){if(!failed){failed=true;first=error;}}warningWindows.clear();if(failed)throw first;},
    };
    try{if(initialize)runSync('initialize');return api;}catch(error){try{api.dispose!();}catch{}throw error;}
  }
  return {backend:'rust',pcmStats:pcm=>statistics(pcm),create:host=>create(host),takeBytes(take){
    // Stateless helper shares the same native policy; no library construction or
    // host callback is needed for byte accounting.
    const api=create({} as TakeShelfHost,false);api.takes.push(take);try{return api.bytes();}finally{api.dispose!();}
  }};
}
