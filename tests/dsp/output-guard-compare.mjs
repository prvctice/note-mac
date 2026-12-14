// The frozen authored output guard and real stereo 4x browser WaveShaper vs
// native/actual WASM. One disposable PCM set; no gain fit or delay alignment.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/output-guard-v1');mkdirSync(out,{recursive:false});
const native=process.env.NOTE_GUARD_NATIVE||join(dspTarget,'release/examples/waveshaper-render'),wasm=process.env.NOTE_GUARD_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const sha=b=>createHash('sha256').update(b).digest('hex');
const rates=(process.env.NOTE_GUARD_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);
const profiles=[{name:'guard',profile:'guard',argument:'@guard'},{name:'identity',curve:[-1,1]},{name:'biased',curve:[.1,.2,.9]}];
const signals=['impulse','negative-impulse','ramp','silence','dc','noise','clip','high-sine','low-sine','late-burst','reset','copy','left-only','right-only'];
const report={kind:'stereo-fourfold-output-guard-native-wasm-web-audio',accepted:false,scope:'Original output safety curve and stereo 4x shaping primitive, delay/history/reset/ownership only; not full master routing, app selection or performance/listening acceptance.',thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6},binaries:{native:sha(readFileSync(native)),wasm:sha(readFileSync(wasm))},frozenSuiteSha256:sha(readFileSync(join(root,'tests/reference/audio-suite.mjs'))),cases:[]};
function metrics(a,b){assert.equal(a.length,b.length);let max=0,index=0,power=0,error=0;for(let i=0;i<a.length;i+=4){const x=a.readFloatLE(i),y=b.readFloatLE(i);assert(Number.isFinite(x)&&Number.isFinite(y));const d=x-y;if(Math.abs(d)>max){max=Math.abs(d);index=i/4;}power+=y*y;error+=d*d;}const snr=error?10*Math.log10(power/error):Infinity;return {maxError:max,maxSample:index,snrDb:Number.isFinite(snr)?snr:null,pass:max<=1e-5&&(power?snr>=80:error===0)};}
function stimulus(name,rate){
 const frames=8192+37,data=new Float32Array(frames*2);let seed=127;
 const noise=()=>{seed=(Math.imul(seed,1664525)+1013904223)|0;return(seed>>>0)/2147483648-1;};
 for(let i=0;i<frames;i++){
  let l=0,r=0;const n=noise();
  if(name==='impulse'){l=i===0?1:0;r=i===65?.3:0;}
  else if(name==='negative-impulse'){l=i===37?-.7:0;r=i===129?-1:0;}
  else if(name==='ramp'||name==='copy'){l=-1.5+3*i/(frames-1);r=-l*.61;}
  else if(name==='dc'){l=i>256&&i<4096?.85:0;r=i>512&&i<3072?-.63:0;}
  else if(name==='high-sine'){l=Math.sin(2*Math.PI*.41*i)*1.2;r=Math.cos(2*Math.PI*.37*i)*1.3;}
  else if(name==='low-sine'){l=Math.sin(2*Math.PI*220*i/rate)*.7;r=Math.cos(2*Math.PI*311*i/rate)*.6;}
  else if(name==='late-burst'){l=i>2000&&i<2500?n*.5:0;r=i>3000&&i<3500?noise():0;}
  else if(name==='left-only'){l=i<6144?n*1.8:0;}
  else if(name==='right-only'){r=i<6144?n*1.8:0;}
  else if(name!=='silence'){const a=name==='clip'?4:.2;l=i<6144?n*a:0;r=i<6144?noise()*a*.7:0;}
  data[i*2]=l;data[i*2+1]=r;
 }return Buffer.from(data.buffer);
}
async function pcm(page,frames){const bytes=Buffer.alloc(frames*8);for(let at=0;at<bytes.length;at+=131072){const count=Math.min(131072,bytes.length-at),chunk=Buffer.from(await page.eval(`readModalReferencePCM(${at},${count})`),'base64');assert.equal(chunk.length,count);chunk.copy(bytes,at);}await page.eval('releaseModalReferencePCM()');return bytes;}
const paths=Object.fromEntries(['input','output','curve','nativeCurve'].map(name=>[name,join(out,'current-'+name+'.f32')]));let browser,failures=0;
try{
 browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));await page.waitFor('typeof renderShaperReference==="function"');
 report.wasm=await page.eval(`prepareModalRust(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of rates)for(const profile of profiles)for(const signal of signals){
  const name=`${profile.name}-${signal}-${rate}`;if(process.env.NOTE_GUARD_CASE&&!name.includes(process.env.NOTE_GUARD_CASE))continue;
  const input=stimulus(signal,rate),frames=input.length/8,config={...(profile.profile?{profile:profile.profile}:{curve:profile.curve}),rate,mode:2,channels:2,inputBase64:input.toString('base64'),...(signal==='reset'?{resetFrame:4096}:{}),...(signal==='copy'?{mutateUpload:true}:{})};
  const reference=await page.eval(`renderShaperReference(${JSON.stringify(config)})`);assert.equal(reference.frames,frames);assert.equal(reference.channels,2);report.userAgent=reference.userAgent;
  const expected=await pcm(page,frames),curve=Buffer.from(reference.curveBase64,'base64');writeFileSync(paths.input,input);writeFileSync(paths.curve,curve);
  const control={...config,...(reference.resetFrame===null?{}:{resetFrame:reference.resetFrame})};
  const run=spawnSync(native,['2',profile.argument||paths.curve,paths.input,paths.output,paths.nativeCurve,String(reference.resetFrame??'-'),'2'],{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);
  const actualNative=readFileSync(paths.output);assert.deepEqual(readFileSync(paths.nativeCurve),curve,'Native prepares original curve bytes');
  const actual=await page.eval(`renderShaperRust(${JSON.stringify(control)})`),actualWasm=await pcm(page,frames);assert.equal(actual.latencyFrames,192);assert.equal(actual.tailFrames,384);assert.equal(actual.memoryStable,true);assert.deepEqual(Buffer.from(actual.curveBase64,'base64'),curve,'WASM prepares original curve bytes');
  const n=metrics(actualNative,expected),w=metrics(actualWasm,expected),nw=metrics(actualNative,actualWasm);
  const repeated=await page.eval(`renderShaperRust(${JSON.stringify({...control,chunks:[2048]})})`);assert.equal(repeated.memoryStable,true);assert.deepEqual(await pcm(page,frames),actualWasm,'Chunk sizes cannot alter interpolation phase or histories');
  if(profile.name!=='biased'){
   if(signal==='left-only')for(let i=1;i<frames*2;i+=2)assert.equal(actualWasm.readFloatLE(i*4),0,'Silent right channel must stay silent');
   if(signal==='right-only')for(let i=0;i<frames*2;i+=2)assert.equal(actualWasm.readFloatLE(i*4),0,'Silent left channel must stay silent');
   if(['impulse','negative-impulse','silence','dc','noise','clip','late-burst','reset','left-only','right-only'].includes(signal))assert(actualWasm.subarray(-128*8).every(b=>b===0),'Full finite tail must drain');
  }
  const row={name,profile:profile.name,rate,signal,frames,channels:2,inputSha256:sha(input),curveSha256:sha(curve),curveSamples:curve.length/4,requestedResetFrame:config.resetFrame??null,observedResetFrame:reference.resetFrame,native:n,wasm:w,nativeWasm:nw,curvesByteIdentical:true,chunkInvariant:true,memoryBytes:actual.memoryBytes,memoryStable:true,latencyFrames:192,tailFrames:384,hashes:{native:sha(actualNative),wasm:sha(actualWasm),reference:sha(expected)},pass:n.pass&&w.pass&&nw.maxError<=1e-6};report.cases.push(row);
  if(!row.pass){failures++;for(const [kind,bytes]of[['input',input],['native',actualNative],['wasm',actualWasm],['reference',expected]])writeFileSync(join(out,name+'.'+kind+'.f32'),bytes);}
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log(`${row.pass?'PASS':'FAIL'} ${name}: native ${n.maxError}, WASM ${w.maxError}, SNR ${n.snrDb}`);
  if(!row.pass&&!process.env.NOTE_GUARD_KEEP_GOING)throw Error('Output guard equivalence failed');
 }
 assert(report.cases.length);report.accepted=failures===0;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert.equal(failures,0,`${failures} output guard comparisons failed`);console.log(`PASS ${report.cases.length} stereo native/WASM/Web Audio 4x comparisons.`);
}finally{if(browser)await browser.close();Object.values(paths).forEach(p=>rmSync(p,{force:true}));}
