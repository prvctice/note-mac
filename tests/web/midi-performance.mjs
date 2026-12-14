// In-process playback through the actual input callback, host, worklet code, Rust
// engine and return path. No browser, device or driver latency is simulated.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import vm from 'node:vm';
import {installWebHostRig} from '../lib/web-host-rig.mjs';

const {run} = createRequire(import.meta.url)('../lib/modules.cjs');
const binary = process.argv[2] || 'assets/wasm/note_engine.wasm';
const module = new WebAssembly.Module(readFileSync(binary));
const rig = installWebHostRig({autoReady:false}), input = {};
Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>({inputs:[input]})});
let Processor, presses=0, lifts=0, state, peak=0;
const scope = vm.createContext({
  sampleRate:48000, currentFrame:0,
  registerProcessor: (_, p) => { Processor=p; },
  AudioWorkletProcessor: class {
    constructor() {
      this.port={postMessage(m) {
        if (m.type==='error') throw Error(m.error);
        if (m.type==='captures') for (const c of m.captures) c.on ? presses++ : lifts++;
        if (m.type==='state') state=structuredClone(m);
        rig.node().port.deliver(structuredClone(m));
      }};
    }
  },
});
run('src/web/engine-processor.js',scope);
const hook = rig.hook(), ready = hook.ready();
for (let i=0;i<200 && !rig.node();i++) await rig.settle();
assert.ok(rig.node());
const processor = new Processor({processorOptions:{module,seed:25}});
const forward = m => processor.port.onmessage({data:structuredClone(m)});
rig.node().port.postMessage=forward;
for (const m of rig.posted) forward(m);
const host = await ready;
rig.gesture(); rig.allow(); await rig.settle();
const output = [[new Float32Array(128),new Float32Array(128)]];
function render(count) {
  for (let i=0;i<count;i++) {
    processor.process([],output);
    for (const v of output[0][0]) peak=Math.max(peak,Math.abs(v));
    scope.currentFrame+=128;
    host.context.currentTime = scope.currentFrame / 48000;
  }
}
render(240);
const startBytes = state.engineBytes;
// Retriggering a pitch under sustain replaces its voice. The recording gets
// one final lift per distinct pitch at pedal-up, while the host sees every key-up.
const pedalled = new Set();
let expectedLifts = 0;
const midi = (...bytes) => input.onmidimessage({data:Uint8Array.from(bytes),timeStamp:performance.now()});
for(let i=0;i<40;i++) {
  if(i%4===0) midi(176,64,127);
  const chord=[48,55,60,64,67,72].map(n=>n+i%5);
  for(const key of chord) {pedalled.add(key); midi(144,key,85);}
  render(56);
  for(const key of chord) midi(128,key,0);
  if(i%4===3) {
    midi(176,64,0);
    expectedLifts += pedalled.size;
    pedalled.clear();
  }
  render(32);
  const {receipts,clock}=await host.invoke('desktop_events');
  assert.equal(receipts.voiceOn, (i+1)*6);
  assert.equal(receipts.voiceOff, receipts.voiceOn);
  assert.equal(lifts,expectedLifts);
  assert.equal(receipts.dropped,0);
  assert.equal(clock.held,0);
}
render(384);
assert.ok(peak>0.001 && Number.isFinite(peak));
assert.equal(presses,240);
assert.equal(host.sent.off,presses);
assert.equal(state.refused,0);
assert.equal(state.pending,0);
assert.ok(startBytes>0 && state.engineBytes<=startBytes+1048576);
assert.match(hook.performanceReport(),/MIDI key events 480/);
console.log('PASS', {presses,lifts,peak,refused:state.refused,pending:state.pending,startBytes,endBytes:state.engineBytes});
console.log(hook.performanceReport());
