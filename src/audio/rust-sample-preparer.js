// A fixed pool of browser threads, sized by Rust's shared preparation bound.
// The caller owns cache/job policy and renderer reservations. This adapter only
// fetches/decodes explicit jobs and returns or cancels their actual results.
export class RustSamplePreparer {
  static async create(module) {
    const e=new WebAssembly.Instance(module,{}).exports;
    if(e.note_asset_abi_version()!==1)throw Error('Rust asset ABI mismatch');
    const pool=new RustSamplePreparer(module,e.note_asset_preparations());
    try{await Promise.all(pool.slots.map(s=>s.ready));return pool;}
    catch(error){pool.slots.forEach(s=>s.worker.terminate());throw error;}
  }
  constructor(module,count) {
    this.next=0;this.closing=false;this.closure=null;this.slots=[];
    for(let i=0;i<count;i++){
      const worker=new Worker(new URL('./rust-sample-worker.js',import.meta.url),{type:'module',name:'NOTE sample preparation'});
      const slot={worker,active:null,failed:false,closed:false};this.slots.push(slot);
      slot.ready=new Promise((resolve,reject)=>{slot.readyResolve=resolve;slot.readyReject=reject;});slot.ready.catch(()=>{});
      slot.closedPromise=new Promise(resolve=>{slot.closedResolve=resolve;});
      const fail=error=>{slot.failed=true;slot.readyReject(error);slot.active?.reject(error);slot.active=null;worker.terminate();slot.closedResolve({forced:true});};
      worker.onerror=event=>fail(Error(event.message||'Sample worker stopped'));
      worker.onmessageerror=()=>fail(Error('Sample worker message could not be read'));
      worker.onmessage=({data})=>{
        if(data.type==='ready'){if(data.live!==0)return fail(Error('Sample worker started with an owner'));slot.readyResolve();return;}
        if(data.type==='closed'){slot.closed=true;slot.closedResolve(data);return;}
        if(data.type==='fault')return fail(Error(data.message));
        const active=slot.active;if(data.type!=='result'||!active||data.id!==active.id)return fail(Error('Stale sample worker result'));
        if(data.live!==0)return fail(Error('Sample worker retained a decoder owner'));
        slot.active=null;
        if(data.error||active.cancelled){const error=Error(data.error||'Sample preparation cancelled');error.cancelled=!!(data.cancelled||active.cancelled);active.reject(error);}
        else active.resolve({frames:data.frames,channels:data.channels,planes:data.planes,decoderLive:data.live});
      };
      worker.postMessage({type:'init',module});
    }
  }
  get active(){return this.slots.filter(s=>s.active).length;}
  start(url,rate) {
    if(this.closing)throw Error('Sample preparation is closed');
    const slot=this.slots.find(s=>!s.active&&!s.failed&&!s.closed);if(!slot)return null;
    if(!Number.isSafeInteger(this.next+1))throw Error('Sample preparation sequence exhausted');
    const active={id:++this.next,cancelled:false};slot.active=active;
    const promise=new Promise((resolve,reject)=>{active.resolve=resolve;active.reject=reject;});promise.catch(()=>{});active.promise=promise;
    const cancel=()=>{if(slot.active===active){active.cancelled=true;slot.worker.postMessage({type:'cancel',id:active.id});}};
    try{slot.worker.postMessage({type:'prepare',id:active.id,url:String(url),rate});}
    catch(error){slot.active=null;active.reject(error);}
    return Object.freeze({promise,cancel});
  }
  close() {
    if(this.closure)return this.closure;this.closing=true;
    this.closure=(async()=>{
      const pending=[];
      for(const slot of this.slots)if(slot.active){slot.active.cancelled=true;pending.push(slot.active.promise);slot.worker.postMessage({type:'cancel',id:slot.active.id});}
      await Promise.allSettled(pending);
      for(const slot of this.slots)if(!slot.failed&&!slot.closed)slot.worker.postMessage({type:'close'});
      const reports=await Promise.all(this.slots.map(s=>s.closedPromise));
      for(const slot of this.slots)slot.worker.terminate();
      if(reports.some(r=>!r.forced&&r.live!==0))throw Error('Sample decoder remained live at close');
      return {workers:this.slots.length,active:this.active,forced:reports.filter(r=>r.forced).length,decoderOwners:reports.reduce((n,r)=>n+(r.live||0),0)};
    })();return this.closure;
  }
}
