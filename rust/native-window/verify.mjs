// Read-only artifact verification. Never starts a device, window or compiler.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {create as createDemo} from '../../tests/reference/demo-player.mjs';
import {browserTransport as T} from '../../tests/reference/audio-transport.mjs';

const [reportPath, wavPath, scorePath, ...extra] = process.argv.slice(2);
assert(reportPath && wavPath && !extra.length, 'Usage: node rust/native-window/verify.mjs <report.json> <capture.wav> [score.json (required for Complete/Stop)]');
const report = JSON.parse(readFileSync(reportPath, 'utf8'));
const interactive = report.kind === 'note-native-window-interactive';
assert(interactive || report.kind === 'note-native-window-audition');
assert.equal(report.version, 1);
assert.equal(report.qa?.passed, true, report.qa?.error);
assert.equal(report.window.controlThreadJoined, true);
assert.equal(report.window.storeDisposed, true);
assert.equal(report.window.error, undefined);
assert(report.window.storeNotifications > 0);
assert(report.window.ui.frames >= 3);
for (const key of ['queued','callbacks','timers','heldVoices','logicalVoices','lights','leases','renderVoices','organKeys']) assert.equal(report.cleanup[key], 0, key);
assert.equal(report.cleanup.rendererAlive, false);
if(report.graph){assert.equal(report.graph.kind,'shared-rust-mixer');assert.equal(report.graph.recordingTap,'pre-master');assert.equal(report.graph.clickGain,0.5);assert.equal(report.cleanup.mixerTailFrames,0);}
assert.equal(report.device.audibleOptIn, false, 'Automated acceptance must use silent device output.');
assert.equal(report.device.nonzeroOutputSamples, 0);
assert(report.device.callbacks > 0);
const expectedFault = report.qa.mode === 'DeviceError';
assert.equal(report.success, !expectedFault);
assert.equal(report.clock.callbackFault, expectedFault ? 1 : 0);
assert.equal(report.clock.lateStarts, 0);
if (!expectedFault) {
  assert.equal(report.cleanup.forcedLeaseTeardown, 0);
  assert.equal(report.cleanup.allocatedVoices, report.cleanup.logicalEnded);
  assert.equal(report.cleanup.allocatedVoices, report.cleanup.renderRetired);
  assert.equal(report.cleanup.commandsSent, report.cleanup.commandsAcknowledged);
  assert.equal(report.commands.length, report.cleanup.commandsAcknowledged);
  const close = report.completion;
  if (interactive && close.reason === 'window-close' && 'windowCloseMonitorSilent' in close) {
    assert.equal(typeof close.windowCloseMonitorSilent, 'boolean');
    assert(close.windowCloseMonitorSilent || report.device.outputState?.available === false,
      'An available device must confirm the quit fade.');
    assert.equal(typeof close.tailsDrainedBeforeDeviceDrop, 'boolean');
  } else {
    assert.equal(close.tailsDrainedBeforeDeviceDrop, true);
  }
  const tokens=new Map(), resources=new Map(); let previousFrame=0;
  for (const command of report.commands) {
    assert(Number.isSafeInteger(command.appliedFrame) && command.appliedFrame>=previousFrame && command.appliedFrame<=report.capture.frames);
    previousFrame=command.appliedFrame;
    assert(['Ok','Stale'].includes(command.status), JSON.stringify(command));
    if(command.intent.kind==='piano-resource') {
      assert.equal(command.status,'Ok');
      assert.equal(command.slot,undefined);assert.equal(command.generation,undefined);
      const {resourceSlot:slot,resourceGeneration:generation,operation}=command.intent;
      assert(Number.isInteger(slot)&&slot>0&&slot<=256);
      assert(Number.isInteger(generation)&&generation>0);
      const key=`${slot}:${generation}`;
      if(operation==='Install') {
        assert(!resources.has(key),'A sample generation installs once.');
        resources.set(key,{retired:false});
      } else {
        assert(['Evict','Retire'].includes(operation));
        assert(resources.has(key)&&!resources.get(key).retired);
        if(operation==='Retire')resources.get(key).retired=true;
      }
      continue;
    }
    if(command.intent.kind==='mixer-control') {
      assert.equal(report.graph?.kind,'shared-rust-mixer');
      assert.equal(command.status,'Ok');
      assert.equal(command.slot,undefined);assert.equal(command.generation,undefined);
      const p=command.intent;
      if(p.operation==='sound')for(const value of [p.volume,p.reverb])assert(Number.isFinite(value)&&value>=0&&value<=1);
      else if(p.operation==='strips'){assert.equal(typeof p.initial,'boolean');assert(Array.isArray(p.values)&&p.values.length===3);for(const [i,values]of p.values.entries()){assert(Array.isArray(values)&&values.length===5&&values.every(Number.isFinite));assert(values[0]>=0&&values[0]<=2);assert(values[1]>=-1&&values[1]<=1);if(i===2)assert.equal(values[1],0);assert(values.slice(2).every(v=>v>=-12&&v<=12));}}
      else if(p.operation==='warm')assert(['glass','wurlitzer','vibraphone','waves','ice','rhodes','organ','piano','lofi'].includes(p.instrument));
      else {assert.equal(p.operation,'strip');assert(Number.isInteger(p.strip)&&p.strip>=0&&p.strip<=2);assert(Number.isInteger(p.field)&&p.field>=0&&p.field<=4);assert(Number.isFinite(p.value));}
      continue;
    }
    if(command.intent.kind==='organ-control') {
      assert.equal(command.status,'Ok');
      assert.equal(command.slot,undefined);assert.equal(command.generation,undefined);
      assert(Number.isFinite(command.intent.requestedTime)&&command.intent.requestedTime>=0&&command.intent.requestedTime<=command.appliedFrame/report.device.sampleRate);
      const targets=[command.intent.speed,command.intent.chorus];
      assert(targets.some(value=>value!==null));
      for(const value of targets)assert(value===null||Number.isInteger(value)&&value>=0&&value<=2);
      continue;
    }
    const token=`${command.slot}:${command.generation}`;
    assert(Number.isInteger(command.slot) && command.slot>0 && command.slot<=64);
    assert(Number.isInteger(command.generation) && command.generation>0);
    if (['start','pending-piano'].includes(command.intent.kind)) {
      assert.equal(command.status,'Ok'); assert(!tokens.has(token),'A generation started twice.');
      assert(command.appliedFrame / report.device.sampleRate <= command.intent.requestedTime, 'A start missed its requested onset.');
      tokens.set(token,{disconnects:0,stop:false,sampled:command.intent.kind==='pending-piano',attached:false});
    } else {
      assert(tokens.has(token),'An effect preceded its generation start.');
      const voice=tokens.get(token);
      if(command.intent.kind==='attach-piano') {
        assert(voice.sampled&&!voice.attached,'Only an unattached piano voice can attach.');
        assert.equal(command.status,'Ok');
        assert(Number.isFinite(command.intent.pitchBend));
        const bindings=command.intent.bindings;
        assert(Array.isArray(bindings)&&bindings.length===2&&bindings.some(Boolean));
        for(const binding of bindings.filter(Boolean))assert(resources.has(binding.join(':'))&&!resources.get(binding.join(':')).retired,'Attach references a published, unretired sample.');
        voice.attached=true;
      }
      if(command.intent.kind==='disconnect' && command.status==='Ok')voice.disconnects++;
      if(command.intent.kind==='envelope' && command.intent.endKind==='Stop')voice.stop=true;
      if(command.intent.kind==='exponential-envelope' && Math.abs(command.intent.duration-.006)<1e-10)voice.stop=true;
    }
  }
  assert.equal(tokens.size,report.cleanup.allocatedVoices);
  if(resources.size) {
    assert([...resources.values()].every(resource=>resource.retired));
    assert.equal(resources.size,report.cleanup.piano.loaded);
    assert.equal(resources.size,report.cleanup.piano.returned);
    for(const key of ['queued','preparing','cached','owned','ownedBytes','pending','workers','forced','credits'])assert.equal(report.cleanup.piano[key],0,key);
    assert.equal(report.cleanup.piano.error,null);
  }
  for(const voice of tokens.values())assert.equal(voice.disconnects,1,'One accepted output disconnect per generation.');
  if(['Stop','CloseHeld','FocusLoss','Keyboard','Interactive','Tracks','Restore','RegionsRestore','Waves','WaveRestore','Ice','IceRestore','Rhodes','RhodesRestore','Organ','OrganRestore'].includes(report.qa.mode))assert([...tokens.values()].some(voice=>voice.stop),'Explicit close/stop must execute shared stop envelopes.');
}

