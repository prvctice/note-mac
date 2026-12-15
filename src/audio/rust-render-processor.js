// AudioWorklet platform glue. Rust owns music, commands, graph and audio time.
// Resource transfer and polling run in MessagePort handlers; process only copies
// borrowed samples and calls the allocation-free shared renderer.
class NoteRustRenderProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.closed = false;
    this.failed = false;
    this.e = new WebAssembly.Instance(options.processorOptions.module, {}).exports;
    if (this.e.note_browser_audio_version() !== 2) throw Error('Rust audio ABI mismatch');
    const e = this.e, preparation = e.note_browser_audio_prepare_new(sampleRate);
    if (!preparation) throw Error('Rust audio preparation refused');
    let consumed = false;
    try {
      const length = e.note_browser_audio_prepare_len(preparation);
      const entropy = options.processorOptions.entropy;
      if (!(entropy instanceof Float64Array) || entropy.length !== length) throw Error('Incorrect audio entropy');
      new Float64Array(e.memory.buffer, e.note_browser_audio_prepare_data(preparation), length).set(entropy);
      consumed = true;
      this.h = e.note_browser_audio_new(preparation, currentFrame);
      if (!this.h) throw Error('Rust audio initialization failed');
    } finally {
      if (!consumed) e.note_browser_audio_prepare_free(preparation);
    }
    this.block = e.note_browser_audio_block();
    this.commandFields = e.note_browser_audio_fields(0);
    this.eventFields = e.note_browser_audio_fields(1);
    this.stateFields = e.note_browser_audio_fields(2);
    // Mixer strips (every engine track, then the master) and the state poll's
    // first meter field; the node checks them against the generated constant.
    this.strips = e.note_browser_audio_fields(3);
    this.stateMeters = e.note_browser_audio_fields(4);
    this.refresh();
    this.port.onmessage = event => {
      if (this.closed) return;
      const message = event.data;
      let accepted = 0;
      try {
        switch (message.type) {
          case 'commands': {
            if (!Array.isArray(message.rows) || message.rows.length > 256) throw Error('Invalid command batch');
            // Voice batches from audio-control still use 32 values. Only a
            // full mixer snapshot (12) needs the wider renderer packet.
            if (message.rows.some(row => !row || (row.length !== this.commandFields &&
                !(row.length === 32 && row[0] !== 12)))) throw Error('Invalid command width');
            for (const row of message.rows) {
              if (row.length < this.commandFields) this.command.fill(0, row.length);
              this.command.set(row);
              const status = e.note_browser_audio_submit(this.h);
              if (status !== 0) { const error=Error('Rust command refused: '+status); error.status=status; throw error; }
              accepted++;
            }
            this.port.postMessage({type: 'accepted', id: message.id, accepted});
            break;
          }
          case 'sample': {
            const planes = message.planes;
            if (!Array.isArray(planes) || planes.length < 1 || planes.length > 2
                || !(planes[0] instanceof Float32Array) || !planes[0].length
                || planes.some(p => !(p instanceof Float32Array) || p.length !== planes[0].length)) throw Error('Invalid PCM planes');
            const stage = e.note_browser_audio_sample_new(message.root, message.layer, message.rate, planes[0].length, planes.length);
            if (!stage) throw Error('Rust sample preparation refused');
            try {
              for (let channel = 0; channel < planes.length; channel++) {
                const ptr = e.note_browser_audio_sample_channel(stage, channel);
                if (!ptr) throw Error('Rust sample view unavailable');
                new Float32Array(e.memory.buffer, ptr, planes[channel].length).set(planes[channel]);
              }
              const status = message.reservation
                ? e.note_browser_audio_sample_publish_reserved(this.h,stage,message.reservation.slot,message.reservation.generation)
                : e.note_browser_audio_sample_publish(this.h, stage);
              if (status !== 0) {const error=Error('Rust sample publication refused: '+status);error.status=status;throw error;}
              accepted=1;
              const record = Array.from(new Float64Array(e.memory.buffer, e.note_browser_audio_event(this.h), this.eventFields));
              this.port.postMessage({type: 'sample-published', id: message.id, record});
            } finally {
              e.note_browser_audio_sample_free(stage);
              this.refresh();
            }
            break;
          }
          case 'sample-reserve': {
            const status=e.note_browser_audio_sample_reserve(this.h);
            if(status!==0){const error=Error('Rust sample reservation refused: '+status);error.status=status;throw error;}
            accepted=1;
            this.port.postMessage({type:'sample-reserved',id:message.id,record:Array.from(this.event)});
            break;
          }
          case 'sample-release': {
            const status=e.note_browser_audio_sample_release(this.h,message.slot,message.generation);
            if(status!==0){const error=Error('Rust sample release refused: '+status);error.status=status;throw error;}
            accepted=1;this.port.postMessage({type:'sample-released',id:message.id});break;
          }
          case 'poll': {
            const events = [], returned = [];
            for (let count = 0; count < 1024 && e.note_browser_audio_next_event(this.h); count++) {
              events.push(Array.from(this.event));
            }
            for (let count = 0; count < 256 && e.note_browser_audio_collect_sample(this.h); count++) {
              returned.push(Array.from(this.event));
            }
            const ptr = e.note_browser_audio_state(this.h);
            const state = Array.from(new Float64Array(e.memory.buffer, ptr, this.stateFields));
            this.port.postMessage({type: 'state', id: message.id, state, events, returned});
            break;
          }
          case 'rhodes-gain': {
            const status=e.note_browser_audio_rhodes_gain(this.h,message.slot,message.generation);
            if(status!==0)throw Error('Rust gain query refused: '+status);
            this.port.postMessage({type:'rhodes-gain',id:message.id,record:Array.from(this.event)});
            break;
          }
          case 'suspension': {
            const status=e.note_browser_audio_observe_suspension(this.h,message.epoch,message.frame,message.budget);
            if(status!==0)throw Error('Rust suspension observation refused: '+status);
            this.port.postMessage({type:'suspension-observed',id:message.id});
            break;
          }
          case 'dispose': {
            this.closed = true;
            e.note_browser_audio_free(this.h);
            this.h = 0;
            this.port.onmessage = null;
            this.port.postMessage({type: 'disposed', id: message.id, live: e.note_browser_audio_live()});
            break;
          }
          default: throw Error('Unknown audio message');
        }
      } catch (error) {
        if (this.h && !this.closed && this.memory !== e.memory.buffer) this.refresh();
        const response = {type: 'error', id: message?.id, accepted, status:error.status, message: String(error.message || error)};
        if (message?.type === 'sample' && accepted===0 && Array.isArray(message.planes)
            && message.planes.every(p => p instanceof Float32Array)) {
          // A refused transfer returns the caller's PCM ownership, including
          // when the incoming message transferred its original ArrayBuffers.
          response.planes = message.planes;
          this.port.postMessage(response, [...new Set(message.planes.map(p => p.buffer))]);
        } else this.port.postMessage(response);
      }
    };
    this.port.postMessage({type: 'ready', frame: currentFrame, rate: sampleRate, layout: {commandFields: this.commandFields, stateFields: this.stateFields, strips: this.strips, stateMeters: this.stateMeters}});
  }
  refresh() {
    const e = this.e, h = this.h, memory = e.memory.buffer;
    this.memory = memory;
    this.external = new Float32Array(memory, e.note_browser_audio_samples(h, 0), this.block * 2);
    this.monitor = new Float32Array(memory, e.note_browser_audio_samples(h, 1), this.block * 2);
    this.output = new Float32Array(memory, e.note_browser_audio_samples(h, 2), this.block * 2);
    this.capture = new Float32Array(memory, e.note_browser_audio_samples(h, 3), this.block * 2);
    this.command = new Float64Array(memory, e.note_browser_audio_command(h), this.commandFields);
    this.event = new Float64Array(memory, e.note_browser_audio_event(h), this.eventFields);
  }
  process(inputs, outputs) {
    if (this.closed || this.failed) return false;
    if (outputs.length !== 2 || outputs[0].length !== 2 || outputs[1].length !== 2) return this.fail(outputs, 1);
    const left = outputs[0][0], right = outputs[0][1];
    const recordLeft = outputs[1][0], recordRight = outputs[1][1];
    const music = inputs[0], monitoring = inputs[1];
    // Resource messages refresh views before the next process. Pull itself must
    // not grow memory; treat a broken contract as a terminal renderer fault.
    if (this.memory !== this.e.memory.buffer) {
      return this.fail(outputs, 6);
    }
    for (let first = 0; first < left.length; first += this.block) {
      const frames = Math.min(this.block, left.length - first);
      for (let i = 0; i < frames; i++) {
        this.external[i * 2] = music[0]?.[first + i] ?? 0;
        this.external[i * 2 + 1] = music[1]?.[first + i] ?? music[0]?.[first + i] ?? 0;
        this.monitor[i * 2] = monitoring[0]?.[first + i] ?? 0;
        this.monitor[i * 2 + 1] = monitoring[1]?.[first + i] ?? monitoring[0]?.[first + i] ?? 0;
      }
      const status = this.e.note_browser_audio_pull(this.h, currentFrame + first, frames);
      if (status !== 0 || this.memory !== this.e.memory.buffer) {
        return this.fail(outputs, status || 6, currentFrame + first);
      }
      for (let i = 0; i < frames; i++) {
        left[first + i] = this.output[i * 2];
        right[first + i] = this.output[i * 2 + 1];
        recordLeft[first + i] = this.capture[i * 2];
        recordRight[first + i] = this.capture[i * 2 + 1];
      }
    }
    return true;
  }
  fail(outputs, status, actualFrame = currentFrame) {
    this.failed = true;
    for (const bus of outputs) for (const channel of bus) channel.fill(0);
    // Destruction is deliberately left to the ordinary dispose message.
    const state = new Float64Array(this.e.memory.buffer, this.e.note_browser_audio_state(this.h), this.stateFields);
    this.port.postMessage({type: 'fault', status, actualFrame, expectedFrame: state[0]});
    return false;
  }
}
registerProcessor('note-rust-render', NoteRustRenderProcessor);
