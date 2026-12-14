// Native + actual WASM + actual Web Audio room. Original impulse generator is
// frozen separately; no comparison-time fitting, alignment or gain normalization; no speakers.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/room-v1');mkdirSync(out,{recursive:false});
const native=process.env.NOTE_ROOM_NATIVE||join(dspTarget,'release/examples/room-render'),wasm=process.env.NOTE_ROOM_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const sha=b=>createHash('sha256').update(b).digest('hex'),floats=b=>new Float32Array(b.buffer,b.byteOffset,b.length/4);
const rates=(process.env.NOTE_ROOM_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);
const names=['room-impulse','room-future','room-chord','room-sustain','room-raw','mono-delta','dense-stereo','sparse-boundaries','room-silence'];
const report={kind:'shared-room-convolution-native-wasm-web-audio',accepted:false,
 scope:'Original NOTE stereo impulse, normalization and streaming diagonal stereo convolution; not complete effects/mixer graph or app activation.',
 thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-5,rawImpulseMaxAbsoluteError:1e-7,rawImpulseMinSnrDb:100},
 binaries:{native:sha(readFileSync(native)),wasm:sha(readFileSync(wasm))},sources:{frozenImpulse:sha(readFileSync(join(root,'tests/reference/room-impulse.mjs')))},cases:[]};
