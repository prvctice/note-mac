// Borrowed-buffer/handle adapter only. Rust selects sources, guards operations,
// plans envelopes and emits platform effects. No host callback runs under Rust.
export class RustVoiceControl {
  constructor(instance, construction, rate) {
    this.e=instance.exports;
    if(this.e.note_audio_control_version()!==1)throw Error('Rust voice-control ABI mismatch');
    if(construction.length!==this.e.note_audio_control_fields(0))throw Error('Invalid voice construction width');
    this.operations=new Set();
    const config=this.e.note_audio_control_config_new();let consumed=false;
    try {
      new Float64Array(this.e.memory.buffer,this.e.note_audio_control_config_data(config),construction.length).set(construction);
      consumed=true;this.owner=this.e.note_audio_control_new(config,rate);
      if(!this.owner)throw Error('Rust voice construction refused');
    }finally{if(!consumed)this.e.note_audio_control_config_free(config);}
  }
  read(kind) {
    if(!this.owner)throw Error('Rust voice owner is closed');
    const pointer=this.e.note_audio_control_output(this.owner,kind);
    return Array.from(new Float64Array(this.e.memory.buffer,pointer,this.e.note_audio_control_fields(kind)));
  }
  begin(kind,value=0,hasAt=false) {
    if(!this.owner)throw Error('Rust voice owner is closed');
    const operation=this.e.note_audio_control_begin(this.owner,kind,value,Number(hasAt));
    if(!operation)throw Error('Rust voice operation refused');
    this.operations.add(operation);return operation;
  }
  advance(operation,reply=0,value=0) {
    if(!this.owner||!this.operations.has(operation))throw Error('Rust voice operation is not owned');
    const status=this.e.note_audio_control_advance(this.owner,operation,reply,value);
    if(status!==1)return {status};
    const effect=this.read(1);
    return {status,effect,...(effect[0]===4?{command:this.read(2)}:{})};
  }
  samplesReady() {
    if(!this.owner)throw Error('Rust voice owner is closed');
    if(this.e.note_audio_control_samples_ready(this.owner)!==0)throw Error('Rust sampled source adoption refused');
  }
  freeOperation(operation) {
    if(this.operations.delete(operation))this.e.note_audio_control_operation_free(operation);
  }
  dispose() {
    if(!this.owner)return;
    for(const operation of this.operations)this.e.note_audio_control_operation_free(operation);
    this.operations.clear();this.e.note_audio_control_free(this.owner);this.owner=0;
  }
}