// Execute the frozen browser sequencer; this harness supplies clocks/timers only.
// It neither walks score rows for playback nor duplicates scheduling decisions.
async function expectedNotes(score) {
  let now=0,next=0; const timers=new Map(),notes=[];
  const demo=createDemo({loop:false,load:async()=>score,prepare:async()=>{},clock:()=>now,
    lookahead:T.timing.LOOKAHEAD,interval:T.timing.TICK_MS,
    noteOn:(midi,velocity,when)=>notes.push({kind:'note-on',midi,velocity,when:when??null}),
    noteOff:(midi,when)=>notes.push({kind:'note-off',midi,when:when??null}),onState(){},
    setTimer(fn,ms){const id=++next;timers.set(id,{fn,at:now+ms/1000,interval:ms/1000});return id;},
    clearTimer(id){timers.delete(id);}});
  await demo.play(); let ticks=0;
  while(timers.size){assert(++ticks<100000,'Finite oracle terminates.');const[,timer]=[...timers].sort(([a,x],[b,y])=>x.at-y.at||a-b)[0];now=timer.at;timer.at+=timer.interval;timer.fn();}
  assert.equal(demo.state,'finished');return notes;
}
if(['Complete','Stop','Interactive','Tracks'].includes(report.qa.mode)) {
  assert(scorePath,'Score acceptance requires the actual score JSON path.');
  const oracle=await expectedNotes(JSON.parse(readFileSync(scorePath,'utf8')));
  const actual=report.events.filter(e=>e.kind==='note-on'||e.kind==='note-off');
  const first=actual.find(e=>e.when!==null), expectedFirst=oracle.find(e=>e.when!==null);
  assert(first && expectedFirst,'Score playback must emit actual notes.');
  // A window starts playback on user input, unlike the CLI's initial time zero.
  // Allow exactly one clock-origin shift, bounded by the logged publications
  // immediately before/after the shared Sequencer's initial ReadClock effects.
  const origin=first.when-expectedFirst.when;
  const loading=report.events.find(e=>e.kind==='state'&&e.state==='Loading');
  const playing=report.events.find(e=>e.kind==='state'&&e.state==='Playing');
  assert(loading&&playing);
  assert(origin>=loading.audioTime-1e-10 && origin<=playing.audioTime+1e-10,'Playback origin must be the actual start clock.');
  function compare(a,b,index,clockOrigin=origin){
    assert.equal(a.kind,b.kind,`event ${index} kind`);assert.equal(a.midi,b.midi,`event ${index} MIDI`);
    if(b.kind==='note-on')assert.equal(a.velocity,b.velocity,`event ${index} velocity`);
    if(b.when===null)assert.equal(a.when,null,`event ${index} unscheduled release`);
    else assert(Math.abs(a.when-(b.when+clockOrigin))<1e-10,`event ${index} scheduled time`);
  }
  if(report.qa.mode==='Interactive') {
    assert(interactive);
    const loads=report.events.flatMap((event,index)=>event.kind==='state'&&event.state==='Loading'?[index]:[]);
    assert.equal(loads.length,2,'Interactive QA starts the score twice.');
    const firstPerformance=report.events.slice(loads[0],loads[1]).filter(e=>e.kind==='note-on'||e.kind==='note-off');
    assert.equal(firstPerformance.length,oracle.length);
    firstPerformance.forEach((event,index)=>compare(event,oracle[index],index));
    assert(report.events.slice(loads[0],loads[1]).some(e=>e.kind==='state'&&e.state==='Finished'));
    const secondEvents=report.events.slice(loads[1]);
    const secondPerformance=secondEvents.filter(e=>e.kind==='note-on'||e.kind==='note-off');
    const secondFirst=secondPerformance.find(e=>e.when!==null);
    assert(secondFirst);
    const secondOrigin=secondFirst.when-expectedFirst.when;
    const secondPlaying=secondEvents.find(e=>e.kind==='state'&&e.state==='Playing');
    assert(secondPlaying && secondOrigin>=report.events[loads[1]].audioTime-1e-10 && secondOrigin<=secondPlaying.audioTime+1e-10);
    const scheduled=secondPerformance.filter(e=>e.when!==null),expected=oracle.filter(e=>e.when!==null);
    assert(scheduled.length>0 && scheduled.length<expected.length,'Stop interrupts the second performance.');
    scheduled.forEach((event,index)=>compare(event,expected[index],index,secondOrigin));
    const release=secondPerformance.findIndex(e=>e.when===null);
    assert(release>=0 && secondPerformance.slice(release).every(e=>e.kind==='note-off'&&e.when===null));
    assert(!secondEvents.some(e=>e.kind==='state'&&e.state==='Finished'));
  } else if(report.qa.mode==='Complete') {
    assert.equal(actual.length,oracle.length,'The entire finite score must be emitted.');
    actual.forEach((event,index)=>compare(event,oracle[index],index));
    assert(report.events.some(e=>e.kind==='state'&&e.state==='Finished'));
  } else {
    const scheduled=actual.filter(e=>e.when!==null), expected=oracle.filter(e=>e.when!==null);
    assert(scheduled.length<expected.length,'Stop must interrupt the finite performance.');
    scheduled.forEach((event,index)=>compare(event,expected[index],index));
    const release=actual.findIndex(e=>e.when===null);
    if(release>=0)assert(actual.slice(release).every(e=>e.kind==='note-off'&&e.when===null),'Stop releases must not resume scheduling.');
    assert(!report.events.some(e=>e.kind==='state'&&e.state==='Finished'));
  }
} else {
  assert(!report.events.some(e=>e.kind==='note-on'||e.kind==='note-off'),'Input-only QA must not silently start the score.');
}
const file = readFileSync(wavPath);
assert.equal(file.toString('ascii',0,4),'RIFF');
assert.equal(file.readUInt32LE(4)+8,file.length);
assert.equal(file.toString('ascii',8,12),'WAVE');
const chunks = new Map();
for (let pos=12;pos<file.length;) {
  assert(pos+8<=file.length);
  const id=file.toString('ascii',pos,pos+4), n=file.readUInt32LE(pos+4);
  assert(pos+8+n<=file.length); assert(!chunks.has(id), `Duplicate ${id}`);
  chunks.set(id,file.subarray(pos+8,pos+8+n)); pos+=8+n+(n&1);
  assert(pos<=file.length);
}
const fmt=chunks.get('fmt '), fact=chunks.get('fact'), data=chunks.get('data');
assert(fmt && fact && data); assert.equal(fmt.length,16);
assert.equal(fmt.readUInt16LE(0),3); assert.equal(fmt.readUInt16LE(2),2);
assert.equal(fmt.readUInt32LE(4),report.device.sampleRate);
assert.equal(fmt.readUInt32LE(8),report.device.sampleRate*8);
assert.equal(fmt.readUInt16LE(12),8); assert.equal(fmt.readUInt16LE(14),32);
assert.equal(data.length%8,0);
const frames=data.length/8;
assert.equal(frames,report.capture.frames); assert.equal(frames,report.clock.renderedFrames);
assert.equal(report.capture.channels,2); assert.equal(report.capture.format,'IEEE-float32-WAV');
assert.equal(fact.readUInt32LE(0),frames);
let peak=0, square=0, left=0, right=0, hash=0xcbf29ce484222325n;
for (let offset=0;offset<data.length;offset+=4) {
  const value=data.readFloatLE(offset); assert(Number.isFinite(value));
  peak=Math.max(peak,Math.abs(value)); square+=value*value;
  if(offset%8===0) left+=value*value; else right+=value*value;
  for(let b=0;b<4;b++) hash=BigInt.asUintN(64,(hash^BigInt(data[offset+b]))*0x100000001b3n);
}
assert(peak>0 && left>0 && right>0, 'Both captured channels must contain real rendered audio.');
assert.equal(hash.toString(16).padStart(16,'0'),report.capture.fnv1a64);
assert.equal(peak,report.capture.peak);
assert(Math.abs(Math.sqrt(square/(frames*2))-report.capture.rms)<1e-12);
// This WAV is pre-monitor. An interactive quit may fade the device while
// the captured effect still rings. A naturally drained capture ends in silence.
if(!expectedFault && report.completion.tailsDrainedBeforeDeviceDrop) for(let offset=Math.max(0,data.length-256*8);offset<data.length;offset+=4) assert.equal(data.readFloatLE(offset),0,'Tail was not silent.');
const ui=report.window.ui;
if(report.persistence?.enabled) {
  const storage=report.persistence;
  assert.equal(storage.readError,null);assert.equal(storage.writeError,null);
  assert.equal(storage.failures,0);assert.equal(storage.discarded,false);
  assert.equal(storage.pending,false);assert.equal(storage.queuedTickets,0);
  assert.equal(storage.threadJoined,true);assert.equal(storage.savedLatest,true);
}
assert(ui.maxExpressionEnergy>0 && ui.maxPcmPeak>0);
assert(ui.injectedInput.length>0);
if(report.qa.mode==='Tracks') {
  assert(interactive && report.device.hardMuted && !report.device.monitorEnabled);
  assert.equal(ui.noteOns,4);assert.equal(ui.noteOffs,4);
  assert.equal(ui.playClicks,1);assert.equal(ui.stopClicks,1);
  assert(ui.loopCommands>=12);
  assert.equal(ui.continuousSession.playerAfterStop,true);
  assert.equal(report.looper.disposed,true);
  assert.equal(report.looper.notes.length,3);
  assert.deepEqual(report.looper.notes.map(n=>[n.track,n.midi,n.velocity]).sort(),[[0,48,.7],[0,50,.7],[1,48,.7]]);
  assert.equal(report.looper.state.tracks[0].notes,2);assert.equal(report.looper.state.tracks[1].notes,1);
  assert.equal(report.looper.state.tracks[0].muted,true);
  assert(ui.loopStates.some((s,i,a)=>s.notes===3 && a[i+1]?.notes===2 && a[i+2]?.notes===3),'Actual undo and redo must reach the GUI.');
  assert(ui.loopStates.some(s=>s.mode==='recording') && ui.loopStates.some(s=>s.mode==='overdubbing') && ui.loopStates.some(s=>s.mode==='paused'));
  const loopOns=report.events.filter(e=>e.kind==='loop-note-on');
  assert(loopOns.length>3 && loopOns.some(e=>e.track===0) && loopOns.some(e=>e.track===1));
  const mute=report.window.inputEvents.find(e=>e.command?.startsWith('Loop(Mute(0.0, true))'));
  assert(mute);
  assert(!loopOns.some(e=>e.track===0 && e.audioTime>mute.audioTime+256/report.device.sampleRate));
  assert.equal(report.completion.reason,'window-close');
  assert.equal(ui.layout.tracksOpen,true);
  assert.equal(ui.paper.error,null);assert.equal(ui.paper.disposed,true);
  assert.equal(ui.paper.surfaceLive,false);assert.equal(ui.paper.textureLive,false);
  assert.equal(ui.paper.received,report.window.visualLane.received);assert.equal(ui.paper.consumed,ui.paper.received);
}
if(report.qa.mode==='Restore') {
  assert(interactive && report.device.hardMuted && !report.device.monitorEnabled);
  assert.equal(ui.noteOns,1);assert.equal(ui.noteOffs,1);assert.equal(ui.loopCommands,2);
  assert.equal(ui.playClicks,0);assert.equal(ui.stopClicks,0);assert.equal(ui.closeRequests,1);
  assert.equal(report.completion.reason,'window-close');assert.equal(report.looper.disposed,true);
  assert.deepEqual(report.looper.notes.map(n=>[n.track,n.midi,n.velocity]).sort(),[[0,48,.7],[0,50,.7],[1,48,.7]]);
  assert.equal(report.looper.state.tracks[0].notes,2);assert.equal(report.looper.state.tracks[1].notes,1);
  assert.equal(report.looper.state.tracks[0].muted,true);
  assert(ui.loopStates.some(s=>s.mode==='paused' && s.notes===3));
  assert(ui.loopStates.some(s=>s.mode==='playing' && s.notes===3));
  const notes=report.events.filter(e=>e.kind==='loop-note-on');
  assert(notes.length>0 && notes.every(e=>e.track===1 && e.midi===48),'Restored loop plays its unmuted track.');
  assert.equal(report.persistence.enabled,true);assert.equal(report.persistence.restored,true);
  assert.equal(report.persistence.prepared,0);assert.equal(report.persistence.written,0);
  assert.equal(ui.layout.tracksOpen,true);assert.equal(ui.paper.error,null);assert.equal(ui.paper.disposed,true);
  assert.equal(ui.paper.surfaceLive,false);assert.equal(ui.paper.textureLive,false);
  assert.equal(ui.paper.received,report.window.visualLane.received);assert.equal(ui.paper.consumed,ui.paper.received);
}
if(report.qa.mode==='Interactive') {
  assert.equal(report.device.hardMuted,true);
  assert.equal(report.device.monitorEnabled,false);
  assert.equal(ui.playClicks,2); assert.equal(ui.stopClicks,1);
  assert.equal(ui.noteOns,2); assert.equal(ui.noteOffs,2);
  assert.equal(ui.closeRequests,1); assert.equal(ui.pointerCaptures,0);
  assert.deepEqual(ui.continuousSession,{finishedAndReady:true,playerAfterStop:true});
  assert.equal(report.window.interactive.stopWhilePlaying,1);
  assert.equal(report.completion.reason,'window-close');
  assert.equal(report.capture.stream.retention,'full');
  assert.equal(report.capture.stream.observedFrames,frames);
  assert.equal(report.capture.stream.retainedFrames,frames);
  assert.equal(report.capture.stream.retainedStartFrame,0);
  assert.equal(report.capture.stream.fnv1a64,report.capture.fnv1a64);
  assert.equal(report.traceRetention.bounded,true);
  assert.equal(report.traceRetention.eventRows,report.events.length,'This artifact requires a complete untruncated event trace.');
  assert.equal(report.traceRetention.commandRows,report.commands.length);
  if(ui.layout.presentation==='note-instrument') {
    assert.equal(ui.paper.error,null);
    assert.equal(ui.paper.received,report.window.visualLane.received);
    assert.equal(ui.paper.consumed,ui.paper.received);
    assert.equal(ui.paper.disposed,true);
    assert.equal(ui.paper.surfaceLive,false);
    assert.equal(ui.paper.textureLive,false);
    assert(ui.paper.uploads>0);
  }
}
if(report.qa.mode==='Complete') { assert.equal(ui.playClicks,1); assert.equal(report.completion.reason,'finished'); }
if(report.qa.mode==='Stop') { assert.equal(ui.playClicks,1); assert.equal(ui.stopClicks,1); assert.equal(ui.noteOns,1); assert.equal(report.completion.reason,'user-stop'); }
if(report.qa.mode==='CloseHeld') { assert.equal(ui.sawHeld,true); assert.equal(ui.closeRequests,1); assert.equal(report.completion.reason,'window-close'); }
if(report.qa.mode==='FocusLoss') { assert.equal(ui.sawFocusReleased,true); assert.equal(ui.noteOns,2); assert.equal(ui.closeRequests,1); }
if(report.qa.mode==='Keyboard') {
  assert.equal(ui.pointerCaptures,0);
  assert.equal(ui.playerEdgesTruncated,false);
  assert.equal(ui.focusReleases,1);
  assert.equal(ui.closeRequests,1);
  assert.equal(report.completion.reason,'window-close');
  assert.deepEqual(ui.playerEdges.map(({kind,midi})=>[kind,midi]),[
    ['on',60],['off',60],['on',64],['off',64],['on',61],['off',61],['on',60],['on',60],
  ]);
  assert.equal(ui.playerEdges[0].source,'computer');
  for(const index of [2,4,6,7])assert.equal(ui.playerEdges[index].source,'pointer');
  for(const [index,velocity] of [[0,.7],[2,.87],[4,.5125],[6,.87],[7,.87]])
    assert(Math.abs(ui.playerEdges[index].velocity-velocity)<1e-5,`strike ${index}`);
  // Binding the UI observations to real bus/DSP receipts prevents a purely
  // painted or command-only keyboard from satisfying this acceptance case.
  const uiStrikes=ui.playerEdges.filter(edge=>edge.kind==='on');
  const actual=report.commands.filter(command=>command.intent.kind==='start');
  const bus=report.events.filter(event=>event.kind==='voice-on');
  assert.equal(actual.length,uiStrikes.length);
  assert.equal(bus.length,uiStrikes.length);
  for(let index=0;index<uiStrikes.length;index++) {
    for(const value of [actual[index].intent,bus[index]]) {
      assert.equal(value.midi,uiStrikes[index].midi);
      assert.equal(value.velocity,uiStrikes[index].velocity);
    }
  }
  assert.equal(ui.layout.keyboard.length,25,'The default native window paints the shared two-octave layout.');
  assert.equal(ui.layout.keyboard.filter(key=>key.kind==='Black').length,10);
  const actions=ui.injectedInput.map(event=>event.action);
  assert.deepEqual(actions,['key-down','surface-c-down','key-up','surface-e-move','surface-sharp-move',
    'surface-sharp-deep','surface-outside','surface-up','surface-c-down','blur','focus','surface-up','surface-c-down','close']);
}
console.log(`PASS native window ${report.qa.mode}: ${frames} stereo frames, silent device, shared state/input and zero retained owners.`);
