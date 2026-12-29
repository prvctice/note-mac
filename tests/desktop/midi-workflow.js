// Original MIDI controls -> actual OS virtual ports -> native Rust recording.
(async()=>{
 const wait=ms=>new Promise(r=>setTimeout(r,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){if(native()?.error)throw Error(native().error);if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);}};
 const source=(action,port=0,bytes=[])=>invoke('desktop_qa_midi',{action,port,bytes});
 const close=action=>invoke('desktop_qa_close',{action});
 const result={success:false,phase:window.__noteMidiPhase,stages:[]};window.__noteMidiProgress=result;let blocked=false;
 const suite=window.__noteSuite;
 // Only the song's tracks are serialized. Empty engine slots and the four
 // live sound readouts are derived on open. Compare the actual saved
 // instrument settings, controls, arrangement and note timings instead.
 const data=()=>{
  const a=native().audio,l=a.loop,n=l.state.tracksInUse;
  const {attackMs,releaseMs,brightness,reverb,...preferences}=a.preferences;
  return {preferences,notes:l.notes,regions:l.regions,takes:l.takes,instruments:l.instruments.slice(0,n),
   quantize:l.quantize.slice(0,n),length:l.state.beats,cycle:l.state.cycle,tempo:l.tempo,controls:suite.trackControls(native()).slice(0,n)};
 };
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading,'native startup');const app=window.__vizi;
  check(native().hardMuted,'MIDI QA is silent');
  await until(()=>!!native().output?.name,'native output metadata');result.outputDevice=structuredClone(native().output);
  if (result.phase === 'controllers') {
   // Dedicated hard-muted QA. Use a private CoreMIDI source, never whichever
   // physical keyboard happens to be connected to this machine.
   const port = await source('create');
   await window.NoteDesktop.send({type:'midiConnect',off:[],on:[]});
   await until(()=>native().midi.inputs.some(i=>i.name===port.name),'connect private MIDI input');
   const view=()=>JSON.parse(localStorage.getItem('note.panel-bridge.v1')).controllers;
   await until(()=>view()?.device===port.name,'controller bridge');
   // Watch as the Controllers page does: what a knob did is published only while a page shows it.
   window.dispatchEvent(new StorageEvent('storage',{key:'note.panel-ask.v1',newValue:JSON.stringify({bridge:'controllers',action:'watch',args:[true],id:'qa-watch'})}));
   const knob=document.querySelector('[data-midi-target=k1]');
   check(knob,'Sound knob learn target');
   const dial=()=>Number(document.querySelector('#set-k1').value),at=v=>Math.abs(dial()-v/127)<.006;
   const turn=async(...values)=>{for(const v of values)await source('send',0,[176,74,v]);};
   // The knob stands on one side of the setting: an absolute knob takes the control over only as it passes it.
   const rest=dial(),side=rest*127>40?20:107,past=side===20?107:20;
   knob.dispatchEvent(new PointerEvent('pointerdown',{button:0,bubbles:true,altKey:true}));
   await until(()=>view().learning==='k1','arm Learn');
   await turn(side);
   await until(()=>view().assignments['0/74']?.target==='k1','learn CC74');
   const heard=native().midi.messages;await turn(side===20?22:105);
   await until(()=>native().midi.messages>heard&&/ · move (up|down) to \d+/.test(view().result||''),'the knob says where the setting is');
   await wait(250);check(dial()===rest,'A learned knob leaves Sound where it is until it passes it: '+dial());
   await turn(past);await until(()=>at(past),'Sound followed CC74 once it passed the setting');
   // A fast sweep to both ends, then a rest and a jump: the knob that has the control keeps it.
   await turn(...Array.from({length:64},(_,i)=>i*2),127);await until(()=>at(127),'a fast sweep up reaches the top');
   await turn(...Array.from({length:64},(_,i)=>126-i*2));await until(()=>at(0),'a fast sweep down reaches the bottom');
   await wait(900);await turn(91);await until(()=>at(91),'Sound followed CC74 after a rest');
   await until(()=>Math.abs((native().soundFields.tracks[0].controls?.values?.k1??-1)-91/127)<.006,'the engine has the knob\'s value');
   result.stages.push('CoreMIDI CC74 learned and moved Sound knob 1');
   await source('send',0,[144,60,96]);
   await until(()=>native().midi.held.some(n=>n[0]===60),'keyboard note');
   await source('send',0,[128,60,0]);
   await until(()=>!native().midi.held.length,'key released');
   // A pitch wheel kept moving while a four-beat loop records take after take: every take keeps the whole movement,
   // also one whose first packet was heard just before the loop came round.
   const looper=window.__vizi.looper;window.__vizi.countIn=0;
   await window.NoteDesktop.send({type:'countIn',bars:0});await window.NoteDesktop.send({type:'tempo',bpm:120});
   await until(()=>native().audio.loop.tempo===120,'tempo');
   const key=async()=>{await source('send',0,[144,60,90]);await wait(150);await source('send',0,[128,60,0]);};
   looper.record();await until(()=>looper.state==='recording','first take');await key();await wait(1650);
   looper.finish();await until(()=>looper.state==='playing','the loop');
   looper.record();await until(()=>looper.state==='overdubbing','takes');
   for(let i=0,start=performance.now(),struck=0;performance.now()-start<9000;i++){
    const bend=Math.round((1-Math.cos(i/30))*8191);await source('send',0,[224,bend&127,bend>>7]);
    if(performance.now()-start>700+struck*1000){struck++;key();}
    await wait(8);
   }
   looper.finish();await until(()=>looper.state==='playing','takes finished');looper.stop();await until(()=>looper.state==='paused','stopped');
   result.takes=looper.snapshot().layers.filter(l=>l.take).map(l=>({take:l.take,span:l.span,wheels:(l.wheels||[]).map(w=>w.beat)}));
   const whole=result.takes.slice(1,-1);check(whole.length>=2,'The loop came round: '+result.takes.length);
   for(const {take,wheels} of whole){
    const gap=Math.max(...[...wheels,4].map((b,i)=>b-(wheels[i-1]??0)));
    check(gap<.5,'Take '+take+' keeps its wheel movement: '+wheels.length+' points, '+gap.toFixed(2)+' beats without one');
   }
   result.stages.push('a moving pitch wheel is whole in every take of a loop');
   await window.NoteDesktop.send({type:'midiDisconnect'});
   await until(()=>!native().midi.enabled,'disconnect');
   await source('drop');
   result.stages.push('note, release and disconnect');
  } else {
  const send = message => window.NoteDesktop.send(message);
  const configure = patch => send({type:'midiConfigure',configuration:{...native().midi.configuration,...patch}});
  const panic = () => send({type:'midiPanic'});
  check(native().output.sampleRate>0 && native().output.channels>0,'Output metadata available');
  if(result.phase==='reopen'){
   check(!native().midi.enabled&&!native().midi.held.length&&!native().audio.held,'Fresh process does not reconnect or hold notes');
   check(app.looper.state==='paused','Reopen paused');result.actual=data();
   const expected=suite.reopened(window.__noteMidiExpected);
   check(result.actual.notes.length===4&&result.actual.instruments.length===2,'Both recorded parts restored');
   for(const key of Object.keys(expected))check(JSON.stringify(result.actual[key])===JSON.stringify(expected[key]),'MIDI recording restored '+key);
   result.stages.push('two parts reopened with all pitches, velocities, timing, controls and loop range');
  }else{
   const first=await source('create'),other=await source('create',1);
   // Name the virtual port before opening MIDI, even with real keyboards present.
   await configure({inKey:false,root:0,channel:1});
   await until(()=>native().midi.configuration.channel===1,'channel selector');
   await send({type:'midiConnect',off:[],on:[]});
   await until(()=>native().midi.inputs.some(i=>i.name===first.name),'private keyboard');
   check(native().midi.status.includes(first.name),'Connection status');
   await source('send',0,[0x90,60,100]);await wait(250);check(!native().midi.held.length,'Wrong channel is ignored');
   const observed=[];const unsubscribe=app.bus.subscribe({name:'native MIDI QA',pedal:e=>observed.push(['pedal',e.value]),bend:e=>observed.push(['bend',e.semitones]),control:e=>observed.push([e.type,e.number])});
   await source('send',0,[0x91,60,100]);await until(()=>native().midi.held.some(n=>n[0]===60)&&app.activeNotes.has(60),'native note and original visual');
   await source('send',0,[0xE1,127,127]);await until(()=>native().midi.wheel===2,'native wheel');
   await source('send',0,[0xB1,64,127]);await until(()=>native().midi.sustain,'native pedal');await source('send',0,[0x81,60,0]);
   await until(()=>native().midi.pedalled.includes(60)&&!native().midi.held.length,'finger lifts under sustain');check(app.bus.voiceAt(60),'Sustain keeps native player voice');
   await source('send',0,[0xB1,121,0]);await until(()=>!native().midi.sustain&&native().midi.wheel===0&&!app.bus.voiceAt(60),'reset controllers lifts pedal and centres wheel');
   await source('send',0,[0xB1,74,90,0xC1,127]);await until(()=>observed.some(e=>e[0]==='cc'&&e[1]===74)&&observed.some(e=>e[0]==='program'&&e[1]===127),'original control destination');
   check(observed.some(e=>e[0]==='pedal')&&observed.some(e=>e[0]==='bend'&&e[1]===2),'Pedal and bend feedback delivered');
   await source('send',0,[0x91,62,100,0xE1,127,127,0xB1,64,127]);await until(()=>native().midi.wheel===2&&native().midi.sustain&&native().midi.held.length===1,'controllers before lifecycle cleanup');
   app.releaseAllNotes(true);await until(()=>!native().midi.held.length&&!native().audio.held,'lifecycle release');check(native().midi.wheel===2&&native().midi.sustain,'Original lifecycle reset preserves physical controller state');
   await source('send',0,[0x91,63,100,0x81,63,0]);await until(()=>native().midi.pedalled.includes(63),'sustain remains active for the next note');
   await panic();await until(()=>!native().midi.sustain&&!native().midi.pedalled.length&&!native().audio.held,'MIDI Panic lifts pedal');check(native().midi.wheel===2,'Original Panic preserves wheel');
   await source('send',0,[0xB1,121,0]);await until(()=>native().midi.wheel===0,'explicit controller reset centres wheel');
   result.stages.push('private connection/channel, note visuals, sustain, wheel, controls and controller-preserving lifecycle/Panic');
   if(app.looper.tracksInUse<2) { app.looper.addTrack(); await until(()=>app.looper.tracksInUse===2,'second track available'); }
   check(await app.setTrackInstrument(1,'rhodes'),'Independent second-track sound before held targeting');
   await configure({root:2});await until(()=>native().midi.configuration.root===2,'transposed MIDI mapping');
   await source('send',0,[0x91,60,100]);await until(()=>native().midi.held.some(n=>n[1]===62),'held transposed note before track target change');
   app.looper.arm(1);await until(()=>app.looper.armed===1&&native().audio.instrument==='rhodes'&&!native().midi.held.length&&!app.bus.voiceAt(62),'Track target releases both native voice and MIDI ownership');
   app.noteOn(62,.7);await until(()=>!!app.bus.voiceAt(62),'later independent player note');await panic();await wait(200);check(!!app.bus.voiceAt(62),'MIDI Panic cannot release a later non-MIDI note from stale track ownership');
   app.noteOff(62);await until(()=>!app.bus.voiceAt(62),'independent note release');await source('send',0,[0x81,60,0]);
   app.looper.arm(0);await until(()=>native().audio.instrument===suite.to('piano'),'first target restored');await configure({root:0});await until(()=>native().midi.configuration.root===0,'root restored');
   result.stages.push('held transposed MIDI across track/sound targeting and later independent player ownership');
   await source('send',0,[0xB1,64,127,0x91,65,100]);await until(()=>native().midi.held.length===1&&native().midi.sustain,'held note with pedal before unplug');const picked=()=>native().midi.inputs.find(i=>i.name===first.name);const oldId=picked().id;
   await source('drop');await until(()=>!picked()&&!native().midi.held.length&&!native().midi.sustain&&!native().midi.pedalled.length&&!native().audio.held,'unplug releases held MIDI and pedal');
   check(native().midi.devices.some(d=>d.name===other.name),'Other source is present');check(native().midi.waiting.some(d=>d.name===first.name),'Waits for the one that left');
   await source('create');await until(()=>native().midi.inputs.some(i=>i.name===first.name),'the source returns');result.stages.push({name:'hotplug cleanup and chosen-device return',oldId,newId:picked().id});
   await configure({channel:null});await until(()=>native().midi.configuration.channel===null,'all channels');
   check(await app.setTrackInstrument(0,'waves'),'Waves selected for maximum-release passage');
   const prefs=native().audio.preferences;
   await send({type:'sound',attack:prefs.attackMs/1000,release:3,brightness:prefs.brightness/8500,volume:prefs.volume,reverb:prefs.reverb});
   await until(()=>native().audio.preferences.releaseMs===3000,'maximum release');
   const passageMessages=native().midi.messages,passageVoices=native().receipts.voiceOn;
   await source('glissando');await source('complete');
   await until(()=>native().midi.messages>=passageMessages+200&&!native().midi.held.length&&!native().audio.held,'100-note OS MIDI passage');
   await until(()=>native().receipts.voiceOn>=passageVoices+100,'all rapid strikes reach original note events');
   check(!native().error&&!native().receipts.fault,'Overlapping release tails cannot terminate the music owner');
   result.stages.push('100-note OS MIDI passage at maximum release, with all native strike receipts');
   const chordMessages=native().midi.messages,chordVoices=native().receipts.voiceOn;
   await source('chords');await source('complete');
   await until(()=>native().midi.messages>=chordMessages+192&&!native().midi.held.length&&!native().audio.held,'five full-polyphony chord retriggers');
   await until(()=>native().receipts.voiceOn>=chordVoices+160,'all 160 chord strikes reach original note events');
   result.stages.push('five 32-note OS MIDI chord retriggers with all strike receipts');
   app.countIn=0;await until(()=>native().audio.click.countIn===0,'no count-in');check(await app.setTrackInstrument(0,'note-piano'),'Piano selected');
   // Let NOTE apply Normal to this new port automatically. Change the
   // response after recording to verify the take keeps its played velocity.
   const linear=Array.from({length:127},(_,i)=>i+1);
   // Route the private input's CC1 just like the MiniLab, without
   // configuring or sending any messages to an attached keyboard.
   await send({type:'midiModulation',device:(({id,name})=>({id,name}))(native().midi.inputs[0]),channels:1});
   app.looper.arm(0);app.looper.record();await until(()=>app.looper.state==='recording','Piano MIDI recording');
   for(const midi of [60,64]){
    if(midi===60)await source('send',0,[0xB0,64,127]);
    await source('send',0,[0x90,midi,98]);await until(()=>native().midi.held.some(n=>n[0]===midi),'Piano MIDI strike');
    if(midi===60){
     await wait(65);await source('send',0,[0xe0,35,101,0xb0,1,105]);
     await wait(90);await source('send',0,[0xe0,0,64,0xb0,1,0]);await wait(75);
    }else await wait(230);
    await source('send',0,[0x80,midi,0]);await until(()=>!native().midi.held.length,'Piano MIDI release');
    if(midi===60){await until(()=>native().midi.pedalled.includes(60)&&native().audio.loop.pass.some(n=>n.midi===60&&n.open),'Original sustain recording remains open after finger lift');await wait(180);await source('send',0,[0xB0,64,0]);await until(()=>!native().midi.pedalled.length,'Recording pedal lifts');}
   }
   app.looper.finish();await until(()=>app.looper.state==='playing','Piano finish');app.looper.stop();await until(()=>app.looper.state==='paused','Piano pause');
   const piano=structuredClone(native().audio.loop.notes.filter(n=>n.track===0));check(piano.length===2&&piano.map(n=>n.midi).join(',')==='60,64'&&piano.every(n=>n.duration>0),'Two native MIDI Piano notes');
   check(piano.every(n=>Math.round(n.velocity*127)===75),'Adjusted piano velocity recorded exactly once');
   await send({type:'midiModulation',device:(({id,name})=>({id,name}))(native().midi.inputs[0]),channels:0});
   await send({type:'midiVelocity',device:(({id,name})=>({id,name}))(native().midi.inputs[0]),curve:linear});
   result.stages.push('Normal preset recorded raw 98 as 75 before switching to linear');
   check(app.looper.setCycle(0,4),'Select four-beat loop');
   await until(()=>native().audio.loop.state.cycle.end===4,'four-beat loop');
   app.looper.play();await until(()=>app.looper.state==='playing','play recorded piano');
   await until(()=>native().audio.loop.state.beat>3,'playhead reaches end of bar');
   await until(()=>native().audio.loop.state.beat<1&&app.activeNotes.get(60)?.voices?.get('loop:0'),'cycle wraps and plays recorded piano');
   result.stages.push('four-beat cycle replays the recorded piano');
   app.looper.stop();await until(()=>app.looper.state==='paused','stop playback');
   app.looper.arm(1);await until(()=>app.looper.armed===1,'Electric piano target');check(await app.setTrackInstrument(1,'note-electric-piano'),'Electric piano selected');app.looper.record();await until(()=>app.looper.state==='overdubbing','Electric piano MIDI recording');
   const count=native().midi.messages;await source('sequence');
   const blackoutStart=performance.now();while(performance.now()-blackoutStart<1500){} // All frontend tasks are blocked; the OS source and native owner continue.
   await source('complete');await until(()=>native().midi.messages>=count+4&&!native().midi.held.length,'native MIDI during frontend blackout');
   app.looper.finish();await until(()=>app.looper.state==='playing','Electric piano finish');app.looper.stop();await until(()=>app.looper.state==='paused','Electric piano pause');
   check(JSON.stringify(native().audio.loop.notes.filter(n=>n.track===0))===JSON.stringify(piano),'MIDI overdub preserves Piano');
   const overdub=native().audio.loop.notes.filter(n=>n.track===1);check(overdub.length===2&&overdub.map(n=>n.midi).sort().join(',')==='60,67'&&overdub.every(n=>n.duration>0),'Two Electric piano notes recorded while frontend tasks were blocked');
   result.stages.push('Piano MIDI part and Electric piano MIDI overdub during 1.5-second frontend blackout');
   await invoke('desktop_save');await invoke('desktop_qa_storage_fault',{blocked:true});blocked=true;app.setTempo(149);await until(()=>!!native().storage.error,'expected file failure');
   await close('close');for(let n=0;n<300;n++){if((await close('status')).phase==='decision')break;await wait(30);}check((await close('status')).phase==='decision','Save failure keeps window open');
   await source('send',0,[0x90,74,100]);await wait(300);check(!native().midi.held.length&&!native().audio.held,'MIDI cannot enter after the closing save barrier');
   await close('keepOpen');await until(()=>native().ready,'Keep open restores input');await invoke('desktop_qa_storage_fault',{blocked:false});blocked=false;
   await source('send',0,[0x90,76,100]);await until(()=>native().midi.held.some(n=>n[0]===76),'MIDI resumes after Keep open');await panic();await until(()=>!native().midi.held.length,'MIDI panic');
   app.setTempo(137);await until(()=>native().audio.loop.tempo===137,'restore tempo');app.looper.arm(0);await until(()=>native().audio.instrument==='note-piano','Piano target before reopen');
   await send({type:'midiDisconnect'});await until(()=>!native().midi.enabled,'MIDI Disconnect');unsubscribe();await source('drop');await source('drop',1);
   result.stages.push('closing-save input barrier, Keep open recovery, MIDI Panic and Disconnect');await invoke('desktop_save');result.expected=data();
  }
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!native().error&&!native().receipts.fault,'Healthy native MIDI delivery');result.success=true;
 }catch(error){result.error=String(error);result.stack=error.stack;result.diagnostics=window.NoteDesktop?.diagnostics();if(blocked){try{await invoke('desktop_qa_storage_fault',{blocked:false});}catch{}}try{if((await close('status')).phase==='decision')await close('keepOpen');}catch{}}
 await invoke('desktop_qa_finish',{value:result});
})();
