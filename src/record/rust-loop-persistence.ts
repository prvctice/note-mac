/* Scalar policy calls; records, Promise objects, timers and storage never cross
   this boundary. Each admitted write has an ordered native ticket. */
export interface LoopPersistenceModel {
  changed():number; timerPending():boolean; timerInstalled(present:boolean):void;
  beginWrite():boolean; admitWrite(hasRecord:boolean,valid:boolean):number; startWrite(ticket:number):number;
  restoreCanReadState(hasRecord:boolean):boolean; loadStarted():void; loadFinished():void;
  restoreFailed():void; restoreFinished():boolean; queuedWrites():number; dispose():void;
}
export interface LoopPersistenceBackend {readonly backend:'rust';create():LoopPersistenceModel}
const FUNCTIONS=['version','new','free','live','command'] as const;
type Core=Record<`note_loop_persistence_${typeof FUNCTIONS[number]}`,(...args:number[])=>number>;
export function readRustLoopPersistenceCore(exports:WebAssembly.Exports):Core {
  for(const suffix of FUNCTIONS)if(typeof exports[`note_loop_persistence_${suffix}`]!=='function')throw new Error('Rust loop persistence is missing '+suffix);
  const core=exports as unknown as Core;
  if(core.note_loop_persistence_version()!==1)throw new Error('Rust loop persistence has an unsupported ABI.');
  return core;
}
export function createRustLoopPersistenceBackend(exports:WebAssembly.Exports):LoopPersistenceBackend {
  const core=readRustLoopPersistenceCore(exports);
  return {backend:'rust',create(){
    const id=core.note_loop_persistence_new();if(!id)throw new Error('Rust loop persistence could not allocate its state.');
    let disposed=false;
    function run(op:number,a=0,b=0):number {
      if(disposed)throw new Error('Rust loop persistence is disposed.');
      const result=core.note_loop_persistence_command(id,op,a,b);
      if(disposed)throw new Error('Rust loop persistence is disposed.');
      if(!Number.isSafeInteger(result)||result<0)throw new Error('Rust loop persistence rejected a command: '+result);
      return result;
    }
    return {changed:()=>run(1),timerPending:()=>!!run(2),timerInstalled:v=>{run(3,Number(v));},beginWrite:()=>!!run(4),
      admitWrite:(has,valid)=>run(5,Number(has),Number(valid)),startWrite:ticket=>run(6,ticket),
      restoreCanReadState:has=>!!run(7,Number(has)),loadStarted:()=>{run(8);},loadFinished:()=>{run(9);},
      restoreFailed:()=>{run(10);},restoreFinished:()=>!!run(11),queuedWrites:()=>run(12),
      dispose(){if(disposed)return;disposed=true;core.note_loop_persistence_free(id);}};
  }};
}
let installed:LoopPersistenceBackend|null=null;
export function installRustLoopPersistence(backend:LoopPersistenceBackend):void {installed=backend;}
export function createLoopPersistenceModel():LoopPersistenceModel {
  if(!installed)throw new Error('Loop persistence requires a Rust backend.');return installed.create();
}
export function loopPersistenceBackend():'rust' {
  if(!installed)throw new Error('Loop persistence requires a Rust backend.');return installed.backend;
}
