// Original MIDI controls -> actual OS virtual ports -> native Rust recording.
(async()=>{
 const wait=ms=>new Promise(r=>setTimeout(r,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){if(native()?.error)throw Error(native().error);if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);}};
 const source=(action,port=0,bytes=[])=>invoke('desktop_qa_midi',{action,port,bytes});
 const close=action=>invoke('desktop_qa_close',{action});
 const result={success:false,phase:window.__noteMidiPhase,stages:[]};window.__noteMidiProgress=result;let blocked=false;
 // The saved Piano preference opens on the suite's Piano; Piano, Felt and Rhodes chosen later on purpose play as they
 // are, and the song reopens on the suite at their pad positions (tests/desktop/suite.js).
 const suite=window.__noteSuite;
 const data=()=>{const a=native().audio,l=a.loop;return{preferences:a.preferences,notes:l.notes,regions:l.regions,takes:l.takes,instruments:l.instruments,quantize:l.quantize,length:l.state.beats,cycle:l.state.cycle,tempo:l.tempo,controls:suite.trackControls(native())};};
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading,'native startup');const app=window.__vizi;
  check(native().hardMuted,'MIDI QA is silent');
  await until(()=>!!native().output?.name,'native output metadata');result.outputDevice=structuredClone(native().output);
  check(document.getElementById('audio-output-status').textContent.includes(native().output.name),'Original Devices card reports the actual native output');
  document.getElementById('field-device-tab-1').click();check(!document.getElementById('field-device-page-1').hidden,'Original Output tab');
  document.getElementById('field-device-tab-2').click();check(!document.getElementById('device-midi').hidden,'Original MIDI tab');
  check(app.ctx===null,'Native Devices card creates no browser audio context');
  if(result.phase==='reopen'){
   check(!native().midi.enabled&&!native().midi.held.length&&!native().audio.held,'Fresh process does not reconnect or hold notes');
   check(app.looper.state==='paused','Reopen paused');result.actual=data();check(JSON.stringify(result.actual)===JSON.stringify(suite.reopened(window.__noteMidiExpected)),'Native MIDI two-part recording restores exactly, on the suite');
  }else{
   const first=await source('create'),other=await source('create',1);
   // This private incognito profile remembers only our private source. Connecting
   // must not transiently select a keyboard belonging to the owner.
   localStorage.setItem('note.midi-device.v1',JSON.stringify({id:'',name:first.name}));
   document.querySelector('#scalemode-buttons [data-value="chromatic"]').click();document.querySelectorAll('#root-grid button')[0].click();
   document.getElementById('midi-connect').click();await until(()=>native().midi.input?.name===first.name,'original Connect MIDI control');
   check(document.getElementById('midi-status').textContent.includes(first.name),'Original connection status');
   const channel=document.getElementById('midi-channel');channel.value='1';channel.dispatchEvent(new Event('change',{bubbles:true}));await until(()=>native().midi.configuration.channel===1,'original channel selector');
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
   document.getElementById('midi-panic').click();await until(()=>!native().midi.sustain&&!native().midi.pedalled.length&&!native().audio.held,'original Panic lifts pedal');check(native().midi.wheel===2,'Original Panic preserves wheel');
   await source('send',0,[0xB1,121,0]);await until(()=>native().midi.wheel===0,'explicit controller reset centres wheel');
   result.stages.push('original connection/channel, note visuals, sustain, wheel, controls and controller-preserving lifecycle/Panic');
   check(await app.setTrackInstrument(1,'rhodes'),'Independent second-track sound before held targeting');
   document.querySelectorAll('#root-grid button')[2].click();await until(()=>native().midi.configuration.root===2,'transposed MIDI mapping');
   await source('send',0,[0x91,60,100]);await until(()=>native().midi.held.some(n=>n[1]===62),'held transposed note before track target change');
   app.looper.arm(1);await until(()=>app.looper.armed===1&&native().audio.instrument==='rhodes'&&!native().midi.held.length&&!app.bus.voiceAt(62),'Track target releases both native voice and MIDI ownership');
   app.noteOn(62,.7);await until(()=>!!app.bus.voiceAt(62),'later independent player note');document.getElementById('midi-panic').click();await wait(200);check(!!app.bus.voiceAt(62),'MIDI Panic cannot release a later non-MIDI note from stale track ownership');
   app.noteOff(62);await until(()=>!app.bus.voiceAt(62),'independent note release');await source('send',0,[0x81,60,0]);
   app.looper.arm(0);await until(()=>native().audio.instrument===suite.to('piano'),'first target restored');document.querySelectorAll('#root-grid button')[0].click();await until(()=>native().midi.configuration.root===0,'root restored');
   result.stages.push('held transposed MIDI across track/sound targeting and later independent player ownership');
   await source('send',0,[0x91,65,100]);await until(()=>native().midi.held.length===1,'held note before unplug');const oldId=native().midi.input.id;
   await source('drop');await until(()=>!native().midi.input&&!native().midi.held.length,'unplug releases held MIDI');
   check(native().midi.devices.some(d=>d.name===other.name),'Other source is present');check(native().midi.status.includes('Waiting'),'Does not switch to another source');
   await source('create');await until(()=>native().midi.input?.name===first.name,'chosen source reconnects by name');result.stages.push({name:'hotplug cleanup and chosen-device return',oldId,newId:native().midi.input.id});
   channel.value='all';channel.dispatchEvent(new Event('change',{bubbles:true}));await until(()=>native().midi.configuration.channel===null,'all channels');
   check(await app.setTrackInstrument(0,'waves'),'Waves selected for maximum-release passage');
   const release=document.getElementById('set-release');release.value='3000';release.dispatchEvent(new Event('input',{bubbles:true}));
   await until(()=>native().audio.preferences.releaseMs===3000,'original maximum release control');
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
   app.countIn=0;await until(()=>native().audio.click.countIn===0,'no count-in');check(await app.setTrackInstrument(0,'piano'),'Piano selected');
   app.looper.arm(0);app.looper.record();await until(()=>app.looper.state==='recording','Piano MIDI recording');
   for(const midi of [60,64]){
    if(midi===60)await source('send',0,[0xB0,64,127]);
    await source('send',0,[0x90,midi,100]);await until(()=>native().midi.held.some(n=>n[0]===midi),'Piano MIDI strike');await wait(230);await source('send',0,[0x80,midi,0]);await until(()=>!native().midi.held.length,'Piano MIDI release');
    if(midi===60){await until(()=>native().midi.pedalled.includes(60)&&native().audio.loop.pass.some(n=>n.midi===60&&n.open),'Original sustain recording remains open after finger lift');await wait(180);await source('send',0,[0xB0,64,0]);await until(()=>!native().midi.pedalled.length,'Recording pedal lifts');}
   }
   app.looper.finish();await until(()=>app.looper.state==='playing','Piano finish');app.looper.stop();await until(()=>app.looper.state==='paused','Piano pause');
   const piano=structuredClone(native().audio.loop.notes.filter(n=>n.track===0));check(piano.length===2,'Two native MIDI Piano notes');
   app.looper.arm(1);await until(()=>app.looper.armed===1,'Felt target');check(await app.setTrackInstrument(1,'lofi'),'Felt selected');app.looper.record();await until(()=>app.looper.state==='overdubbing','Felt MIDI recording');
   const count=native().midi.messages;await source('sequence');
   const blackoutStart=performance.now();while(performance.now()-blackoutStart<1500){} // All frontend tasks are blocked; the OS source and native owner continue.
   await source('complete');await until(()=>native().midi.messages>=count+4&&!native().midi.held.length,'native MIDI during frontend blackout');
   app.looper.finish();await until(()=>app.looper.state==='playing','Felt finish');app.looper.stop();await until(()=>app.looper.state==='paused','Felt pause');
   check(JSON.stringify(native().audio.loop.notes.filter(n=>n.track===0))===JSON.stringify(piano),'MIDI overdub preserves Piano');
   const felt=native().audio.loop.notes.filter(n=>n.track===1);check(felt.length===2&&felt.every(n=>[60,67].includes(n.midi)&&n.duration>0),'Two Felt notes recorded while frontend tasks were blocked');
   result.stages.push('Piano MIDI part and Felt MIDI overdub during 1.5-second frontend blackout');
   await invoke('desktop_save');await invoke('desktop_qa_storage_fault',{blocked:true});blocked=true;app.setTempo(149);await until(()=>!!native().storage.error,'expected file failure');
   await close('close');for(let n=0;n<300;n++){if((await close('status')).phase==='decision')break;await wait(30);}check((await close('status')).phase==='decision','Save failure keeps window open');
   await source('send',0,[0x90,74,100]);await wait(300);check(!native().midi.held.length&&!native().audio.held,'MIDI cannot enter after the closing save barrier');
   await close('keepOpen');await until(()=>native().ready,'Keep open restores input');await invoke('desktop_qa_storage_fault',{blocked:false});blocked=false;
   await source('send',0,[0x90,76,100]);await until(()=>native().midi.held.some(n=>n[0]===76),'MIDI resumes after Keep open');document.getElementById('midi-panic').click();await until(()=>!native().midi.held.length,'original MIDI panic');
   app.setTempo(137);await until(()=>native().audio.loop.tempo===137,'restore tempo');app.looper.arm(0);await until(()=>native().audio.instrument==='piano','Piano target before reopen');
   document.getElementById('midi-disconnect').click();await until(()=>!native().midi.enabled,'original Disconnect');unsubscribe();await source('drop');await source('drop',1);
   result.stages.push('closing-save input barrier, Keep open recovery, original Panic and Disconnect');await invoke('desktop_save');result.expected=data();
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!native().error&&!native().receipts.fault,'Healthy native MIDI delivery');result.success=true;
 }catch(error){result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();if(blocked){try{await invoke('desktop_qa_storage_fault',{blocked:false});}catch{}}try{if((await close('status')).phase==='decision')await close('keepOpen');}catch{}}
 await invoke('desktop_qa_finish',{value:result});
})();
