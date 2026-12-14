/* Web Audio objects, property coercion and host calls around shared Rhodes ownership. */
import type {RhodesVoice} from './rhodes-voice.js';
export interface RhodesNode { frequency?: AudioParam; detune?: AudioParam; stop?(at?: number): void; disconnect(): void }
export interface RhodesControlHost {
  start: number; release: number; ctx: Pick<BaseAudioContext,'currentTime'>;
  output: GainNode; volume: GainNode; nodes: RhodesNode[];
  detach(): void; onEnded(voice: RhodesVoice): void; setTimer(callback: () => void, milliseconds: number): unknown;
}
export interface RhodesControlBackend {
  readonly backend: 'rust';
  initialize(output: GainNode, start: number): void;
  voice(host: RhodesControlHost): RhodesVoice;
  resources(): {voices: number; operations: number};
}
interface Core extends WebAssembly.Exports {
  note_rhodes_control_version(): number;
  note_rhodes_control_initial(start: number, field: number): number;
  note_rhodes_control_new(start: number): number;
  note_rhodes_control_state(id: number): number;
  note_rhodes_control_live(kind: number): number;
  note_rhodes_control_retire(id: number): number;
  note_rhodes_control_free(id: number): void;
  note_rhodes_control_operation(owner: number, code: number): number;
  note_rhodes_control_terminal(flags: number, code: number): number;
  note_rhodes_control_advance(id: number, kind: number, value: number, index: number): number;
  note_rhodes_control_value(id: number, field: number): number;
  note_rhodes_control_operation_free(id: number): void;
}
const FUNCTIONS=['note_rhodes_control_version','note_rhodes_control_initial','note_rhodes_control_new',
 'note_rhodes_control_state','note_rhodes_control_live','note_rhodes_control_retire','note_rhodes_control_free',
 'note_rhodes_control_operation','note_rhodes_control_terminal','note_rhodes_control_advance',
 'note_rhodes_control_value','note_rhodes_control_operation_free'] as const;
export function readRustRhodesControlCore(exports: WebAssembly.Exports): Core {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust Rhodes control is missing '+name);
  const core=exports as Core;
  if(core.note_rhodes_control_version()!==1)throw new Error('Rust Rhodes control has an unsupported ABI; rebuild the website.');
  return core;
}
interface Method {receiver: unknown; fn: Function}
export function createRustRhodesControlBackend(exports: WebAssembly.Exports): RhodesControlBackend {
 const core=readRustRhodesControlCore(exports);
 return {
  backend:'rust',
  initialize(output,start){
   output.gain.setValueAtTime(core.note_rhodes_control_initial(start,0),core.note_rhodes_control_initial(start,1));
   output.gain.exponentialRampToValueAtTime(core.note_rhodes_control_initial(start,2),core.note_rhodes_control_initial(start,3));
  },
  resources:()=>({voices:core.note_rhodes_control_live(0),operations:core.note_rhodes_control_live(1)}),
  voice(host){
   const {start,ctx,nodes,output,volume,release,detach,onEnded,setTimer}=host;
   let id=core.note_rhodes_control_new(start),terminal=0;
   if(!id)throw new Error('Rust Rhodes control could not allocate its model.');
   const flags=()=>id?core.note_rhodes_control_state(id):terminal;
   let api: RhodesVoice;
   function cleanup(){run(4);}
   function run(code:number,argument?:number):void{
    const operation=id?core.note_rhodes_control_operation(id,code):core.note_rhodes_control_terminal(terminal,code);
    if(!operation)throw new Error('Rust Rhodes control could not allocate its operation.');
    // Per-operation references preserve nodes already fetched by forEach while
    // allowing live array mutations and nested calls. No resource table survives it.
    const references: RhodesNode[]=[];
    let resolved:Method|undefined,failure:unknown,reply:[number,number,number]=[0,0,0];
    try{
     for(;;){
      const effect=core.note_rhodes_control_advance(operation,...reply);
      if(effect===0)return;
      if(effect===98)throw failure;
      if(effect===99)throw new Error('Rust Rhodes control received an invalid host reply.');
      const f=(field:number)=>core.note_rhodes_control_value(operation,field);
      reply=[0,0,0];
      try{
       switch(effect){
        case 1:reply=[1,ctx.currentTime,0];break;
        // Relational comparison accepts BigInt, while the following ToNumber
        // does not. The original conditional performs both at separate stages.
        case 2:reply=[2,0,Number((argument as number)>f(0))];break;
        case 3:reply=[1,+(argument as number),0];break;
        case 4:reply=[1,+release,0];break;
        case 5:output.gain.cancelScheduledValues(f(0));break;
        case 6:{const receiver=output.gain;resolved={receiver,fn:receiver.setValueAtTime};break;}
        case 7:reply=[1,+output.gain.value,0];break;
        case 8:Reflect.apply(resolved!.fn,resolved!.receiver,[f(0),f(1)]);break;
        case 9:output.gain.exponentialRampToValueAtTime(f(0),f(1));break;
        case 10:reply=[3,0,nodes.length];break;
        case 11:{const index=f(0);if(index in nodes){references.push(nodes[index]);reply=[4,0,references.length];}else reply=[4,0,0];break;}
        case 12:{const node=references[f(0)-1];reply=[2,0,Number(!!(node.frequency&&node.detune))];break;}
        case 13:{const receiver=references[f(0)-1].detune!;resolved={receiver,fn:receiver.setTargetAtTime};break;}
        case 14:reply=[1,+(argument as number),0];break;
        case 15:Reflect.apply(resolved!.fn,resolved!.receiver,[f(0),f(1),f(2)]);break;
        case 16:{const receiver=volume.gain;resolved={receiver,fn:receiver.setTargetAtTime};break;}
        // WebIDL conversion of the unmodified volume argument occurs inside the
        // original setter, after resolving the method and reading the clock.
        case 17:Reflect.apply(resolved!.fn,resolved!.receiver,[argument,f(1),f(2)]);break;
        case 18:references[f(0)-1].stop!(f(1));break;
        case 19:references[f(0)-1].disconnect();break;
        case 20:detach();break;
        case 21:onEnded(api);break;
        case 22:setTimer(cleanup,f(0));break;
        default:throw new Error('Rust Rhodes control returned an unknown effect.');
       }
      }catch(error){failure=error;reply=[5,0,0];}
     }
    }finally{
     core.note_rhodes_control_operation_free(operation);
     if(id){const snapshot=flags();if(core.note_rhodes_control_retire(id)){terminal=snapshot;id=0;}}
    }
   }
   api={
    get ended(){return !!(flags()&4);},get released(){return !!(flags()&2);},
    setPitchBend(value){run(2,value);},setVolume(value){run(3,value);},
    release(at){run(0,at);},stop(){run(1);},
   };
   return api;
  },
 };
}
let installed: RhodesControlBackend|undefined;
export function installRustRhodesControl(backend:RhodesControlBackend):void{
 if(installed&&installed!==backend)throw new Error('Rust Rhodes control has already been initialized.');installed=backend;
}
export function requireRustRhodesControl():RhodesControlBackend{
 if(!installed)throw new Error('Rust Rhodes control has not been initialized.');return installed;
}

export function rhodesControlBackend(): 'rust' {return requireRustRhodesControl().backend;}
