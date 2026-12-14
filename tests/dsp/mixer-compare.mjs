// Full post-voice graph against the sealed original Web Audio builder. Input
// and native PCM use an isolated localhost file endpoint; no large CDP uploads.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,rmSync,copyFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch,serve} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
import {mixerShape} from '../reference/graph-mixer-shape.mjs';
const root=resolve(fileURLToPath(new URL('../../',import.meta.url))),out=resolve(process.argv[2]||'artifacts/mixer-native-v1');mkdirSync(out,{recursive:false});
const native=process.env.NOTE_MIXER_NATIVE||join(dspTarget,'release/examples/mixer-render'),hash=b=>createHash('sha256').update(b).digest('hex');
const wasm=process.env.NOTE_MIXER_WASM||join(dspTarget,'wasm32-unknown-unknown/release/note_dsp.wasm');
const rates=(process.env.NOTE_MIXER_RATES||'8000,22050,44100,48000,96000,192000').split(',').map(Number);
const names=[...Array.from({length:9},(_,i)=>'instrument-'+i),'shared-instrument','mixed-instruments','all-instruments','four-tracks','extreme-strips','live-strips','late-instance','volume-mute','muted-record','reverb-sweep','external-click','backing-bypass','room-tail'];
const report={kind:'full-mixer-native-wasm-web-audio',accepted:false,scope:'Post-voice track/instrument/room/master/record-monitor graph with canonical instrument profiles; no app activation or performance/listening acceptance.',thresholds:{maxAbsoluteErrorByTap:[1e-4,1e-4,1e-4],strictDiagnosticByTap:[1e-5,1e-5],isolatedMasterError:1e-7,upstreamError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6,taps:['preMaster','monitor','masterStrip']},binaries:{native:hash(readFileSync(native)),wasm:hash(readFileSync(wasm))},frozenBuilderSha256:hash(readFileSync(join(root,'tests/reference/audio-graph.mjs'))),cases:[]};
function fixture(name,rate){
 const trackCount=name==='four-tracks'?4:2,shape=mixerShape(trackCount),initial=shape.normalize({}),slots=[],actions=[],at=seconds=>Math.ceil(rate*seconds/128)*128;
 let reverb=.35,volume=.85,muted=false,external=false,click=false;
 const add=(destination,instrument,first=0,amplitude=.12)=>{const slot=slots.length;slots.push({destination,instrument,first,amplitude});actions.push({frame:first,kind:'activate',slot});};
 const strip=(seconds,index,field,settingValue)=>actions.push({frame:at(seconds),kind:'strip',strip:index,field,value:field===0?shape.gain(settingValue):settingValue,settingValue,tau:shape.RAMP});
 const control=(seconds,kind,value)=>actions.push({frame:at(seconds),kind,value});
 if(name.startsWith('instrument-'))add(0,Number(name.split('-')[1]));
 if(name==='shared-instrument'){add(0,0);add(1,0,0,.09);add(2,0,0,.07);initial.track0.pan=-.3;initial.track1.pan=.4;}
 if(name==='mixed-instruments'){add(0,0);add(1,5,0,.1);add(2,7,0,.07);add(0,6,0,.06);initial.track1.level=-3;external=true;}
 if(name==='all-instruments')for(let code=0;code<9;code++)add(code%3,code,0,.055);
 if(name==='four-tracks'){add(0,0);add(3,5,0,.1);add(4,0,0,.07);add(2,8,0,.08);initial.track3.pan=.5;strip(.2,3,0,-12);strip(.3,4,2,6);}
 if(name==='extreme-strips'){add(0,1,0,.035);add(1,5,0,.035);initial.track0={level:6,pan:-.6,low:12,mid:-12,high:12};initial.track1={level:-18,pan:.9,low:-12,mid:12,high:-12};initial.master={level:6,low:12,mid:-12,high:12};}
 if(name==='live-strips'){add(0,0);add(1,0,0,.09);for(const [time,values]of[[.1,[-20,-1,12,9,-6]],[.2,[6,1,-12,-9,12]],[.4,[-60,0,0,0,0]]])values.forEach((v,field)=>strip(time,0,field,v));for(const [field,v]of[[0,-6],[2,6],[3,-3],[4,6]])strip(.3,2,field,v);}
 if(name==='late-instance'){add(0,0);add(0,7,at(.18),.11);strip(.12,0,0,-24);strip(.12,0,2,9);strip(.12,0,3,-6);}
 if(name==='volume-mute'){add(0,2);click=true;control(.1,'volume',.2);control(.2,'mute',true);control(.3,'volume',.6);control(.4,'mute',false);control(.5,'volume',0);control(.6,'volume',.9);}
 if(name==='muted-record'){add(0,7);muted=true;click=true;}
 if(name==='reverb-sweep'){add(0,1);add(1,2,0,.08);reverb=0;control(.1,'reverb',1);control(.3,'reverb',.2);control(.5,'reverb',.7);}
 if(name==='external-click'){external=true;click=true;initial.master.level=-60;}
 if(name==='backing-bypass'){add(0,6,0,.7);add(2,6,0,.1);initial.track0.level=-60;}
 if(name==='room-tail')add(0,7,0,.15);
 actions.sort((a,b)=>a.frame-b.frame);
 const frames=Math.ceil(rate*(name==='room-tail'?3:.8)/128)*128+37,stride=slots.length*2+4,data=new Float32Array(frames*stride);let seed=127;
 for(let frame=0;frame<frames;frame++){
  const time=frame/rate;for(let slot=0;slot<slots.length;slot++){
   const source=slots[slot];if(frame<source.first||time>(name==='room-tail'?.05:.66))continue;
   seed=(Math.imul(seed,1664525)+1013904223)|0;const n=(seed>>>0)/2147483648-1,t=(frame-source.first)/rate;
   data[frame*stride+slot*2]=source.amplitude*(Math.sin(2*Math.PI*(131+slot*23)*t)+.35*Math.sin(2*Math.PI*521*t)+.1*n);
   data[frame*stride+slot*2+1]=source.amplitude*(.6*Math.cos(2*Math.PI*(197+slot*31)*t)-.2*n);
  }
  if(external&&time<.65){data[frame*stride+slots.length*2]=.14*Math.sin(2*Math.PI*113*time);data[frame*stride+slots.length*2+1]=-.09*Math.cos(2*Math.PI*419*time);}
  if(click){const t=time%0.1;if(t<.008){const value=.2*Math.sin(2*Math.PI*1300*t)*Math.exp(-t*600);data[frame*stride+slots.length*2+2]=value;data[frame*stride+slots.length*2+3]=value;}}
 }
 const normalized=shape.normalize(initial),params=s=>[shape.gain(s.level),s.pan??0,s.low,s.mid,s.high];
 const settings={instrument:'rhodes',reverb,volume,mixer:normalized,rotary:'slow',organChorus:'off',organRegistration:'original',attackMs:16,releaseMs:700,brightness:8500};
 return {input:Buffer.from(data.buffer),config:{rate,bands:[shape.bands.low.frequency,shape.bands.mid.frequency,shape.bands.mid.Q,shape.bands.high.frequency],parameters:Array.from({length:trackCount},(_,i)=>params(normalized['track'+i])),master:params(normalized.master),reverb,volume,muted,settings,slots,actions}};
}
const paths={config:join(out,'current-config.json'),input:join(out,'current-input.f32'),native:join(out,'current-native.f32')},modulePath=join(out,'current-module.wasm');copyFileSync(wasm,modulePath);assert.equal(hash(readFileSync(modulePath)),report.binaries.wasm);let browser,dataServer,failed=0,success=false;
try{
 dataServer=await serve(out,0,{headers:{'Access-Control-Allow-Origin':'*'}});browser=await launch({root});const page=browser.page;await page.goto(page.url('tests/dsp/mixer-browser.html?mute=1'));await page.waitFor('mixerReady===true');
 report.wasm=await page.eval(`prepareMixerRust(${JSON.stringify(dataServer.base+'current-module.wasm')})`);assert.equal(report.wasm.sha256,report.binaries.wasm);
 for(const rate of rates)for(const signal of names){const name=`${signal}-${rate}`;if(process.env.NOTE_MIXER_CASE&&!name.includes(process.env.NOTE_MIXER_CASE))continue;
  const {config,input}=fixture(signal,rate);writeFileSync(paths.config,JSON.stringify(config));writeFileSync(paths.input,input);
  const run=spawnSync(native,[paths.config,paths.input,paths.native],{encoding:'utf8'});assert.equal(run.status,0,run.stderr||run.error?.message);const frames=input.length/((config.slots.length*2+4)*4);assert.equal(run.stdout,`frames=${frames} outputs=6\n`);
  const result=await page.eval(`compareMixerNative(${JSON.stringify(dataServer.base+'current-config.json')},${JSON.stringify(dataServer.base+'current-input.f32')},${JSON.stringify(dataServer.base+'current-native.f32')})`);assert.equal(result.frames,frames);assert.equal(result.hashes.input,hash(input));assert.equal(result.hashes.native,hash(readFileSync(paths.native)));
  const rust=await page.eval('compareMixerRust()'),again=await page.eval('compareMixerRust([2048])');assert.equal(again.hashes.wasm,rust.hashes.wasm,'Mixer output must ignore caller chunk boundaries');assert.equal(rust.hashes.wasm,result.hashes.native,'Native and WASM mixer output must be byte identical');
  const row={name,rate,signal,frames,slots:config.slots,actions:config.actions,initial:{tracks:config.parameters,master:config.master,reverb:config.reverb,volume:config.volume,muted:config.muted},...result,wasm:rust.taps,nativeWasm:rust.nativeWasm,memoryBytes:rust.memoryBytes,memoryStable:rust.memoryStable,chunkInvariant:true,hashes:{...result.hashes,wasm:rust.hashes.wasm},pass:result.pass&&rust.pass};report.cases.push(row);
  if(process.env.NOTE_MIXER_DIAGNOSE_MASTER||(rate===192000&&['four-tracks','live-strips'].includes(signal))){const file=join(out,'diagnostic-flat-config.json'),output=join(out,'diagnostic-flat-native.f32'),flat={...config,master:[1,0,0,0,0],actions:config.actions.filter(a=>!(a.kind==='strip'&&a.strip===config.parameters.length))};writeFileSync(file,JSON.stringify(flat));const run=spawnSync(native,[file,paths.input,output],{encoding:'utf8'});assert.equal(run.status,0,run.stderr);row.masterDiagnosis=await page.eval(`diagnoseMixerMaster(${JSON.stringify(dataServer.base+'diagnostic-flat-native.f32')})`);const d=row.masterDiagnosis;row.pass&&=d.tracePreservesOutput&&d.upstreamInputDifference.pass&&d.isolatedStripOnExactReferenceInput.pass&&d.reconstructedNativeMaster.pass;}
  if(process.env.NOTE_MIXER_DIAGNOSE_REPEAT)row.referenceRepeat=await page.eval('diagnoseMixerRepeat()');
  if(!row.pass){failed++;for(const [kind,path]of Object.entries(paths))copyFileSync(path,join(out,name+'.'+(kind==='config'?'json':kind+'.f32')));for(const kind of ['Reference','Rust']){const bytes=Buffer.alloc(frames*24);for(let offset=0;offset<bytes.length;offset+=131072){const count=Math.min(131072,bytes.length-offset);Buffer.from(await page.eval(`readMixer${kind}PCM(${offset},${count})`),'base64').copy(bytes,offset);}writeFileSync(join(out,name+'.'+(kind==='Rust'?'wasm':'reference')+'.f32'),bytes);}}
  await page.eval('releaseMixerComparison()');writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');console.log(`${row.pass?'PASS':'FAIL'} ${name}: ${row.taps.map(t=>t.maxError).join(', ')}; SNR ${row.taps.map(t=>t.snrDb).join(', ')}`);if(!row.pass&&!process.env.NOTE_MIXER_KEEP_GOING)throw Error('Mixer equivalence failed');
 }
 assert(report.cases.length);report.accepted=failed===0;writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert.equal(failed,0,`${failed} full mixer comparisons failed`);success=true;console.log(`PASS ${report.cases.length} native/WASM/original Web Audio mixer comparisons.`);
}finally{if(browser)await browser.close();if(dataServer)await new Promise(resolve=>dataServer.server.close(resolve));if(success)[...Object.values(paths),modulePath,join(out,'diagnostic-flat-config.json'),join(out,'diagnostic-flat-native.f32')].forEach(p=>rmSync(p,{force:true}));}
