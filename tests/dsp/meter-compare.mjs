// Isolated original analyser/native/WASM comparison; never starts the app.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync,rmSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch,serve} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/meter-native-v1');mkdirSync(out,{recursive:false});
const hash=b=>createHash('sha256').update(b).digest('hex'),native=join(dspTarget,'release/examples/meter-render'),wasm=join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const paths={config:join(out,'current-config.json'),input:join(out,'current-input.f32'),native:join(out,'current-native.json'),wasm:join(out,'current-module.wasm')};copyFileSync(wasm,paths.wasm);
const report={kind:'analyser-meter-native-wasm-original-browser',accepted:false,window:2048,thresholdDb:1e-10,binaries:{native:hash(readFileSync(native)),wasm:hash(readFileSync(wasm))},frozenMeterSha256:hash(readFileSync(join(root,'tests/reference/analyser-meter.mjs'))),cases:[]};let browser,server,success=false;
try{
 server=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp/meter-browser.html?mute=1'));await page.waitFor('meterReady===true');report.wasm=await page.eval(`prepareMeter(${JSON.stringify(server.base+'current-module.wasm')})`);assert.equal(report.wasm.sha256,report.binaries.wasm);
 for(const rate of [8000,22050,44100,48000,96000,192000])for(const channel of ['track0','master'])for(const kind of ['silence','constant','antiphase','noise','sine','expiry','late-enable']){
  const enable=kind==='late-enable'?2048:0,frames=enable+4736,input=new Float32Array(frames*2);let seed=123456789;
  const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296-.5;};
  for(let i=0;i<frames;i++){
   let l=0,r=0;
   if(kind==='constant'){l=.5;r=.25;}
   if(kind==='antiphase'){l=Math.fround(Math.sin(i*440/rate*2*Math.PI));r=-l;}
   if(kind==='noise'||kind==='late-enable'){l=random();r=random();}
   if(kind==='sine'){l=Math.sin(i*261.6256/rate*2*Math.PI)*.7;r=Math.cos(i*329.6276/rate*2*Math.PI)*.3;}
   if(kind==='expiry'&&i===16){l=1;r=.5;}
   input[i*2]=l;input[i*2+1]=r;
  }
  const config={rate,channel,enable,snapshots:[enable,enable+128,enable+256,enable+2048,enable+2176,enable+4096]};writeFileSync(paths.config,JSON.stringify(config));writeFileSync(paths.input,new Uint8Array(input.buffer));
  const run=spawnSync(native,[paths.config,paths.input,paths.native],{cwd:root,encoding:'utf8'});assert.equal(run.status,0,run.stderr);
  const result=await page.eval(`compareMeter(${JSON.stringify(server.base+'current-config.json')},${JSON.stringify(server.base+'current-input.f32')},${JSON.stringify(server.base+'current-native.json')})`);
  const row={name:`${kind}-${channel}-${rate}`,config,inputSha256:hash(new Uint8Array(input.buffer)),...result};report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(row.pass,row.name);console.log(`PASS ${row.name}: ${row.maxError} dB`);
 }
 assert.equal(report.cases.length,84);report.accepted=true;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');success=true;console.log('PASS 84 original analyser/native/WASM meter cases; exact native/WASM readings, aligned windows, stable memory, no retained handles.');
}finally{if(browser)await browser.close();if(server)await new Promise(r=>server.server.close(r));if(success)for(const p of Object.values(paths))rmSync(p,{force:true});}
