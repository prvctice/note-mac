// Read-only real-OS artifact verification. Never launches a compiler, browser,
// window or audio device. Unlike verify.mjs, this accepts no simulated QA input.
//
// A passing report establishes the recorded commands, PCM and cleanup. It does
// not identify which OS gesture caused an input command. In particular a lone
// ReleasePlayer with no held player note does not establish focus-loss release
// while held. Hide, minimize, resize and zoom require separate observed evidence.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {create as createDemo} from '../../tests/reference/demo-player.mjs';
import {browserTransport as T} from '../../tests/reference/audio-transport.mjs';

async function expectedNotes(score) {
  let now=0,next=0;
  const timers=new Map(),notes=[];
  const demo=createDemo({loop:false,load:async()=>score,prepare:async()=>{},clock:()=>now,
    lookahead:T.timing.LOOKAHEAD,interval:T.timing.TICK_MS,
    noteOn:(midi,velocity,when)=>notes.push({kind:'note-on',midi,velocity,when:when??null}),
    noteOff:(midi,when)=>notes.push({kind:'note-off',midi,when:when??null}),onState(){},
    setTimer(fn,ms){const id=++next;timers.set(id,{fn,at:now+ms/1000,interval:ms/1000});return id;},
    clearTimer(id){timers.delete(id);}});
  await demo.play();let ticks=0;
  // Supply a deterministic clock to the frozen sequencer; do not walk score
  // rows here or implement another scheduler.
  while(timers.size){
    assert(++ticks<100000,'Finite oracle terminates.');
    const[,timer]=[...timers].sort(([a,x],[b,y])=>x.at-y.at||a-b)[0];
    now=timer.at;timer.at+=timer.interval;timer.fn();
  }
  assert.equal(demo.state,'finished');
  return notes;
}

async function verifyScore(report,scorePath) {
  const notes=report.events.filter(event=>event.kind==='note-on'||event.kind==='note-off');
  const scheduled=notes.filter(event=>event.when!==null);
  for(const event of scheduled)assert(Number.isFinite(event.when),'Score time must be finite.');
  const release=notes.findIndex(event=>event.when===null);
  if(release>=0)assert(notes.slice(release).every(event=>event.kind==='note-off'&&event.when===null),'Stopped score playback must not resume scheduling.');
  if(!scorePath)return {checked:false,scheduledEvents:scheduled.length};
  const oracle=await expectedNotes(JSON.parse(readFileSync(scorePath,'utf8')));
  const expected=oracle.filter(event=>event.when!==null);
  assert(scheduled.length<=expected.length,'Score playback emitted beyond the finite score.');
  if(scheduled.length){
    const origin=scheduled[0].when-expected[0].when;
    const loading=report.events.find(event=>event.kind==='state'&&event.state==='Loading');
    const playing=report.events.find(event=>event.kind==='state'&&event.state==='Playing');
    assert(loading&&playing,'Score playback must publish its actual start boundary.');
    assert(origin>=loading.audioTime-1e-10&&origin<=playing.audioTime+1e-10,'The single playback origin must lie within the logged initial clock reads.');
    scheduled.forEach((event,index)=>{
      const ref=expected[index];
      assert.equal(event.kind,ref.kind,`score ${index} kind`);
      assert.equal(event.midi,ref.midi,`score ${index} MIDI`);
      if(ref.kind==='note-on')assert.equal(event.velocity,ref.velocity,`score ${index} velocity`);
      assert(Math.abs(event.when-(ref.when+origin))<1e-10,`score ${index} scheduled time`);
    });
  }
  if(report.completion.reason==='finished'){
    assert.equal(scheduled.length,expected.length,'Natural completion must emit the entire score.');
    assert(report.events.some(event=>event.kind==='state'&&event.state==='Finished'));
  }
  return {checked:true,scheduledEvents:scheduled.length,scoreEvents:expected.length,complete:scheduled.length===expected.length};
}

