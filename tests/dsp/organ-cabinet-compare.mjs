import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const out=resolve(process.env.NOTE_ORGAN_CABINET_ARTIFACTS||'artifacts/organ-cabinet-'+Date.now());mkdirSync(out,{recursive:true});
const binary=join(dspTarget,'release/examples/organ-cabinet-render'),wasm=readFileSync(join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm'));
const hash=b=>createHash('sha256').update(b).digest('hex');
const frozen=readFileSync('tests/reference/audio-suite.mjs','utf8'),current=readFileSync('src/audio/audio-suite.js','utf8');
const cabinetSource=s=>s.slice(s.indexOf('    function rotary('),s.indexOf('    function organ('));
assert(cabinetSource(current).length>1000);assert.equal(cabinetSource(current),cabinetSource(frozen));
const helpers=s=>s.slice(s.indexOf('    const gain ='),s.indexOf('    function load('));
assert(helpers(current).length>100);assert.equal(helpers(current),helpers(frozen));
const report={
 accepted:false,
 scope:'Shared Organ destination cabinet; voices, native routing and website backend selection are not covered.',
 thresholds:{maxError:1e-5,minSnrDb:80},
 selection:process.env.NOTE_DSP_CASE||null,
 oracle:hash(Buffer.from(frozen)),
 currentCabinetExactlyMatchesFrozen:true,
 currentGainAndFilterHelpersExactlyMatchFrozen:true,
 cabinetSourceSha256:hash(Buffer.from(cabinetSource(current))),
 nativeBinarySha256:hash(readFileSync(binary)),wasmSha256:hash(wasm),
 sources:Object.fromEntries([
  'rust/dsp/src/lib.rs','rust/dsp/src/biquad.rs','rust/dsp/src/waveform.rs',
  'rust/dsp/src/organ_cabinet.rs','rust/dsp/src/organ_cabinet_wasm.rs',
  'rust/dsp/examples/organ-cabinet-render.rs','tests/dsp/organ-cabinet-compare.mjs',
  'tests/dsp-organ-cabinet-browser.html'
 ].map(p=>[p,hash(readFileSync(p))])),
 cases:[]
};
const save=()=>writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
function metrics(a,b){assert.equal(a.length,b.length);let maxError=0,maxSample=0,error=0,signal=0;for(let i=0;i<a.length;i+=4){const x=a.readFloatLE(i),y=b.readFloatLE(i);assert(Number.isFinite(x)&&Number.isFinite(y));const d=x-y;error+=d*d;signal+=y*y;if(Math.abs(d)>maxError){maxError=Math.abs(d);maxSample=i/4;}}const snrDb=error?10*Math.log10(signal/error):Infinity;return{maxError,maxSample,snrDb,pass:maxError<=1e-5&&(signal===0?error===0:snrDb>=80)};}
const {page,close}=await launch({root:process.cwd()});let failures=0;
async function pcm(frames){const bytes=Buffer.alloc(frames*8);for(let at=0;at<bytes.length;at+=49152){const n=Math.min(49152,bytes.length-at);Buffer.from(await page.eval(`readCabinetPCM(${at},${n})`),'base64').copy(bytes,at);}await page.eval('releaseCabinetPCM()');return bytes;}
try{
 await page.goto(page.url('tests/dsp-organ-cabinet-browser.html?mute=1'));await page.waitFor('window.cabinetReady');
 assert.equal(await page.eval(`loadCabinetWasm(${JSON.stringify(wasm.toString('base64'))})`),1);
 for(const rate of [8000,22050,44100,48000,96000,192000])for(const variant of [0,1,2,3,4,5]){
  const name=rate+'-'+variant;if(process.env.NOTE_DSP_CASE&&!name.includes(process.env.NOTE_DSP_CASE))continue;
  const frames=Math.ceil(rate*1.3),created=variant===3?16384:0,input=Buffer.alloc(frames*4);let seed=127;
  for(let i=0;i<frames;i++){seed=(Math.imul(seed,1664525)+1013904223)|0;const active=i<rate*.35||(i>rate*.6&&i<rate*.9);input.writeFloatLE(active?seed/2147483648*.2:0,i*4);}
  const quant=t=>created+Math.floor(rate*t/128)*128;
  const events=variant===2?[{frame:quant(.15),kind:'speed',value:1},{frame:quant(.4),kind:'chorus',value:2},{frame:quant(.7),kind:'speed',value:2},{frame:quant(.95),kind:'chorus',value:0}]:variant===5?[
    {frame:quant(.12),kind:'speed',value:2},{frame:quant(.12),kind:'speed',value:1},
    {frame:quant(.12),kind:'chorus',value:1},{frame:quant(.12),kind:'chorus',value:2},
    {frame:quant(.45),kind:'speed',value:0},{frame:quant(.8),kind:'chorus',value:0},{frame:quant(1.0),kind:'chorus',value:1}]:[];
  const config={rate,created,speed:variant===1||variant===5?1:variant===4?2:0,chorus:variant===1?1:variant===3||variant===4?2:0,input:input.toString('base64'),events};
  const ref=await page.eval(`renderCabinetReference(${JSON.stringify(config)})`);assert.equal(ref.createdFrame,created);assert.deepEqual(ref.calls,[...new Set(events.map(e=>e.frame))]);report.userAgent=ref.userAgent;
  const expected=await pcm(frames);writeFileSync(join(out,name+'.browser.f32'),expected);writeFileSync(join(out,name+'.input.f32'),input);
  const rows=events.map(e=>`${e.frame} ${e.kind==='speed'?e.value:3} ${e.kind==='chorus'?e.value:3}`).join('\n');writeFileSync(join(out,name+'.events.txt'),rows);
  const run=spawnSync(binary,[String(rate),String(created),String(config.speed),String(config.chorus),join(out,name+'.input.f32'),join(out,name+'.native.f32'),join(out,name+'.events.txt')],{encoding:'utf8'});assert.equal(run.status,0,run.stderr);
  const native=readFileSync(join(out,name+'.native.f32'));
  const wr=await page.eval(`renderCabinetRust(${JSON.stringify(config)})`);assert(wr.memoryStable);const actual=await pcm(frames);writeFileSync(join(out,name+'.wasm.f32'),actual);
  const a=metrics(native,expected),b=metrics(actual,expected),c=metrics(native,actual);const passed=a.pass&&b.pass&&c.pass;if(!passed)failures++;
  report.cases.push({name,config:{...config,input:undefined},frames,inputSha256:hash(input),nativeSha256:hash(native),browserSha256:hash(expected),wasmSha256:hash(actual),nativeReference:a,wasmReference:b,nativeWasm:c,passed});save();console.log(`${passed?'PASS':'FAIL'} ${name}: max=${a.maxError.toExponential(3)}, SNR=${a.snrDb.toFixed(1)} dB`);
 }
 assert(report.cases.length);if(!report.selection)assert.equal(report.cases.length,36);report.accepted=failures===0;save();assert.equal(failures,0);
}catch(error){report.error=error.stack||String(error);save();throw error;}finally{await close();}
