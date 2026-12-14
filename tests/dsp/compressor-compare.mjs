// Actual Web Audio vs native Rust vs actual WASM. One disposable PCM pair at a
// time; all transfers bounded, failed vectors retained, no alignment/gain fit.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url)));
const out=resolve(process.argv[2]||'artifacts/compressor-v1');mkdirSync(out,{recursive:false});
const native=process.env.NOTE_COMPRESSOR_NATIVE||join(dspTarget,'release/examples/compressor-render'),wasm=process.env.NOTE_COMPRESSOR_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const rates=(process.env.NOTE_COMPRESSOR_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);
const profiles=[
 ['suite',[-14,12,2,.025,.2]],['rhodes',[-12,12,4,.001,.15]],['default',[-24,30,12,.003,.25]],
 ['hard-knee',[-30,0,20,0,0]],['unity-ratio',[-20,6,1,.05,.7]],
].filter(([name])=>!process.env.NOTE_COMPRESSOR_PROFILES||process.env.NOTE_COMPRESSOR_PROFILES.split(',').includes(name));
const signals=['silence','impulse','quiet-mono','stereo-linked','steps','bursts','hot-noise','chord','k-rate','ragged','release-tail','subnormals'];
const report={kind:'shared-compressor-native-wasm-web-audio',accepted:false,
 scope:'Stereo DynamicsCompressor primitive and k-rate parameters only; not full instrument buses, room, mixer, native app or website activation.',
 thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6,meterAbsoluteError:1e-3},
 binaries:{native:sha(readFileSync(native)),wasm:sha(readFileSync(wasm))},cases:[]};
