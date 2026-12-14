// Actual Web Audio vs native Rust vs actual WASM. No alignment, rescale or
// speaker output. Passing PCM is hashed then removed; failing vectors retained.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
import {bands,ramp,gain} from '../reference/strip-shape.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/strip-v1');mkdirSync(out,{recursive:false});
const native=process.env.NOTE_STRIP_NATIVE||join(dspTarget,'release/examples/strip-render'),wasm=process.env.NOTE_STRIP_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const rates=(process.env.NOTE_STRIP_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);
const live=(process.env.NOTE_STRIP_TIMING||'live')==='live';
const names=['flat','eq-boost','eq-cut','master-eq','pan-left','pan-right','pan-negative','fader-off','mono-center','gain-glides','pan-glides','eq-glides','all-glides','same-frame','tail-retune','late-input','master-glides','boundary-glides','quantum-neighbors'];
const report={kind:'shared-strip-native-wasm-web-audio',accepted:false,timing:live?'live-currentTime':'future-timeline-diagnostic',scope:'Fixed stereo EQ/pan/gain primitive and live currentTime targets only; no future automation queue, full mixer routing, app activation or performance acceptance.',thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6},binaries:{native:sha(readFileSync(native)),wasm:sha(readFileSync(wasm))},cases:[]};
function compare(a,b){assert.equal(a.length,b.length);let max=0,index=0,power=0,error=0;for(let i=0;i<a.length;i++){assert(Number.isFinite(a[i])&&Number.isFinite(b[i]));const d=a[i]-b[i];if(Math.abs(d)>max){max=Math.abs(d);index=i;}power+=b[i]*b[i];error+=d*d;}const snr=error?10*Math.log10(power/error):Infinity;return {maxError:max,maxSample:index,snrDb:Number.isFinite(snr)?snr:null,pass:max<=1e-5&&(power?snr>=80:error===0)};}
const floats=b=>new Float32Array(b.buffer,b.byteOffset,b.length/4);
function fixture(name,rate){
 const frames=Math.ceil(rate*.4/128)*128+37,data=new Float32Array(frames*2),parameters=[1,0,0,0,0],changes=[];let seed=127;
 const noise=()=>{seed=(Math.imul(seed,1664525)+1013904223)|0;return(seed>>>0)/2147483648-1;};
 const pan=!name.startsWith('master'),mono=name==='mono-center';
 for(let i=0;i<frames;i++){const t=i/rate,a=t<.24?Math.exp(-t*2):0;let l=a*(.15*Math.sin(2*Math.PI*73*t)+.1*Math.sin(2*Math.PI*997*t)+.06*Math.sin(2*Math.PI*7321*t)+.05*noise()),r=a*(.11*Math.cos(2*Math.PI*183*t)+.07*noise());if(name==='late-input'&&t<.08)l=r=0;if(name==='tail-retune'){l=i===0?.3:0;r=i===65?-.2:0;}data[i*2]=l;data[i*2+1]=mono?l:r;}
 if(name==='eq-boost')parameters.splice(2,3,12,9,12);
 if(name==='eq-cut')parameters.splice(2,3,-12,-12,-12);
 if(name==='master-eq')parameters.splice(0,5,gain(6),0,6,-9,4);
 if(name==='pan-left')parameters[1]=-1;
 if(name==='pan-right')parameters[1]=1;
 if(name==='pan-negative')parameters[1]=-.37;
 if(name==='fader-off')parameters.splice(0,5,0,.4,12,-12,12);
 if(name==='tail-retune')parameters.splice(2,3,6,-6,6);
 const add=(frame,field,value,tau=ramp)=>changes.push({frame:live?Math.ceil(frame/128)*128:frame,field,value,tau});
 const [a,b,c]=live?[128,384,512]:[17,127,131],d=Math.floor(rate*.065)+13,e=Math.floor(rate*.14)+7,f=Math.floor(rate*.22)+29;
 if(['gain-glides','all-glides','master-glides'].includes(name)){add(a,0,gain(-60));add(b,0,gain(6));add(d,0,gain(-14));add(e,0,1);add(f,0,0);}
 if(['pan-glides','all-glides','same-frame'].includes(name)){add(a,1,-1);add(b,1,1);add(c,1,-.31);add(d,1,.72);add(e,1,0);}
 if(['eq-glides','all-glides','master-glides'].includes(name))for(let band=2;band<5;band++){add(a+band,band,12);add(b+band,band,-12);add(d+band,band,band===3?9:6);add(e+band,band,0);}
 if(name==='same-frame'){add(a,0,.2);add(a,0,1.4);add(d,2,12);add(d,2,-12);add(d,2,3);}
 if(name==='tail-retune'){add(129,2,12);add(257,3,-12);add(513,4,9);}
 if(name==='late-input'){add(a,0,.2);add(b,1,-.8);add(c,2,8);add(d,3,-9);add(e,0,1);}
 if(name==='boundary-glides')for(const [frame,value]of[[0,.2],[128,1.3],[256,.4],[Math.floor(d/128)*128,1.1],[Math.floor(e/128)*128,.6]]){add(frame,0,value);add(frame,1,value-1);add(frame,2,(value-.6)*12);add(frame,3,(.6-value)*12);add(frame,4,(value-.6)*8);}
 if(name==='quantum-neighbors')for(const [frame,value]of(live?[[0,.2],[128,1.2],[128,.7],[256,1.3],[256,.3],[384,1.1],[512,.8],[512,.5]]:[[17,.2],[126,1.2],[127,.7],[128,1.3],[129,.3],[255,1.1],[256,.8],[257,.5]])){add(frame,0,value);add(frame,1,value-1);add(frame,2,(value-.6)*12);add(frame,4,(value-.6)*8);}
 changes.sort((a,b)=>a.frame-b.frame);
 return {input:Buffer.from(data.buffer),config:{rate,pan,mono,parameters,changes,live}};
}
async function pcm(page,frames){const bytes=Buffer.alloc(frames*8);for(let offset=0;offset<bytes.length;offset+=131072){const count=Math.min(131072,bytes.length-offset);Buffer.from(await page.eval(`readStripPCM(${offset},${count})`),'base64').copy(bytes,offset);}await page.eval('releaseStripPCM()');return bytes;}
const paths={input:join(out,'current-input.f32'),output:join(out,'current-output.f32'),changes:join(out,'current-changes.txt')};let browser,failed=0;
try{
 browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp/strip-browser.html?mute=1'));await page.waitFor('stripReady===true');
 report.browser=await page.eval(`prepareStrip(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const rate of rates)for(const signal of names){
  const name=`${signal}-${rate}`;if(process.env.NOTE_STRIP_CASE&&!name.includes(process.env.NOTE_STRIP_CASE))continue;
  const {input,config}=fixture(signal,rate),frames=input.length/8;writeFileSync(paths.input,input);writeFileSync(paths.changes,config.changes.map(c=>[c.frame,c.field,c.value,c.tau].join(' ')).join('\n'));
  const run=spawnSync(native,[String(rate),String(Number(config.pan)),String(bands[0].frequency),String(bands[1].frequency),String(bands[1].Q),String(bands[2].frequency),...config.parameters.map(String),paths.input,paths.output,paths.changes],{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);assert.equal(run.stdout,`frames=${frames}\n`);
  const nativeBytes=readFileSync(paths.output);await page.eval(`beginStripInput(${frames})`);
  for(let offset=0;offset<input.length;offset+=131072)await page.eval(`putStripInput(${offset},${JSON.stringify(input.subarray(offset,offset+131072).toString('base64'))})`);
  await page.eval(`renderStripReference(${JSON.stringify(config)})`);const referenceBytes=await pcm(page,frames);
  const actual=await page.eval(`renderStripRust(${JSON.stringify(config)})`),wasmBytes=await pcm(page,frames);
  const n=compare(floats(nativeBytes),floats(referenceBytes)),w=compare(floats(wasmBytes),floats(referenceBytes)),nw=compare(floats(nativeBytes),floats(wasmBytes));
  const row={name,rate,signal,config,frames,inputSha256:sha(input),native:n,wasm:w,nativeWasm:nw,memoryBytes:actual.memoryBytes,memoryStable:actual.memoryStable,hashes:{native:sha(nativeBytes),wasm:sha(wasmBytes),reference:sha(referenceBytes)},pass:n.pass&&w.pass&&nw.maxError<=1e-6};report.cases.push(row);
  if(!row.pass){failed++;for(const [kind,data]of[['input',input],['native',nativeBytes],['wasm',wasmBytes],['reference',referenceBytes]])writeFileSync(join(out,`${name}.${kind}.f32`),data);}
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log(`${row.pass?'PASS':'FAIL'} ${name}: native ${n.maxError}, WASM ${w.maxError}, SNR ${n.snrDb}`);
  if(!row.pass&&!process.env.NOTE_STRIP_KEEP_GOING)throw Error('Strip equivalence failed');
 }
 assert(report.cases.length);report.accepted=failed===0;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert.equal(failed,0,`${failed} strip cases failed`);console.log(`PASS ${report.cases.length} native/WASM/Web Audio strip comparisons.`);
}finally{if(browser)await browser.close();for(const file of Object.values(paths))rmSync(file,{force:true});}
