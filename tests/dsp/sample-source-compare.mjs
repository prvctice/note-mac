// Native and actual WASM sample playback against Web Audio BufferSource.
// No fitting, alignment or level normalization; unchanged 1e-5 / 80 dB gates.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,mkdtempSync,rmSync}from'node:fs';
import {spawnSync}from'node:child_process';
import {createHash}from'node:crypto';
import {fileURLToPath}from'node:url';
import {join,resolve,relative}from'node:path';
import {launch}from'../lib/browser.mjs';
import {writePianoBank} from '../fixtures/piano-bank.mjs';
import {dspTarget}from'../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/sample-source-v1');
mkdirSync(out,{recursive:false});
mkdirSync(join(root,'artifacts'),{recursive:true});
const inputDirectory=relative(root,out).startsWith('..')?mkdtempSync(join(root,'artifacts/sample-source-input-')):out;
const binary=join(dspTarget,'release/examples/sample-source-render'),wasm=join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const hash=b=>createHash('sha256').update(b).digest('hex');
const report={kind:'sample-source-comparison',accepted:false,thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6},sources:{native:hash(readFileSync(binary)),wasm:hash(readFileSync(wasm))},cases:[],scope:'Prepared immutable PCM source only; no complete Piano/Felt voice, decoder/resampler, asset cache or application backend activation claim.'};
function floats(bytes){assert.equal(bytes.length%4,0);const a=new Float32Array(bytes.length/4);for(let i=0;i<a.length;i++)a[i]=bytes.readFloatLE(i*4);return a;}
function comparison(a,b){assert.equal(a.length,b.length);let max=0,error=0,power=0,at=0;for(let i=0;i<a.length;i++){assert(Number.isFinite(a[i])&&Number.isFinite(b[i]));const d=a[i]-b[i];if(Math.abs(d)>max){max=Math.abs(d);at=i;}error+=d*d;power+=b[i]*b[i];}const snr=error?10*Math.log10(power/error):Infinity;return {maxError:max,maxFrame:Math.floor(at/2),snrDb:Number.isFinite(snr)?snr:null,pass:max<=1e-5&&(power?snr>=80:error===0)};}
function bank(channels){const bytes=Buffer.alloc(4097*channels*4);let seed=421;for(let i=0;i<4097;i++)for(let c=0;c<channels;c++){seed=(Math.imul(seed,1664525)+1013904223)|0;const value=(seed/2147483648)*.08+Math.sin(i*(c?.037:.071))*.3;bytes.writeFloatLE(value,(i*channels+c)*4);}return bytes;}
const inputs=new Map();for(const channels of[1,2]){const file=join(inputDirectory,`input-${channels}.f32`);writeFileSync(file,bank(channels),{flag:'wx'});inputs.set(channels,file);}
const cases=[];const rates=(process.env.NOTE_SAMPLE_RATES||'44100,48000').split(',').map(Number);
for(const rate of rates){
 for(const channels of[1,2])for(const playbackRate of[.5,2**(-1/12),1,2**(1/12),2])for(const offset of[0,.004])cases.push({name:`r${rate}-c${channels}-p${playbackRate}-o${offset}`,rate,channels,playbackRate,offset,start:.010013,callFrame:0,bufferRate:rate,frames:16384,actions:[]});
 for(const [name,changes]of[
  ['bend',[{frame:128,kind:'detune',value:150,tau:.025},{frame:384,kind:'detune',value:-100,tau:.025},{frame:768,kind:'detune',value:0,tau:.025}]],
  ['future-bend',[{frame:0,kind:'detune',value:200,tau:.025},{frame:256,kind:'detune',value:-200,tau:.025}]],
  ['partial-quantum-bend',[{frame:51,kind:'detune',value:150,tau:.025},{frame:317,kind:'detune',value:-100,tau:.025},{frame:733,kind:'detune',value:0,tau:.025},{frame:1501,kind:'detune',value:200,tau:.025}]],
  ['same-frame-bend',[{frame:0,kind:'detune',value:200,tau:.025},{frame:0,kind:'detune',value:-100,tau:.025},{frame:256,kind:'detune',value:150,tau:.025},{frame:256,kind:'detune',value:0,tau:.025}]],
  ['stop',[{frame:512,kind:'stop',at:768/rate}]],
  ['stop-extension',[{frame:0,kind:'stop',at:768/rate},{frame:256,kind:'stop',at:2048/rate}]],
  ['stopped-no-revive',[{frame:0,kind:'stop',at:768/rate},{frame:1024,kind:'stop',at:8192/rate}]],
  ['stop-before-onset',[{frame:0,kind:'stop',at:128/rate}]],
 ])cases.push({name:`r${rate}-${name}`,rate,channels:2,playbackRate:2**(1/12),offset:.004,start:.010013,callFrame:0,bufferRate:rate,frames:16384,actions:changes});
 cases.push({name:`r${rate}-frozen-rate`,rate,channels:1,playbackRate:0,offset:.004,start:.010013,callFrame:0,bufferRate:rate,frames:16384,actions:[{frame:4096,kind:'stop',at:8192/rate}]});
 cases.push({name:`r${rate}-past-end-offset`,rate,channels:2,playbackRate:1,offset:3,start:.010013,callFrame:0,bufferRate:rate,frames:16384,actions:[]});
 cases.push({name:`r${rate}-late-construction`,rate,channels:2,playbackRate:1,offset:.004,start:4096/rate+.010013,callFrame:4096,bufferRate:rate,frames:16384,actions:[{frame:4096,kind:'detune',value:150,tau:.025}]});
 cases.push({name:`r${rate}-rate-conversion`,rate,channels:2,playbackRate:1,offset:.004,start:.010013,callFrame:0,bufferRate:48000,frames:16384,actions:[]});
}
let browser;
try{
 browser=await launch({root});
 await browser.page.goto(browser.page.url('tests/dsp/sample-source-browser.html?mute=1'));await browser.page.waitFor('window.sourceReady===true');
 report.browser=await browser.page.eval(`window.prepareSource(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 assert.equal(report.browser.version,1);assert.equal(report.browser.live,0);
 const fixtureDir=join(inputDirectory,'test-bank');
 writePianoBank(fixtureDir,[60]);
 const fixtureUrl='/'+relative(root,join(fixtureDir,'C4v7.flac')).split('\\').join('/');
 if(process.env.NOTE_SAMPLE_REAL!=='0')for(const rate of rates){const decoded=await browser.page.eval(`window.decodeSourceRecording(${rate},${JSON.stringify(fixtureUrl)})`);const file=join(inputDirectory,`piano-c4v7-${rate}.f32`);const bytes=Buffer.alloc(decoded.bytes);for(let at=0;at<bytes.length;at+=131072){const count=Math.min(131072,bytes.length-at);const chunk=await browser.page.eval(`window.readSourceRecording(${at},${count})`);Buffer.from(chunk,'base64').copy(bytes,at);}await browser.page.eval('window.releaseSourceRecording()');writeFileSync(file,bytes,{flag:'wx'});for(const playbackRate of[1,2**(1/12)])cases.push({name:`r${rate}-recording-${playbackRate}`,rate,channels:decoded.channels,playbackRate,offset:.004,start:.010013,callFrame:0,bufferRate:decoded.rate,frames:32768,inputFile:file,actions:[{frame:4096,kind:'detune',value:150,tau:.025},{frame:8192,kind:'stop',at:12288/rate}]});}
 for(const [index,c]of cases.entries()){
  if(process.env.NOTE_SAMPLE_CASE&&!c.name.includes(process.env.NOTE_SAMPLE_CASE))continue;
  const inputFile=c.inputFile||inputs.get(c.channels),config={...c,input:'/'+relative(root,inputFile).split('\\').join('/')};delete config.inputFile;
  const expected=await browser.page.eval(`window.renderSourceReference(${JSON.stringify(config)})`);config.actions=expected.actions;
  const actual=await browser.page.eval(`window.renderSourceRust(${JSON.stringify(config)})`);
  const name=String(index).padStart(3,'0'),trace=join(out,name+'.trace.txt'),nativeOut=join(out,name+'.native.f32');
  writeFileSync(trace,config.actions.map(a=>[a.frame,a.kind,a.kind==='stop'?a.at:a.value,...(a.kind==='detune'?[a.tau]:[])].join(' ')).join('\n')+'\n',{flag:'wx'});
  const result=spawnSync(binary,[c.rate,c.bufferRate,c.channels,c.callFrame,c.start,c.offset,c.playbackRate,c.frames,inputFile,trace,nativeOut].map(String),{encoding:'utf8'});assert.equal(result.status,0,result.stderr);
  const refBytes=Buffer.from(expected.pcm,'base64'),wasmBytes=Buffer.from(actual.pcm,'base64'),nativeBytes=readFileSync(nativeOut);
  writeFileSync(join(out,name+'.reference.f32'),refBytes,{flag:'wx'});writeFileSync(join(out,name+'.wasm.f32'),wasmBytes,{flag:'wx'});
  const reference=floats(refBytes),native=floats(nativeBytes),wasmPcm=floats(wasmBytes);
  const n=comparison(native,reference),w=comparison(wasmPcm,reference),nw=comparison(native,wasmPcm);
  const row={name:c.name,config,native:n,wasm:w,nativeWasm:nw,endedFrame:actual.endedFrame,memoryStable:actual.memoryStable,nativeResult:result.stdout.trim(),referenceEnded:expected.ended,pass:n.pass&&w.pass&&nw.maxError<=1e-6};report.cases.push(row);
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
  console.log(`${row.pass?'PASS':'FAIL'} ${row.name}: native=${n.maxError} wasm=${w.maxError} frame=${n.maxFrame} SNR=${n.snrDb}`);
  if(!row.pass&&!process.env.NOTE_SAMPLE_KEEP_GOING)throw Error('Sample source comparison failed: '+row.name);
 }
 report.accepted=report.cases.every(c=>c.pass);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(report.accepted);console.log(`PASS ${report.cases.length} native/WASM/browser sample-source cases.`);
}finally{await browser?.close();if(inputDirectory!==out)rmSync(inputDirectory,{recursive:true,force:true});}
