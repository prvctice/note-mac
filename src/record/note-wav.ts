/* 24-bit stereo WAV from recorded PCM chunks ({l:[Float32Array], r:[Float32Array], rate}). Pure: one byte array per
   PCM chunk written in a typed loop, no per-sample arrays and no single contiguous copy of a long take. TPDF dither at
   the final quantization (never at playback) comes from a seeded generator, so the same take always exports the same
   bytes; pass {random} to use another source (tests/note-wav.cjs proves the bytes match the earlier encoder).

   An ES module (the exports import it). */

/** Recorded PCM: per channel, the chunks in order (the worklet's 2048-frame blocks), and the sample rate. */
export interface Pcm { l: Float32Array[]; r: Float32Array[]; rate: number }
export interface EncodeOptions { random?: () => number }

const SEED=0x4e4f5445; // 'NOTE'
// mulberry32: tiny, fast and evenly spread, which is all dither needs.
function seeded(seed=SEED): () => number{
  let a=seed>>>0;
  return ()=>{a=a+0x6d2b79f5|0;let t=Math.imul(a^a>>>15,1|a);t=t+Math.imul(t^t>>>7,61|t)^t;return ((t^t>>>14)>>>0)/4294967296;};
}
const frames=(pcm: Pcm): number=>pcm.l.reduce((n,c)=>n+c.length,0);
function header(rate: number,frameCount: number): Uint8Array<ArrayBuffer>{
  const view=new DataView(new ArrayBuffer(44)),bytes=frameCount*6,str=(at: number,s: string)=>{for(let i=0;i<s.length;i++)view.setUint8(at+i,s.charCodeAt(i));};
  str(0,'RIFF');view.setUint32(4,36+bytes,true);str(8,'WAVE');
  str(12,'fmt ');view.setUint32(16,16,true);view.setUint16(20,1,true);view.setUint16(22,2,true);
  view.setUint32(24,rate,true);view.setUint32(28,rate*6,true);view.setUint16(32,6,true);view.setUint16(34,24,true);
  str(36,'data');view.setUint32(40,bytes,true);
  return new Uint8Array(view.buffer);
}
// One PCM chunk, interleaved L R, little-endian signed 24-bit. Out-of-range input saturates; NaN writes silence.
function chunk(L: Float32Array,R: Float32Array,random: () => number): Uint8Array<ArrayBuffer>{
  const out=new Uint8Array(L.length*6);
  for(let i=0,o=0;i<L.length;i++){
    let v=Math.round(Math.min(1,Math.max(-1,L[i]))*8388607+random()-random());
    v=Math.min(8388607,Math.max(-8388608,v));out[o++]=v&255;out[o++]=(v>>8)&255;out[o++]=(v>>16)&255;
    v=Math.round(Math.min(1,Math.max(-1,R[i]))*8388607+random()-random());
    v=Math.min(8388607,Math.max(-8388608,v));out[o++]=v&255;out[o++]=(v>>8)&255;out[o++]=(v>>16)&255;
  }
  return out;
}
// The file as parts (44-byte header, then one part per PCM chunk) for a Blob or a zip entry.
function encode(pcm: Pcm,{random=seeded()}: EncodeOptions={}): Uint8Array<ArrayBuffer>[]{
  const parts=[header(pcm.rate,frames(pcm))];
  for(let c=0;c<pcm.l.length;c++)parts.push(chunk(pcm.l[c],pcm.r[c],random));
  return parts;
}
const blob=(pcm: Pcm,options?: EncodeOptions): Blob=>new Blob(encode(pcm,options),{type:'audio/wav'});
const NoteWav={SEED,seeded,frames,header,encode,blob};
export type NoteWavApi = typeof NoteWav;

export {SEED, seeded, frames, header, encode, blob, NoteWav};

