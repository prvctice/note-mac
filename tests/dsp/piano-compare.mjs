import {writePianoBank} from '../fixtures/piano-bank.mjs';
// Complete frozen Piano/Felt voice graphs against the common Rust engine.
import assert from'node:assert/strict';import{readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync}from'node:fs';import{spawnSync}from'node:child_process';import{createHash}from'node:crypto';import{resolve,join,relative}from'node:path';import{fileURLToPath}from'node:url';import{launch}from'../lib/browser.mjs';import{dspTarget}from'../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/piano-graph-v1');mkdirSync(out,{recursive:false});mkdirSync(join(root,'artifacts'),{recursive:true});
const inputs=relative(root,out).startsWith('..')?mkdtempSync(join(root,'artifacts/piano-graph-input-')):out;
const binary=join(dspTarget,'release/note-glass-render'),wasm=join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm'),hash=b=>createHash('sha256').update(b).digest('hex');
const report={kind:'piano-felt-graph-comparison',accepted:false,thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6},sources:{native:hash(readFileSync(binary)),wasm:hash(readFileSync(wasm)),reference:hash(readFileSync(join(root,'tests/reference/audio-suite.mjs')))},cases:[],diagnosticStereoOverride:!!process.env.NOTE_PIANO_KEEP_STEREO,scope:'Complete dry prepared Piano/Felt graphs from identical PCM, including original observed source-clean callbacks. Decoding/resampling, loading/cache ownership and application activation are separate.'};
const rates=(process.env.NOTE_PIANO_RATES||'44100,48000').split(',').map(Number),cases=[];
for(const rate of rates)for(const instrument of['piano','lofi']){
 const base={rate,instrument,seconds:1.4,voices:[{id:1,midi:60,velocity:.5,start:.010013}],actions:[{frame:Math.floor(rate*.65/128)*128,kind:'release',id:1}]};
 for(const velocity of[.01,.1875,.3125,.43725,.4372501,.4375,.6875,.9375,1])cases.push({...base,name:`r${rate}-${instrument}-velocity-${velocity}`,voices:[{...base.voices[0],velocity}]});
 for(const [name,patch]of[
 ['tone-level',{voices:[{...base.voices[0],brightness:.35,volume:.23,release:1.4}]}],
 ['early-release',{actions:[{frame:0,kind:'release',id:1,at:.0104}]}],
 ['bend-volume',{actions:[{frame:128,kind:'bend',id:1,value:1.5},{frame:384,kind:'bend',id:1,value:-1},{frame:768,kind:'bend',id:1,value:0},{frame:1024,kind:'volume',id:1,value:.25},{frame:8192,kind:'volume',id:1,value:.8},{frame:16384,kind:'release',id:1}]}],
 ['stop-repeat',{actions:[{frame:512,kind:'stop',id:1},{frame:768,kind:'stop',id:1},{frame:1024,kind:'bend',id:1,value:2}]}],
 ['overlap-clean',{voices:[...base.voices,{id:2,midi:61,velocity:.8,start:.030013}],actions:[{frame:4096,kind:'clean',id:1},{frame:8192,kind:'release',id:2}]}],
 ['natural-end',{actions:[],seconds:1.6}],
 ['mono-natural',{actions:[],seconds:1.6,bankMode:'mono'}],
 ['staggered-natural',{actions:[],seconds:1.6,bankMode:'stagger'}],
 ['mixed-channels',{actions:[],seconds:1.6,bankMode:'mixed'}],
 ['root-midpoint',{root:63,voices:[{...base.voices[0],midi:61.5}]}],
 ['low-fold',{root:21,voices:[{...base.voices[0],midi:12}]}],
 ['high-fold',{root:108,voices:[{...base.voices[0],midi:127}]}],
 ['late-construction',{voices:[],actions:[{frame:4096,kind:'on',id:1,midi:60,velocity:.8,delay:.100013},{frame:4096,kind:'bend',id:1,value:1.5},{frame:16384,kind:'release',id:1}]}],
 ])cases.push({...base,...patch,...(patch.actions?{actions:patch.actions.map(a=>({...a,frame:Math.floor(a.frame*rate/48000/128)*128}))}:{}),name:`r${rate}-${instrument}-${name}`});
}
for(const rate of rates)for(const instrument of['piano','lofi']){
 const frame=t=>Math.floor(t*rate/128)*128,ready=frame(.25),release={frame:frame(.65),kind:'release',id:1};
 const base={rate,instrument,seconds:1.6,pianoDeferred:true,voices:[{id:1,midi:60,velocity:.5,start:.010013}]};
 for(const [name,changes]of[
  ['late',{actions:[{frame:ready,kind:'ready',id:1},release]}],
  ['future-onset',{voices:[{...base.voices[0],start:.400013}],actions:[{frame:frame(.02),kind:'bend',id:1,value:1.5},{frame:frame(.05),kind:'ready',id:1},release]}],
  ['bend-volume',{actions:[{frame:frame(.04),kind:'bend',id:1,value:1.5},{frame:frame(.08),kind:'volume',id:1,value:.25},{frame:frame(.16),kind:'bend',id:1,value:-1},{frame:ready,kind:'ready',id:1},{frame:frame(.45),kind:'bend',id:1,value:0},release]}],
  ['released',{actions:[{frame:frame(.04),kind:'release',id:1},{frame:ready,kind:'ready',id:1}]}],
  ['stopped',{actions:[{frame:frame(.04),kind:'stop',id:1},{frame:ready,kind:'ready',id:1}]}],
  ['cleaned',{actions:[{frame:frame(.04),kind:'clean',id:1},{frame:ready,kind:'ready',id:1}]}],
  ['failed',{actions:[{frame:ready,kind:'load-fail',id:1}]}],
  ['overlap',{voices:[...base.voices,{id:2,midi:61,velocity:.8,start:.030013}],actions:[{frame:ready,kind:'ready',id:1},{frame:frame(.5),kind:'clean',id:1},{frame:frame(.65),kind:'release',id:2}]}],
  ['attack',{actions:[{frame:Math.max(128,frame(.011)),kind:'ready',id:1},release]}],
  ['natural',{seconds:1.8,actions:[{frame:ready,kind:'ready',id:1}]}],
 ])cases.push({...base,...changes,name:`r${rate}-${instrument}-pending-${name}`});
}
const bankCache=new Map();
function writeBank(rate,mode='stereo'){
 const key=rate+':'+mode;if(bankCache.has(key))return bankCache.get(key);const bank=[];
 for(const layer of[3,7,11,15]){
  const channels=mode==='mono'||mode==='mixed'&&layer>=11?1:2;
  const duration=mode==='stagger'||mode==='mixed'?.6+layer*.04:1.2;
  const frames=Math.ceil(rate*duration),bytes=Buffer.alloc(frames*channels*4);let seed=127+layer;
  for(let i=0;i<frames;i++){
   seed=(Math.imul(seed,1664525)+1013904223)|0;const t=i/rate,decay=Math.exp(-t*(2+layer*.03)),noise=(seed/2147483648)*.008;
   bytes.writeFloatLE((Math.sin(2*Math.PI*(150+layer*9)*t)*(.1+layer*.015)+noise)*decay,i*channels*4);
   if(channels===2)bytes.writeFloatLE((Math.sin(2*Math.PI*(153+layer*8)*t)*(.08+layer*.011)-noise)*decay,i*channels*4+4);
  }
  const path=join(inputs,`synthetic-${mode}-${rate}-${layer}.f32`);writeFileSync(path,bytes,{flag:'wx'});bank.push({root:60,layer,rate,channels,path,url:'/'+relative(root,path).split('\\').join('/')});
 }
 bankCache.set(key,bank);return bank;
}
function floatBytes(bytes){assert.equal(bytes.length%4,0);const a=new Float32Array(bytes.length/4);for(let i=0;i<a.length;i++)a[i]=bytes.readFloatLE(i*4);return a;}
function wav(bytes){assert.equal(bytes.toString('ascii',0,4),'RIFF');let data;for(let at=12;at+8<=bytes.length;){const kind=bytes.toString('ascii',at,at+4),n=bytes.readUInt32LE(at+4);if(kind==='data')data=bytes.subarray(at+8,at+8+n);at+=8+n+(n&1);}assert(data);return data;}
function compare(a,b){assert.equal(a.length,b.length);let max=0,error=0,power=0,index=0;for(let i=0;i<a.length;i++){assert(Number.isFinite(a[i])&&Number.isFinite(b[i]));const d=a[i]-b[i];if(Math.abs(d)>max){max=Math.abs(d);index=i;}error+=d*d;power+=b[i]*b[i];}const snr=error?10*Math.log10(power/error):Infinity;return {maxError:max,maxFrame:Math.floor(index/2),maxChannel:index%2,snrDb:Number.isFinite(snr)?snr:null,pass:max<=1e-5&&(power?snr>=80:error===0)};}
async function pcm(page,frames){const bytes=Buffer.alloc(frames*8);for(let at=0;at<bytes.length;at+=131072){const n=Math.min(131072,bytes.length-at);Buffer.from(await page.eval(`window.readModalReferencePCM(${at},${n})`),'base64').copy(bytes,at);}await page.eval('window.releaseModalReferencePCM()');return bytes;}
function trace(rate,frames,events){return [`note-glass-dsp-v1 ${rate} ${frames}`,...events.map(e=>{const row=[e.frame,e.kind==='on'?(e.pending?'pending:':'on:')+e.instrument:e.kind,e.id];if(e.kind==='on')row.push(e.midi,e.velocity,e.start,e.release,e.brightness,e.volume,e.attack??.016);else if(e.kind==='release')row.push(e.at??'now');else if(e.kind==='bend'||e.kind==='volume')row.push(e.value);return row.join(' ');})].join('\n')+'\n';}
let browser;try{
 browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));await page.waitFor('typeof window.renderModalReference==="function"');await page.eval(`window.prepareModalRust(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 const fixtureDir = join(inputs, 'test-bank');
 writePianoBank(fixtureDir, [60]);
 const fixtureUrl = '/' + relative(root, fixtureDir).split('\\').join('/') + '/';
 if(process.env.NOTE_PIANO_REAL!=='0')for(const rate of rates){
  const bank=[];
  for(const layer of[3,7,11,15]){
   const decoded=await page.eval(`window.decodePianoRecording(${rate},${JSON.stringify(fixtureUrl+'C4v'+layer+'.flac')})`),bytes=await pcm(page,decoded.frames),path=join(inputs,`recording-c4-${rate}-${layer}.f32`);
   writeFileSync(path,bytes,{flag:'wx'});bank.push({root:60,layer,rate:decoded.rate,channels:decoded.channels,path,url:'/'+relative(root,path).split('\\').join('/')});
  }
  for(const instrument of['piano','lofi'])for(const velocity of[.3125,.8])cases.push({name:`r${rate}-${instrument}-recording-${velocity}`,rate,instrument,seconds:1.4,recordingBank:bank,voices:[{id:1,midi:velocity===.8?61.2:60,velocity,start:.010013}],actions:[{frame:Math.floor(rate*.03/128)*128,kind:'bend',id:1,value:1.5},{frame:Math.floor(rate*.1/128)*128,kind:'volume',id:1,value:.4},{frame:Math.floor(rate*.65/128)*128,kind:'release',id:1}]});
 }
 for(const [i,c]of cases.entries()){
  if(process.env.NOTE_PIANO_CASE&&!c.name.includes(process.env.NOTE_PIANO_CASE))continue;
  const bank=(c.recordingBank??writeBank(c.rate,c.bankMode)).map(s=>({...s,root:c.root??s.root})),pianoSamples=bank.map(({path,...s})=>s);const reference=await page.eval(`window.renderModalReference(${JSON.stringify({...c,pianoSamples,pianoKeepStereo:!!process.env.NOTE_PIANO_KEEP_STEREO})})`),expected=await pcm(page,reference.frames);
  const events=reference.events;assert(events.every((e,i)=>i===0||e.frame>=events[i-1].frame));const prefix=String(i).padStart(3,'0'),tracePath=join(out,prefix+'.trace.txt'),nativePath=join(out,prefix+'.native.wav');writeFileSync(tracePath,trace(c.rate,reference.frames,events),{flag:'wx'});
  const args=[tracePath,nativePath,...bank.flatMap(s=>['--sample',s.root,s.layer,s.rate,s.channels,s.path])].map(String),native=spawnSync(binary,args,{encoding:'utf8'});assert.equal(native.status,0,native.stderr);
  const actual=await page.eval(`window.renderModalRust(${JSON.stringify({rate:c.rate,frames:reference.frames,events,pianoSamples})})`),actualPCM=await pcm(page,reference.frames),nativePCM=wav(readFileSync(nativePath));
  writeFileSync(join(out,prefix+'.reference.f32'),expected,{flag:'wx'});writeFileSync(join(out,prefix+'.wasm.f32'),actualPCM,{flag:'wx'});
  const n=compare(floatBytes(nativePCM),floatBytes(expected)),w=compare(floatBytes(actualPCM),floatBytes(expected)),nw=compare(floatBytes(nativePCM),floatBytes(actualPCM));
  const row={name:c.name,config:c,events,referenceStates:reference.states,wasmStates:actual.states,native:n,wasm:w,nativeWasm:nw,memoryStable:actual.memoryStable,pass:n.pass&&w.pass&&nw.maxError<=1e-6&&actual.memoryStable};report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log(`${row.pass?'PASS':'FAIL'} ${c.name}: native=${n.maxError} wasm=${w.maxError} frame=${n.maxFrame} SNR=${n.snrDb}`);
  if(!row.pass&&!process.env.NOTE_PIANO_KEEP_GOING)throw Error('Piano graph comparison failed: '+c.name);
 }
 report.accepted=report.cases.length>0&&report.cases.every(c=>c.pass);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(report.accepted);console.log(`PASS ${report.cases.length} native/WASM/browser Piano/Felt graph cases.`);
}finally{await browser?.close();if(inputs!==out)rmSync(inputs,{recursive:true,force:true});}
