/* Required shared Rust surface; renderer and platform services stay outside. */
export interface SpringState {x:number;v:number}
export interface Currents {
 size:number;n:number;
 x:Float32Array;z:Float32Array;nextX:Float32Array;nextZ:Float32Array;
 pressure:Float32Array;nextPressure:Float32Array;divergence:Float32Array;
 readonly backend:'rust';
 push(x:number,z:number,dx:number,dz:number,radius?:number):void;
 step(dt:number):void;sampleX(x:number,z:number):number;sampleZ(x:number,z:number):number;
 /** A Waves-owned view borrows its parent; only standalone Currents disposes itself. */
 dispose():void;
}
export interface Waves {
 n:number;size:number;height:Float32Array;previous:Float32Array;next:Float32Array;
 accumulator:number;currents:Currents;advected:Float32Array;advectedPrevious:Float32Array;
 readonly backend:'rust';
 impulse(x:number,z:number,strength?:number,radius?:number):void;
 stir(x:number,z:number,dx:number,dz:number):void;step(dt:number):boolean;sample(x:number,z:number):number;
 dispose():void;
}
export interface WaterBackend {
 readonly backend:'rust';
 createCurrents(size:number,n?:number):Currents;createWaves(n?:number,size?:number):Waves;
 sampleGrid(a:Float32Array,n:number,x:number,y:number):number;
 spring(state:SpringState,target:number,dt:number,omega?:number):number;
 driftTurn(state:SpringState,rate:number,dt:number,damping?:number):number;
}
let backend:WaterBackend|undefined,used=false;
export function installRustWater(next:WaterBackend):void {
 if(used)throw Error('The Rust water system is already in use.');
 if(!next||next.backend!=='rust'||['createCurrents','createWaves','sampleGrid','spring','driftTurn'].some(key=>typeof next[key as keyof WaterBackend]!=='function'))throw Error('A Rust water backend is required.');
 backend=next;
}
function required():WaterBackend {if(!backend)throw Error('The Rust water system has not been initialized.');used=true;return backend;}
export function waterBackend():'rust' {return required().backend;}
const CurrentsClass=class {constructor(size:number,n?:number){
 const currents=required().createCurrents(size,n);
 try{return Object.setPrototypeOf(currents,new.target.prototype);}catch(error){try{currents.dispose();}catch{}throw error;}
}} as unknown as {new(size:number,n?:number):Currents};
const WavesClass=class {constructor(n?:number,size?:number){
 const waves=required().createWaves(n,size);
 try{Object.setPrototypeOf(waves.currents,CurrentsClass.prototype);return Object.setPrototypeOf(waves,new.target.prototype);}
 catch(error){try{waves.dispose();}catch{}throw error;}
}} as unknown as {new(n?:number,size?:number):Waves};
export const NoteWater={Currents:CurrentsClass,
 sampleGrid(a:Float32Array,n:number,x:number,y:number):number{return required().sampleGrid(a,n,x,y);},
 Waves:WavesClass,
 spring(state:SpringState,target:number,dt:number,omega?:number):number{return required().spring(state,target,dt,omega);},
 driftTurn(state:SpringState,rate:number,dt:number,damping?:number):number{return required().driftTurn(state,rate,dt,damping);},
};
