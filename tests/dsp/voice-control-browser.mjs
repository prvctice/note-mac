import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync,unlinkSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {isDeepStrictEqual} from 'node:util';
import {rustTarget} from '../../scripts/rust-target.mjs';
import {launch,serve} from '../lib/browser.mjs';
const root=process.cwd(),out=resolve(process.argv[2]||'artifacts/voice-control-browser-v1');mkdirSync(out,{recursive:true});
const hash=b=>createHash('sha256').update(b).digest('hex');
const control=join(rustTarget,'wasm32-unknown-unknown/release/note_audio_control.wasm'),audio=join(rustTarget,'wasm32-unknown-unknown/release/note_browser_audio.wasm');
copyFileSync(control,join(out,'control.wasm'));copyFileSync(audio,join(out,'audio.wasm'));
const report={kind:'shared-voice-controller-native-wasm-actual-worklet',accepted:false,scope:'All-nine controller and prepared graph; frozen audio clock during host effects, manual cleanup, no app activation or platform-timer/first-gesture acceptance',binaries:{controlWasm:hash(readFileSync(control)),audioWasm:hash(readFileSync(audio)),nativeControl:hash(readFileSync(join(rustTarget,'release/examples/voice-control-replay'))),nativeRender:hash(readFileSync(join(rustTarget,'release/examples/worklet-replay')))},cases:[]};
const rates=(process.env.NOTE_VOICE_CONTROL_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);let browser,server;
const mask=Number(process.env.NOTE_VOICE_CONTROL_MASK||511);assert(Number.isInteger(mask)&&mask>0&&mask<=511);
try{
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/voice-control-browser.html?mute=1'));await page.waitFor('voiceControlBrowserReady===true');
 for(const rate of rates)for(const offset of[false,true]){
  const row=await page.eval(`runVoiceControlBrowser(${JSON.stringify(server.base+'control.wasm')},${JSON.stringify(server.base+'audio.wasm')},${rate},${offset},${mask})`);report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
  const prefix=`${rate}-${offset}`,program=join(out,prefix+'-program.json'),expected=join(out,prefix+'-native-control.json');writeFileSync(program,JSON.stringify(row.program));
  const nativeControl=spawnSync(join(rustTarget,'release/examples/voice-control-replay'),[program,expected],{encoding:'utf8'});assert.equal(nativeControl.status,0,nativeControl.stderr);
  const nativeCalls=JSON.parse(readFileSync(expected)),browserCalls=row.program.calls.map(c=>({steps:c.steps,state:c.state}));
  row.nativeWasmControlExact=isDeepStrictEqual(nativeCalls,browserCalls);
  if(!row.nativeWasmControlExact)writeFileSync(join(out,prefix+'-browser-control.json'),JSON.stringify(browserCalls));
  assert.deepEqual(nativeCalls,browserCalls,'Native/WASM control effects or state differ');
  const plan=join(out,prefix+'-render-plan.json'),nativePCM=join(out,'current-native.f32');writeFileSync(plan,JSON.stringify(row.replay));
  const nativeRender=spawnSync(join(rustTarget,'release/examples/worklet-replay'),[plan,nativePCM],{encoding:'utf8'});assert.equal(nativeRender.status,0,nativeRender.stderr);
  const actual=Buffer.alloc(row.replay.frames*16);for(let at=0;at<actual.length;at+=65536){const n=Math.min(65536,actual.length-at);Buffer.from(await page.eval(`readVoiceControlPCM(${at},${n})`),'base64').copy(actual,at);}
  const reference=readFileSync(nativePCM);row.nativePcmSha256=hash(reference);row.workletPcmSha256=hash(actual);row.nativeWorkletPcmExact=actual.equals(reference);
  if(!row.nativeWorkletPcmExact)writeFileSync(join(out,'current-worklet.f32'),actual);
  writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(row.nativeWorkletPcmExact,'Native/actual Worklet PCM differs');unlinkSync(nativePCM);
  console.log('PASS '+rate+'/'+offset+': all-nine native/WASM controller effects/state and four-channel actual Worklet PCM exact');
 }
 report.focused=mask!==511||JSON.stringify([...new Set(rates)].sort((a,b)=>a-b))!==JSON.stringify([8000,22050,44100,48000,96000,192000]);
 report.accepted=!report.focused&&report.cases.length===12;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
}catch(error){report.error=error.message;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');throw error;}
finally{if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));}