function verifyOwnership(report) {
  const {cleanup,device,clock,window}=report;
  assert.equal(window.controlThreadJoined,true);
  assert.equal(window.storeDisposed,true);
  assert.equal(window.error,undefined);
  assert.equal(window.controlError,undefined);
  assert(window.storeNotifications>0);
  for(const key of ['queued','callbacks','timers','heldVoices','logicalVoices','lights','leases','renderVoices'])assert.equal(cleanup[key],0,key);
  assert.equal(cleanup.rendererAlive,false);
  assert.equal(cleanup.forcedLeaseTeardown,0);
  assert.equal(cleanup.allocatedVoices,cleanup.logicalEnded);
  assert.equal(cleanup.allocatedVoices,cleanup.renderRetired);
  assert.equal(cleanup.commandsSent,cleanup.commandsAcknowledged);
  assert.equal(report.commands.length,cleanup.commandsAcknowledged);
  assert.equal(report.completion.tailsDrainedBeforeDeviceDrop,true);
  assert.equal(clock.lateStarts,0);
  assert.equal(clock.callbackFault,0);
  assert.equal(device.audibleOptIn,false,'Acceptance captures must keep the device silent.');
  assert.equal(device.gain,0);
  assert.equal(device.nonzeroOutputSamples,0);
  assert(device.callbacks>0);
  assert.equal(device.pauseError,null);
  assert(Number.isSafeInteger(device.sampleRate)&&device.sampleRate>0);
  const tokens=new Map(),slots=new Map();let previousFrame=0;
  for(const command of report.commands){
    assert(Number.isSafeInteger(command.appliedFrame)&&command.appliedFrame>=previousFrame&&command.appliedFrame<=report.capture.frames,'Acknowledgment frames must be monotonic and inside capture.');
    previousFrame=command.appliedFrame;
    assert(['Ok','Stale'].includes(command.status),JSON.stringify(command));
    assert(Number.isInteger(command.slot)&&command.slot>0&&command.slot<=64);
    assert(Number.isInteger(command.generation)&&command.generation>0);
    const token=`${command.slot}:${command.generation}`;
    if(command.intent.kind==='start'){
      assert.equal(command.status,'Ok');
      assert(!tokens.has(token),'A generation started twice.');
      const previous=slots.get(command.slot);
      if(previous){assert.equal(previous.disconnects,1,'A slot was reused before its accepted disconnect.');assert(command.generation>previous.generation,'A generation was reused or moved backward.');}
      assert(Number.isFinite(command.intent.requestedTime));
      assert(command.appliedFrame/device.sampleRate<=command.intent.requestedTime,'A start missed its requested onset.');
      const voice={generation:command.generation,disconnects:0};tokens.set(token,voice);slots.set(command.slot,voice);
    }else{
      const voice=tokens.get(token);assert(voice,'An effect preceded its generation start.');
      if(command.status==='Ok')assert.equal(voice.disconnects,0,'An accepted effect followed renderer retirement.');
      if(command.intent.kind==='disconnect'&&command.status==='Ok')voice.disconnects++;
    }
  }
  assert.equal(tokens.size,cleanup.allocatedVoices);
  for(const voice of tokens.values())assert.equal(voice.disconnects,1,'Exactly one accepted disconnect per generation.');
}

function verifyPcm(report,wavPath) {
  const file=readFileSync(wavPath);
  assert(file.length>=12,'WAV header is truncated.');
  assert.equal(file.toString('ascii',0,4),'RIFF');
  assert.equal(file.readUInt32LE(4)+8,file.length);
  assert.equal(file.toString('ascii',8,12),'WAVE');
  const chunks=new Map();
  for(let pos=12;pos<file.length;){
    assert(pos+8<=file.length,'Truncated RIFF chunk header.');
    const id=file.toString('ascii',pos,pos+4),length=file.readUInt32LE(pos+4);
    assert(pos+8+length<=file.length,`Truncated ${id} payload.`);
    assert(!chunks.has(id),`Duplicate ${id} chunk.`);
    chunks.set(id,file.subarray(pos+8,pos+8+length));pos+=8+length+(length&1);
    assert(pos<=file.length,'Missing RIFF padding.');
  }
  const fmt=chunks.get('fmt '),fact=chunks.get('fact'),data=chunks.get('data');
  assert(fmt&&fact&&data);assert.equal(fmt.length,16);assert.equal(fact.length,4);
  assert.equal(fmt.readUInt16LE(0),3);assert.equal(fmt.readUInt16LE(2),2);
  assert.equal(fmt.readUInt32LE(4),report.device.sampleRate);
  assert.equal(fmt.readUInt32LE(8),report.device.sampleRate*8);
  assert.equal(fmt.readUInt16LE(12),8);assert.equal(fmt.readUInt16LE(14),32);
  assert.equal(data.length%8,0);
  const frames=data.length/8;
  assert(frames>0);assert.equal(frames,report.capture.frames);assert.equal(frames,report.clock.renderedFrames);
  assert.equal(report.capture.channels,2);assert.equal(report.capture.format,'IEEE-float32-WAV');
  assert.equal(fact.readUInt32LE(0),frames);assert.equal(report.capture.nonfinite,0);
  let peak=0,square=0,left=0,right=0,hash=0xcbf29ce484222325n;
  for(let offset=0;offset<data.length;offset+=4){
    const value=data.readFloatLE(offset);assert(Number.isFinite(value),'Nonfinite PCM sample.');
    const power=value*value;peak=Math.max(peak,Math.abs(value));square+=power;
    if(offset%8===0)left+=power;else right+=power;
    for(let b=0;b<4;b++)hash=BigInt.asUintN(64,(hash^BigInt(data[offset+b]))*0x100000001b3n);
  }
  assert(peak>0&&left>0&&right>0,'Both channels must contain actual rendered PCM.');
  const rms=Math.sqrt(square/(frames*2));
  assert.equal(hash.toString(16).padStart(16,'0'),report.capture.fnv1a64);
  assert.equal(peak,report.capture.peak);
  assert.equal(rms,report.capture.rms,'PCM RMS must exactly match its independently recomputed report statistic.');
  for(let offset=Math.max(0,data.length-256*8);offset<data.length;offset+=4)assert.equal(data.readFloatLE(offset),0,'Capture must finish with a silent drained tail.');
  return {frames,sampleRate:report.device.sampleRate,peak,rms};
}

