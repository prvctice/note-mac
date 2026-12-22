// In-process playback through the actual input callback, host, worklet code, Rust
// engine and return path. No browser, device or driver latency is simulated.
import {DESKTOP_BRIDGE_VERSION as version} from '../../src/platform/protocol.generated.js';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import vm from 'node:vm';
import {installWebHostRig} from '../lib/web-host-rig.mjs';

const {run} = createRequire(import.meta.url)('../lib/modules.cjs');
const binary = process.argv[2] || 'assets/wasm/note_engine.wasm';
const module = new WebAssembly.Module(readFileSync(binary));
const rig = installWebHostRig({autoReady:false}), input = {id:'one',type:'input'}, other = {id:'two',type:'input'};
const access = {inputs:[input,other]};
Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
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
if (process.argv[3] === '--switch') {
  await switchTrack();
} else {
  await stress();
  // Keep long reverb tails and adaptive load shedding out of the release measurement.
  execFileSync(process.execPath, [process.argv[1], binary, '--switch'], {stdio:'inherit'});
}

async function stress() {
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
}

async function switchTrack() {
  // Lifting the pedal on the newly armed track must not leave the old instrument
  // latched. Check both the recording edge and the rendered Organ release.
  globalThis.dispatchEvent = () => true;
  async function command(message) {
    await host.invoke('desktop_command',{version,message});
    render(40);
  }
  await command({type:'instrument',id:'note-organ'});
  await command({type:'loop',action:'addTrack',track:null,ticket:1});
  const arm = (track,ticket) => command({type:'loop',action:'arm',track,ticket});
  await arm(0,2);
  midi(176,64,127); render(32);
  await arm(1,3);
  midi(176,64,0); render(32);
  await arm(0,4);
  const before = lifts;
  peak=0;
  midi(144,60,95); render(80);
  assert.ok(peak>0.001);
  midi(128,60,0); render(1400);
  peak=0; render(375);
  const releasePeak=peak;
  assert.ok(peak<0.0001,'Organ still sounding after change of track and pedal up: '+peak);
  assert.equal(lifts,before+1);

  // One keyboard is unplugged with a key and pedal held. The second stays live.
  const keys = (...data) => other.onmidimessage({data,timeStamp:performance.now()});
  midi(176,64,127); midi(144,60,95); keys(144,64,96); render(80);
  input.state='disconnected'; access.onstatechange({port:input}); render(80);
  assert.equal((await host.invoke('desktop_events')).clock.held,1);
  assert.equal(lifts,before+2);
  keys(128,64,0); render(80);
  assert.equal(lifts,before+3);
  assert.equal((await host.invoke('desktop_events')).clock.held,0);
  input.state='connected'; access.onstatechange({port:input});
  midi(144,67,95); keys(144,67,96); render(40);
  midi(128,67,0); render(40);
  assert.equal((await host.invoke('desktop_events')).clock.held,1,'an older key-up must not cut off a retrigger');
  keys(128,67,0); render(40);
  assert.equal((await host.invoke('desktop_events')).clock.held,0);
  console.log('PASS track switch and MIDI disconnect', {releasePeak,lifts});
}
