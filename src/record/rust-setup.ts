/* Setup host effects. Rust owns capture/apply/recall decisions; settings,
   loop and callback objects remain opaque in an operation-local host arena.
   Synchronous effects do not add Promise turns. Nested apply and each explicit
   await retain the original async function boundaries. */
import type {Setup, Setups, SetupHost, SetupBackend, SetupTransaction} from './setup.js';
import {trackIds} from '../core/tracks.js';

export interface RustSetupCore {
  memory: WebAssembly.Memory;
  note_setup_version(): number;
  note_setup_new(): number;
  note_setup_new_transactional?(): number;
  note_setup_free(owner: number): void;
  note_setup_live(kind: number): number;
  note_setup_operation(owner: number, command: number, truthy: number, open: number, track: number): number;
  note_setup_operation_free(id: number): void;
  note_setup_text(id: number, length: number): number;
  note_setup_advance(id: number, kind: number, value: number): number;
  note_setup_value_len(id: number): number;
  note_setup_value(id: number, index: number): number;
  note_setup_error_ptr(code: number): number;
  note_setup_error_len(code: number): number;
}
const FUNCTIONS = ['note_setup_version','note_setup_new','note_setup_free','note_setup_live','note_setup_operation',
  'note_setup_operation_free','note_setup_text','note_setup_advance','note_setup_value_len','note_setup_value',
  'note_setup_error_ptr','note_setup_error_len'] as const;
export function readRustSetupCore(exports: WebAssembly.Exports): RustSetupCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust setups are missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust setups are missing memory.');
  const core = exports as unknown as RustSetupCore;
  if (core.note_setup_version() !== 1) throw new Error('Rust setups have an unsupported ABI; rebuild the website.');
  return core;
}
interface Scope { id: number; refs: unknown[]; done: boolean; abort?: AbortController }
interface Captured { receiver: unknown; method: unknown; awaitResult: boolean; transaction?: boolean }
interface Action { code: number; fields: number[] }
// Indexed by the core's field codes; the retired accompaniment's codes (3, 4, 6, 7, 8) are unused.
const FIELDS: Readonly<Record<number, string>> = {0:'loop',1:'settings',2:'metronomeOn',5:'instrument',9:'muted',10:'version',11:'tracks',
  12:'load',13:'snapshot',14:'clear',15:'setInstrument'};
