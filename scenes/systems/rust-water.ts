/* Texture mirrors are platform storage, never a second solver. Rust owns all
   numerical work. Scalar samples read four cells, not an entire grid. */
import type {Currents,Waves,WaterBackend,SpringState} from './water.js';
export interface RustWaterCore {
 memory:WebAssembly.Memory;
 note_water_version():number;note_water_max_dimension():number;
 note_water_new(kind:number,n:number,size:number):number;note_water_free(id:number):void;note_water_live():number;
 note_water_field(id:number,kind:number,field:number):number;
 note_water_config(id:number,kind:number,size:number,accumulator:number):number;note_water_accumulator(id:number):number;
 note_water_region(id:number,kind:number,x:number,z:number,radius:number):number;
 note_water_push(id:number,x:number,z:number,dx:number,dz:number,radius:number):number;
 note_water_impulse(id:number,x:number,z:number,strength:number,radius:number):number;
 note_water_stir(id:number,x:number,z:number,dx:number,dz:number):number;
 note_water_step(id:number,kind:number,dt:number):number;
 note_water_sample_plan(n:number,size:number,x:number,z:number,world:number):number;
 note_water_sample_mix(a:number,b:number,c:number,d:number,u:number,v:number):number;
 note_water_spring(x:number,v:number,target:number,dt:number,omega:number):number;
 note_water_spring_velocity(v:number,r:number,decay:number,dt:number,omega:number):number;
 note_water_turn(v:number,rate:number,dt:number,damping:number):number;
}
const FUNCTIONS=['version','max_dimension','new','free','live','field','config','accumulator','region','push','impulse','stir','step','sample_plan','sample_mix','spring','spring_velocity','turn'] as const;
export function readRustWaterCore(exports:WebAssembly.Exports):RustWaterCore {
 for(const suffix of FUNCTIONS)if(typeof exports['note_water_'+suffix]!=='function')throw Error('Rust water is missing note_water_'+suffix);
 if(!(exports.memory instanceof WebAssembly.Memory))throw Error('Rust water is missing memory.');
 const core=exports as unknown as RustWaterCore;
 if(core.note_water_version()!==1||core.note_water_max_dimension()<160)throw Error('Rust water has an unsupported layout.');return core;
}
const CURRENT=['x','z','nextX','nextZ','pressure','nextPressure','divergence'] as const;
const WAVE=['height','previous','next','advected','advectedPrevious'] as const;
const CURRENT_INPUT=[0,1,2,3,6] as const;
type GridHost=Pick<Currents,typeof CURRENT[number]>|Pick<Waves,typeof WAVE[number]>;
function methods(target:object,values:Record<string,unknown>):void {
 for(const [key,value] of Object.entries(values))Object.defineProperty(target,key,{value,writable:true,configurable:true});
}
export function createRustWaterBackend(exports:WebAssembly.Exports):WaterBackend {
 const core=readRustWaterCore(exports);let scratch:Float64Array|undefined;
 function packet(ptr:number):Float64Array {
  if(!ptr)throw Error('Rust water has no scalar result.');
  if(!scratch||scratch.buffer!==core.memory.buffer||scratch.byteOffset!==ptr)scratch=new Float64Array(core.memory.buffer,ptr,6);return scratch;
 }
 function sample(a:Float32Array,n:number,size:number,x:number,z:number,world:number):number {
  const p=packet(core.note_water_sample_plan(n,size,x,z,world));
  // Snapshot scratch before reading host storage: recursive host calls cannot
  // replace a pending sample's addresses or weights.
  const i0=p[0],i1=p[1],i2=p[2],i3=p[3],u=p[4],v=p[5];
  return core.note_water_sample_mix(a[i0],a[i1],a[i2],a[i3],u,v);
 }
 function allocate(kind:number,n:number,size:number){
  if(!Number.isInteger(n)||n<2||n>core.note_water_max_dimension()||!Number.isFinite(size)||size<=0)throw RangeError('Rust water requires a supported grid dimension and positive finite size.');
  const id=core.note_water_new(kind,n,size);if(!id)throw Error('Rust water could not allocate its grids.');
  let disposed=false,buffer=core.memory.buffer;const views=new Map<number,Float32Array>();
  const check=()=>{if(disposed)throw Error('Rust water has been disposed.');};
  const dispose=()=>{if(disposed)return;disposed=true;views.clear();core.note_water_free(id);};
  const field=(kind:number,index:number,count:number)=>{
   check();const ptr=core.note_water_field(id,kind,index);if(!ptr)throw Error('Rust water has no requested grid.');
   if(buffer!==core.memory.buffer){buffer=core.memory.buffer;views.clear();}
   let view=views.get(ptr);if(!view){view=new Float32Array(buffer,ptr,count);views.set(ptr,view);}return view;
  };
  function sync(host:GridHost,kind:number,indices:readonly number[],count:number,upload:boolean):void {
   const keys=kind===0?CURRENT:WAVE;
   for(const i of indices){
    const array=(host as unknown as Record<string,Float32Array>)[keys[i]];
    if(!(array instanceof Float32Array)||array.length!==count)throw RangeError('Rust water grid storage has changed shape.');
    const native=field(kind,i,count);if(upload)native.set(array);else array.set(native);
   }
  }
  function region(kind:number,x:number,z:number,radius:number):readonly number[] {
   check();const p=packet(core.note_water_region(id,kind,x,z,radius));return [p[0],p[1],p[2],p[3]];
  }
  function syncRegion(host:GridHost,kind:number,indices:readonly number[],n:number,area:readonly number[],upload:boolean):void {
   const keys=kind===0?CURRENT:WAVE,[left,right,top,bottom]=area;
   for(const i of indices){
    const array=(host as unknown as Record<string,Float32Array>)[keys[i]];
    if(!(array instanceof Float32Array)||array.length!==n*n)throw RangeError('Rust water grid storage has changed shape.');
    const native=field(kind,i,n*n);
    // Rust supplies the affected rectangle. These are storage copies only;
    // no per-row subarrays or full surface transfers for a pointer wake.
    for(let row=top;row<bottom;row++)for(let col=left;col<right;col++){const at=row*n+col;if(upload)native[at]=array[at];else array[at]=native[at];}
   }
  }
  return {id,check,dispose,field,sync,region,syncRegion};
 }
 type Owner=ReturnType<typeof allocate>;
 function currents(owner:Owner,size:number,n:number,standalone:boolean):Currents {
  const c={size,n} as Currents;
  for(const key of CURRENT)c[key]=new Float32Array(n*n);
  const check=()=>{owner.check();if(c.n!==n)throw RangeError('Rust water grid dimensions cannot change after construction.');};
  const configure=()=>{check();core.note_water_config(owner.id,0,c.size,0);};
  methods(c,{backend:'rust',
   push(x:number,z:number,dx:number,dz:number,radius=.5){configure();const area=owner.region(0,x,z,radius);owner.syncRegion(c,0,[0,1],n,area,true);core.note_water_push(owner.id,x,z,dx,dz,radius);owner.syncRegion(c,0,[0,1],n,area,false);},
   step(dt:number){configure();owner.sync(c,0,CURRENT_INPUT,n*n,true);core.note_water_step(owner.id,0,dt);owner.sync(c,0,[0,1,2,3,4,5,6],n*n,false);},
   sampleX(x:number,z:number){check();return sample(c.x,c.n,c.size,x,z,1);},
   sampleZ(x:number,z:number){check();return sample(c.z,c.n,c.size,x,z,1);},
   // Borrowed view has no independent registry entry or free operation.
   dispose(){if(standalone)owner.dispose();},
  });return c;
 }
 return {backend:'rust',
  createCurrents(size:number,n=56):Currents {
   const owner=allocate(0,n,size);try{return currents(owner,size,n,true);}catch(error){owner.dispose();throw error;}
  },
  createWaves(n=160,size=14):Waves {
   const owner=allocate(1,n,size);
   try {
    const w={n,size,height:new Float32Array(n*n),previous:new Float32Array(n*n),next:new Float32Array(n*n),accumulator:0,
     currents:currents(owner,size,56,false),advected:new Float32Array(n*n),advectedPrevious:new Float32Array(n*n)} as Waves;
    const borrowed=w.currents;
    const check=()=>{owner.check();if(w.n!==n||w.currents!==borrowed||borrowed.n!==56)throw RangeError('Rust water grid dimensions and current owner cannot change after construction.');};
    const configure=()=>{check();core.note_water_config(owner.id,1,w.size,w.accumulator);core.note_water_config(owner.id,0,borrowed.size,0);};
    methods(w,{backend:'rust',
     impulse(x:number,z:number,strength=.05,radius=.12){configure();const area=owner.region(1,x,z,radius);owner.syncRegion(w,1,[0],n,area,true);core.note_water_impulse(owner.id,x,z,strength,radius);owner.syncRegion(w,1,[0],n,area,false);},
     stir(x:number,z:number,dx:number,dz:number){configure();const area=owner.region(0,x,z,.5);owner.syncRegion(borrowed,0,[0,1],56,area,true);core.note_water_stir(owner.id,x,z,dx,dz);owner.syncRegion(borrowed,0,[0,1],56,area,false);},
     step(dt:number){
      configure();owner.sync(w,1,[0,1,2,3,4],n*n,true);owner.sync(borrowed,0,CURRENT_INPUT,56*56,true);
      const before=core.note_water_field(owner.id,1,0);const stepped=core.note_water_step(owner.id,1,dt);
      if(stepped<0)throw Error('Rust water could not step its surface.');
      w.accumulator=core.note_water_accumulator(owner.id);
      if(core.note_water_field(owner.id,1,0)!==before){const old=w.height;w.height=w.next;w.next=old;}
      if(stepped){owner.sync(w,1,[0,1,2,3,4],n*n,false);owner.sync(borrowed,0,[0,1,2,3,4,5,6],56*56,false);}
      return !!stepped;
     },
     sample(x:number,z:number){check();return sample(w.height,w.n,w.size,x,z,1);},
     dispose:owner.dispose,
    });return w;
   }catch(error){owner.dispose();throw error;}
  },
  sampleGrid(a,n,x,y){return sample(a,n,0,x,y,0);},
  spring(state:SpringState,target:number,dt:number,omega=4){
   const p=packet(core.note_water_spring(state.x,state.v,target,dt,omega));const x=p[0],r=p[1],decay=p[2];
   state.x=x;state.v=core.note_water_spring_velocity(state.v,r,decay,dt,omega);return state.x;
  },
  driftTurn(state:SpringState,rate:number,dt:number,damping=.7){
   const p=packet(core.note_water_turn(state.v,rate,dt,damping));const distance=p[0],velocity=p[1];
   state.x+=distance;state.v=velocity;return state.x;
  },
 };
}
