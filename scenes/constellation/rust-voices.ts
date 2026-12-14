/* Stable renderer boundary for Rust's Constellation voice bank. It copies a
   fixed uniform packet into the scene's existing arrays/vectors in place. */
interface Vector3Value {x:number;y:number;z:number}
interface Vector3Target {set(x:number,y:number,z:number):unknown}
export interface ConstellationVoiceUniforms {
  uVoiceDir:Vector3Target[];uVoiceOnset:number[];uVoiceRelease:number[];uVoiceAmp:number[];
  uVoiceFootprint:number[];uVoiceSwirl:number[];uVoiceOnsetEase:number[];uVoiceReleaseEase:number[];
  uWaveSpeed:number[];uWaveWidth:number[];uWaveAmp:number[];uVoiceShellSpin:Vector3Target[];
}
export interface ConstellationVoices {
  readonly backend:'rust';readonly heldCount:number;
  noteOn(id:number,velocity:number,time:number,yaw:number,shellSpin:Vector3Value):number;
  noteOff(id:number,time:number):number|undefined;
  has(id:number):boolean;reset():void;resetShellSpins():void;
  /** Borrowed output-only storage, valid until disposal or WASM memory growth.
      Repeated reads reuse its identity while the memory buffer is unchanged. */
  packet():Readonly<Float64Array>;
  writeTo(uniforms:ConstellationVoiceUniforms,bands:number[]):void;
  dispose():void;
}
export type ConstellationVoicesBackend=()=>ConstellationVoices;
export interface RustConstellationVoicesCore {
  memory:WebAssembly.Memory;
  note_constellation_voices_version():number;note_constellation_voices_count():number;
  note_constellation_voices_stride():number;note_constellation_voices_frame_len():number;
  note_constellation_voices_new():number;note_constellation_voices_free(id:number):void;
  note_constellation_voices_on(handle:number,id:number,velocity:number,time:number,yaw:number,sx:number,sy:number,sz:number):number;
  note_constellation_voices_off(handle:number,id:number,time:number):number;
  note_constellation_voices_has(handle:number,id:number):number;note_constellation_voices_held(handle:number):number;
  note_constellation_voices_reset(handle:number):void;note_constellation_voices_reset_spins(handle:number):void;
  note_constellation_voices_frame(handle:number):number;
}
const FUNCTIONS=['note_constellation_voices_version','note_constellation_voices_count','note_constellation_voices_stride','note_constellation_voices_frame_len','note_constellation_voices_new','note_constellation_voices_free','note_constellation_voices_on','note_constellation_voices_off','note_constellation_voices_has','note_constellation_voices_held','note_constellation_voices_reset','note_constellation_voices_reset_spins','note_constellation_voices_frame'] as const;
export function readRustConstellationVoicesCore(exports:WebAssembly.Exports):RustConstellationVoicesCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust Constellation voices are missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust Constellation voices are missing their memory.');
  const core=exports as unknown as RustConstellationVoicesCore;
  if(core.note_constellation_voices_version()!==1||core.note_constellation_voices_count()!==16||core.note_constellation_voices_stride()!==17||core.note_constellation_voices_frame_len()!==275)throw new Error('Rust Constellation voices have an unsupported uniform layout; rebuild the website.');
  return core;
}
export function createRustConstellationVoicesBackend(exports:WebAssembly.Exports):ConstellationVoicesBackend {
  const core=readRustConstellationVoicesCore(exports),count=core.note_constellation_voices_count(),stride=core.note_constellation_voices_stride(),length=core.note_constellation_voices_frame_len();
  return ()=>{
    const id=core.note_constellation_voices_new();if(!id)throw new Error('Rust Constellation voices could not allocate a bank.');
    let disposed=false,view:Float64Array|undefined;
    const check=():void=>{if(disposed)throw new Error('The Rust Constellation voice bank has been disposed.');};
    function packet():Float64Array {
      check();const pointer=core.note_constellation_voices_frame(id);
      if(!pointer)throw new Error('Rust Constellation voices did not return their uniform buffer.');
      if(!view||view.buffer!==core.memory.buffer||view.byteOffset!==pointer)view=new Float64Array(core.memory.buffer,pointer,length);
      return view;
    }
    return {
      backend:'rust',get heldCount(){check();return core.note_constellation_voices_held(id);},
      noteOn(note,velocity=0.7,time,yaw,spin){check();const slot=core.note_constellation_voices_on(id,Number(note),typeof velocity==='number'?velocity:NaN,time,yaw,spin.x,spin.y,spin.z);if(!slot)throw new Error('Rust Constellation voices could not allocate a visual voice.');return slot-1;},
      noteOff(note,time){check();const slot=core.note_constellation_voices_off(id,note,time);return slot?slot-1:undefined;},
      has(note){check();return !!core.note_constellation_voices_has(id,note);},
      reset(){check();core.note_constellation_voices_reset(id);},resetShellSpins(){check();core.note_constellation_voices_reset_spins(id);},
      packet,
      writeTo(uniforms,bands){
        const p=packet();
        for(let i=0;i<count;i++){
          const k=i*stride;
          uniforms.uVoiceDir[i].set(p[k],p[k+1],p[k+2]);
          uniforms.uVoiceOnset[i]=p[k+3];uniforms.uVoiceRelease[i]=p[k+4];uniforms.uVoiceAmp[i]=p[k+5];
          uniforms.uVoiceFootprint[i]=p[k+6];uniforms.uVoiceSwirl[i]=p[k+7];uniforms.uVoiceOnsetEase[i]=p[k+8];uniforms.uVoiceReleaseEase[i]=p[k+9];
          uniforms.uWaveSpeed[i]=p[k+10];uniforms.uWaveWidth[i]=p[k+11];uniforms.uWaveAmp[i]=p[k+12];
          uniforms.uVoiceShellSpin[i].set(p[k+13],p[k+14],p[k+15]);bands[i]=p[k+16];
        }
      },
      dispose(){if(disposed)return;disposed=true;view=undefined;core.note_constellation_voices_free(id);},
    };
  };
}
let backend:ConstellationVoicesBackend|undefined,used=false;
export function installRustConstellationVoices(next:ConstellationVoicesBackend):void{if(used)throw new Error('Rust Constellation voices are already in use.');backend=next;}
export function createConstellationVoices():ConstellationVoices{if(!backend)throw new Error('Rust Constellation voices have not been initialized.');used=true;return backend();}
