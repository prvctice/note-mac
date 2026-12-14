import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {createHash} from 'node:crypto';
import {rustTarget} from '../../scripts/rust-target.mjs';
import {launch,serve} from '../lib/browser.mjs';
const root=process.cwd(),out=resolve(process.argv[2]||'artifacts/audio-session-browser-v1');mkdirSync(out,{recursive:true});
const hash=p=>createHash('sha256').update(readFileSync(p)).digest('hex');
for(const [crate,name]of[['note_audio_control','control'],['note_browser_audio','audio']])copyFileSync(join(rustTarget,`wasm32-unknown-unknown/release/${crate}.wasm`),join(out,name+'.wasm'));
const report={kind:'shared-rust-session-timers-outbox-actual-worklet',accepted:false,scope:'Isolated ordinary-thread browser session service, confirmed/uncertain receipt ownership, actual Worklet partial acceptance and wall cleanup. Prepared samples and one Organ key; cache/worker/key services, application selection and recording/export readiness remain separate.',binaries:{control:hash(join(out,'control.wasm')),audio:hash(join(out,'audio.wasm'))},cases:[]};
let browser,server;
try{
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/audio-session-browser.html?mute=1'));await page.waitFor('audioSessionBrowserReady===true');
 await page.eval(`prepareAudioSession(${JSON.stringify(server.base+'control.wasm')},${JSON.stringify(server.base+'audio.wasm')})`);
 for(const [name,fn]of[['receipts','runAudioSessionReceipts()'],['local-full','runAudioSessionLocalFull()'],['lost-receipt','runAudioSessionLostReceipt()'],['pressure','runAudioSessionPressure()'],['live-44100','runAudioSessionLive(44100)'],['live-48000','runAudioSessionLive(48000)']]){
  const result=await page.eval(fn);report.cases.push({name,...result});writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log('PASS '+name);
 }
 assert.equal(report.cases.length,6);report.accepted=true;
}catch(error){report.error=error.message;throw error;}
finally{writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));}
