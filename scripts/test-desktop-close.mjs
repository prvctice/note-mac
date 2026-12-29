#!/usr/bin/env node
// Repeatable silent native close/recovery regression. Creates new private data
// directories; never modifies the user's normal application data or old runs.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const option=(name,fallback)=>process.argv.find(v=>v.startsWith(name+'='))?.slice(name.length+1)||fallback;
const output=path.resolve(root,option('--out','artifacts/desktop-close-'+Date.now()));
if(!output.startsWith(path.join(root,'artifacts')+path.sep))throw Error('QA output belongs in artifacts.');
fs.mkdirSync(output); // An existing run is always preserved.
const app=path.resolve(root,option('--app','artifacts/desktop/NOTE QA.app'));
const executable=path.join(app,'Contents/MacOS/note-desktop');
const sha=file=>crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const read=file=>JSON.parse(fs.readFileSync(file));
const assert=(condition,message)=>{if(!condition)throw Error(message);};
const document={version:2,length:4,bpm:137,savedAt:1,muted:[true,false],soloed:[false,false],quantize:[0,.25],instruments:['glass','rhodes'],
  layers:[{track:0,notes:[{id:1,midi:60,velocity:.7,beat:0,duration:1}]},{track:1,notes:[{id:2,midi:67,velocity:.6,beat:1,duration:1}]}]};
