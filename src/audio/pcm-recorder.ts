/* Capture on the audio rendering thread; scene frame rate cannot drop PCM.

   An AudioWorklet module (src/record/recorder.ts adds it as src/audio/pcm-recorder.js): it registers the
   'note-pcm-recorder' processor and publishes no window global. The worklet scope's names are declared below, for
   this file only (TypeScript has no AudioWorklet library). */

declare class AudioWorkletProcessor {
  readonly port: MessagePort;
  constructor();
}
declare function registerProcessor(name: string, processor: new () => AudioWorkletProcessor): void;
/** The frame of the block being processed, on the audio clock (the worklet scope's global). */
declare const currentFrame: number;

class NotePCMRecorder extends AudioWorkletProcessor {
  // Set in the constructor and on messages (declared only: the emitted class is the plain one).
  declare active: boolean; declare offset: number; declare announce: boolean;
  declare left: Float32Array<ArrayBuffer>; declare right: Float32Array<ArrayBuffer>;
  constructor() {
    super(); this.active = false; this.offset = 0; this.reset();
    this.port.onmessage = ({data}) => {
      if (data === 'start') { this.reset(); this.active = true; this.announce = true; }
      if (data === 'stop') { this.active = false; this.flush(); this.port.postMessage({done:true}); }
    };
  }
  reset() { this.left = new Float32Array(2048); this.right = new Float32Array(2048); this.offset = 0; }
  flush() {
    if (!this.offset) return;
    const l = this.left.slice(0,this.offset), r = this.right.slice(0,this.offset);
    this.port.postMessage({l,r},[l.buffer,r.buffer]); this.reset();
  }
  process(inputs: Float32Array[][]) {
    // The first captured block's frame on the audio clock: exports place notes on this sample grid.
    if (this.active && this.announce) { this.announce = false; this.port.postMessage({started:currentFrame}); }
    if (this.active) {
      // An idle graph delivers no channels: that is silence, and it still takes time.
      const l = inputs[0]?.[0], r = inputs[0]?.[1] || l, n = l ? l.length : 128;
      for (let i=0;i<n;i++) {
        this.left[this.offset]=l?l[i]:0; this.right[this.offset]=r?r[i]:0;
        if (++this.offset===2048) this.flush();
      }
    }
    return true;
  }
}
registerProcessor('note-pcm-recorder',NotePCMRecorder);

export {NotePCMRecorder};
