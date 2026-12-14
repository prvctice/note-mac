import assert from 'node:assert/strict';
import {copyFileSync,mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {rustTarget} from '../../scripts/rust-target.mjs';
import {launch,serve} from '../lib/browser.mjs';
import {SuiteEngine,phraseScript} from './suite-engine.js';
const root=process.cwd(),out=resolve(process.argv[2]||'artifacts/browser-render-worklet-v1');mkdirSync(out);
const liveOnly=process.argv.includes('--live-only');
const liveCount=Number(process.argv.find(v=>v.startsWith('--live-count='))?.slice(13)||1);
const wasm=join(rustTarget,'wasm32-unknown-unknown/release/note_browser_audio.wasm');copyFileSync(wasm,join(out,'current.wasm'));
// --suite=<wasm>: also the desktop engine's build (feature desktop) in a real AudioWorklet (suite-engine-worklet.html).
const suiteWasm=process.argv.find(v=>v.startsWith('--suite='))?.slice(8);if(suiteWasm)copyFileSync(suiteWasm,join(out,'suite.wasm'));
const report={kind:'production-audioworklet-shared-rust-renderer',accepted:false,wasmSha256:createHash('sha256').update(readFileSync(wasm)).digest('hex'),cases:[],buses:[]};
let browser,server;
try{
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});
 // launch() keeps the test Chrome off the macOS keychain itself (tests/lib/chrome-profile.mjs chromeFlags).
 browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/browser-render-worklet.html?mute=1'));await page.waitFor('browserRenderWorkletReady===true');
 for(const rate of liveOnly?[]:[8000,22050,44100,48000,96000,192000])for(const offset of[false,true]){
  const row=await page.eval(`runBrowserRenderWorklet(${JSON.stringify(server.base+'current.wasm')},${rate},${offset})`);report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS '+rate+'/'+offset+': all nine sounds, PCM ownership transfer, suspend/resume, capture and drain');
  const plan=join(out,`replay-${rate}-${offset}.json`),nativePCM=join(out,'current-native.f32');writeFileSync(plan,JSON.stringify(row.replay));
  const native=spawnSync(join(rustTarget,'release/examples/worklet-replay'),[plan,nativePCM],{encoding:'utf8'});assert.equal(native.status,0,native.stderr);
  const actual=Buffer.alloc(row.frames*16);for(let at=0;at<actual.length;at+=65536){const n=Math.min(65536,actual.length-at);Buffer.from(await page.eval(`readBrowserRenderPCM(${at},${n})`),'base64').copy(actual,at);}
  const expected=readFileSync(nativePCM);assert.equal(expected.length,actual.length);row.nativeSha256=createHash('sha256').update(expected).digest('hex');row.workletSha256=createHash('sha256').update(actual).digest('hex');row.nativeWorkletByteIdentical=actual.equals(expected);
  if(!row.nativeWorkletByteIdentical)writeFileSync(join(out,'current-worklet.f32'),actual);
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(row.nativeWorkletByteIdentical,'Native/actual AudioWorklet PCM differs');
 }
 for(const rate of liveOnly?[]:[8000,48000])for(const monitoring of[false,true]){
  report.buses.push(await page.eval(`runBrowserRenderBuses(${JSON.stringify(server.base+'current.wasm')},${rate},${monitoring})`));
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS buses '+rate+'/'+monitoring);
 }
 report.liveCases=[];
 for(let i=0;i<liveCount;i++){
  report.live=await page.eval(`runBrowserRenderLive(${JSON.stringify(server.base+'current.wasm')})`);report.liveCases.push(report.live);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS live context '+i+': late graph creation and repeated suspend/resume; virtual sink only');
 }
 if(!liveOnly){report.refusals=await page.eval(`runBrowserRenderRefusals(${JSON.stringify(server.base+'current.wasm')})`);console.log('PASS control refusal: accepted prefix and transferred PCM returned for retry');}
 if(suiteWasm){
  // Each stock instrument's phrase through the processor in an OfflineAudioContext, against the same build in Node.
  await page.goto(page.url('tests/dsp/suite-engine-worklet.html?mute=1'));await page.waitFor('suiteEngineReady===true');
  report.suite={startup:await page.eval(`suiteEngineLoad(${JSON.stringify(server.base+'suite.wasm')})`),cases:[]};
  const {instance}=await WebAssembly.instantiate(readFileSync(suiteWasm),{});
  for(let instrument=0;instrument<10;instrument++){
   const row=await page.eval(`suiteEngineRender(${instrument})`);
   const script=phraseScript(48000),engine=new SuiteEngine(instance,48000,0x5eed);engine.install();engine.script(script.events,engine.bind(instrument));
   // Node steps one 128-frame render quantum at a time, as the processor does (events apply at step boundaries).
   const node=new Float32Array(script.frames*2);for(let at=0;at<node.length;at+=256){const b=engine.step(128);node.set(b.subarray(0,Math.min(b.length,node.length-at)),at);}engine.free();
   const expected=Buffer.from(node.buffer),actual=Buffer.alloc(expected.length);
   for(let at=0;at<actual.length;at+=65536){const n=Math.min(65536,actual.length-at);Buffer.from(await page.eval(`suiteEngineRead(${at},${n})`),'base64').copy(actual,at);}
   let peak=0;for(const v of node)peak=Math.max(peak,Math.abs(v));
   row.workletNodeByteIdentical=actual.equals(expected);row.peak=peak;
   if(!row.workletNodeByteIdentical){const a=new Float32Array(actual.buffer,actual.byteOffset,actual.length/4);let first=-1,max=0;for(let i=0;i<a.length;i++){const d=Math.abs(a[i]-node[i]);if(d>0&&first<0)first=i;max=Math.max(max,d);}
    let lag=null;for(let k=-1024;k<=1024&&lag===null;k+=2){let ok=true;for(let i=Math.max(0,-k)+20000;i<20400;i++)if(a[i+k]!==node[i]){ok=false;break;}if(ok)lag=k/2;}
    Object.assign(row,{firstDifferingFrame:first<0?null:first>>1,maxDifference:max,lagFrames:lag});}report.suite.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
   assert(peak>1e-3,row.id+' is silent');assert(row.workletNodeByteIdentical,row.id+': AudioWorklet PCM differs from Node');
   console.log('PASS suite engine '+row.id+': AudioWorklet PCM byte-identical to Node');
  }
  console.log('suite engine start-up in Chrome: '+JSON.stringify(report.suite.startup));
 }
 assert.equal(report.cases.length,liveOnly?0:12);assert.equal(report.buses.length,liveOnly?0:4);report.accepted=!liveOnly;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
}catch(error){report.error=error.message;if(browser)report.liveDiagnostic=await browser.page.eval('window.browserRenderLiveDiagnostic||null').catch(()=>null);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');throw error;}
finally{if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));}
