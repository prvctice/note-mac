// Shared filters against actual Web Audio PCM, with native and actual WASM
// execution. No app/backend activation, speakers, alignment or level fitting.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=process.cwd(),keep=!!process.env.NOTE_BIQUAD_ARTIFACTS;
const dir=keep?resolve(process.env.NOTE_BIQUAD_ARTIFACTS):mkdtempSync(join(tmpdir(),'note-biquad-'));mkdirSync(dir,{recursive:true});
const binary=process.env.NOTE_BIQUAD_BINARY||join(dspTarget,'release/examples/biquad-render');
const wasm=process.env.NOTE_DSP_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const kinds=['lowpass','highpass','bandpass','lowshelf','highshelf','peaking'];
const report={scope:'shared mono biquad primitives, including retained-history exponential frequency sweeps; not complete Ice/effects',
 thresholds:{maxError:1e-5,minSnrDb:80},cases:[],sources:{equations:'https://webaudio.github.io/web-audio-api/#filters-characteristics'}};
const inputs=new Map();
function input(frames){
 if(inputs.has(frames))return inputs.get(frames);
 const bytes=Buffer.alloc(frames*4);let seed=127;
 for(let i=0;i<frames;i++){
  seed=(Math.imul(seed,1664525)+1013904223)|0;
  const value=i===0?.5:i>=256&&i<frames*.6?seed/2147483648*.2:0;
  bytes.writeFloatLE(value,i*4);
 }
 const path=join(dir,'excitation-'+frames+'.f32');writeFileSync(path,bytes);
 const value={bytes,path,base64:bytes.toString('base64'),sha256:createHash('sha256').update(bytes).digest('hex')};
 inputs.set(frames,value);return value;
}
function metrics(actual,expected){
 assert.equal(actual.length,expected.length);let maxError=0,maxFrame=0,error=0,signal=0;
 for(let at=0;at<actual.length;at+=4){
  const a=actual.readFloatLE(at),b=expected.readFloatLE(at);assert(Number.isFinite(a)&&Number.isFinite(b));
  const d=a-b;error+=d*d;signal+=b*b;if(Math.abs(d)>maxError){maxError=Math.abs(d);maxFrame=at/4;}
 }
 const frames=actual.length/4,rmsError=Math.sqrt(error/frames),referenceRms=Math.sqrt(signal/frames),snrDb=error?10*Math.log10(signal/error):Infinity;
 return {maxError,maxFrame,rmsError,referenceRms,snrDb,pass:maxError<=1e-5&&(referenceRms<1e-12?rmsError<1e-12:snrDb>=80)};
}
const {page,close}=await launch({root});let failures=0;
async function pcm(frames){
 const result=Buffer.alloc(frames*4);
 for(let at=0;at<result.length;at+=65536){const size=Math.min(65536,result.length-at);
  const bytes=Buffer.from(await page.eval(`readModalReferencePCM(${at},${size})`),'base64');assert.equal(bytes.length,size);bytes.copy(result,at);}
 await page.eval('releaseModalReferencePCM()');return result;
}
try{
 await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));
 await page.waitFor('typeof renderBiquadReference==="function"',{what:'browser filter oracle'});
 await page.eval(`prepareModalRust(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of (process.env.NOTE_DSP_RATES||'24000,44100,48000,96000').split(',').map(Number))
 for(const kind of kinds){
  const fixtures=[
   {name:'ice-highpass',frequency:70,q:1,gain:-10},
   {name:'ice-noise',frequency:800,q:.6,gain:0},
   {name:'ice-highshelf',frequency:2900,q:1,gain:-10},
   {name:'rhodes-air',frequency:4600,q:1,gain:-6.5},
   {name:'rhodes-body',frequency:180,q:.707,gain:.5},
   {name:'felt-body',frequency:220,q:.707,gain:1.5},
   {name:'eq-boost',frequency:1000,q:1,gain:12},
   {name:'resonance',frequency:Math.min(12000,rate*.4),q:8,gain:-12},
   ...[0,-1,.001,12].map(q=>({name:'q-'+q,frequency:800,q,gain:-10})),
   ...[0,-40,rate*.5,rate].map((frequency,i)=>({name:'edge-'+i,frequency,q:1,gain:-10})),
   {name:'ice-closing-tone',frequency:3100,q:.6,gain:-10,frames:Math.ceil(rate*1.4),sweep:{end:780,duration:1.2}},
   {name:'opening-tone',frequency:240,q:.6,gain:6,frames:Math.ceil(rate*.85),sweep:{end:14000,duration:.7}},
  ];
  for(const fixture of fixtures){
   const name=kind+'-'+fixture.name+'-'+rate;if(process.env.NOTE_DSP_CASE&&!name.includes(process.env.NOTE_DSP_CASE))continue;
   const {name:label,frames=8192,...parameters}=fixture,source=input(frames),config={...parameters,kind,rate,inputBase64:source.base64};
   const reference=await page.eval(`renderBiquadReference(${JSON.stringify(config)})`);assert.equal(reference.frames,frames);report.userAgent=reference.userAgent;
   const expected=await pcm(frames);writeFileSync(join(dir,name+'.browser.f32'),expected);
   const path=join(dir,name+'.native.f32'),args=[String(kinds.indexOf(kind)),String(rate),String(parameters.frequency),String(parameters.q),String(parameters.gain),source.path,path];
   if(parameters.sweep)args.push(String(parameters.sweep.end),String(parameters.sweep.duration));
   const run=spawnSync(binary,args,{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);
   const native=readFileSync(path),nativeReference=metrics(native,expected);
   const rendered=await page.eval(`renderBiquadRust(${JSON.stringify(config)})`);assert.equal(rendered.frames,frames);assert.equal(rendered.memoryStable,true);
   const wasmPCM=await pcm(frames);writeFileSync(join(dir,name+'.wasm.f32'),wasmPCM);
   const wasmReference=metrics(wasmPCM,expected),nativeWasm=metrics(native,wasmPCM);
   const pass=nativeReference.pass&&wasmReference.pass&&nativeWasm.pass;if(!pass)failures++;
   report.cases.push({name,kind,rate,frames,parameters,input:{path:source.path,sha256:source.sha256},nativeReference,wasmReference,nativeWasm,wasmMemoryStable:true,wasmMemoryBytes:rendered.memoryBytes,pass});
   writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
   console.log((pass?'PASS ':'FAIL ')+name+': native max='+nativeReference.maxError.toExponential(3)+', SNR='+nativeReference.snrDb.toFixed(1)+' dB, WASM max='+wasmReference.maxError.toExponential(3));
  }
 }
 assert(report.cases.length);console.log(report.cases.length+' native/actual-WASM/browser filter comparisons, '+failures+' failures');
 if(failures&&process.env.NOTE_DSP_MEASURE_ONLY!=='1')process.exitCode=1;
}finally{await close();if(!keep)rmSync(dir,{recursive:true,force:true});}
