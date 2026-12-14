import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync,unlinkSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {rustTarget} from '../../scripts/rust-target.mjs';
import {launch,serve} from '../lib/browser.mjs';
import {writePianoBank} from '../fixtures/piano-bank.mjs';
const root=process.cwd(),out=resolve(process.argv[2]||'artifacts/audio-services-v1');mkdirSync(out,{recursive:true});
const hash=b=>createHash('sha256').update(b).digest('hex');
for(const [crate,name]of[['note_audio_control','control'],['note_browser_audio','audio'],['note_audio_assets','assets']])copyFileSync(join(rustTarget,`wasm32-unknown-unknown/release/${crate}.wasm`),join(out,name+'.wasm'));
const report={kind:'rust-organ-services-reserved-flac-worker-preparation',accepted:false,scope:'Rust Organ key service and actual four-worker FLAC decode/resampling with pre-reserved renderer tokens, publication refusal/retry, normal/cancel/failure close and prepared Piano/Felt voices. Shared cache/pending policy application connection and first-gesture/full media acceptance remain work.',binaries:Object.fromEntries(['control','audio','assets'].map(n=>[n,hash(readFileSync(join(out,n+'.wasm')))])),thresholds:{nativeWasmMaxError:1e-6,nativeRateByteExact:true},organ:null,reservationScope:null,preparations:[]};
let browser,server;
try{
 const bank = join(out, 'test-bank');
 writePianoBank(bank, [60]);
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/audio-session-browser.html?mute=1'));await page.waitFor('audioSessionBrowserReady===true');
 await page.eval(`prepareAudioSession(${JSON.stringify(server.base+'control.wasm')},${JSON.stringify(server.base+'audio.wasm')})`);await page.eval(`prepareSampleService(${JSON.stringify(server.base+'assets.wasm')})`);
 report.organ=await page.eval('runAudioSessionOrgan()');writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS Organ: destination legato, scheduled releases and actual retirement');
 report.reservationScope=await page.eval('runSampleReservationScope()');console.log('PASS reservation scope and actual publication reply lost before disposal');
 for(const rate of[44100,48000,96000]){
  const result=await page.eval(`runReservedSampleWorkers(${rate},${JSON.stringify(server.base + 'test-bank/')})`);report.preparations.push(result);
  for(const [index,pcm]of result.workerPCM.entries()){
   const file=join(out,'current-native.f32'),input=join(bank,`C4v${pcm.layer}.flac`);
   const native=spawnSync(join(rustTarget,'release/examples/decode-piano'),[String(rate),input,file],{encoding:'utf8'});assert.equal(native.status,0,native.stderr);
   const expected=readFileSync(file),actual=Buffer.alloc(pcm.frames*pcm.channels*4);
   for(let at=0;at<actual.length;at+=65536){const n=Math.min(65536,actual.length-at);Buffer.from(await page.eval(`readSampleServicePCM(${index},${at},${n})`),'base64').copy(actual,at);}
   assert.equal(hash(actual),pcm.sha256);assert.equal(actual.length,expected.length);let maxError=0;
   for(let i=0;i<actual.length;i+=4)maxError=Math.max(maxError,Math.abs(actual.readFloatLE(i)-expected.readFloatLE(i)));
   pcm.nativeSha256=hash(expected);pcm.maxError=maxError;pcm.byteExact=actual.equals(expected);
   if(!(maxError<=1e-6&&(rate!==48000||pcm.byteExact))){writeFileSync(join(out,'failed-worker.f32'),actual);throw Error('Worker PCM differs from native decoding');}
   unlinkSync(file);
  }
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS '+rate+': four reserved worker preparations, Piano/Felt, failures/cancel/close and native PCM');
 }
 report.accepted=true;
}catch(error){report.error=error.message;throw error;}
finally{writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));}
