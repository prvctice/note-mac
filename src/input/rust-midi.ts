/* Web MIDI/DOM effects for the shared Rust input controller. Port identity,
   permissions and callback receivers remain platform objects; music, ownership
   and connection decisions are supplied by the native model. */
import type {MidiBackend,MidiHost,MidiInput,MidiPort,MidiAccessLike,MidiMessage} from './midi.js';
import type {NoteBus} from '../core/note-bus.js';
type Wire={kind:string;value?:unknown};
type Scope={id:number;references:Set<number>;done:boolean};
type Method={receiver:unknown;method:Function};
type Timer={lamp:ElementLike;value:unknown;returned:boolean;active:boolean};
type ElementLike={classList:{add(name:string):void;remove(name:string):void};addEventListener(type:string,fn:Function):void;removeEventListener?(type:string,fn:Function):void};
type Timers=NonNullable<MidiHost['timers']>;
const none:Wire={kind:'none'},wire=(kind:string,value:unknown):Wire=>({kind,value});
export interface RustMidiCore {
  memory:WebAssembly.Memory;note_midi_input_version():number;note_midi_input_bend(lsb:number,msb:number):number;
  note_midi_input_new():number;note_midi_input_free(id:number):void;note_midi_input_request(owner:number):number;
  note_midi_input_input(id:number,length:number):number;note_midi_input_step(id:number):number;
  note_midi_input_output(id:number):number;note_midi_input_output_len(id:number):number;note_midi_input_request_free(id:number):void;
  note_midi_input_roots(owner:number,buffer:number):number;note_midi_input_cleanup(owner:number,buffer:number):number;
  note_midi_input_live_states():number;note_midi_input_live_requests():number;
}
const FUNCTIONS=['note_midi_input_version','note_midi_input_bend','note_midi_input_new','note_midi_input_free','note_midi_input_request',
  'note_midi_input_input','note_midi_input_step','note_midi_input_output','note_midi_input_output_len','note_midi_input_request_free',
  'note_midi_input_roots','note_midi_input_cleanup','note_midi_input_live_states','note_midi_input_live_requests'] as const;