const summary={success:false,output,executable,binaryHash:sha(executable),cases:[]};
const cases=['held-record','held-reopen','held-record-piano','held-reopen-piano','held-record-organ','held-reopen-organ','failure-keep','failure-retry','failure-discard','unreadable-aside','unsupported-aside','unreachable-discard','pending-close','pending-timeout','pending-load'];
const selected=option('--case','');if(selected&&!cases.includes(selected))throw Error('Unknown native close case');
try {
 for(const phase of cases.filter(phase=>!selected||phase===selected)) {
  const dir=path.join(output,phase),data=path.join(dir,'session-data');fs.mkdirSync(data,{recursive:true});
  if(phase.startsWith('held-reopen'))for(const name of ['current-loop.json','settings.json'])fs.copyFileSync(path.join(output,phase.replace('reopen','record'),'session-data',name),path.join(data,name));
  if(phase.startsWith('failure')||phase.startsWith('pending-')) {
   fs.writeFileSync(path.join(data,'current-loop.json'),JSON.stringify(document));
   fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:'glass',bpm:137,countIn:0}));
  }
  if(phase.startsWith('unreadable')) {
   fs.writeFileSync(path.join(data,'current-loop.json'),'{unreadable saved loop');
   fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:'glass',bpm:137,countIn:0}));
  }
  if(phase.startsWith('unsupported')) {
   // Not an instrument id: any valid id is a library instrument a song may
   // name (it restores with the fallback), so it would not be refused.
   fs.writeFileSync(path.join(data,'current-loop.json'),JSON.stringify({...document,bpm:220,instruments:['Sampler (website)','glass']}));
   fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:'glass',bpm:137,countIn:0}));
  }
  const loopFile=path.join(data,'current-loop.json');
  if(phase.startsWith('unreachable')) {
   fs.writeFileSync(loopFile,JSON.stringify(document));
   fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:'glass',bpm:137,countIn:0}));
  }
  const original=fs.existsSync(path.join(data,'current-loop.json'))?sha(path.join(data,'current-loop.json')):null;
  if(phase.startsWith('unreachable'))fs.chmodSync(loopFile,0);
  const log=fs.openSync(path.join(dir,'app.log'),'w');
  const run=spawnSync(executable,[],{cwd:'/private/tmp',env:{...process.env,NOTE_LIBRARY_DIR:'',NOTE_DESKTOP_SILENT:'1',NOTE_DESKTOP_QA_AUTORUN:'1',
   NOTE_DESKTOP_QA_CLOSE:phase,NOTE_DESKTOP_QA_DIR:dir,NOTE_DESKTOP_DATA_DIR:data},stdio:['ignore',log,log],timeout:110000});fs.closeSync(log);
  if(phase.startsWith('unreachable'))fs.chmodSync(loopFile,0o600);
  if(run.error)throw run.error;assert(run.status===0,`${phase}: native process exit ${run.status}`);
  const result=read(path.join(dir,'results.json')),native=read(path.join(dir,'native.json'));
  assert(result.success,`${phase}: ${result.error}`);assert(native.success,`${phase}: ${native.error}`);
  assert(native.window.controlThreadJoined,`${phase}: native worker did not join`);
  for(const key of ['heldVoices','leases','lights','renderVoices'])assert(native.cleanup[key]===0,`${phase}: remaining ${key}`);
  assert(native.clock.callbackFault===0 && native.device.nonzeroOutputSamples===0,`${phase}: audio fault or non-silent output`);
  const trace=fs.readFileSync(path.join(dir,'close-events.jsonl'),'utf8').trim().split('\n').map(s=>JSON.parse(s));
  if(phase.startsWith('failure')||phase.startsWith('unreachable')||phase==='pending-timeout')assert(trace.some(e=>e.stage==='save-failed'),`${phase}: no actual failed-close path`);
  if(phase.endsWith('discard')) {
   assert(sha(path.join(data,'current-loop.json'))===original,'Discard altered the last good loop');
   assert(native.persistence.discarded,'Explicit discard was not applied');
   if(phase.startsWith('unreachable'))assert(!fs.existsSync(path.join(data,'songs','unreadable')),'A file NOTE cannot get at is not moved');
  } else {
   assert(native.persistence.savedLatest && native.persistence.threadJoined,`${phase}: latest loop not committed/joined`);
   const saved=read(path.join(data,'current-loop.json'));
   if(phase.startsWith('held-record'))assert(saved.layers.flatMap(l=>l.notes).length===1,'Held recording committed more than once');
   if(phase.endsWith('aside')) {
    const folder=path.join(data,'songs','unreadable'),kept=fs.readdirSync(folder).filter(name=>!name.startsWith('.'));
    assert(kept.length===1&&sha(path.join(folder,kept[0]))===original,`${phase}: the song set aside is kept, byte for byte`);
    assert(saved.bpm===149&&saved.layers.flatMap(l=>l.notes).map(n=>n.midi).join(',')==='62',`${phase}: the new song saves in its place`);
    assert(!trace.some(e=>e.stage==='save-failed'),`${phase}: closing asks nothing`);
   }
   if(phase==='failure-keep')assert(saved.bpm===151 && trace.some(e=>e.stage==='kept-open'),'Keep open/edit/save did not recover');
   if(phase==='failure-retry')assert(saved.bpm===149 && trace.some(e=>e.stage==='retry'),'Retry did not save the new arrangement');
   if(phase==='pending-close')assert(saved.bpm===151&&saved.layers[0].notes[0].midi===61,'An immediate close must include the queued edit and final tempo gesture');
   if(phase==='pending-timeout')assert(saved.bpm===151&&trace.some(e=>e.stage==='kept-open'),'An unresponsive frontend must keep the native window for recovery before a new successful close');
   if(phase==='pending-load') {
    assert(saved.bpm===151&&saved.layers[0].notes.length===30&&saved.layers[1].notes.length===1,'Closing after the legacy Piano song loads saves the complete arrangement');
    assert(native.window.inputEvents.some(event=>event.command==='LoadLoop'),'Native host received the legacy Piano song');
    assert(native.cleanup.piano.loaded===0&&!native.cleanup.piano.forced,'Synthesized Piano needed no sampled voices to retire');
   }
  }
  summary.cases.push({phase,success:true,trace:trace.map(e=>e.stage),savedLatest:native.persistence.savedLatest,discarded:native.persistence.discarded});
  fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');console.log(phase+' passed');
 }
 summary.success=true;
} finally {fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');}
console.log(output);
