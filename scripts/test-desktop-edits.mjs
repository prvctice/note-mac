#!/usr/bin/env node
// Original timeline controls and native history, followed by a real process reopen.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {verifyLinearTiming} from '../tests/desktop/linear-timing.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const option=(name,fallback)=>process.argv.find(v=>v.startsWith(name+'='))?.slice(name.length+1)||fallback;
const suite=option('--suite','edits');if(!['edits','controls','tempo','tracks','record-controls','blackout','capture','preset-cycle','preset-cycle-drums','pattern-cycle','parallel-tracks','midi','load','music-capture','scenes','soak','linear','monitoring','dense','setup-refusal','audio','sound'].includes(suite))throw Error('Unknown native workflow suite');
const mixedSession=option('--song','waves')==='mixed';
const parallelSounds=mixedSession?['note-piano','note-bells','note-organ','note-electric-piano']:Array(4).fill('note-waves');
const presetCycle=suite==='preset-cycle'||suite==='preset-cycle-drums';
const runPhase=presetCycle?'preset-cycle':suite==='tracks'||suite==='audio'?'record':['tempo','blackout','capture','soak','linear','monitoring','dense','setup-refusal','record-controls','pattern-cycle','parallel-tracks'].includes(suite)?suite:'run';
const workflowEnvironment={scenes:'NOTE_DESKTOP_QA_SCENES',midi:'NOTE_DESKTOP_QA_MIDI',load:'NOTE_DESKTOP_QA_LOOP_LOAD','music-capture':'NOTE_DESKTOP_QA_MUSIC_CAPTURE',tracks:'NOTE_DESKTOP_QA_TRACKS',audio:'NOTE_DESKTOP_QA_AUDIO',sound:'NOTE_DESKTOP_QA_SOUND',edits:'NOTE_DESKTOP_QA_EDITS'}[suite]||'NOTE_DESKTOP_QA_CONTROLS';
const output=path.resolve(root,option('--out','artifacts/desktop-edits-'+Date.now()));
if(!output.startsWith(path.join(root,'artifacts')+path.sep))throw Error('QA output belongs in artifacts.');
fs.mkdirSync(output);
const app=path.resolve(root,option('--app','artifacts/desktop/NOTE QA.app'));
const executable=path.join(app,'Contents/MacOS/note-desktop');
const read=file=>JSON.parse(fs.readFileSync(file));
const assert=(condition,message)=>{if(!condition)throw Error(message);};
const seed={version:2,length:8,bpm:137,savedAt:1,muted:[false,false],soloed:[false,false],quantize:[0,.25],instruments:['piano','lofi'],layers:[
 {track:0,span:[0,4],notes:[{id:1,midi:60,velocity:.72,beat:.15,duration:.4},{id:2,midi:64,velocity:.7,beat:1.2,duration:.35}]},
 {track:1,group:1,take:1,active:false,span:[0,4],notes:[{id:3,midi:67,velocity:.6,beat:.6,duration:.5}]},
 {track:1,group:1,take:2,active:true,span:[0,4],notes:[{id:4,midi:71,velocity:.62,beat:.9,duration:.6}]}
]};
/** A mono float WAV with a click on every beat (the stand-in microphone). */
function clickWav(rate,seconds,bpm){
 const frames=rate*seconds,data=Buffer.alloc(frames*4);
 for(let i=0;i<frames;i++){const t=i%Math.round(rate*60/bpm);data.writeFloatLE(t<48?0.6*(1-t/48):0.02*Math.sin(i*2*Math.PI*220/rate),i*4);}
 const h=Buffer.alloc(44);h.write('RIFF',0);h.writeUInt32LE(36+data.length,4);h.write('WAVEfmt ',8);h.writeUInt32LE(16,16);
 h.writeUInt16LE(3,20);h.writeUInt16LE(1,22);h.writeUInt32LE(rate,24);h.writeUInt32LE(rate*4,28);h.writeUInt16LE(4,32);h.writeUInt16LE(32,34);
 h.write('data',36);h.writeUInt32LE(data.length,40);return Buffer.concat([h,data]);
}
const summary={success:false,suite,output,executable,binaryHash:crypto.createHash('sha256').update(fs.readFileSync(executable)).digest('hex'),cases:[]};
try {
 for(const phase of [runPhase,'reopen']) {
  const dir=path.join(output,phase),data=path.join(dir,'session-data');fs.mkdirSync(data,{recursive:true});
  if(phase===runPhase) {
   const blackout=suite==='blackout';
   let document=seed;
   if(suite==='preset-cycle-drums'||suite==='pattern-cycle')document={version:4,length:4,layers:[],tracks:1,bpm:137,savedAt:1,
    ...(suite==='pattern-cycle'?{tracks:2,bpm:130,instruments:['note-electric-piano','note-phase-77']}:{}),
    drums:{kit:'note-kit-basement',mode:'pattern',selected:0,patterns:[{slot:0,length:16,lanes:[{steps:[{at:0,velocity:.8}]}]}]}};
   else if(suite==='soak'&&option('--song','')==='six-live'){
    const instruments=['note-reed-71','note-piano','note-pocket-bass','note-phase-77','note-parlor-poly','note-bells'];
    // A different register and attack on every track, plus drums and live input.
    document={version:4,length:8,bpm:120,savedAt:1,tracks:6,instruments,
     drums:{kit:'note-kit-basement',mode:'pattern',selected:0,patterns:[{slot:0,length:16,lanes:[{steps:[{at:0,velocity:.85},{at:8,velocity:.75}]}]}]},
     layers:instruments.map((_,track)=>({track,span:[0,8],notes:[0,2,4,6].flatMap((beat,i)=>
      (track===2||track===5?[0]:[0,4,7]).map((interval,j)=>({id:1+track*16+i*4+j,midi:[55,48,36,60,43,72][track]+interval+[0,-3,-5,-2][i],
      velocity:.52,beat:beat+track*.03,duration:track===2?.6:1.65})))}))};
   }
   else if(suite==='parallel-tracks'){
    const tracks=[0,1,2,3],length=8;
    document={version:4,length,bpm:120,tracks:tracks.length,savedAt:1,instruments:parallelSounds,
     ...(mixedSession?{drums:{kit:'note-kit-basement',mode:'pattern',selected:0,patterns:[{slot:0,length:16,lanes:[{steps:[{at:0,velocity:.85},{at:8,velocity:.75}]}]}]}}:{}),
     layers:tracks.map(track=>({track,span:[0,length],notes:[0,2].flatMap((beat,chord)=>
      Array.from({length:8},(_,key)=>({id:1+track*16+chord*8+key,midi:38+track*5+chord*2+key*3,velocity:.55,beat,duration:1.75})))}))};
   }
   else if(suite==='dense')document={version:2,length:4096,bpm:137,muted:[false,false],soloed:[false,false],quantize:[0,0],instruments:['piano','lofi'],layers:[0,1].map(track=>({track,span:[0,4096],notes:Array.from({length:2500},(_,i)=>({id:1+track*2500+i,midi:48+(i*3+track*7)%36,velocity:.65,beat:i*4096/2500,duration:.25}))}))};
   else if(suite==='monitoring')document={version:2,length:64,bpm:120,muted:[false,false],soloed:[false,false],quantize:[0,0],instruments:['piano','lofi'],layers:[0,1].map(track=>({track,span:[0,64],notes:[{id:1+track,midi:track?67:60,velocity:.65,beat:0,duration:64}]}))};
   else if(blackout)document={version:2,length:4,bpm:220,muted:[false,false],soloed:[false,false],quantize:[0,0],instruments:['wurlitzer','organ'],layers:[0,1].map(track=>({track,span:[0,4],notes:Array.from({length:12},(_,i)=>({id:1+track*12+i,midi:(track?67:60)+i%2*4,velocity:.6,beat:i/3+track/6,duration:.08}))}))};
   if(!['tracks','record-controls','capture','preset-cycle','midi','linear','audio'].includes(suite))fs.writeFileSync(path.join(data,'current-loop.json'),JSON.stringify(document));
   fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:blackout?'wurlitzer':'piano',bpm:blackout?220:137,countIn:0,...(blackout?{releaseMs:50,reverb:0}:{}),...(suite==='pattern-cycle'?{instrument:'note-electric-piano',bpm:130}:{}),...(suite==='parallel-tracks'?{bpm:120,brightness:6200,reverb:.15}:{})}));
  } else {
   for(const name of ['current-loop.json','settings.json'])fs.copyFileSync(path.join(output,runPhase,'session-data',name),path.join(data,name));
   // Audio takes live beside the autosave and move with it.
   if(suite==='audio')fs.cpSync(path.join(output,runPhase,'session-data','audio'),path.join(data,'audio'),{recursive:true});
   fs.writeFileSync(path.join(dir,'expected.json'),JSON.stringify(read(path.join(output,runPhase,'results.json')).expected));
  }
  const log=fs.openSync(path.join(dir,'app.log'),'w');
  // A file stands in for the microphone; no input device is ever opened.
  const inputFile=path.join(output,'test-input.wav');
  if(suite==='audio'&&!fs.existsSync(inputFile))fs.writeFileSync(inputFile,clickWav(48000,12,120));
  const run=spawnSync(executable,[],{cwd:'/private/tmp',env:{...process.env,NOTE_LIBRARY_DIR:'',NOTE_DESKTOP_SILENT:'1',NOTE_DESKTOP_QA_AUTORUN:'1',
   ...(suite==='audio'?{NOTE_DESKTOP_INPUT_FILE:inputFile,NOTE_DESKTOP_INPUT_LATENCY_MS:'9'}:{}),
   [workflowEnvironment]:phase,
   NOTE_DESKTOP_QA_CLOSE:suite,NOTE_DESKTOP_QA_DIR:dir,NOTE_DESKTOP_DATA_DIR:data},stdio:['ignore',log,log],timeout:suite==='soak'?380000:suite==='scenes'?200000:110000});
  const exitedAt=Date.now();fs.closeSync(log);
  if(run.error)throw run.error;assert(run.status===0,`${phase}: native process exit ${run.status}`);
  const resultFile=path.join(dir,'results.json'),result=read(resultFile),native=read(path.join(dir,'native.json'));
  if(suite==='pattern-cycle'&&phase===runPhase){
   // desktop_qa_finish writes this file immediately before requesting window close. The stuck Electric piano
   // used the entire six-second drain deadline; allow three seconds for the save, healthy release and process exit.
   summary.recordingCloseMs=Math.round(exitedAt-fs.statSync(resultFile).mtimeMs);
   assert(summary.recordingCloseMs<3000,`Closing after recording Electric piano took ${summary.recordingCloseMs} ms`);
   if(native.device.outputState.available)assert(native.completion.windowCloseMonitorSilent===true,'The output callback must confirm silence before device teardown');
   assert(native.cleanup.forcedLeaseTeardown===0,'Electric piano must release its voices before device teardown');
  }
  assert(result.success,`${phase}: ${result.error}`);assert(native.success,`${phase}: ${native.error}`);
  if(suite==='parallel-tracks'){
   const song=phase===runPhase?result.expected:result.actual;
   const {tracksInUse,instruments}=song;
   assert(tracksInUse===parallelSounds.length&&instruments.length===tracksInUse&&
    instruments.every((id,index)=>id===parallelSounds[index])&&song.notes.length===64,`${phase}: four selected sounds and both chords restored`);
   if(phase===runPhase){
    const {parallelTrackBlocks,helperTrackJobs,parallelMixBlocks,helperMixJobs,workgroupHelpers}=native.device;
    assert(parallelTrackBlocks>0&&helperTrackJobs>0,'Native device must render track jobs on a helper');
    assert(native.capture.rms>0&&native.capture.nonfinite===0,'The pre-monitor capture contains finite music');
    assert(native.cleanup.allocatedVoices>=32,'The dense chord started across the four tracks');
    if(mixedSession)assert(parallelMixBlocks>0&&helperMixJobs>0,'The mixed song must process mixer work on a helper');
    summary.parallelTracks={instruments,parallelTrackBlocks,helperTrackJobs,parallelMixBlocks,helperMixJobs,workgroupHelpers,rms:native.capture.rms};
   }
   assert(native.cleanup.allocatedVoices===native.cleanup.renderRetired&&native.cleanup.forcedLeaseTeardown===0,`${phase}: every voice retired cleanly`);
  }
  if(suite==='soak'&&option('--song','')==='six-live'){
   const snapshot=phase===runPhase?result.expected:result.actual;
   assert(snapshot.tracksInUse===6&&snapshot.notes.length===56,'All six tracks and 56 notes must survive');
   if(phase===runPhase){
    assert(result.audioAdvanced>=299&&result.samples.length>25,'Five minutes of playback');
    assert(result.stages.filter(x=>x.scene).length>=6,'Visual changes must exercise live playback');
    assert(native.capture.nonfinite===0&&native.capture.rms>0,'Finite audible signal before the mute');
    assert(native.cleanup.allocatedVoices===native.cleanup.renderRetired&&native.cleanup.forcedLeaseTeardown===0,'Every voice retired cleanly');
    summary.live={seconds:result.audioAdvanced,starts:result.nativeStrikes,samples:result.samples.length,
     voicesRetired:native.cleanup.renderRetired,parallelBlocks:native.device.parallelTrackBlocks,rms:native.capture.rms};
   }
  }
  if(suite==='capture') {
   const song=phase===runPhase?result.expected:result.actual,group=song.takes[1][0];
   assert(group?.takes.length===3&&group.takes.filter(t=>t.active).length===1&&group.takes[0].active,`${phase}: first of three bass takes selected`);
   assert(song.notes.filter(n=>n.track===1&&n.active).map(n=>n.midi).join(',')==='36',`${phase}: only the selected bass pass plays`);
   assert(song.notes.filter(n=>n.track===0).map(n=>n.midi).sort((a,b)=>a-b).join(',')==='60,64,67',`${phase}: original piano chord retained`);
  }
  if(suite==='record-controls'&&phase===runPhase)assert(result.workflow===suite,'Packaged binary must contain the current Record-control workflow');
  if(presetCycle||suite==='pattern-cycle'){
   const pattern=suite==='pattern-cycle',end=pattern?4:20,takes=pattern?3:2;
   const song=phase===runPhase?result.expected:result.actual;
   assert(song.cycle.start===0&&song.cycle.end===end,`${phase}: recording range retained`);
   assert(song.takes[0][0]?.takes.length===takes&&song.notes.length===takes,`${phase}: every performance retained`);
   assert(song.notes.filter(n=>n.active).map(n=>n.midi).join(',')==='60',`${phase}: first take stays selected`);
  }
  if(suite==='linear'&&phase===runPhase)fs.writeFileSync(path.join(dir,'timing-check.json'),JSON.stringify(verifyLinearTiming(result,native),null,2)+'\n');
  const wavFile=path.join(dir,'native.wav'),wavHeader=Buffer.alloc(56),wav=fs.openSync(wavFile,'r');
  try{assert(fs.readSync(wav,wavHeader,0,56,0)===56,'Complete diagnostic WAV header');}finally{fs.closeSync(wav);}
  assert(wavHeader.toString('ascii',0,4)==='RIFF'&&wavHeader.toString('ascii',8,12)==='WAVE'&&wavHeader.toString('ascii',48,52)==='data','Diagnostic WAV structure');
  assert(wavHeader.readUInt16LE(20)===3&&wavHeader.readUInt16LE(22)===2&&wavHeader.readUInt32LE(24)===native.device.sampleRate,'Diagnostic stereo float format');
  assert(wavHeader.readUInt32LE(44)===native.capture.frames&&wavHeader.readUInt32LE(52)===native.capture.frames*8,'Diagnostic capture frame count');
  assert(fs.statSync(wavFile).size===56+native.capture.frames*8,'Diagnostic WAV cannot be a partial export');
  assert(native.window.controlThreadJoined && native.persistence.threadJoined && native.persistence.savedLatest,'Workers must save and join');
  for(const key of ['heldVoices','leases','lights','renderVoices','releasingVoices'])assert(native.cleanup[key]===0,`${phase}: remaining ${key}`);
  assert(native.cleanup.refusedVoiceStarts===0,`${phase}: a musical strike was refused`);
  assert(native.clock.callbackFault===0 && native.device.nonzeroOutputSamples===0,`${phase}: audio fault or non-silent output`);
  if(suite==='midi')assert(!native.midi.enabled && !native.midi.inputs.length && !native.midi.held.length && !native.midi.pedalled.length && !native.midi.sustain && native.midi.wheel===0,`${phase}: native MIDI ownership did not close`);
  if(suite==='midi')assert(result.outputDevice.name===native.device.name && result.outputDevice.sampleRate===native.device.sampleRate && result.outputDevice.channels===native.device.channels,'Devices card metadata must match the actual native stream');
  if(suite==='midi')assert(!result.diagnostics.errors.length,'MIDI/device workflow must have no bridge or presentation errors');
  if(suite==='midi') {
   const saved=read(path.join(data,'current-loop.json'));
   const part=saved.layers.find(l=>l.track===0);
   // The mod wheel lifts the pad from where the instrument has it, toward the top, and lets go there at rest.
   const id=saved.instruments[0],own=saved.sound?.tracks?.[0]?.controls;
   const pad=own?.instrument===id&&own.values.pad_y!=null?own.values.pad_y:read(path.join(root,'rust/instrument/suite',id+'.json')).macros.find(m=>m.name==='pad_y').default;
   const rest=Math.round(pad*127),lifted=Math.round((pad+(1-pad)*105/127)*127);
   assert(lifted>rest&&rest>0,'The wheel has somewhere to lift the pad from');
   const sweep=part.wheels.find(p=>p.bend===101*128+35&&p.pad_y===lifted);
   assert(sweep&&sweep.beat>0&&part.wheels.some(p=>p.beat>sweep.beat&&p.bend===8192&&p.pad_y===rest),`Both wheels and their return persist (pad ${rest}, lifted ${lifted}): ${JSON.stringify(part.wheels)}`);
   assert(!saved.layers.some(l=>l.track===1&&l.wheels?.length),'No bleed onto the overdub');
   result.stages.push('14-bit pitch and CC1 retained on their own track after save');
  }
  if(suite==='midi'&&phase===runPhase) {
   const intents=native.window.inputEvents.filter(e=>e.kind==='input').map(e=>e.command);
   assert(intents.filter(c=>c==='MidiDisconnect').length===1,'One native disconnect per request');
   assert(intents.filter(c=>c==='MidiPanic').length===3,'One panic per explicit MIDI panic request');
  }
  const trace=fs.readFileSync(path.join(dir,'close-events.jsonl'),'utf8').trim().split('\n').map(JSON.parse);
  assert(trace.some(e=>e.stage==='saved'),'Actual close saved the edited document');
  summary.cases.push({phase,success:true,stages:result.stages,trace:trace.map(e=>e.stage)});
  fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');console.log(phase+' passed');
 }
 summary.success=true;
} finally {fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');}
console.log(output);
