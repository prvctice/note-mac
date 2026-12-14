// Actual original voice curves + browser WaveShaper against native/actual WASM.
// Exact source frames, fixed original error gates; no audio device or app change.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=process.cwd(),keep=!!process.env.NOTE_SHAPER_ARTIFACTS,dir=keep?resolve(process.env.NOTE_SHAPER_ARTIFACTS):mkdtempSync(join(tmpdir(),'note-shaper-'));mkdirSync(dir,{recursive:true});
const binary=process.env.NOTE_SHAPER_BINARY||join(dspTarget,'release/examples/waveshaper-render'),wasm=process.env.NOTE_DSP_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const profiles=[{name:'tape',profile:'tape'},{name:'rhodes',profile:'rhodes'},
 {name:'linear-even',curve:[-1,1]},{name:'linear-odd',curve:[-1,0,1]},
 {name:'biased',curve:[.1,.2,.9]},{name:'hard',curve:[-1,-1,-.25,0,.25,1,1]}];
const report={scope:'prepared curves and none/2x streaming waveshaping; complete Ice/Rhodes voices remain work',thresholds:{maxError:1e-5,minSnrDb:80},cases:[]};
const {page,close}=await launch({root});let failures=0;
const hash=b=>createHash('sha256').update(b).digest('hex');
function input(name,rate){
 const frames=8192,bytes=Buffer.alloc(frames*4);let seed=127;
 for(let i=0;i<frames;i++){
  seed=(Math.imul(seed,1664525)+1013904223)|0;let value;
  if(name==='impulse')value=i===0?1:0;
  else if(name==='negative-impulse')value=i===37?-.7:0;
  else if(name==='ramp'||name==='copy')value=-1.5+3*i/(frames-1);
  else if(name==='silence')value=0;
  else if(name==='dc')value=i>256&&i<4096?.25:0;
  else if(name==='high-sine')value=Math.sin(2*Math.PI*.41*i)*1.2;
  else if(name==='low-sine')value=Math.sin(2*Math.PI*220*i/rate)*.7;
  else if(name==='late-burst')value=i>2000&&i<2500?seed/2147483648*.5:0;
  else value=seed/2147483648*(name==='clip'?4:.2);
  bytes.writeFloatLE(value,i*4);
 }
 const path=join(dir,`input-${name}-${rate}.f32`);writeFileSync(path,bytes);
 return {frames,bytes,path,base64:bytes.toString('base64')};
}
function metrics(a,b){
 assert.equal(a.length,b.length);let maxError=0,maxFrame=0,error=0,signal=0;
 for(let i=0;i<a.length;i+=4){const x=a.readFloatLE(i),y=b.readFloatLE(i);assert(Number.isFinite(x)&&Number.isFinite(y));
  const d=x-y;error+=d*d;signal+=y*y;if(Math.abs(d)>maxError){maxError=Math.abs(d);maxFrame=i/4;}}
 const rmsError=Math.sqrt(error/(a.length/4)),referenceRms=Math.sqrt(signal/(a.length/4)),snrDb=error?10*Math.log10(signal/error):Infinity;
 return {maxError,maxFrame,rmsError,referenceRms,snrDb,pass:maxError<=1e-5&&(referenceRms<1e-12?rmsError<1e-12:snrDb>=80)};
}
async function pcm(frames){
 const bytes=Buffer.alloc(frames*4);for(let at=0;at<bytes.length;at+=65536){const size=Math.min(65536,bytes.length-at);
  const chunk=Buffer.from(await page.eval(`readModalReferencePCM(${at},${size})`),'base64');assert.equal(chunk.length,size);chunk.copy(bytes,at);}
 await page.eval('releaseModalReferencePCM()');return bytes;
}
try{
 await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));
 await page.waitFor('typeof renderShaperReference==="function"',{what:'original curve and browser shaper'});
 await page.eval(`prepareModalRust(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of (process.env.NOTE_DSP_RATES||'24000,44100,48000,96000').split(',').map(Number))for(const profile of profiles)for(const mode of [0,1])
 for(const signal of ['impulse','negative-impulse','ramp','silence','dc','noise','clip','high-sine','low-sine','late-burst','reset','copy']){
  const name=[profile.name,mode?'2x':'none',signal,rate].join('-');if(process.env.NOTE_DSP_CASE&&!name.includes(process.env.NOTE_DSP_CASE))continue;
  const source=input(signal,rate),config={...(profile.profile?{profile:profile.profile}:{curve:profile.curve}),mode,rate,inputBase64:source.base64,
    ...(signal==='reset'?{resetFrame:4096}:{}),...(signal==='copy'?{mutateUpload:true}:{})};
  const reference=await page.eval(`renderShaperReference(${JSON.stringify(config)})`);assert.equal(reference.frames,source.frames);report.userAgent=reference.userAgent;
  const expected=await pcm(source.frames),curve=Buffer.from(reference.curveBase64,'base64'),prefix=join(dir,name);writeFileSync(prefix+'.browser.f32',expected);writeFileSync(prefix+'.browser-curve.f32',curve);
  const control={...config,...(reference.resetFrame===null?{}:{resetFrame:reference.resetFrame})};
  const args=[String(mode),profile.profile?'@'+profile.profile:prefix+'.browser-curve.f32',source.path,prefix+'.native.f32',prefix+'.native-curve.f32'];
  if(reference.resetFrame!==null)args.push(String(reference.resetFrame));
  const run=spawnSync(binary,args,{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);
  const native=readFileSync(prefix+'.native.f32'),nativeCurve=readFileSync(prefix+'.native-curve.f32');assert.deepEqual(nativeCurve,curve,'Native preset/curve matches the original authored samples');
  const rendered=await page.eval(`renderShaperRust(${JSON.stringify(control)})`);assert.equal(rendered.frames,source.frames);assert.equal(rendered.memoryStable,true);
  const wasmPCM=await pcm(source.frames),wasmCurve=Buffer.from(rendered.curveBase64,'base64');writeFileSync(prefix+'.wasm.f32',wasmPCM);assert.deepEqual(wasmCurve,curve,'Actual WASM prepares the original curve exactly');
  const nativeReference=metrics(native,expected),wasmReference=metrics(wasmPCM,expected),nativeWasm=metrics(native,wasmPCM),pass=nativeReference.pass&&wasmReference.pass&&nativeWasm.pass;if(!pass)failures++;
  // A second actual-WASM call uses different arbitrary host buffer boundaries.
  const chunked=await page.eval(`renderShaperRust(${JSON.stringify({...control,chunks:[2048]})})`);assert.equal(chunked.memoryStable,true);
  assert.deepEqual(await pcm(source.frames),wasmPCM,'Host chunk size cannot change processing phase/history');
  report.cases.push({name,profile:profile.name,mode,signal,rate,frames:source.frames,requestedResetFrame:config.resetFrame??null,observedResetFrame:reference.resetFrame,
    inputSha256:hash(source.bytes),curveSha256:hash(curve),curveSamples:curve.length/4,curvesByteIdentical:true,nativeReference,wasmReference,nativeWasm,
    hashes:{native:hash(native),wasm:hash(wasmPCM),reference:hash(expected)},wasmMemoryStable:true,wasmMemoryBytes:rendered.memoryBytes,chunkInvariant:true,pass});
  if(pass&&!process.env.NOTE_SHAPER_KEEP_PCM){for(const suffix of ['.browser.f32','.browser-curve.f32','.native.f32','.native-curve.f32','.wasm.f32'])rmSync(prefix+suffix,{force:true});}
  else if(!pass)writeFileSync(prefix+'.input.f32',source.bytes);
  writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
  console.log((pass?'PASS ':'FAIL ')+name+': max='+nativeReference.maxError.toExponential(3)+', SNR='+nativeReference.snrDb.toFixed(1)+' dB, WASM max='+wasmReference.maxError.toExponential(3));
 }
 assert(report.cases.length);console.log(report.cases.length+' native/actual-WASM/browser shaper comparisons, '+failures+' failures');
 if(failures&&process.env.NOTE_DSP_MEASURE_ONLY!=='1')process.exitCode=1;
}finally{await close();if(!keep)rmSync(dir,{recursive:true,force:true});}