function compare(a,b,max=1e-5,snrLimit=80){assert.equal(a.length,b.length);let peak=0,index=0,error=0,power=0;
 for(let i=0;i<a.length;i++){assert(Number.isFinite(a[i])&&Number.isFinite(b[i]));const d=a[i]-b[i];if(Math.abs(d)>peak){peak=Math.abs(d);index=i;}error+=d*d;power+=b[i]*b[i];}
 const snr=error?10*Math.log10(power/error):Infinity;return {maxError:peak,maxSample:index,snrDb:Number.isFinite(snr)?snr:null,pass:peak<=max&&(power?snr>=snrLimit:error===0)};
}
function fixture(name,rate){
 const mode=name.startsWith('room-')?'room':'custom',irFrames=mode==='room'?Math.floor(rate*2.4):name==='mono-delta'?1:name==='dense-stereo'?591:16389;
 const activeFrames=name==='room-sustain'?Math.ceil(rate*3):name==='room-impulse'||name==='room-future'?1:Math.ceil(rate*.2),startFrame=name==='room-future'?129:0;
 const frames=Math.ceil((activeFrames+startFrame+irFrames+8192)/128)*128;
 const ir=new Float32Array(mode==='room'?0:irFrames*2),source=new Float32Array(frames*2);let seed=127;
 const noise=()=>{seed=(Math.imul(seed,1664525)+1013904223)|0;return (seed>>>0)/2147483648-1;};
 if(name==='mono-delta')ir[0]=ir[1]=1;
 if(name==='dense-stereo')for(let i=0;i<irFrames;i++){ir[i*2]=noise()*.013;ir[i*2+1]=noise()*.019;}
 if(name==='sparse-boundaries')for(const [i,tap]of[0,1,31,127,128,129,255,256,511,512,1023,1024,2047,2048,4095,4096,6144,8192,10240,16388].entries()){ir[tap*2]=Math.sin(i*.37)*.07;ir[tap*2+1]=Math.cos(i*.71)*.05;}
 const mono=['room-future','mono-delta'].includes(name);
 for(let i=0;i<activeFrames;i++){const t=i/rate;let l=0,r=0;
  if(['room-impulse','room-future'].includes(name))l=r=1;
  else if(name!=='room-silence'){l=.08*(Math.sin(2*Math.PI*261.63*t)+.7*Math.sin(2*Math.PI*329.63*t)+.5*Math.sin(2*Math.PI*392*t));r=mono?l:.06*Math.sin(2*Math.PI*440*t)+.035*noise();}
  source[(startFrame+i)*2]=l;source[(startFrame+i)*2+1]=r;
 }
 return {config:{rate,mode,irFrames,irChannels:name==='mono-delta'?1:2,normalize:!['room-raw','mono-delta','sparse-boundaries'].includes(name),mono,activeFrames,startFrame},input:Buffer.from(source.buffer),ir:Buffer.from(ir.buffer),frames};
}
async function pcm(page,kind,frames){const bytes=Buffer.alloc(frames*8);for(let offset=0;offset<bytes.length;offset+=131072){const count=Math.min(131072,bytes.length-offset);Buffer.from(await page.eval(`readRoomPCM(${JSON.stringify(kind)},${offset},${count})`),'base64').copy(bytes,offset);}return bytes;}
const files={input:join(out,'current-input.f32'),output:join(out,'current-output.f32'),custom:join(out,'current-custom.f32'),impulse:join(out,'current-impulse.f32')};
let browser,failures=0;
try{
 browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp/room-browser.html?mute=1'));await page.waitFor('roomReady===true');
 report.browser=await page.eval(`prepareRoom(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of rates)for(const label of names){const name=label+'-'+rate;if(process.env.NOTE_ROOM_CASE&&!name.includes(process.env.NOTE_ROOM_CASE))continue;
  const {config,input,ir,frames}=fixture(label,rate);writeFileSync(files.input,input);writeFileSync(files.custom,ir);
  const run=spawnSync(native,[String(rate),String(Number(config.normalize)),config.mode,String(config.irChannels),files.input,files.output,files.custom,files.impulse],{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);
  const match=run.stdout.match(/^frames=(\d+) impulse=(\d+) scale=([^ ]+) tail=(\d+) renderNs=(\d+) maxQuantumNs=(\d+)\n$/);assert(match,run.stdout);assert.equal(Number(match[1]),frames);assert.equal(Number(match[2]),config.irFrames);
  const nativeBytes=readFileSync(files.output),nativeIR=readFileSync(files.impulse);
  await page.eval(`beginRoomInput(${frames},${ir.length/8})`);
  for(const [kind,bytes]of[['source',input],['impulse',ir]])for(let offset=0;offset<bytes.length;offset+=131072)await page.eval(`putRoomInput(${JSON.stringify(kind)},${offset},${JSON.stringify(bytes.subarray(offset,offset+131072).toString('base64'))})`);
  const ref=await page.eval(`renderRoomReference(${JSON.stringify(config)})`);assert.equal(ref.frames,frames);assert.equal(ref.impulseFrames,config.irFrames);
  const reference=await pcm(page,'output',frames),referenceIR=await pcm(page,'impulse',config.irFrames);await page.eval('releaseRoomPCM()');
  const actual=await page.eval(`renderRoomRust(${JSON.stringify(config)})`);assert.equal(actual.frames,frames);assert.equal(actual.impulseFrames,config.irFrames);assert.equal(actual.tailFrames,Number(match[4]));
  const wasmBytes=await pcm(page,'output',frames),wasmIR=await pcm(page,'impulse',config.irFrames);await page.eval('releaseRoomPCM()');
  const n=compare(floats(nativeBytes),floats(reference)),w=compare(floats(wasmBytes),floats(reference)),nw=compare(floats(nativeBytes),floats(wasmBytes));
  const ni=compare(floats(nativeIR),floats(referenceIR),1e-7,100),wi=compare(floats(wasmIR),floats(referenceIR),1e-7,100);
  const tailSilent=[nativeBytes,wasmBytes,reference].every(bytes=>floats(bytes).subarray(-256).every(v=>v===0));
  const row={name,rate,config,frames,inputSha256:sha(input),native:n,wasm:w,nativeWasm:nw,impulse:{native:ni,wasm:wi,hashes:{native:sha(nativeIR),wasm:sha(wasmIR),reference:sha(referenceIR)}},
   hashes:{native:sha(nativeBytes),wasm:sha(wasmBytes),reference:sha(reference)},tailSilent,memoryStable:actual.memoryStable,memoryBytes:actual.memoryBytes,impulseUnchanged:actual.impulseUnchanged,
   diagnosticTiming:{nativeRenderNanoseconds:Number(match[5]),nativeMaximum128FrameNanoseconds:Number(match[6]),wasmRenderMillisecondsIncludingCopies:actual.diagnosticRenderMillisecondsIncludingCopies,performanceAcceptance:false},
   pass:n.pass&&w.pass&&nw.maxError<=1e-5&&ni.pass&&wi.pass&&tailSilent};
  report.cases.push(row);if(!row.pass){failures++;for(const [kind,bytes]of[['input',input],['native',nativeBytes],['wasm',wasmBytes],['reference',reference],['native-ir',nativeIR],['wasm-ir',wasmIR],['reference-ir',referenceIR]])writeFileSync(join(out,name+'.'+kind+'.f32'),bytes);}
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log(`${row.pass?'PASS':'FAIL'} ${name}: max ${n.maxError}/${w.maxError}, SNR ${n.snrDb}, IR ${ni.maxError}/${wi.maxError}`);
  if(!row.pass&&!process.env.NOTE_ROOM_KEEP_GOING)throw Error('Room/convolution equivalence failed');
 }
 assert(report.cases.length);report.accepted=failures===0;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert.equal(failures,0);console.log(`PASS ${report.cases.length} native/WASM/Web Audio room/convolution cases.`);
}finally{if(browser)await browser.close();for(const file of Object.values(files))rmSync(file,{force:true});}
