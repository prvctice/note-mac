/* Native navigation is the sole mutable viewport authority. The small host
   snapshot is refreshed after every commit; paint-time getters never cross WASM.
   Every borrowed view is consumed synchronously, before any platform callback. */
export interface TimelineViewport {
  readonly backend:'rust'; readonly zoom:number; readonly scroll:number; readonly follow:boolean;
  readonly split:number; readonly meter:number; readonly pixelsPerBeat:number;
  /** How far out the zoom goes now: the whole song in about 90% of the width (never less far than 16 bars across). */
  readonly zoomMin:number;
  resize(width:number,height:number):boolean; setMeter(value:number):void;
  advance(dt:number,length:number,play:number,running:boolean,regionEnd:number,drag:boolean,reduced:boolean):boolean;
  scaleAt(zoom:number):number; zoomTo(zoom:number,x:number|null|undefined,play:number,oldScale:number):boolean;
  fit(end:number):void; pan(px:number):boolean; setFollow(on:boolean):boolean;
  setSplit(value:number):boolean; previewSplit(value:number):void; resetScroll():void; activate():void;
  laneBox():{h:number[],top:number[]}; snapshot():readonly number[]; dispose():void;
}
export interface TimelineViewportBackend {readonly backend:'rust'; create(lanes:number,follow:boolean,split:number):TimelineViewport}
const FUNCTIONS=['version','new','free','live','input','command','output','lanes','lane_count','scale'] as const;
type Core={memory:WebAssembly.Memory}&Record<`note_timeline_view_${typeof FUNCTIONS[number]}`,(...args:number[])=>number>;
export function readRustTimelineViewportCore(exports:WebAssembly.Exports):Core {
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust timeline viewport is missing memory.');
  for(const suffix of FUNCTIONS)if(typeof exports[`note_timeline_view_${suffix}`]!=='function')throw new Error('Rust timeline viewport is missing '+suffix);
  const core=exports as unknown as Core;
  if(core.note_timeline_view_version()!==2)throw new Error('Rust timeline viewport has an unsupported ABI.');
  return core;
}
export function createRustTimelineViewportBackend(exports:WebAssembly.Exports):TimelineViewportBackend {
  const core=readRustTimelineViewportCore(exports);
  return {backend:'rust',create(count,follow,split){
    if(!Number.isInteger(count)||count<1||count>0xffffffff)throw new Error('Rust timeline viewport has an invalid lane count.');
    const state=new Float64Array(15),lanes=new Float64Array(count*2);
    const id=core.note_timeline_view_new(count,Number(follow),split);
    if(!id)throw new Error('Rust timeline viewport could not allocate its state.');
    let disposed=false;
    const check=()=>{if(disposed)throw new Error('Rust timeline viewport is disposed.');};
    const view=(ptr:number,n:number)=>{
      const buffer=core.memory.buffer;
      if(!Number.isSafeInteger(ptr)||ptr<=0||ptr%8||ptr+n*8>buffer.byteLength)throw new Error('Rust timeline viewport returned an invalid buffer.');
      return new Float64Array(buffer,ptr,n);
    };
    function refresh(){check();const statePtr=core.note_timeline_view_output(id);check();state.set(view(statePtr,15));
      const laneCount=core.note_timeline_view_lane_count(id);check();if(laneCount!==count)throw new Error('Rust timeline viewport returned an invalid lane count.');
      const lanePtr=core.note_timeline_view_lanes(id);check();lanes.set(view(lanePtr,count*2));}
    function run(op:number,...values:number[]):boolean {check();const ptr=core.note_timeline_view_input(id);check();const input=view(ptr,7);input.fill(0);input.set(values);
      const status=core.note_timeline_view_command(id,op);check();if(status!==1)throw new Error('Rust timeline viewport command failed: '+status);
      refresh();return !!state[13];}
    function dispose(){if(disposed)return;disposed=true;core.note_timeline_view_free(id);}
    try {refresh();return {
      backend:'rust',get zoom(){return state[0];},get scroll(){return state[1];},get follow(){return !!state[2];},
      get split(){return state[7];},get meter(){return state[8];},get pixelsPerBeat(){return state[9];},get zoomMin(){return state[14];},
      resize:(w,h)=>run(1,w,h),setMeter(v){run(2,v);},
      advance(dt,length,play,running,end,drag,reduced){run(3,dt,length,play,Number(running),end,Number(drag),Number(reduced));return !!state[12];},
      scaleAt(z){check();const value=core.note_timeline_view_scale(id,z);check();return value;},
      zoomTo:(z,x,play,old)=>run(4,z,x==null?0:x,Number(x!=null),play,old),fit(end){run(5,end);},pan:px=>run(6,px),
      setFollow:on=>run(7,Number(on)),setSplit:v=>run(8,v),previewSplit(v){run(9,v);},resetScroll(){run(10);},activate(){run(11);},
      laneBox(){check();const h:number[]=[],top:number[]=[];for(let i=0;i<count;i++){h.push(lanes[i*2]);top.push(lanes[i*2+1]);}return {h,top};},
      snapshot(){return Array.from(state);},dispose,
    };}catch(error){dispose();throw error;}
  }};
}
let installed:TimelineViewportBackend|null=null;
export function installRustTimelineViewport(backend:TimelineViewportBackend):void {installed=backend;}
export function createTimelineViewport(lanes:number,follow:boolean,split:number):TimelineViewport {
  if(!installed)throw new Error('Timeline viewport requires a Rust backend.');return installed.create(lanes,follow,split);
}
export function timelineViewportBackend():'rust' {
  if(!installed)throw new Error('Timeline viewport requires a Rust backend.');return installed.backend;
}