report.profiles=profiles.map(([name])=>name);
function compare(a,b){
 assert.equal(a.length,b.length);let max=0,index=0,power=0,error=0;
 for(let i=0;i<a.length;i++){assert(Number.isFinite(a[i])&&Number.isFinite(b[i]));const d=a[i]-b[i];if(Math.abs(d)>max){max=Math.abs(d);index=i;}power+=b[i]*b[i];error+=d*d;}
 const snr=error?10*Math.log10(power/error):Infinity;
 return {maxError:max,maxSample:index,snrDb:Number.isFinite(snr)?snr:null,pass:max<=1e-5&&(power?snr>=80:error===0)};
}
const floats=b=>new Float32Array(b.buffer,b.byteOffset,b.length/4);
function stimulus(name,rate){
 const frames=Math.ceil(rate*(name==='release-tail'?3:.6)/128)*128+(name==='ragged'?37:0),data=new Float32Array(frames*2);let seed=127;
 const noise=()=>{seed=(Math.imul(seed,1664525)+1013904223)|0;return (seed>>>0)/2147483648-1;};
 for(let i=0;i<frames;i++){
  const t=i/rate,s=Math.sin(2*Math.PI*220*t),n=noise();let l=0,r=0;
  if(name==='impulse'){l=i===0?1:0;r=i===65?-.6:0;}
  if(name==='quiet-mono')l=r=.00005*s;
  if(name==='stereo-linked'){l=(t<.3?1.5:.02)*s;r=-l*.13;}
  if(name==='steps'){const a=t<.12?.001:t<.24?.12:t<.36?2:t<.48?.04:0;l=a*s;r=a*Math.cos(2*Math.PI*313*t);}
  if(name==='bursts'){const a=Math.floor(t/.04)%3===0?2:0;l=a*n;r=a*Math.sin(2*Math.PI*440*t);}
  if(name==='hot-noise'){l=3*n;r=1.7*noise();}
  if(name==='release-tail'){l=(t<.1?2:.005)*s;r=l*.7;}
  if(name==='subnormals'){l=1e-40*s;r=1e-40*n;}
  if(['chord','k-rate','ragged'].includes(name)){const a=t<.04?t/.04:Math.exp(-(t-.04)*4);l=a*(Math.sin(2*Math.PI*261.63*t)+.7*Math.sin(2*Math.PI*329.63*t)+.5*Math.sin(2*Math.PI*392*t));r=l*.6+.3*a*Math.sin(2*Math.PI*523.26*t);}
  data[i*2]=l;data[i*2+1]=r;
 }
 return Buffer.from(data.buffer);
}
async function pcm(page,frames){const bytes=Buffer.alloc(frames*8);for(let offset=0;offset<bytes.length;offset+=131072){const count=Math.min(131072,bytes.length-offset);Buffer.from(await page.eval(`readCompressorPCM(${offset},${count})`),'base64').copy(bytes,offset);}await page.eval('releaseCompressorPCM()');return bytes;}
const paths={input:join(out,'current-input.f32'),output:join(out,'current-output.f32'),changes:join(out,'current-changes.txt')};
let browser,failed=0;
try{
 browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/compressor-browser.html?mute=1'));await page.waitFor('compressorReady===true');
 report.browser=await page.eval(`prepareCompressor(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of rates)for(const [profile,parameters] of profiles)for(const signal of signals){
  const name=`${profile}-${signal}-${rate}`;if(process.env.NOTE_COMPRESSOR_CASE&&!name.includes(process.env.NOTE_COMPRESSOR_CASE))continue;
  const input=stimulus(signal,rate),frames=input.length/8;
  const changes=signal==='k-rate'?[{frame:17,parameters:[-40,8,12,.01,.1]},{frame:127,parameters:[-3,5,1,.1,.9]},{frame:131,parameters:[-18,12,4,.002,.2]},{frame:Math.floor(frames/2)+13,parameters}]:[];
  const config={rate,parameters,changes,mono:signal==='quiet-mono'};
  writeFileSync(paths.input,input);writeFileSync(paths.changes,changes.map(c=>[c.frame,...c.parameters].join(' ')).join('\n'));
  const run=spawnSync(native,[String(rate),...parameters.map(String),paths.input,paths.output,paths.changes],{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);
  const match=run.stdout.match(/^latency=(\d+) reduction=([^ ]+) frames=(\d+)\n$/);assert(match,run.stdout);assert.equal(Number(match[3]),frames);
  const nativeBytes=readFileSync(paths.output);
  await page.eval(`beginCompressorInput(${frames})`);
  for(let offset=0;offset<input.length;offset+=131072)await page.eval(`putCompressorInput(${offset},${JSON.stringify(input.subarray(offset,offset+131072).toString('base64'))})`);
  const reference=await page.eval(`renderCompressorReference(${JSON.stringify(config)})`),referenceBytes=await pcm(page,frames);
  const actual=await page.eval(`renderCompressorRust(${JSON.stringify(config)})`),wasmBytes=await pcm(page,frames);
  assert.equal(actual.latency,Number(match[1]));
  const n=compare(floats(nativeBytes),floats(referenceBytes)),w=compare(floats(wasmBytes),floats(referenceBytes)),nw=compare(floats(nativeBytes),floats(wasmBytes));
  const meter=frames%128===0?{native:Number(match[2]),wasm:actual.reduction,reference:reference.reduction}:null;
  const meterPass=!meter||Math.abs(meter.native-meter.reference)<=1e-3&&Math.abs(meter.wasm-meter.reference)<=1e-3;
  const row={name,rate,profile,signal,parameters,changes,frames,inputSha256:sha(input),native:n,wasm:w,nativeWasm:nw,meter,latencyFrames:actual.latency,memoryBytes:actual.memoryBytes,memoryStable:actual.memoryStable,hashes:{native:sha(nativeBytes),wasm:sha(wasmBytes),reference:sha(referenceBytes)},pass:n.pass&&w.pass&&nw.maxError<=1e-6&&meterPass};
  report.cases.push(row);if(!row.pass){failed++;for(const [kind,data]of [['input',input],['native',nativeBytes],['wasm',wasmBytes],['reference',referenceBytes]])writeFileSync(join(out,`${name}.${kind}.f32`),data);}
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
  console.log(`${row.pass?'PASS':'FAIL'} ${name}: native ${n.maxError}, WASM ${w.maxError}, SNR ${n.snrDb}, meter ${meter?Math.abs(meter.wasm-meter.reference):'partial'}`);
  if(!row.pass&&!process.env.NOTE_COMPRESSOR_KEEP_GOING)throw Error('Compressor equivalence failed');
 }
 assert(report.cases.length);report.accepted=failed===0;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert.equal(failed,0,`${failed} compressor cases failed`);
 console.log(`PASS ${report.cases.length} native/WASM/Web Audio compressor comparisons.`);
}finally{if(browser)await browser.close();for(const file of Object.values(paths))rmSync(file,{force:true});}
