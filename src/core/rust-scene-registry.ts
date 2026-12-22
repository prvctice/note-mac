/* Scene/platform effects. Rust owns the lifecycle; these objects retain DOM,
   Promise, scene, note and callback identity without serializing their contents. */
import type {SceneRegistryBackend,SceneRegistryOptions,SceneRegistryHost,SceneRegistryEntry,SceneRegistryEntrySpec,
  SceneRegistryScene,SceneRegistryElement,SceneRegistryLoadHost,SceneRegistryQuality,SceneRegistryNote,SceneRegistryPointer,SceneRegistryCapture} from './scene-registry.js';
type Wire={kind:string;value?:unknown};
type Scope={id:number;references:Set<number>;cleanup:boolean;done:boolean};
type Method={receiver:unknown;fn:Function};
type Acquisition={entry:SceneRegistryEntry;result:unknown;element:SceneRegistryElement|null};
type ObjectLike=Record<PropertyKey,unknown>;
const numeric=(value:number):string=>Object.is(value,-0)?'-0':String(value);
const none:Wire={kind:'none'},wire=(kind:string,value?:unknown):Wire=>({kind,value});
const STYLE='position:fixed;inset:0;width:100%;height:100%;pointer-events:none;z-index:2;display:none';
export interface RustSceneRegistryCore {
  memory:WebAssembly.Memory;
  note_scene_registry_version():number;note_scene_registry_new(warm:number):number;note_scene_registry_free(owner:number):void;
  note_scene_registry_request(owner:number):number;note_scene_registry_input(id:number,length:number):number;
  note_scene_registry_step(id:number):number;note_scene_registry_output(id:number):number;note_scene_registry_output_len(id:number):number;
  note_scene_registry_request_free(id:number):void;note_scene_registry_roots(owner:number,buffer:number):number;
  note_scene_registry_live_states():number;note_scene_registry_live_requests():number;
}
const FUNCTIONS=['note_scene_registry_version','note_scene_registry_new','note_scene_registry_free','note_scene_registry_request',
  'note_scene_registry_input','note_scene_registry_step','note_scene_registry_output','note_scene_registry_output_len',
  'note_scene_registry_request_free','note_scene_registry_roots','note_scene_registry_live_states','note_scene_registry_live_requests'] as const;
