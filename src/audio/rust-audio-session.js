// Ordinary-thread service facade. Rust owns voice identity/lifetimes, leases,
// timers and retained queue policy. No handle or borrowed view enters Worklet pull.
export class RustAudioSession {
  constructor(instance,rate,capacity=4096) {
    this.e=instance.exports;this.rate=rate;
    if(this.e.note_audio_session_version()!==1)throw Error('Rust audio-session ABI mismatch');
    this.owner=this.e.note_audio_session_new(rate,capacity);
    if(!this.owner)throw Error('Rust audio session refused');
    this.operations=new Set();this.batches=new Set();
  }
  check(){if(!this.owner)throw Error('Rust audio session is closed');}
  read(kind,id=0) {
    this.check();const ptr=this.e.note_audio_session_output(this.owner,kind,id);
    return ptr?Array.from(new Float64Array(this.e.memory.buffer,ptr,this.e.note_audio_session_fields(kind))):null;
  }
  config(packet,call) {
    this.check();if(packet.length!==32)throw Error('Invalid audio packet width');
    const p=this.e.note_audio_control_config_new();let consumed=false;
    try {new Float64Array(this.e.memory.buffer,this.e.note_audio_control_config_data(p),32).set(packet);consumed=true;return call(p);}
    finally{if(!consumed)this.e.note_audio_control_config_free(p);}
  }
  prepare(packet) {
    const id=this.config(packet,p=>this.e.note_audio_session_prepare(this.owner,p));
    if(!id)throw Error('Rust session voice admission refused: '+this.read(3)[14]);return id;
  }
  enqueue(packet){return this.config(packet,p=>this.e.note_audio_session_enqueue(this.owner,p));}
  begin(id,kind,value=0,hasAt=false) {
    this.check();const handle=this.e.note_audio_session_begin(this.owner,id,kind,value,Number(hasAt));
    if(!handle){if(this.read(3)[14])throw Error('Rust session operation refused');return null;}
    const op={handle};this.operations.add(op);return op;
  }
  advance(op,reply=0,value=0) {
    this.check();if(!this.operations.has(op))throw Error('Session operation is not owned');
    const status=this.e.note_audio_session_advance(this.owner,op.handle,reply,value);
    if(status!==1)return {status};const effect=this.read(0);
    return {status,effect,...(effect[0]===4?{command:this.read(1)}:{})};
  }
  freeOperation(op){if(this.operations.delete(op))this.e.note_audio_session_operation_free(op.handle);}
  samplesReady(id){this.check();if(this.e.note_audio_session_samples_ready(this.owner,id))throw Error('Sampled voice adoption refused');}
  pianoOpen(limits={}){this.check();if(this.e.note_audio_session_piano_open(this.owner,limits.entries||0,limits.cachedBytes||0,limits.ownedBytes||0))throw Error('Piano cache admission refused');}
  pianoWarm(){this.check();if(this.e.note_audio_session_piano_warm(this.owner))throw Error('Piano warm request refused');}
  cancelPending(id){this.check();if(this.e.note_audio_session_cancel_pending(this.owner,id))throw Error('Pending-note cancellation refused');}
  pianoNext(){this.check();if(!this.e.note_audio_session_piano_next(this.owner))return null;const r=this.read(6),ptr=this.e.note_audio_session_piano_file(this.owner),n=this.e.note_audio_session_piano_file_len(this.owner);return {root:r[1],layer:r[2],file:new TextDecoder().decode(new Uint8Array(this.e.memory.buffer,ptr,n))};}
  pianoBegin(key,token,wall){this.check();if(this.e.note_audio_session_piano_begin(this.owner,key.root,key.layer,token.slot,token.generation,wall))throw Error('Piano worker admission refused');}
  pianoComplete(token,frames,channels){this.check();if(this.e.note_audio_session_piano_complete(this.owner,token.slot,token.generation,frames,channels))throw Error('Piano completion refused');}
  pianoFail(token){this.check();if(this.e.note_audio_session_piano_fail(this.owner,token.slot,token.generation))throw Error('Piano failure settlement refused');}
  pianoPublication(token,wall){this.check();return this.e.note_audio_session_piano_publication(this.owner,token.slot,token.generation,wall);}
  pianoReceipt(token,kind){this.check();if(this.e.note_audio_session_piano_receipt(this.owner,token.slot,token.generation,kind))throw Error('Piano publication receipt refused');}
  pianoReady(){this.check();if(this.e.note_audio_session_piano_ready(this.owner))throw Error('Piano attachment/retirement refused');}
  pianoReturned(token){this.check();if(this.e.note_audio_session_piano_returned(this.owner,token.slot,token.generation))throw Error('Piano ownership return refused');}
  pianoFailedVoice(){this.check();return this.e.note_audio_session_piano_failed_voice(this.owner);}
  pianoClose(){this.check();if(this.e.note_audio_session_piano_close(this.owner))throw Error('Piano cache close refused');}
  organEffect(effect){this.check();if(this.e.note_audio_session_organ_effect(this.owner,effect[0],effect[1],effect[2],effect[3]||0))throw Error('Organ key effect refused');}
  timer(id,wall,delayMs){this.check();const timer=this.e.note_audio_session_timer(this.owner,id,wall,delayMs);if(!timer)throw Error('Session timer refused');return timer;}
  cancelTimer(id){this.check();this.e.note_audio_session_cancel_timer(this.owner,id);}
  due(wall){this.check();const id=this.e.note_audio_session_due(this.owner,wall);if(this.read(3)[14])throw Error('Invalid session wall time');return id;}
  sourceEnded(slot,generation){this.check();return this.e.note_audio_session_source_end(this.owner,slot,generation);}
  retire(slot,generation){this.check();return !!this.e.note_audio_session_retire(this.owner,slot,generation);}
  batch(limit=256) {
    this.check();const handle=this.e.note_audio_session_batch(this.owner,limit);
    if(!handle){if(this.read(3)[14])throw Error('Session batch refused');return null;}
    const count=this.e.note_audio_session_batch_len(handle),ptr=this.e.note_audio_session_batch_data(handle);
    const flat=new Float64Array(this.e.memory.buffer,ptr,count*32),rows=[];
    for(let i=0;i<count;i++)rows.push(Array.from(flat.subarray(i*32,(i+1)*32)));
    const batch={handle,rows};this.batches.add(batch);return batch;
  }
  receipt(batch,kind,accepted=0) {
    this.check();if(!this.batches.has(batch))throw Error('Session batch is not owned');
    if(this.e.note_audio_session_receipt(this.owner,batch.handle,kind,accepted))throw Error('Invalid session receipt');
  }
  freeBatch(batch){if(this.batches.delete(batch))this.e.note_audio_session_batch_free(batch.handle);}
  // One bounded submission. A confirmed-full suffix stays in Rust for the next
  // host pump; it is never fed to the voice controller as a suppressed exception.
  async flush(transport) {
    const batch=this.batch();if(!batch)return {accepted:0,blocked:false};
    let result;
    try {
      try {result=await transport.submit(batch.rows);}
      catch(error) {
        if(error?.delivery==='not-delivered'){this.receipt(batch,1);throw error;}
        if(error?.delivery==='refused'){
          try{this.receipt(batch,0,error.accepted);}catch(invalid){this.receipt(batch,2);throw invalid;}
          if(error.status===2)return {accepted:error.accepted,blocked:true};
          throw error;
        }
        this.receipt(batch,2);throw error;
      }
      try{this.receipt(batch,0,result.accepted);}catch(invalid){this.receipt(batch,2);throw invalid;}
      return {accepted:result.accepted,blocked:result.accepted<batch.rows.length};
    }finally{this.freeBatch(batch);}
  }
  afterRendererDrop(){this.check();this.e.note_audio_session_after_renderer_drop(this.owner);}
  // Actual renderer disposal is the caller's responsibility and precedes this.
  dispose() {
    if(!this.owner)return;
    for(const op of this.operations)this.e.note_audio_session_operation_free(op.handle);
    for(const batch of this.batches)this.e.note_audio_session_batch_free(batch.handle);
    this.operations.clear();this.batches.clear();this.e.note_audio_session_free(this.owner);this.owner=0;
  }
}
