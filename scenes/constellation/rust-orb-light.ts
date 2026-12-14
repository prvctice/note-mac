/* Fixed analytical light boundary. Rust owns every energy, ranking, pulse and
   spring calculation; this host reads the existing voice values, obtains theme
   colours, and writes the existing Three uniform objects in place. */
import type * as T from '../shared-pool/vendor/three.module.js';
import type {OrbLight,OrbLightBackend,OrbUniforms,OrbVoices} from './orb-light.js';
export interface RustOrbLightCore {
 memory:WebAssembly.Memory;
 note_orb_light_version():number;note_orb_light_packet_len():number;
 note_orb_light_new():number;note_orb_light_free(id:number):void;note_orb_light_live():number;
 note_orb_light_packet(id:number):number;
 note_orb_light_palette(id:number,index:number,r:number,g:number,b:number):number;
 note_orb_light_pole(id:number,r:number,g:number,b:number):number;
 note_orb_light_tint(id:number,present:number,r:number,g:number,b:number):number;
 note_orb_light_pattern(id:number,from:number,to:number,morph:number):number;
 note_orb_light_begin(id:number,time:number,dt:number,yaw:number,tilt:number):number;
 note_orb_light_onset(id:number,index:number,onset:number):number;
 note_orb_light_amplitude(id:number,amp:number):number;
 note_orb_light_measure(id:number,x:number,y:number,z:number,width:number,speed:number):number;
 note_orb_light_release(id:number,release:number):number;note_orb_light_energy(id:number,release:number):number;
 note_orb_light_color(id:number,r:number,g:number,b:number,waveAmp:number):number;
 note_orb_light_rank(id:number):number;note_orb_light_selected(id:number,index:number):number;
 note_orb_light_light_color(id:number,index:number,r:number,g:number,b:number):number;
 note_orb_light_direction(id:number,index:number,x:number,y:number,z:number):number;
 note_orb_light_finish(id:number):number;
 note_orb_light_camera(width:number,height:number,radius:number,distance:number,field:number):number;
}
const FUNCTIONS=['version','packet_len','new','free','live','packet','palette','pole','tint','pattern','begin','onset','amplitude','measure','release','energy','color','rank','selected','light_color','direction','finish','camera'] as const;
export function readRustOrbLightCore(exports:WebAssembly.Exports):RustOrbLightCore {
 for(const suffix of FUNCTIONS)if(typeof exports['note_orb_light_'+suffix]!=='function')throw new Error('Rust orb light is missing note_orb_light_'+suffix);
 if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust orb light is missing memory.');
 const core=exports as unknown as RustOrbLightCore;
 if(core.note_orb_light_version()!==1||core.note_orb_light_packet_len()!==85)throw new Error('Rust orb light has an unsupported uniform layout.');return core;
}
export function createRustOrbLightBackend(exports:WebAssembly.Exports):OrbLightBackend {
 const core=readRustOrbLightCore(exports);
 return {create(Vector3:typeof T.Vector3):OrbLight {
  const id=core.note_orb_light_new();if(!id)throw new Error('Rust orb light could not allocate its state.');
  let disposed=false,view:Float64Array|undefined;
  const check=():void=>{if(disposed)throw new Error('Rust orb light has been disposed.');};
  function packet():Float64Array {
   check();const ptr=core.note_orb_light_packet(id);if(!ptr)throw new Error('Rust orb light has no uniform packet.');
   if(!view||view.buffer!==core.memory.buffer||view.byteOffset!==ptr)view=new Float64Array(core.memory.buffer,ptr,85);return view;
  }
  let uniforms:OrbUniforms;
  const state={nod:0,turn:0,pulse:0};
  const write=(target:T.Vector3,index:number):void=>{const p=packet();target.set(p[index],p[index+1],p[index+2]);};
  try {
   uniforms={
    uOrbBand:{value:Array.from({length:8},()=>new Vector3())},uOrbPole:{value:new Vector3()},uOrbTint:{value:new Vector3()},uOrbPulse:{value:new Vector3()},
    uOrbYaw:{value:0},uOrbTilt:{value:0},uOrbPatFrom:{value:0},uOrbPatTo:{value:0},uOrbMorph:{value:0},
    uOrbLightDir:{value:Array.from({length:4},()=>new Vector3())},uOrbLightCol:{value:Array.from({length:4},()=>new Vector3())},
   };
   for(let i=0;i<8;i++)write(uniforms.uOrbBand.value[i],i*3);
   write(uniforms.uOrbPole.value,24);write(uniforms.uOrbTint.value,27);write(uniforms.uOrbPulse.value,30);
   const p=packet();uniforms.uOrbYaw.value=p[33];uniforms.uOrbTilt.value=p[34];uniforms.uOrbPatFrom.value=p[35];uniforms.uOrbPatTo.value=p[36];uniforms.uOrbMorph.value=p[37];
   for(let i=0;i<4;i++){write(uniforms.uOrbLightDir.value[i],38+i*3);write(uniforms.uOrbLightCol.value[i],50+i*3);}
  } catch(error){core.note_orb_light_free(id);throw error;}
  return {backend:'rust',uniforms,state,
   setPalette(colors,pole){check();for(let i=0;i<8;i++){const c=colors[i];core.note_orb_light_palette(id,i,c[0],c[1],c[2]);if(disposed)return;write(uniforms.uOrbBand.value[i],i*3);}const p=pole||colors[0];core.note_orb_light_pole(id,p[0],p[1],p[2]);if(!disposed)write(uniforms.uOrbPole.value,24);},
   setTint(t){check();core.note_orb_light_tint(id,Number(!!t),t?t[0]:0,t?t[1]:0,t?t[2]:0);if(t&&!disposed)write(uniforms.uOrbTint.value,27);},
   setPattern(from,to,morph){check();core.note_orb_light_pattern(id,from,to,morph);const p=packet();uniforms.uOrbPatFrom.value=p[35];uniforms.uOrbPatTo.value=p[36];uniforms.uOrbMorph.value=p[37];},
   step(time,dt,yaw,tilt,voices:OrbVoices,colorOf){
    check();core.note_orb_light_begin(id,time,dt,yaw,tilt);
    const p=packet();uniforms.uOrbYaw.value=p[33];uniforms.uOrbTilt.value=p[34];
    for(let i=0;i<16;i++){
     if(!core.note_orb_light_onset(id,i,voices.uVoiceOnset[i]))continue;
     if(!core.note_orb_light_amplitude(id,voices.uVoiceAmp[i]))continue;
     const v=voices.uVoiceDir[i];
     core.note_orb_light_measure(id,v.x,v.y,v.z,voices.uWaveWidth[i],voices.uWaveSpeed[i]);
     const reread=core.note_orb_light_release(id,voices.uVoiceRelease[i]);
     core.note_orb_light_energy(id,reread?voices.uVoiceRelease[i]:0);
     const c=colorOf(i);if(disposed)return;
     core.note_orb_light_color(id,c[0],c[1],c[2],voices.uWaveAmp[i]);
    }
    core.note_orb_light_rank(id);
    for(let k=0;k<4;k++){
     const i=core.note_orb_light_selected(id,k);
     if(i<0){core.note_orb_light_light_color(id,k,0,0,0);write(uniforms.uOrbLightCol.value[k],50+k*3);continue;}
     const c=colorOf(i);if(disposed)return;
     core.note_orb_light_light_color(id,k,c[0],c[1],c[2]);write(uniforms.uOrbLightCol.value[k],50+k*3);
     const v=voices.uVoiceDir[i];core.note_orb_light_direction(id,k,v.x,v.y,v.z);write(uniforms.uOrbLightDir.value[k],38+k*3);
    }
    core.note_orb_light_finish(id);write(uniforms.uOrbPulse.value,30);
    const next=packet();state.nod=next[62];state.turn=next[63];state.pulse=next[64];
   },
   dispose(){if(disposed)return;disposed=true;view=undefined;core.note_orb_light_free(id);},
  };
 },fitCamera(camera,w,h,radius,dist){camera.aspect=core.note_orb_light_camera(w,h,radius,dist,0);camera.fov=core.note_orb_light_camera(w,h,radius,dist,1);camera.updateProjectionMatrix();}};
}