export function readRustMidiCore(exports:WebAssembly.Exports):RustMidiCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust MIDI input is missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust MIDI input is missing its memory.');
  const core=exports as unknown as RustMidiCore;if(core.note_midi_input_version()!==1)throw new Error('Rust MIDI input has an unsupported ABI; rebuild the website.');return core;
}
export function createRustMidiBackend(exports:WebAssembly.Exports):MidiBackend {
  const core=readRustMidiCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  function runtime(host:MidiHost|null,bus:NoteBus|null,timers:Timers|null) {
    const owner=core.note_midi_input_new();if(!owner)throw new Error('Rust MIDI input could not allocate its state.');
    const values=new Map<number,unknown>(),identities=new Map<unknown,number>(),scopes=new Set<Scope>();
    const held=new Map<number,number>(),pedalled=new Set<number>(),jobs=new Set<Timer>(),lamps=new Set<ElementLike>();
    const boundPorts=new Set<MidiPort>(),boundAccess=new Set<MidiAccessLike>(),listeners:{element:ElementLike;event:string;fn:Function}[]=[];
    let nextReference=0,disposed=false;
    const check=():void=>{if(disposed)throw new Error('The Rust MIDI input has been disposed.');};
    function encode(value:unknown,scope:Scope):Wire {
      check();if(value===undefined)return {kind:'undefined'};if(value===null)return {kind:'null'};
      if(typeof value==='boolean')return wire('bool',value);if(typeof value==='number')return wire('number',Object.is(value,-0)?'-0':String(value));
      if(typeof value==='string')return wire('text',Array.from({length:value.length},(_,i)=>value.charCodeAt(i)));
      let id=identities.get(value);if(id===undefined){id=++nextReference;if(id>=2**32)throw new Error('Rust MIDI reference identity exhausted.');values.set(id,value);identities.set(value,id);}scope.references.add(id);return wire('reference',{id,truthy:!!value});
    }
    function decode(value:Wire,scope?:Scope):unknown {
      switch(value.kind){case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);
        case 'text':return(value.value as number[]).map(unit=>String.fromCharCode(unit)).join('');
        case 'reference':{const id=(value.value as {id:number}).id;scope?.references.add(id);if(!values.has(id))throw new Error('Rust MIDI referenced an unowned platform value.');return values.get(id);}
        case 'list':return(value.value as Wire[]).map(v=>decode(v,scope));case 'object':return Object.fromEntries((value.value as [string,Wire][]).map(([k,v])=>[k,decode(v,scope)]));
        default:throw new Error('Rust MIDI returned an invalid value.');}
    }
    function output(id:number):unknown{return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_midi_input_output(id),core.note_midi_input_output_len(id))));}
    function collect():void {
      if(disposed)return;const buffer=core.note_midi_input_request(owner);if(!buffer)throw new Error('Rust MIDI could not allocate a root query.');
      try{if(core.note_midi_input_roots(owner,buffer)!==1)throw new Error('Rust MIDI could not read its roots.');const retained=new Set(output(buffer) as number[]);for(const scope of scopes)for(const id of scope.references)retained.add(id);
        for(const[id,value]of values)if(!retained.has(id)){values.delete(id);identities.delete(value);}
      }finally{core.note_midi_input_request_free(buffer);}
    }
    function step(scope:Scope,input:unknown):Wire {
      check();const bytes=encoder.encode(JSON.stringify(input)),pointer=core.note_midi_input_input(scope.id,bytes.length);if(!pointer)throw new Error('Rust MIDI could not allocate its command buffer.');
      new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);if(core.note_midi_input_step(scope.id)!==1)throw new Error('Rust MIDI could not decode its command/reply.');return output(scope.id) as Wire;
    }
    function call(method:Method,args:unknown[]):unknown {if(disposed)return;return Reflect.apply(method.method,method.receiver,args);}
    function capture(receiver:unknown,key:string):Method {const method=disposed?undefined:(receiver as Record<string,Function>)[key];return {receiver,method:method as Function};}
    function effect(action:Wire,scope:Scope):Wire {
      const v=action.value as Record<string,Wire>,read=(value:Wire):unknown=>decode(value,scope),result=(value:unknown):Wire=>disposed?none:wire('value',encode(value,scope));
      const h=host!;
      switch(action.kind){
        case 'storageRead':{const object=h.storage,method=capture(object,'read');return result(call(method,['midiDevice']));}
        case 'find':{const object=h.document,method=capture(object,'getElementById'),id=({status:'midi-status',connect:'midi-connect',device:'midi-device',deviceRow:'midi-device-row',channel:'midi-channel',indicator:'midi-ind'} as Record<string,string>)[action.value as string];const value=call(method,[id]);if(action.value==='indicator'&&value)lamps.add(value as ElementLike);return result(value);}
        case 'createOption':{const object=h.document,method=capture(object,'createElement');return result(call(method,['option']));}
        case 'newChoice':return result({id:read(v.id),name:read(v.name)});
        case 'get':return result((read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey]);
        case 'set':(read(v.object) as Record<PropertyKey,unknown>)[v.key as unknown as string]=read(v.value);return none;
        case 'capture':return result(capture(read(v.object),v.key as unknown as string));
        case 'captureHook':switch(action.value){
          case 'session':return result(capture(h,'session'));case 'ensureAudio':return result(capture(h,'ensureAudio'));
          case 'clearTimer':return result(capture(timers,'clearTimeout'));case 'setTimer':return result(capture(timers,'setTimeout'));
          case 'storageWrite':return result(capture(h.storage,'write'));
          case 'requestAccess':return result(h.navigator.requestMIDIAccess);
        }break;
        case 'captureBus':return result(capture(bus,({normalize:'normalize',on:'on',off:'off',keyUp:'keyUp',bend:'bend',pedal:'pedal',control:'control'} as Record<string,string>)[action.value as string]));
        case 'invoke':return result(call(read(v.method) as Method,(v.args as unknown as Wire[]).map(read)));
        case 'bindMessage':{const port=read(v.port) as MidiPort;if(v.enabled as unknown as boolean){boundPorts.add(port);port.onmidimessage=onMessage;}else{port.onmidimessage=null;boundPorts.delete(port);}return none;}
        case 'bindState':{const access=read(v.access) as MidiAccessLike;if(v.enabled as unknown as boolean){boundAccess.add(access);access.onstatechange=refresh;}else{access.onstatechange=null;boundAccess.delete(access);}return none;}
        case 'close':{const port=read(action.value as Wire) as MidiPort,close=port.close;if(disposed)return none;if(close!=null)Reflect.apply(close,port,[]).catch(()=>{});return none;}
        case 'devices':{const inputs=(read(action.value as Wire) as MidiAccessLike).inputs,method=capture(inputs,'values'),iterator=call(method,[]);if(disposed)return none;
          const ports=Array.from(iterator as Iterable<MidiPort>);if(disposed)return none;return wire('value',wire('list',ports.map(port=>encode(port,scope))));}
        case 'port':{const inputs=(read(v.access) as MidiAccessLike).inputs,method=capture(inputs,'get');return result(call(method,[read(v.id)]));}
        case 'isMessageHandler':return result((read(action.value as Wire) as MidiPort).onmidimessage===onMessage);
        case 'setHeld':held.set(read(v.key) as number,read(v.value) as number);return none;
        case 'deleteHeld':held.delete(read(action.value as Wire) as number);return none;
        case 'addPedalled':pedalled.add(read(action.value as Wire) as number);return none;
        case 'deletePedalled':pedalled.delete(read(action.value as Wire) as number);return none;
        case 'clear':if(action.value==='held')held.clear();else pedalled.clear();return none;
        case 'bend':{const method=read(v.method) as Method,midis=(v.midis as unknown as Wire[]).map(read);call(method,[{source:'midi',semitones:read(v.semitones),midis:(v.set as unknown as boolean)?new Set(midis):midis}]);return none;}
        case 'release':{const midi=read(v.midi),method=capture(bus,'off');call(method,[{source:'midi',midi}]);return none;}
        case 'clearActivity':{const value=read(v.timer);call(read(v.method) as Method,[value]);for(const job of jobs)if(job.returned&&Object.is(job.value,value)){job.active=false;jobs.delete(job);}return none;}
        case 'startActivity':{
          const lamp=read(v.lamp) as ElementLike,job:Timer={lamp,returned:false,active:true,value:undefined};jobs.add(job);
          const callback=():void=>{job.active=false;try{if(!disposed){run<void>('activityExpired',s=>encode(lamp,s));lamps.delete(lamp);}}finally{if(job.returned)jobs.delete(job);}};
          try{job.value=call(read(v.method) as Method,[callback,read(v.milliseconds)]);job.returned=true;}catch(error){jobs.delete(job);throw error;}
          if(disposed){try{timers!.clearTimeout(job.value);}finally{jobs.delete(job);}}else if(!job.active)jobs.delete(job);
          return result(job.value);
        }
        case 'request':{
          const request=read(v.request) as NonNullable<MidiHost['navigator']['requestMIDIAccess']>,generation=v.generation as unknown as number,button=read(v.button);
          // Keep the original chain, including catch handling a failure from
          // granted/refresh and finally running after either completion path.
          const apply=request.call;if(disposed)return none;const navigator=h.navigator;if(disposed)return none;
          const promise=Reflect.apply(apply,request,[navigator,{sysex:false}]) as Promise<MidiAccessLike>;
          promise.then(access=>{if(!disposed)run('permissionGranted',s=>({generation,button:encode(button,s),access:encode(access,s)}));})
            .catch(error=>{if(!disposed)run('permissionFailed',s=>({generation,button:encode(button,s),error:encode(error,s)}));})
            .finally(()=>{if(!disposed)run('permissionFinished',s=>({generation,button:encode(button,s)}));});return none;
        }
        case 'listen':{const element=read(v.element) as ElementLike,event=v.event as unknown as string,fn=(v.connect as unknown as boolean)?connect:(event:{target:{value:string}})=>{if(!disposed)select(event.target.value);};
          const method=capture(element,'addEventListener');if(disposed)return none;listeners.push({element,event,fn});call(method,[event,fn]);return none;}
        case 'number':return result(Number(read(action.value as Wire)));
        case 'add':return result((read(v.left) as string)+(read(v.right) as string));
      }
      throw new Error('Rust MIDI returned an unsupported effect: '+action.kind);
    }
    function run<T=void>(kind:string,value?:(scope:Scope)=>unknown):T {
      check();const id=core.note_midi_input_request(owner);if(!id)throw new Error('Rust MIDI could not allocate an operation.');const scope:Scope={id,references:new Set(),done:false};scopes.add(scope);
      try{let input:unknown={command:{kind,...(value?{value:value(scope)}:{})}};
        for(;;){if(disposed)return undefined as T;const result=step(scope,input);
          if(result.kind==='complete'){const out=result.value as Wire;return(out.kind==='value'?decode(out.value as Wire,scope):undefined) as T;}
          if(result.kind==='failed'){const failure=result.value as Wire;if(failure.kind==='host')throw decode(failure.value as Wire,scope);throw new Error('Rust MIDI input failed: '+failure.kind);}
          if(result.kind!=='effect')throw new Error('Rust MIDI input stopped without a host effect.');
          let reply:Wire;try{reply=effect(result.value as Wire,scope);}catch(error){if(disposed)throw error;reply=wire('thrown',encode(error,scope));}
          input={reply};
        }
      }finally{scope.done=true;scopes.delete(scope);core.note_midi_input_request_free(id);collect();}
    }
    const connect=():void=>{if(!disposed)run('connect');},refresh=():void=>{if(!disposed)run('refresh');},select=(id:string):void=>{if(!disposed)run('select',s=>encode(id,s));};
    const onMessage=(event:{data:ArrayLike<number>}):void=>{if(!disposed)run('message',s=>encode(event,s));};
    function dispose():void {
      if(disposed)return;const buffer=core.note_midi_input_request(owner);let cleanup:{input:Wire;access:Wire;timer:Wire;midis:Wire[]};
      try{if(!buffer||core.note_midi_input_cleanup(owner,buffer)!==1)throw new Error('Rust MIDI could not retire its resources.');cleanup=output(buffer) as typeof cleanup;}finally{if(buffer)core.note_midi_input_request_free(buffer);}
      disposed=true;const input=decode(cleanup.input) as MidiPort|null,access=decode(cleanup.access) as MidiAccessLike|null,midis=cleanup.midis.map(v=>decode(v));
      const pending=[...jobs],lights=[...new Set([...lamps,...pending.map(job=>job.lamp)])],ports=[...boundPorts],accesses=[...boundAccess];
      core.note_midi_input_free(owner);held.clear();pedalled.clear();jobs.clear();lamps.clear();boundPorts.clear();boundAccess.clear();values.clear();identities.clear();
      let failed=false,first:unknown;const attempt=(fn:()=>void):void=>{try{fn();}catch(error){if(!failed){failed=true;first=error;}}};
      for(const {element,event,fn}of listeners.splice(0))attempt(()=>element.removeEventListener?.(event,fn));
      if(input&&!ports.includes(input))ports.push(input);for(const port of ports)attempt(()=>{port.onmidimessage=null;});
      if(access&&!accesses.includes(access))accesses.push(access);for(const value of accesses)attempt(()=>{value.onstatechange=null;});
      if(input)attempt(()=>{input.close?.().catch(()=>{});});
      for(const job of pending)if(job.returned)attempt(()=>timers!.clearTimeout(job.value));
      for(const lamp of lights)attempt(()=>lamp.classList.remove('on'));
      for(const midi of midis)attempt(()=>bus!.off({source:'midi',midi:midi as number}));
      if(failed)throw first;
    }
    const input=(kind:string,value:unknown):void=>run(kind,scope=>encode(value,scope));
    function read<T>(field:string):T{return run<T>('read',()=>field);}
    const message=(status:number,data1:number,data2:number):void=>run('handle',scope=>({status:encode(status,scope),data1:encode(data1,scope),data2:encode(data2,scope)}));
    const parse=(data:ArrayLike<number>,running:number):{messages:MidiMessage[];running:number}=>run('parse',scope=>({data:encode(data,scope),running:encode(running,scope)}));
    return {run,input,read,message,parse,dispose,connect,refresh,select,onMessage,held,pedalled};
  }
  return {backend:'rust',bendSemitones:(lsb,msb)=>core.note_midi_input_bend(lsb,msb),
    parseMIDI(data,running=0){const model=runtime(null,null,null);try{return model.parse(data,running);}finally{model.dispose();}},
    createMidiInput(host:MidiHost):MidiInput {
      const {bus}=host,timers=host.timers||{setTimeout:(fn:()=>void,ms:number)=>setTimeout(fn,ms),clearTimeout:(id:unknown)=>clearTimeout(id as ReturnType<typeof setTimeout>)};
      const model=runtime(host,bus,timers);
      try{model.run('initialize');}catch(error){try{model.dispose();}catch{/* preserve construction error */}throw error;}
      return {backend:'rust',connect:model.connect,refresh:model.refresh,select:model.select,onMessage:model.onMessage,held:model.held,pedalled:model.pedalled,
        disconnect:()=>model.run('disconnect'),panic:()=>model.run('panic'),reset:()=>model.run('reset'),attach:()=>model.run('attach'),
        setStatus:text=>model.input('setStatus',text),setAccess:access=>model.input('setAccess',access),
        handle:(status,data1,data2)=>model.message(status,data1,data2),
        get input(){return model.read<MidiPort|null>('input');},get access(){return model.read<MidiAccessLike|null>('access');},get sustain(){return model.read<boolean>('sustain');},get wheel(){return model.read<number>('wheel');},dispose:model.dispose};
    }};
}