export async function verifyOsCapture(reportPath,wavPath,scorePath) {
  const report=JSON.parse(readFileSync(reportPath,'utf8'));
  assert.equal(report.kind,'note-native-window-audition');assert.equal(report.version,1);
  assert.equal(report.success,true,report.error);assert.equal(report.error,null);
  assert.equal(report.qa,undefined,'A simulated QA report is not real-OS evidence.');
  const ui=report.window.ui;
  assert.equal(ui.focusBoundary.mode,'os');assert.equal(ui.focusBoundary.qaFrames,0);
  assert.equal(ui.interactionBoundary.mode,'os');
  assert.equal(ui.interactionBoundary.suppressedOsEvents,0);
  assert.equal(ui.interactionBoundary.suppressedOsPointerEvents,0);
  assert.equal(ui.interactionBoundary.viewportClosePreserved,true);
  assert.deepEqual(ui.injectedInput,[]);
  assert(ui.frames>=3);assert(ui.maxExpressionEnergy>0&&ui.maxPcmPeak>0);
  let wall=0,audio=0;
  for(const event of report.window.inputEvents){
    assert(Number.isFinite(event.wall)&&event.wall>=wall);
    if(event.kind==='input'){
      assert.equal(typeof event.command,'string');
      assert(Number.isFinite(event.audioTime)&&event.audioTime>=audio&&event.audioTime<=report.capture.frames/report.device.sampleRate);
      assert.notEqual(event.command,'InjectFault');audio=event.audioTime;
    }else{
      assert.equal(event.kind,'close-request');
      assert.equal(event.phase,'draining','Only an ordinary close request is valid in a successful OS capture.');
    }
    wall=event.wall;
  }
  if(report.completion.reason==='user-stop')assert(report.window.inputEvents.some(event=>event.command==='Stop'));
  if(report.completion.reason==='window-close'){
    assert(ui.closeRequests>0);
    assert(report.window.inputEvents.some(event=>event.kind==='close-request'));
  }
  verifyOwnership(report);
  const pcm=verifyPcm(report,wavPath),playback=await verifyScore(report,scorePath);
  return {reason:report.completion.reason,voices:report.cleanup.allocatedVoices,...pcm,score:playback,
    input:{noteOns:ui.noteOns,noteOffs:ui.noteOffs,playClicks:ui.playClicks,stopClicks:ui.stopClicks,closeRequests:ui.closeRequests},
    limitations:['OS focus-loss release while a player note is held requires separate evidence; ReleasePlayer alone is insufficient.','This report does not independently establish hide, minimize, resize, zoom, visual parity or audible listening quality.']};
}

if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  const [reportPath,wavPath,scorePath,...extra]=process.argv.slice(2);
  assert(reportPath&&wavPath&&!extra.length,'Usage: node rust/native-window/verify-os.mjs <report.json> <capture.wav> [score.json]');
  const result=await verifyOsCapture(reportPath,wavPath,scorePath);
  console.log(`PASS native OS window ${result.reason}: ${result.voices} voices, ${result.frames} stereo frames, silent device, exact PCM statistics and zero retained owners.`);
  console.log(result.score.checked?`Score: ${result.score.scheduledEvents}/${result.score.scoreEvents} events match the frozen sequencer in order and time.`:'Score parity was not requested.');
  for(const limitation of result.limitations)console.log(`Scope: ${limitation}`);
}
