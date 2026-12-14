/* The looper's autosave: a debounced local save of the current loop (src/record/looper-host.ts keeps the app's in
   IndexedDB through note-library.js) and its restore on load. A loop the format (loop-format.ts) would not read back is
   never saved; every failure reaches onError or the storage error channel (src/core/storage.ts). */
import type {TimerId} from '../audio/audio-transport.js';
import type {LoopData, StoredLoop} from './loop-format.js';
import {sanitize} from './loop-format.js';
import {NoteStorage} from '../core/storage.js';
import {createLoopPersistenceModel} from './rust-loop-persistence.js';

/** Where persist() keeps the loop: promises for the stored record. */
export interface LoopStorage { get(): Promise<StoredLoop | null | undefined>; put(record: LoopData & {bpm: number | undefined; savedAt: number}): Promise<unknown>; remove(): Promise<unknown> }
export interface PersistOptions {
  looper: {snapshot(): LoopData | null; readonly state: string; load(data: StoredLoop | null | undefined, message?: string): boolean; readonly tracks?: number};
  storage: LoopStorage;
  tempo?(): number | undefined;
  delay?: number;
  message?: string;
  setTimer?(run: () => void, ms: number): TimerId;
  clearTimer?(id: TimerId): void;
  onError?(error: unknown, operation: 'write' | 'read'): void;
}
// Debounced local save of the current loop. storage: {get(), put(record), remove()} returning promises.
// onError(error, operation): operation 'write' (a save or removal failed, or the loop is too large to keep: an error
// named LoopTooLargeError, the last good save stays) or 'read' (the restore). A restore that failed leaves the stored
// loop as it is: nothing is saved over it from this page (the next load tries again). Without onError, a failure
// reaches the app's storage error channel (storage.ts); nothing is dropped silently, and an onError that throws never
// stops later saves.
export const LOOP_TOO_LARGE='LoopTooLargeError';
const reportLoop=(error: unknown,operation: 'write' | 'read')=>{NoteStorage.report({id:'loop',key:'note-library/media note:current-loop',kind:'indexeddb',operation,error});};
export function persist({looper,storage,tempo=()=>undefined,delay=400,message='',setTimer=setTimeout,clearTimer=clearTimeout,onError=reportLoop}: PersistOptions){
  // The model has no platform references. The executor retains captured records
  // and the original Promise chain until their admitted I/O has completed.
  let timer: TimerId | null=null,chain: Promise<unknown>=Promise.resolve(),dead=false,reads=0,drained=false;
  const model=createLoopPersistenceModel();
  let completion:Promise<void>|null=null,resolveCompletion:()=>void=()=>{},rejectCompletion:(error:unknown)=>void=()=>{};
  let cleanupError:unknown,cleanupFailed=false;
  const check=()=>{if(dead)throw new Error('Loop persistence is disposed.');};
  const failed=(error:unknown)=>{if(!cleanupFailed){cleanupFailed=true;cleanupError=error;}};
  const finish=()=>{if(!dead||!drained||reads)return;try{model.dispose();}catch(error){failed(error);}if(cleanupFailed)rejectCompletion(cleanupError);else resolveCompletion();};
  // A throwing onError is rethrown on its own task, never into the save chain.
  const tell=(error: unknown,operation: 'write' | 'read')=>{try{onError(error,operation);}catch(thrown){setTimeout(()=>{throw thrown;},0);}};
  function write(){
    check();timer=null;
    if(!model.beginWrite())return chain; // The stored loop could not be read: never saved over.
    const loop=looper.snapshot(),record=loop&&{...loop,bpm:tempo(),savedAt:Date.now()};
    check();const valid=!record||!!sanitize(record,looper.tracks);check();
    const ticket=model.admitWrite(!!record,valid);
    if(!ticket){ // Too large to keep; the last good save stays.
      tell(Object.assign(new Error('The loop is too large to save.'),{name:LOOP_TOO_LARGE}),'write');return chain;
    }
    chain=chain.then(()=>model.startWrite(ticket)===1?storage.put(record!):storage.remove()).catch(error=>tell(error,'write'));
    return chain;
  }
  function changed(){
    check();if(model.changed()!==2)return;
    if(model.timerPending())clearTimer(timer!);
    check();timer=setTimer(write,delay);check();model.timerInstalled(timer!==null);
  }
  function flush(){check();if(!model.timerPending())return chain;clearTimer(timer!);return write();}
  async function restore(){
    check();reads++;
    try {
    let restored=false;
    try{
      const record=await storage.get();
      if(dead)return false;
      if(model.restoreCanReadState(!!record) && looper.state==='empty'){
        if(dead)return false;model.loadStarted();try{restored=looper.load(record,message);}finally{model.loadFinished();}
      }
    }catch(error){if(dead)return false;model.restoreFailed();tell(error,'read');}
    if(dead)return false;if(model.restoreFinished())changed();
    return restored;
    }finally{reads--;finish();}
  }
  // Explicit unmount is additional lifecycle support. Already-admitted writes
  // drain in their original order; entered reads stay observed but cannot load
  // after disposal. Ordinary changed/flush/restore paths add no Promise turns.
  function dispose():Promise<void>{
    if(completion)return completion;dead=true;
    completion=new Promise<void>((resolve,reject)=>{resolveCompletion=resolve;rejectCompletion=reject;});
    try{if(model.timerPending())clearTimer(timer!);}catch(error){failed(error);}
    timer=null;try{model.timerInstalled(false);}catch(error){failed(error);}
    void chain.then(()=>{drained=true;finish();},()=>{drained=true;finish();});
    return completion;
  }
  return {changed,flush,restore,dispose};
}