export function readRustSceneRegistryCore(exports:WebAssembly.Exports):RustSceneRegistryCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust scene registry is missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust scene registry is missing its memory.');
  const core=exports as unknown as RustSceneRegistryCore;
  if(core.note_scene_registry_version()!==1)throw new Error('Rust scene registry has an unsupported ABI; rebuild the website.');return core;
}
export function createRustSceneRegistryBackend(exports:WebAssembly.Exports):SceneRegistryBackend {
  const core=readRustSceneRegistryCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  return {backend:'rust',create(options:SceneRegistryOptions):SceneRegistryHost {
    // Preserve construction capture order before acquiring native ownership.
    const warm=options.warm==null?Infinity:options.warm;
    const log=options.log||((message:string,error?:unknown)=>console.error(message,error));
    const warn=options.warn||((message:string)=>console.warn(message));
    const absent=()=>undefined;
    const owner=core.note_scene_registry_new(warm);if(!owner)throw new Error('Rust scene registry could not allocate its state.');
    let disposed=false,freed=false,nextReference=0;
    const values=new Map<number,unknown>(),identities=new Map<unknown,number>(),scopes=new Set<Scope>(),entries=new Map<number,SceneRegistryEntry>();
    const canvasListeners=new WeakMap<object,Array<[string,EventListener]>>();
    const canvases=new Set<WeakRef<SceneRegistryElement>>(),acquisitions=new Set<Acquisition>();
    function transferred(value:unknown):void{for(const owned of acquisitions)if(owned.result===value)acquisitions.delete(owned);}
    const disposedError=()=>new Error('The Rust scene registry has been shut down.');
    function check(scope?:Scope):void{if(freed||(disposed&&!scope?.cleanup))throw disposedError();}
    function encode(value:unknown,scope:Scope):Wire {
      check(scope);
      if(value===undefined)return wire('undefined');if(value===null)return wire('null');
      if(typeof value==='boolean')return wire('bool',value);
      if(typeof value==='number')return wire('number',Object.is(value,-0)?'-0':String(value));
      if(typeof value==='string')return wire('text',Array.from({length:value.length},(_,i)=>value.charCodeAt(i)));
      let id=identities.get(value);if(id===undefined){id=++nextReference;if(id>=2**32)throw new Error('Scene reference identities exhausted.');identities.set(value,id);values.set(id,value);}
      scope.references.add(id);return wire('reference',{id,truthy:!!value});
    }
    function decode(value:Wire,scope:Scope):unknown {
      check(scope);switch(value.kind){
        case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);
        case 'text':return(value.value as number[]).map(unit=>String.fromCharCode(unit)).join('');
        case 'reference':{const id=(value.value as {id:number}).id;scope.references.add(id);if(!values.has(id))throw new Error('Rust scene registry referenced an unowned value.');return values.get(id);}
        case 'list':return(value.value as Wire[]).map(v=>decode(v,scope));
        case 'object':return Object.fromEntries((value.value as [string,Wire][]).map(([key,v])=>[key,decode(v,scope)]));
        default:throw new Error('Unknown Rust scene registry value.');
      }
    }
    function output(id:number):unknown{return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_scene_registry_output(id),core.note_scene_registry_output_len(id))));}
    function roots():number[]{const id=core.note_scene_registry_request(owner);if(!id)throw new Error('Scene registry root query failed.');try{if(core.note_scene_registry_roots(owner,id)!==1)throw new Error('Scene registry roots unavailable.');return output(id) as number[];}finally{core.note_scene_registry_request_free(id);}}
    function collect():void{if(freed||disposed)return;const keep=new Set(roots());for(const scope of scopes)for(const id of scope.references)keep.add(id);for(const[id,value]of values)if(!keep.has(id)){values.delete(id);identities.delete(value);}}
    function finish(scope:Scope):void{if(scope.done)return;scope.done=true;scopes.delete(scope);core.note_scene_registry_request_free(scope.id);collect();}
    function get(object:unknown,key:PropertyKey,scope:Scope):unknown{check(scope);const value=(object as ObjectLike)[key];check(scope);return value;}
    function capture(object:unknown,key:PropertyKey,scope:Scope):Method{return {receiver:object,fn:get(object,key,scope) as Function};}
    function invoke(method:Method,args:unknown[],scope:Scope):unknown{check(scope);return Reflect.apply(method.fn,method.receiver,args);}
    function call(object:unknown,key:PropertyKey,args:unknown[],scope:Scope):unknown{return invoke(capture(object,key,scope),args,scope);}
    function callArgs(object:unknown,key:PropertyKey,args:()=>unknown[],scope:Scope):unknown{const method=capture(object,key,scope);return invoke(method,args(),scope);}
    function entry(id:number):SceneRegistryEntry {const e=entries.get(id);if(!e)throw new Error('Scene registry entry identity is unavailable.');return e;}
    function removeCanvasListeners(canvas:SceneRegistryElement):void {
      const list=canvasListeners.get(canvas)||[];canvasListeners.delete(canvas);let first:unknown,failed=false;
      for(const[type,fn]of list)try{canvas.removeEventListener?.(type,fn);}catch(error){if(!failed){failed=true;first=error;}}
      if(failed)throw first;
    }
    function releaseContext(element:SceneRegistryElement|null,terminal=false):void {
      let first:unknown,failed=false;
      try{
        const gl=element&&element.sceneContext as WebGLRenderingContext|undefined;
        if(gl&&typeof gl.getExtension==='function')try{const lose=gl.getExtension('WEBGL_lose_context');if(lose&&!gl.isContextLost())lose.loseContext();}catch{ /* original best-effort context loss */ }
      }catch(error){failed=true;first=error;}
      if(terminal&&element)try{removeCanvasListeners(element);}catch(error){if(!failed){failed=true;first=error;}}
      if(failed)throw first;
    }
    function destroyLate(e:SceneRegistryEntry,scene:SceneRegistryScene|null|undefined,element:SceneRegistryElement|null):void {
      let first:unknown,failed=false;
      try{if(scene&&scene.dispose)scene.dispose();}catch(error){try{log('Scene "'+e.id+'" failed to dispose',error);}catch(thrown){failed=true;first=thrown;}}
      try{releaseContext(element,true);}catch(error){if(!failed){failed=true;first=error;}}
      if(failed)throw first;
    }
    // Only an abandoned acquisition is observed here. Normal load/thenable
    // reads and Promise turns still follow the original exact chain below.
    function retireAbandoned(e:SceneRegistryEntry,value:unknown,element:SceneRegistryElement|null):void {
      if(value&&typeof(value as PromiseLike<unknown>).then==='function'){
        void Promise.resolve(value).then(scene=>destroyLate(e,scene as SceneRegistryScene,element),()=>{}).catch(()=>{});
      }else destroyLate(e,value as SceneRegistryScene,element);
    }
    function qualityOf(id:number|null):SceneRegistryQuality {
      const q={get scale(){return run<number>('quality',()=>({entry:id,cap:null}));},cap(maxDpr:number){return run<number>('quality',()=>({entry:id,cap:numeric(maxDpr)}));}};return q;
    }
    const quality=qualityOf(null);
    function makeCanvas(id:number,scope:Scope):SceneRegistryElement {
      const e=entry(id),doc=get(options,'document',scope);
      const canvas=call(doc,'createElement',['canvas'],scope) as SceneRegistryElement;
      try{
        check(scope);canvas.id=e.id+'-canvas';check(scope);canvas.style.cssText=STYLE;check(scope);
        const describe=get(options,'describe',scope);let label:unknown;
        if(describe)label=callArgs(options,'describe',()=>[e.id],scope);
        if(label){call(canvas,'setAttribute',['role','img'],scope);call(canvas,'setAttribute',['aria-label',label],scope);}
        for(const key in e.canvas||{})callArgs(canvas,'setAttribute',()=>[key,e.canvas![key]],scope);
        const old=get(canvas,'getContext',scope);
        if(typeof old==='function')canvas.getContext=function(...args:unknown[]){const context=old.apply(canvas,args) as RenderingContext|null;if(context)canvas.sceneContext=context;return context;} as SceneRegistryElement['getContext'];
        const lost=()=>{if(!disposed)run('contextLost',s=>({entry:id,element:encode(canvas,s)}));};
        // The host owns the context of every canvas it makes (the Rust side marks the entry Stale and revives it on a
        // fresh canvas): the one owner of a scene canvas's lost context. `gl` only says whether the entry counts in the
        // warm set; Pool (gl: false) is a WebGL scene too (docs/architecture.md, "State and phases").
        if(get(canvas,'addEventListener',scope)){
          const list:Array<[string,EventListener]>=[];canvasListeners.set(canvas,list);
          for(const ref of canvases)if(!ref.deref())canvases.delete(ref);canvases.add(new WeakRef(canvas));
          for(const type of ['webglcontextlost','webglcontextrestored']){list.push([type,lost]);call(canvas,'addEventListener',[type,lost],scope);}
        }
        if(disposed&&!scope.cleanup){releaseContext(canvas,true);throw disposedError();}return canvas;
      }catch(error){try{releaseContext(canvas,true);}catch{ /* preserve original creation error */ }throw error;}
    }
    function sceneCall(scene:SceneRegistryScene,command:Wire,scope:Scope):unknown {
      const v=command.value as Record<string,unknown>,read=(v:unknown)=>decode(v as Wire,scope);
      switch(command.kind){
        case 'frame':return call(scene,'frame',[Number(command.value)],scope);
        case 'noteOn':return call(scene,'noteOn',[read(command.value)],scope);
        case 'noteOff':if(get(scene,'noteOff',scope))call(scene,'noteOff',[Number(command.value)],scope);return undefined;
        case 'move':if(get(scene,'move',scope))call(scene,'move',[Number(v.midi),Number(v.x),Number(v.y)],scope);return undefined;
        case 'setActive':return call(scene,'setActive',[command.value],scope);
        case 'setRenderScale':if(get(scene,'setRenderScale',scope))callArgs(scene,'setRenderScale',()=>[get(read(v.governor),'scale',scope)],scope);return undefined;
        case 'replay':{
          const held=call(options,'held',[],scope),method=capture(held,'forEach',scope);
          invoke(method,[(note:{vel:number;x?:number;y?:number},midi:number)=>{check(scope);callArgs(scene,'noteOn',()=>[{midi,vel:note.vel,x:note.x,y:note.y,positioned:v.on_load}],scope);}],scope);return undefined;
        }
        case 'pointer':{
          const pointer=get(scene,'pointer',scope);if(!pointer)return pointer;
          const down=get(get(scene,'pointer',scope),'down',scope);if(!down)return down;
          return call(get(scene,'pointer',scope),'down',[Number(v.x),Number(v.y),read(v.event)],scope);
        }
        case 'pointerMove':{
          if(get(scene,'pointer',scope)&&get(get(scene,'pointer',scope),'move',scope))call(get(scene,'pointer',scope),'move',[Number(v.x),Number(v.y),read(v.event)],scope);return undefined;
        }
        case 'pointerUp':{
          if(get(scene,'pointer',scope)&&get(get(scene,'pointer',scope),'up',scope))call(get(scene,'pointer',scope),'up',[read(command.value)],scope);return undefined;
        }
        case 'action':{
          const name=read(v.name) as PropertyKey,args=read(v.args) as unknown[];
          if(!get(scene,'actions',scope)||typeof get(get(scene,'actions',scope),name,scope)!=='function')return undefined;
          const method=get(get(scene,'actions',scope),name,scope),apply=capture(method,'apply',scope);
          return invoke(apply,[get(scene,'actions',scope),args],scope);
        }
        case 'filmFrame':return get(scene,'filmFrame',scope)?call(scene,'filmFrame',[],scope):null;
        default:throw new Error('Unknown Rust scene invocation.');
      }
    }
    function effect(action:Wire,scope:Scope):Wire {
      const v=action.value as Record<string,unknown>,read=(v:unknown):unknown=>decode(v as Wire,scope),value=(v:unknown):Wire=>wire('value',encode(v,scope));
      switch(action.kind){
        case 'define':{
          const spec=read(v.spec) as SceneRegistryEntrySpec,id=v.entry as number,defaults=Object.fromEntries((v.defaults as [string,Wire][]).map(([key,val])=>[key,read(val)]));
          const {gl,replay,...state}=defaults;
          // Argument evaluation order is deliberate: spec.element is read
          // before Object.assign enumerates/copies the spec's own properties.
          const e=Object.assign({grounds:[spec.id],gl,replay},spec,{...state,adopt:spec.element||null}) as SceneRegistryEntry;
          check(scope);entries.set(id,e);return value(e);
        }
        case 'get':return value(get(read(v.object),v.key as string,scope));
        case 'set':{const object=read(v.object) as ObjectLike,val=read(v.value);check(scope);object[v.key as string]=val;return none;}
        // Rust owns each entry's phase and publishes it whole: the entry's scene, loading, failed, stale and attached
        // fields are its projection, written only here.
        case 'commit':{const val=read(v.value);if(v.field==='phase'){const phase=val as ObjectLike;transferred(phase.scene);check(scope);Object.assign(entry(v.entry as number),phase);return none;}
          check(scope);(entry(v.entry as number) as unknown as ObjectLike)[v.field as string]=val;return none;}
        case 'ground':return value(call(options,'ground',[],scope));
        case 'matchesGround':{const e=read(v.entry) as SceneRegistryEntry,ground=read(v.ground);return value(call(e.grounds,'indexOf',[ground],scope)!==-1);}
        case 'optionFallback':return value(get(options,'fallback',scope));
        case 'makeCanvas':return value(makeCanvas(v.entry as number,scope));
        case 'adopt':{const e=read(action.value) as SceneRegistryEntry;return value(typeof get(e,'adopt',scope)==='function'?call(e,'adopt',[],scope):get(e,'adopt',scope));}
        case 'mount':call(options,'mount',[read(action.value)],scope);return none;
        case 'replace':{const old=read(v.old) as SceneRegistryElement,next=read(v.new);if(get(old,'parentNode',scope))call(get(old,'parentNode',scope),'replaceChild',[next,old],scope);else call(options,'mount',[next],scope);return none;}
        case 'datasetReady':return value(get(get(read(action.value),'dataset',scope),'ready',scope)==='true');
        case 'datasetError':{const dataset=get(read(v.element),'dataset',scope) as ObjectLike,error=read(v.error);dataset.error=get(error,'message',scope);return none;}
        case 'clearDatasetError':{const element=read(action.value);if(get(element,'dataset',scope))delete(get(element,'dataset',scope) as ObjectLike).error;return none;}
        case 'makeAbort':{const controller=typeof AbortController==='function'?new AbortController():null;if(disposed&&!scope.cleanup){controller?.abort();throw disposedError();}return value(controller);}
        case 'abort':call(read(action.value),'abort',[],scope);return none;
        case 'buildLoadHost':{
          const id=v.entry as number,element=read(v.element) as SceneRegistryElement,controller=read(v.abort) as AbortController|null;
          const host={canvas:element,settings:get(options,'settings',scope)||absent,notes:get(options,'notes',scope)||absent,expression:get(options,'expression',scope)||absent,
            tempo:get(options,'tempo',scope)||absent,quality:qualityOf(id),surface:get(options,'surface',scope)||null,signal:controller?get(controller,'signal',scope):null,contexts:'replace' as const};return value(host);
        }
        case 'invokeLoad':{
          const e=read(v.entry) as SceneRegistryEntry,method=read(v.method) as Function,host=read(v.host) as SceneRegistryLoadHost;
          const result=invoke({receiver:e,fn:method},[host],scope);
          if(disposed&&!scope.cleanup){retireAbandoned(e,result,host.canvas);throw disposedError();}
          acquisitions.add({entry:e,result,element:host.canvas});return value(result);
        }
        case 'thenable':return value(typeof get(read(action.value),'then',scope)==='function');
        case 'watch':{
          const id=v.entry as number,scene=read(v.scene),ready=read(v.ready);
          call(ready,'then',[null,(error:unknown)=>{if(!disposed)run('watchRejected',s=>({entry:id,scene:encode(scene,s),error:encode(error,s)}));}],scope);return none;
        }
        case 'resolve':{const original=read(action.value),resolved=Promise.resolve(original);if(disposed&&!scope.cleanup){void resolved.catch(()=>{});throw disposedError();}
          for(const owned of acquisitions)if(owned.result===original)owned.result=resolved;return value(resolved);}
        case 'loadChain':{
          const id=v.entry as number,e=entry(id),element=read(v.element) as SceneRegistryElement,result=read(v.result) as PromiseLike<SceneRegistryScene>;
          let pending:Promise<SceneRegistryScene>|undefined,latest:unknown;
          // A later chain getter may shut down after the preceding native
          // Promise has already been returned. Observe that exact abandoned
          // chain only on terminal failure; normal chain reads stay unchanged.
          const receive=(returned:unknown):unknown=>{latest=returned;check(scope);return returned;};
          try {
          const then=capture(result,'then',scope);transferred(result);
          // Keep this exact then/then/catch construction, including synchronous
          // custom thenables seeing pending===undefined before assignment.
          const first=receive(invoke(then,[(scene:SceneRegistryScene)=>{
            if(disposed){destroyLate(e,scene,element);return scene;}
            return run('loadResolved',s=>({entry:id,pending:encode(pending,s),scene:encode(scene,s),element:encode(element,s)}));
          }],scope));
          const second=receive(call(first,'then',[(scene:SceneRegistryScene)=>{
            if(!disposed)run('loadAttached',s=>({entry:id,pending:encode(pending,s)}));return scene;
          }],scope));
          pending=receive(call(second,'catch',[(error:unknown)=>{
            if(!disposed)run('loadRejected',s=>({entry:id,pending:encode(pending,s),error:encode(error,s)}));throw error;
          }],scope)) as Promise<SceneRegistryScene>;
          return value(pending);
          }catch(error){if(disposed&&latest!==undefined)void Promise.resolve(latest).catch(()=>{});throw error;}
        }
        case 'observePending':call(read(action.value),'catch',[()=>{}],scope);return none;
        case 'readyPromise':{const scene=read(action.value) as SceneRegistryScene;return value(Promise.resolve(get(scene,'ready',scope)).then(()=>scene));}
        case 'call':return value(sceneCall(read(v.scene) as SceneRegistryScene,v.call as Wire,scope));
        case 'disposeScene':{const scene=read(action.value);if(scene&&get(scene,'dispose',scope))call(scene,'dispose',[],scope);return none;}
        case 'releaseContext':releaseContext(read(action.value) as SceneRegistryElement|null,scope.cleanup);return none;
        case 'log':{const message=read(v.message),error=read(v.error);check(scope);log(message as string,error);return none;}
        case 'warn':{const message=read(action.value);check(scope);warn(message as string);return none;}
        case 'hasLoadNotice':return value(!!get(options,'onLoadError',scope));
        case 'loadNotice':{const e=read(v.entry) as SceneRegistryEntry,error=read(v.error);callArgs(options,'onLoadError',()=>[e.id,error,call(e.grounds,'slice',[],scope)],scope);return none;}
        case 'hasGovernor':return value(!!get(options,'governor',scope));
        case 'makeGovernor':{const e=read(action.value),g=call(options,'governor',[e],scope);if(disposed&&!scope.cleanup){(g as {dispose?():void}|null)?.dispose?.();throw disposedError();}return value(g);}
        case 'restartGovernor':call(read(action.value),'restart',[],scope);return none;
        case 'sampleGovernor':call(read(v.governor),'sample',[Number(v.ms)],scope);return none;
        case 'disposeGovernor':{const g=read(action.value);if(g&&get(g,'dispose',scope))call(g,'dispose',[],scope);return none;}
        case 'repeatedLossError':return value(new Error('The WebGL context was lost repeatedly.'));
        default:throw new Error('Unknown Rust scene registry effect '+action.kind);
      }
    }
    function step(scope:Scope,input:unknown):Wire {
      check(scope);const bytes=encoder.encode(JSON.stringify(input)),pointer=core.note_scene_registry_input(scope.id,bytes.length);
      if(!pointer)throw new Error('Scene registry command allocation failed.');new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);
      if(core.note_scene_registry_step(scope.id)!==1)throw new Error('Rust scene registry could not decode a command or reply.');return output(scope.id) as Wire;
    }
    function result(out:Wire,scope:Scope):unknown {
      const v=out.value as Record<string,unknown>;
      switch(out.kind){
        case 'none':return undefined;case 'value':return decode(out.value as Wire,scope);
        case 'entry':return out.value===null?null:entry(out.value as number);
        case 'defined':return decode(v.object as Wire,scope);
        case 'pointer':{const id=out.value as number|null;if(id===null)return null;return {move:(x:number,y:number,event:PointerEvent)=>run('pointerMove',s=>({entry:id,x:numeric(x),y:numeric(y),event:encode(event,s)})),up:(event:PointerEvent)=>run('pointerUp',s=>({entry:id,event:encode(event,s)}))} satisfies SceneRegistryPointer;}
        case 'capture':{const id=v.entry as number,canvas=decode(v.canvas as Wire,scope) as SceneRegistryElement,cadence=decode(v.cadence as Wire,scope) as string;return {canvas,cadence,frame:()=>run('captureFrame',s=>({entry:id,cadence:encode(cadence,s)}))} satisfies SceneRegistryCapture;}
        case 'states':return(out.value as Record<string,unknown>[]).map(row=>({...row,id:decode(row.id as Wire,scope),failed:decode(row.failed as Wire,scope)}));
        default:throw new Error('Unknown Rust scene registry result.');
      }
    }
    function run<T=void>(kind:string,build?:(scope:Scope)=>unknown):T {
      const cleanup=kind==='shutdown';check(cleanup?{cleanup:true} as Scope:undefined);
      const references=new Set(roots());
      const scope:Scope={id:core.note_scene_registry_request(owner),references,cleanup,done:false};
      if(!scope.id)throw new Error('Scene registry operation allocation failed.');scopes.add(scope);
      try{let input:unknown={command:build?{kind,value:build(scope)}:{kind}};
        for(;;){const next=step(scope,input);
          if(next.kind==='complete')return result(next.value as Wire,scope) as T;
          if(next.kind==='failed'){const failure=next.value as Wire;if(failure.kind==='host')throw decode(failure.value as Wire,scope);throw new Error(failure.kind==='disposed'?'The Rust scene registry has been shut down.':'Rust scene registry failed: '+failure.kind);}
          if(next.kind!=='effect')throw new Error('Scene registry did not yield a host effect.');
          try{input={reply:effect(next.value as Wire,scope)};}catch(error){if(disposed&&!cleanup)throw error;input={reply:wire('thrown',encode(error,scope))};}
        }
      }finally{finish(scope);}
    }
    const unary=<T>(kind:string,value:unknown):T=>run<T>(kind,s=>encode(value,s));
    function shutdown():void {
      if(disposed)return;disposed=true;
      let first:unknown,failed=false;
      const attempt=(fn:()=>void)=>{try{fn();}catch(error){if(!failed){failed=true;first=error;}}};
      try{
        attempt(()=>{run('shutdown');});
        // Weak surface bookkeeping does not keep retired canvases alive. Any
        // still retained externally lose their inert listeners at shutdown.
        for(const ref of canvases){const canvas=ref.deref();if(canvas)attempt(()=>removeCanvasListeners(canvas));}
        for(const owned of acquisitions)attempt(()=>retireAbandoned(owned.entry,owned.result,owned.element));
      }finally{canvases.clear();acquisitions.clear();freed=true;core.note_scene_registry_free(owner);scopes.clear();values.clear();identities.clear();entries.clear();}
      if(failed)throw first;
    }
    const api:SceneRegistryHost={
      define:spec=>unary('define',spec),mount:()=>run('mount'),sync:()=>run('sync'),frame:seconds=>run('frame',()=>numeric(seconds)),
      noteOn:note=>unary('noteOn',note),noteOff:midi=>run('noteOff',()=>numeric(midi)),move:(midi,x,y)=>run('move',()=>({midi:numeric(midi),x:numeric(x),y:numeric(y)})),
      pointer:(x,y,event)=>run('pointer',s=>({x:numeric(x),y:numeric(y),event:encode(event,s)})),
      action:(id,name,...args)=>run('action',s=>({id:encode(id,s),name:encode(name,s),args:encode(args,s)})),
      ready:()=>run('ready'),settled:()=>run('settled'),capture:()=>run('capture'),active:()=>run('active'),drawing:()=>run('drawing'),quality,
      isActive:id=>unary('isActive',id),instance:id=>unary('instance',id),canvas:id=>unary('canvas',id),stats:id=>unary('stats',id),loaded:id=>unary('loaded',id),
      dispose:id=>unary('dispose',id),disposeQuality:()=>run('disposeQuality'),state:()=>run('state'),
    };
    // A current entry's own canvas that the host listens on (the Rust side revives that entry on a fresh canvas).
    const ownsContext=(element:unknown):boolean=>{
      if(disposed||!element||typeof element!=='object'||!canvasListeners.has(element))return false;
      for(const e of entries.values())if(e.element===element)return true;return false;
    };
    Object.defineProperties(api,{backend:{value:'rust'},shutdown:{value:shutdown},ownsContext:{value:ownsContext}});return api;
  }};
}
