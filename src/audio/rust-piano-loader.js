// Platform effects for Rust's cache/pending controller. This owns only worker
// promises, actual PCM planes and renderer-scoped reservation objects. Rust
// selects keys, readiness/holds, eviction, publication fences and retirement.
import {RustSamplePreparer} from './rust-sample-preparer.js';
export class RustPianoLoader {
  constructor(session,renderer,assetModule,options={}) {
    this.session=session;this.renderer=renderer;this.module=assetModule;
    if (!options.base) throw Error('A sample directory URL is required for the sampled piano loader.');
    this.rate=options.rate||session.rate;this.base=options.base;
    this.clock=options.clock||(()=>performance.now()/1000);
    this.pool=null;this.poolCreating=null;this.records=new Map();this.pumping=null;this.closing=false;this.rendererGone=false;this.error=null;this.fault=null;
    session.pianoOpen(options.limits);
  }
  warm(){this.session.pianoWarm();}
  returned(records){if(this.rendererGone)return;for(const r of records)this.session.pianoReturned({slot:r[1],generation:r[2]});}
  async fail(record,error) {
    if(record.phase!=='failed'){this.session.pianoFail(record.token);record.phase='failed';}
    if(!this.rendererGone)try{await this.renderer.releaseSample(record.token);}catch(failure){if(failure?.delivery!=='not-delivered')this.fault=failure;throw failure;}
    this.records.delete(record.token);this.error=String(error?.message||error);
  }
  pump() {
    if(this.pumping)return this.pumping;
    this.pumping=this.run().finally(()=>{this.pumping=null;});return this.pumping;
  }
  async run() {
    if(this.fault&&!this.rendererGone)throw this.fault;
    const s=this.session;s.pianoReady();
    for(const record of [...this.records.values()]){
      if(record.phase==='failed'){await this.fail(record,this.error);continue;}
      if(record.phase==='working'){
        if(!record.settled)continue;
        if(record.settled.error){await this.fail(record,record.settled.error);continue;}
        record.pcm=record.settled.value;s.pianoComplete(record.token,record.pcm.frames,record.pcm.channels);record.phase='complete';
      }
      if(record.phase!=='complete')continue;
      if(this.closing){await this.fail(record,Error('Sample loader closed'));continue;}
      const status=s.pianoPublication(record.token,this.clock());
      if(status===0)continue;
      if(status===4){await this.fail(record,Error('Completed sample loading timed out'));continue;}
      if(status===5){await this.fail(record,Error('Prepared sample exceeds cache capacity'));continue;}
      if(status!==1){this.fault=Error('Rust publication admission failed');throw this.fault;}
      record.phase='publishing';
      try{
        await this.renderer.publishReservedSample(record.token,record.key,this.rate,record.pcm.planes,true);
        if(!this.rendererGone)s.pianoReceipt(record.token,0);this.error=null;
        this.records.delete(record.token);
      }catch(error){
        if(this.rendererGone){this.records.delete(record.token);throw error;}
        if(error?.delivery==='refused'||error?.delivery==='not-delivered'){
          s.pianoReceipt(record.token,1);record.pcm.planes=error.planes||record.pcm.planes;record.phase='complete';
          if(error.delivery==='refused'&&error.status===2)break;
          await this.fail(record,error);
        }else{s.pianoReceipt(record.token,2);record.phase='uncertain';this.fault=error||Error('Sample publication delivery uncertain');throw this.fault;}
      }
      s.pianoReady();
    }
    s.pianoReady();
    if(!this.closing){
      for(let key;(key=s.pianoNext());){
        if(!this.pool){if(!this.poolCreating)this.poolCreating=RustSamplePreparer.create(this.module).then(pool=>{this.pool=pool;return pool;});await this.poolCreating;}
        if(this.closing)break;
        const token=await this.renderer.reserveSample();
        if(this.closing){await this.renderer.releaseSample(token);break;}
        try{s.pianoBegin(key,token,this.clock());}catch(error){await this.renderer.releaseSample(token);throw error;}
        const task=this.pool.start(new URL(key.file,this.base),this.rate);
        if(!task){s.pianoFail(token);await this.renderer.releaseSample(token);throw Error('Sample worker unavailable');}
        const record={token,key,task,phase:'working',settled:null};this.records.set(token,record);
        task.promise.then(value=>{record.settled={value};},error=>{record.settled={error};});
      }
    }
  }
  // This settles worker preparation, not renderer/voice tails. The caller keeps
  // pumping/polling until Rust reports actual cache/resource return completion.
  async closePreparation() {
    this.closing=true;this.session.pianoClose();
    if(this.poolCreating)await this.poolCreating;
    const workers=this.pool?await this.pool.close():{workers:0,active:0,forced:0,decoderOwners:0};
    if(this.pumping)await this.pumping;await this.pump();return workers;
  }
  // Caller has already received actual renderer disposal. Unknown publications
  // are forced/accounted by Rust, never transformed into successful delivery.
  async afterRendererDrop() {
    this.rendererGone=true;this.closing=true;this.session.afterRendererDrop();
    if(this.poolCreating)await this.poolCreating;
    const workers=this.pool?await this.pool.close():{workers:0,active:0,forced:0,decoderOwners:0};
    if(this.pumping)await this.pumping.catch(()=>{});
    for(const record of [...this.records.values()]){
      if(record.phase==='working'&&record.settled?.value)this.session.pianoComplete(record.token,record.settled.value.frames,record.settled.value.channels);
      if(record.phase==='working'||record.phase==='complete')this.session.pianoFail(record.token);
      this.records.delete(record.token);
    }
    return workers;
  }
}
