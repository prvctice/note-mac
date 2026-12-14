// The same complete shared renderer on native Rust and WebAssembly. No app/device.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync,rmSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch,serve} from '../lib/browser.mjs';
import {rustTarget} from '../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/render-host-v1');mkdirSync(out,{recursive:false});
const diagnostic=process.argv.includes('--diagnostic');
const focused=process.argv.find(a=>a.startsWith('--case='))?.slice(7);
if(focused&&!diagnostic)throw Error('--case requires --diagnostic');
const native=join(rustTarget,'release/examples/render-probe'),wasm=join(rustTarget,'wasm32-unknown-unknown/release/note_audio_render.wasm'),hash=b=>createHash('sha256').update(b).digest('hex');
const report={kind:'shared-renderer-native-wasm',accepted:false,binaries:{native:hash(readFileSync(native)),wasm:hash(readFileSync(wasm))},scope:'All-nine runtime pulls, queues/acknowledgments, sample credits/returns, clock, metering and full mixer; no website adoption or performance/listening acceptance.',cases:[]};
copyFileSync(wasm,join(out,'current-module.wasm'));let browser,server,success=false;
try{
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp/render-host-browser.html?mute=1'));await page.waitFor('renderHostReady===true');report.module=await page.eval(`prepareRenderHost(${JSON.stringify(server.base+'current-module.wasm')})`);assert.equal(report.module.sha256,report.binaries.wasm);
 for(const rate of [8000,22050,44100,48000,96000,192000])for(const [channels,mask] of [...[1,2,6].map(c=>[c,511]),...Array.from({length:9},(_,i)=>[2,1<<i])]){
  if(focused&&focused!==`${rate}/${channels}/${mask}`)continue;
  const prefix=join(out,'current-native'),run=spawnSync(native,[String(rate),String(channels),prefix,String(mask)],{cwd:root,encoding:'utf8'});assert.equal(run.status,0,run.stderr);
  const row={rate,channels,mask,...await page.eval(`compareRenderHost(${JSON.stringify(server.base+'current-native')},${rate},${channels},${mask})`)};report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');if(!row.pass&&!diagnostic){for(const [index,name]of ["monitor.f32","capture.f32","state.f64"].entries()){const bytes=readFileSync(prefix+"-"+name).length,parts=[];for(let offset=0;offset<bytes;offset+=65536)parts.push(Buffer.from(await page.eval(`readRenderHost(${index},${offset},${Math.min(65536,bytes-offset)})`),"base64"));writeFileSync(join(out,"current-wasm-"+name),Buffer.concat(parts));}}if(!diagnostic)assert(row.pass,JSON.stringify(row.differences));console.log(`${row.pass?'PASS':'DIFF'} ${rate}/${channels}/${mask}: ${row.frames} frames, audio max ${row.differences[1].maxAbsoluteError}, state fields ${row.differences[2].fields}.`);
 }
 assert.equal(report.cases.length,focused?1:72);report.accepted=!focused&&report.cases.every(c=>c.pass);report.focused=focused||null;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');success=report.accepted;if(!report.cases.every(c=>c.pass))process.exitCode=1;
}finally{if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));if(success)for(const f of ['current-module.wasm','current-native-monitor.f32','current-native-capture.f32','current-native-state.f64'])rmSync(join(out,f),{force:true});}