type Reply = [kind: number, value: number];
// An await source that has already been called still needs rejection handling
// if that call synchronously disposes the controller. Assimilate it exactly
// once, without retaining an operation/host or resuming any setup effects.
async function observeAbandonedAwait(value: unknown): Promise<void> {try{await value;}catch{}}
export function createRustSetupBackend(exports: WebAssembly.Exports): SetupBackend {
  const core = readRustSetupCore(exports), decoder = new TextDecoder();
  const error = (code: number): Error => new Error(decoder.decode(new Uint8Array(core.memory.buffer,core.note_setup_error_ptr(code),core.note_setup_error_len(code))));
  const create = (host: SetupHost, transaction?: SetupTransaction): Setups => {
    if (transaction && typeof core.note_setup_new_transactional !== 'function')
      throw new Error('Rust setup transactions are missing; rebuild the application.');
    const owner = transaction ? core.note_setup_new_transactional!() : core.note_setup_new();
    if (!owner) throw new Error('Rust setups could not allocate a controller.');
    let disposed = false;
    const scopes = new Set<Scope>();
    const check = (): void => {if (disposed) throw error(1);};
    function keep(scope: Scope, value: unknown): number {check();scope.refs.push(value);return scope.refs.length-1;}
    function encode(scope: Scope, value: unknown): Reply {
      check();
      if (value === undefined) return [0,0];
      if (value === null) return [1,0];
      if (typeof value === 'boolean') return [2,Number(value)];
      if (typeof value === 'number') return [3,value];
      if (typeof value === 'string') {
        const pointer = core.note_setup_text(scope.id,value.length);
        if (!pointer && value.length) throw new Error('Rust setups could not allocate their text boundary.');
        const units = new Uint16Array(core.memory.buffer,pointer,value.length);
        for (let i=0;i<value.length;i++) units[i]=value.charCodeAt(i);
        return [6,0];
      }
      return [value ? 5 : 4,keep(scope,value)];
    }
    function reader(scope: Scope, fields: number[]): {number(): number; value(): unknown} {
      let at=0;
      const number = (): number => {if(at>=fields.length)throw new Error('Rust setups returned a truncated effect.');return fields[at++];};
      return {number,value(): unknown {
        switch(number()) {
          case 0:return undefined;case 1:return null;case 2:return !!number();case 3:return number();
          case 4:case 5:{const index=number();if(!Number.isInteger(index)||index<0||index>=scope.refs.length)throw new Error('Rust setups referenced an unowned host value.');return scope.refs[index];}
          case 6:{const length=number(),parts=[];for(let i=0;i<length;i+=8192){const units=[];for(let j=0;j<Math.min(8192,length-i);j++)units.push(number());parts.push(String.fromCharCode(...units));}return parts.join('');}
          default:throw new Error('Rust setups returned an invalid host value.');
        }
      }};
    }
    function createScope(command: number, value?: unknown, open=false, track=0, secondary?: unknown): Scope {
      check();const id=core.note_setup_operation(owner,command,Number(!!value),Number(!!open),track);
      if(!id)throw new Error('Rust setups could not allocate an operation.');
      const scope={id,refs:[undefined,value,secondary],done:false};scopes.add(scope);return scope;
    }
    function finish(scope: Scope): void {if(scope.done)return;scope.done=true;scopes.delete(scope);core.note_setup_operation_free(scope.id);scope.refs.length=0;}
    function step(scope: Scope, reply: Reply): Action {
      check();const code=core.note_setup_advance(scope.id,...reply);
      // Snapshot before entering any host getter: reentry may grow memory or
      // dispose this operation. No effect rereads freed native storage.
      const fields=Array.from({length:core.note_setup_value_len(scope.id)},(_,i)=>core.note_setup_value(scope.id,i));
      if(code<0){if(fields[0]===6)throw scope.refs[fields[1]];throw error(fields[0]);}
      return {code,fields};
    }
    function captured(receiver: unknown, name: PropertyKey, awaitResult=false): Captured {
      check();const method=(receiver as Record<PropertyKey,unknown>)[name];check();return {receiver,method,awaitResult};
    }
    function hostMethod(code: number): Captured {
      let receiver: unknown=host,name: string;
      switch(code) {
        case 0:name='releaseAll';break;case 1:receiver=host.click;name='stop';break;
        case 2:name='looper';break;case 3:name='settings';break;
        case 4:receiver=host.instruments;name='keepTrackInstruments';break;
        case 5:name='adopt';break;
        case 7:name='save';break;case 8:name='applyGround';break;case 9:name='buildKeyboard';break;
        case 10:name='applyKeyboardMin';break;case 11:name='applySound';break;case 12:name='publishMixer';break;
        case 13:name='refreshControls';break;case 14:receiver=host.click;name='showTempo';break;
        case 15:receiver=host.instruments;name='select';break;
        case 16:receiver=host.instruments;name='armedInstrument';break;
        case 17:name='setMuted';break;case 18:name='hardMuted';break;
        case 19:receiver=host.click;name='start';break;case 20:receiver=host.click;name='sync';break;
        case 23:name='muted';break;case 24:name='recording';break;
        case 25:{
          if (!transaction) throw new Error('The setup transaction host is unavailable.');
          return {...captured(transaction, 'apply', true), transaction:true};
        }
        default:throw new Error('Rust setups requested an invalid host method.');
      }
      check();return captured(receiver,name,code===15);
    }
    function invoke(call: Captured, args: unknown[], scope: Scope): unknown {
      check();
      if (call.transaction) args.push((scope.abort ||= new AbortController()).signal);
      const value=Reflect.apply(call.method as Function,call.receiver,args);
      if(disposed&&call.awaitResult)void observeAbandonedAwait(value);
      return value;
    }
    function effect(scope: Scope, action: Action): unknown {
      const r=reader(scope,action.fields);
      switch(action.code) {
        case 1:return invoke(hostMethod(r.number()),[],scope);
        case 2:return hostMethod(r.number());
        case 3:{const object=r.value(),key=FIELDS[r.number()];return (object as Record<string,unknown>)[key];}
        case 4:{const object=r.value(),key=FIELDS[r.number()],call=captured(object,key);return call.method==null?call.method:call;}
        case 5:{const call=r.value() as Captured,count=r.number(),args=[];for(let i=0;i<count;i++)args.push(r.value());return invoke(call,args,scope);}
        case 6:{const object=r.value(),key=FIELDS[r.number()],value=r.value();(object as Record<string,unknown>)[key]=value;return undefined;}
        case 7:{const value=r.value();return JSON.parse(JSON.stringify(value));}
        case 10:return {version:1,muted:r.value(),settings:r.value(),loop:r.value()};
        case 12:{
          const setup=r.value(),open=!!r.number(),pending=runAsync<boolean>(1,setup,open);
          // A synchronous host callback can dispose both operations before the
          // outer driver can encode and await this internally created Promise.
          // Observe only that orphan, retaining the exact Promise and the normal
          // await path's timing. Normal host await sources are not pre-observed.
          if(disposed)void pending.catch(()=>{});
          return pending;
        }
        case 13:{const looper=r.value(),count=r.number();return trackIds(count).map(track=>runSync<unknown>(3,looper,false,track));}
        case 14:{const looper=r.value(),tracks=r.value() as unknown[];tracks.forEach((id,track)=>{runSync<void>(4,looper,false,track,id);});return undefined;}
        default:throw new Error('Rust setups requested an invalid host effect.');
      }
    }
    function runSync<T>(command: number, value?: unknown, open=false, track=0, secondary?: unknown): T {
      const scope=createScope(command,value,open,track,secondary);let reply:Reply=[0,0];
      try {for(;;){const action=step(scope,reply);if(!action.code)return reader(scope,action.fields).value() as T;
        if(action.code===11)throw new Error('Rust setups requested asynchronous work from a synchronous operation.');
        try{reply=encode(scope,effect(scope,action));}catch(e){check();reply=[7,keep(scope,e)];}
      }}finally{finish(scope);}
    }
    async function runAsync<T>(command: number, value?: unknown, open=false): Promise<T> {
      const scope=createScope(command,value,open);let reply:Reply=[0,0];
      try {for(;;){const action=step(scope,reply);if(!action.code)return reader(scope,action.fields).value() as T;
        try {
          if(action.code===11){const value=await reader(scope,action.fields).value();check();reply=encode(scope,value);}
          else reply=encode(scope,effect(scope,action));
        }catch(e){check();reply=[7,keep(scope,e)];}
      }}finally{finish(scope);}
    }
    return {
      backend:'rust',capture:()=>runSync<Setup>(0),apply:(setup,open)=>runAsync<boolean>(1,setup,open),restore:setup=>runAsync<void>(2,setup),
      dispose(){if(disposed)return;disposed=true;core.note_setup_free(owner);for(const scope of scopes){scope.abort?.abort();scope.done=true;scope.refs.length=0;}scopes.clear();},
    };
  };
  return {backend:'rust',create:host=>create(host),createTransactional(host,transaction) {
    if (!transaction || typeof transaction.apply !== 'function') throw new Error('A native setup transaction is required.');
    return create(host,transaction);
  }};
}
