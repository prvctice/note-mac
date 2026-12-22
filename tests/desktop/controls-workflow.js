// The Sound panel's stock instruments with their pads, knobs and square, the original organ controls, mixer and Play
// controls. Old ids chosen on purpose (setTrackInstrument) play as they are; a song saved with them reopens on the
// suite at the old sounds' pad positions (tests/desktop/suite.js).
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
 const check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){
  if(native()?.error)throw Error(native().error);if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);
 }};
 const prefs=()=>native().audio.preferences,loop=()=>native().audio.loop;
 const near=(a,b,tolerance=1e-6)=>Math.abs(a-b)<tolerance;
 const click=(id,value)=>{const b=document.querySelector('#'+id+' [data-value="'+value+'"]');check(b,'Control '+id+'/'+value);b.click();};
 const range=(id,value)=>{const input=document.getElementById(id);check(input,'Range '+id);input.value=String(value);input.dispatchEvent(new Event('input',{bubbles:true}));};
 const suite=window.__noteSuite;
 // Only the song's instruments are serialized. Unused engine slots get fresh defaults on reopen.
 const saved=()=>({preferences:prefs(),countIn:native().audio.click.countIn,click:native().audio.click.enabled,
  tracksInUse:loop().state.tracksInUse,instruments:loop().instruments.slice(0,loop().state.tracksInUse),
  notes:loop().notes,regions:loop().regions,takes:loop().takes,length:loop().state.beats,cycle:loop().state.cycle,quantize:loop().quantize,tempo:loop().tempo,
  muted:loop().state.tracks.map(t=>t.muted),soloed:loop().state.tracks.map(t=>t.soloed),controls:suite.trackControls(native())});
 const result={success:false,phase:window.__noteControlsPhase,stages:[]};window.__noteControlsProgress=result;
 try {
  await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized&&!native().storage.loading,'native startup');
  check(native().hardMuted,'Controls QA must be silent');const app=window.__vizi;
  if(result.phase==='reopen') {
   // Saved on an old id, a track reopens on its suite instrument at the old sound's pad position.
   const expected=suite.reopened(window.__noteControlsExpected),old=window.__noteControlsExpected.instruments[1];
   // The restored sounds are published just after the song.
   // Startup leaves the outgoing sound under the old piano no track can choose; the suite's own are what a song has.
   const kept=()=>{const now=structuredClone(saved());if(!expected.preferences.instrumentSounds.piano)delete now.preferences.instrumentSounds.piano;return now;};
   await until(()=>JSON.stringify(result.actual=kept())===JSON.stringify(expected),'All sound, organ, mixer and track controls survive process reopen');
   check(app.looper.state==='paused' && native().audio.held===0,'Paused clean restore');
   if(suite.controls(old)){
    app.looper.arm(1);await until(()=>native().audio.instrument===suite.to(old),'restored second-track sound');
    check(JSON.stringify(suite.trackControls(native())[1])===JSON.stringify(suite.controls(old)),'Restored '+old+' opens on '+suite.to(old)+' at its pad position');
    app.looper.arm(0);await until(()=>native().audio.instrument===loop().instruments[0],'first track target restored');
    result.stages.push('restored second-track sound recall');
   }
  } else if(result.phase==='parallel-tracks') {
   const {state,notes}=loop();
   check(state.tracksInUse===4&&notes.length===64&&[0,1,2,3].every(track=>
    [0,2].every(beat=>notes.filter(n=>n.track===track&&n.beat===beat).length===8)),
    'Four tracks loaded with two eight-note chords each');
   const play=document.getElementById('display-play'),onsets=native().receipts.voiceOn;
   play.click();await until(()=>app.looper.state==='playing','native rail Play');
   const start=native().audio.time;
   await until(()=>native().audio.time>=start+2.2&&native().receipts.voiceOn>=onsets+32,'four-track chords through the audio device');
   play.click();await until(()=>app.looper.state==='paused','native rail Stop');
   await invoke('desktop_save');result.expected=saved();
   result.stages.push('Played and saved four simultaneous instrument tracks');
  } else if(result.phase==='record-controls') {
   result.workflow='record-controls';
   const record=document.getElementById('display-record'),play=document.getElementById('display-play');
   record.click();await until(()=>loop().state.waiting&&record.getAttribute('aria-pressed')==='true','rail Record arms the native first take');
   check(document.getElementById('record-menu').inert&&!app.recordingActive,'Track Record cannot enter unavailable media capture');
   check(play.getAttribute('aria-label')==='Stop'&&play.getAttribute('aria-disabled')==='false','Stop is available while waiting for the first note');
   play.click();await until(()=>!loop().state.waiting&&record.getAttribute('aria-pressed')==='false','Stop cancels an empty armed take');
   app.countIn=1;await until(()=>native().audio.click.countIn===1,'one-bar count-in');
   record.click();await until(()=>loop().state.countIn,'rail count-in');
   record.click();await until(()=>!loop().state.countIn&&record.getAttribute('aria-pressed')==='false','Record cancels count-in');
   app.countIn=0;await until(()=>native().audio.click.countIn===0,'count-in off');
   document.getElementById('tracks-toggle').click();
   for(const [track,instrument,midi] of [[0,'note-piano',60],[1,'note-electric-piano',67]]){
    document.querySelector('.tracks-head[data-track="'+track+'"] .tracks-name').click();await until(()=>app.looper.armed===track,'track target '+track);
    check(await app.setTrackInstrument(track,instrument),'Prepared '+instrument);
    record.click();await until(()=>record.getAttribute('aria-pressed')==='true','rail records '+instrument);
    app.noteOn(midi,.7);await until(()=>app.activeNotes.has(midi),'live '+instrument);await wait(300);app.noteOff(midi);
    await until(()=>!app.bus.voiceAt(midi),'release '+instrument);
    (track?play:record).click();await until(()=>app.looper.state==='paused'&&record.getAttribute('aria-pressed')==='false','rail stops '+instrument);
    check(loop().notes.filter(n=>n.track===track&&n.midi===midi).length===1,'Exactly one '+instrument+' note committed');
   }
   check(loop().notes.length===2&&loop().instruments[0]==='note-piano'&&loop().instruments[1]==='note-electric-piano','Independent Piano and Electric piano parts');
   // The original Stop button treats a second click within 400 ms as locate(0).
   await wait(450);play.click();await until(()=>app.looper.state==='playing','rail plays both parts');play.click();await until(()=>app.looper.state==='paused','rail pauses both parts');
   document.querySelector('.tracks-head[data-track="0"] .tracks-name').click();await until(()=>app.looper.armed===0&&native().audio.instrument==='note-piano','first target before save');
   result.stages.push('Original Record/Stop controls: first-note cancel, count-in cancel, independent Piano/Electric piano recording and playback');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='setup-refusal') {
   const before=structuredClone(await window.NoteDesktop.captureMusic()),presentation=structuredClone(app.captureSetup());
   check(before.arrangement.document.layers.reduce((n,l)=>n+l.notes.length,0)===4,'Existing two-track arrangement');
   const replacement=structuredClone(presentation);replacement.settings.bpm=149;replacement.settings.volume=.31;
   replacement.settings.instrument='organ';replacement.settings.world='signal';
   replacement.loop.layers[0].notes[0].midi=99;
   let refused;try{await app.restoreSetup(replacement);}catch(error){refused=String(error);}
   const after=await window.NoteDesktop.captureMusic();
   result.refusal=refused;result.before=before;result.after=after;
   check(refused?.includes('Native setup recall is not connected yet'),'Unconnected native setup restore rejects explicitly');
   check(JSON.stringify(after)===JSON.stringify(before),'Refused setup leaves the complete native musical capture unchanged');
   check(JSON.stringify(app.captureSetup())===JSON.stringify(presentation),'Refused setup leaves original presentation and settings unchanged');
   check(!app.activeNotes.size&&!native().audio.held,'Refused setup leaves no new held notes');
   result.stages.push('Public setup recall refuses before any partial native or presentation mutation');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='dense') {
   check(loop().notes.length===5000&&loop().state.beats===4096,'Complete two-track dense fixture restored');
   check(await app.setTrackInstrument(0,'note-piano'),'Piano prepared');check(await app.setTrackInstrument(1,'note-electric-piano'),'Electric piano prepared');
   const original=structuredClone(loop().notes);app.looper.play();await until(()=>app.looper.state==='playing','dense arrangement plays');
   const clock=native().audio.time,voices=native().receipts.voiceOn,documents=window.NoteDesktop.diagnostics().lanes.state.documents;
   await until(()=>native().audio.time>=clock+6&&native().receipts.voiceOn>=voices+12,'dense native playback advances');
   check(window.NoteDesktop.diagnostics().lanes.state.documents===documents,'Playback does not retransmit a 5000-note document on transport updates');
   check(JSON.stringify(loop().notes)===JSON.stringify(original),'Dense playback preserves every note');
   result.stages.push({name:'5000-note native playback with transport-only deltas',audioAdvanced:native().audio.time-clock,voiceReceipts:native().receipts.voiceOn-voices,documentPublications:documents});
   app.looper.stop();await until(()=>app.looper.state==='paused','dense playback pauses');
   const last=original.at(-1);app.timeline.select({kind:'notes',ids:[last.id]});check(app.timeline.run('nudge:ArrowUp').done,'Original timeline admits edit near song end');
   await until(()=>loop().notes.find(n=>n.id===last.id)?.midi===last.midi+1,'last note edit acknowledged');
   app.looper.undo();await until(()=>JSON.stringify(loop().notes)===JSON.stringify(original),'one Undo restores the dense arrangement');
   app.looper.redo();await until(()=>loop().notes.find(n=>n.id===last.id)?.midi===last.midi+1,'Redo restores the far-end edit');
   check(loop().notes.length===5000&&new Set(loop().notes.map(n=>n.id)).size===5000,'Dense history keeps exact note counts and unique identities');
   const receipt=await window.NoteDesktop.captureLoop(),setup=app.captureSetup();
   check(receipt.document.layers.reduce((n,l)=>n+l.notes.length,0)===5000,'Ordered capture includes every dense note');
   check(JSON.stringify(receipt.document)===JSON.stringify(setup.loop),'Original setup capture matches the complete dense native document');
   result.stages.push('far-end original timeline edit, grouped history and complete setup/native capture');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='monitoring') {
   // Mute and solo close a track's strip: its held note goes on unheard and is heard again from where it is.
   const initial=structuredClone(saved()),voice=(midi,owner)=>app.activeNotes.get(midi)?.voices?.get(owner);
   const events=[],unsubscribe=app.bus.subscribe({name:'native track monitoring QA',voiceOn:e=>events.push({on:true,owner:e.owner,midi:e.midi,at:e.at}),voiceOff:e=>events.push({on:false,owner:e.owner,midi:e.midi,at:e.at})});
   check(await app.setTrackInstrument(0,'note-organ'),'Organ prepared');check(await app.setTrackInstrument(1,'note-strings'),'Strings prepared');
   await window.NoteDesktop.send({type:'metering',enabled:true});
   const level=track=>native().audio.meters?.[track]?.peak??-Infinity;
   app.looper.play();await until(()=>voice(60,'loop:0')&&voice(67,'loop:1')&&level(0)>-50&&level(1)>-50,'both held notes heard');
   app.noteOn(84,.7);await until(()=>app.bus.voiceAt(84),'independent player owner');
   const player=app.bus.voiceAt(84),organ=voice(60,'loop:0'),strings=voice(67,'loop:1');
   const step=async(track,key,heard,label)=>{
    const button=document.querySelector('.tracks-head[data-track="'+track+'"] .tracks-'+key);check(button,'Track '+key+' control');button.click();
    await until(()=>heard.every((on,t)=>on?level(t)>-50:level(t)<-70),label);
    check(app.bus.voiceAt(84)===player,'The player\'s own note goes on: '+label);check(app.looper.state==='playing','The transport goes on: '+label);
    check(voice(60,'loop:0')===organ&&voice(67,'loop:1')===strings,'No held note is struck again: '+label);
   };
   await step(0,'mute',[false,true],'mute silences the Organ alone');
   await step(0,'mute',[true,true],'unmute brings its held note back');
   await step(0,'solo',[true,false],'Organ solo leaves the Strings out');
   await step(1,'solo',[true,true],'both solos combine');
   await step(0,'mute',[false,true],'mute takes precedence over solo');
   await step(1,'solo',[false,false],'a muted sole solo leaves both silent');
   await step(0,'mute',[true,false],'unmute the sole solo');
   await step(0,'solo',[true,true],'no solo left, both are heard');
   check(JSON.stringify(loop().notes)===JSON.stringify(initial.notes),'Monitoring never edits recorded notes');
   app.looper.stop();await until(()=>app.looper.state==='paused'&&!voice(60,'loop:0')&&!voice(67,'loop:1'),'stop Tracks');check(app.bus.voiceAt(84)===player,'Track stop preserves the live player');
   app.noteOff(84);await until(()=>!app.bus.voiceAt(84)&&!app.activeNotes.size,'final live release');unsubscribe();
   check(events.length===6&&events.every(e=>Number.isFinite(e.at)),'Three notes, each struck and let go once, with audio times: '+JSON.stringify(events));
   result.stages.push({name:'mute and solo on held notes',events});
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='linear') {
   check(app.looper.state==='empty','Linear recording starts without an arrangement');
   app.countIn=0;app.setTempo(220);app.looper.setLoop(false);
   await until(()=>native().audio.click.countIn===0&&loop().tempo===220&&!app.looper.loop,'linear recording controls');
   check(await app.setTrackInstrument(0,'note-piano'),'Piano selected');
   check(await app.setTrackInstrument(1,'note-electric-piano'),'Electric piano assigned independently');
   app.looper.arm(0);await until(()=>app.looper.armed===0&&native().audio.instrument==='note-piano','first recording target');
   app.looper.record();await until(()=>app.looper.state==='recording'&&loop().state.waiting,'first recording waits for a played note');
   app.noteOn(60,.72);await until(()=>app.activeNotes.has(60),'held Piano input');await wait(420);
   app.looper.arm(1);await until(()=>app.looper.armed===1&&app.looper.state==='overdubbing'&&native().audio.instrument==='note-electric-piano','target switch continues the running recording');
   app.noteOff(60);await until(()=>!app.bus.voiceAt(60),'outgoing Piano input closes');
   const piano=structuredClone(loop().notes.filter(n=>n.track===0)),initialLength=loop().state.beats;
   check(piano.length===1&&piano[0].midi===60&&piano[0].duration>0,'First held note remains on Piano track exactly once');
   result.stages.push({name:'first-pass held-note target switch',initialLength,piano});
   app.noteOn(67,.64);await until(()=>app.activeNotes.has(67),'Electric piano recording input');
   const start=native().audio.time;await until(()=>native().audio.time>=start+3.2,'linear audio clock passes original song end');
   app.noteOff(67);await until(()=>!app.bus.voiceAt(67),'Electric piano note closes');
   app.looper.finish();await until(()=>app.looper.state==='playing','linear take commits');app.looper.stop();await until(()=>app.looper.state==='paused','linear recording pauses');
   const complete=structuredClone(saved()),felt=complete.notes.filter(n=>n.track===1);
   check(JSON.stringify(complete.notes.filter(n=>n.track===0))===JSON.stringify(piano),'Long second part cannot reassign or alter the first part');
   check(felt.length===1&&felt[0].midi===67&&felt[0].beat>0&&felt[0].beat+felt[0].duration>initialLength+4,'Second part keeps continuous timing beyond the former end');
   check(complete.length>initialLength&&complete.length%4===0&&complete.length>=felt[0].beat+felt[0].duration,'Linear song expands to complete bars around the performance');
   check(!app.looper.takes(1).length,'Linear recording creates no cycle alternatives');
   result.stages.push({name:'repeat-off linear extension',initialLength,length:complete.length,felt});
   app.looper.undo();await until(()=>!loop().notes.some(n=>n.track===1),'undo the second part');
   check(JSON.stringify(loop().notes)===JSON.stringify(piano),'One Undo preserves the first recorded part');
   app.looper.redo();await until(()=>JSON.stringify(loop().notes)===JSON.stringify(complete.notes)&&loop().state.beats===complete.length,'redo restores the complete extended part');
   result.stages.push('one-step second-part undo and redo');
   app.looper.arm(0);await until(()=>app.looper.armed===0&&native().audio.instrument==='note-piano','first target before save');
   const capture=await window.NoteDesktop.captureLoop();
   check(capture.document.layers.length===2&&capture.document.length===complete.length,'Ordered capture contains both independent parts');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='soak') {
   // The opened song's sounds are published just after it.
   let last='',since=0;await until(()=>{const now=JSON.stringify(saved());if(now!==last){last=now;since=performance.now();}return performance.now()-since>500;},'the opened song settles');
   const original=structuredClone(saved()),start=performance.now();result.samples=[];
   app.looper.play();await until(()=>app.looper.state==='playing','native playback before five-minute check');
   const audioStart=native().audio.time,voicesStart=native().receipts.voiceOn;let iteration=0,nextStall=60000,nextSave=60000;
   while(performance.now()-start<300000){
    check(app.looper.state==='playing','Native transport keeps playing');
    const pitch=[72,74,76,79][iteration%4];app.noteOn(pitch,.65);await until(()=>app.activeNotes.has(pitch),'live note during native playback');
    if(original.tracksInUse===6&&iteration%6===0){
     const scene=['blue-hour','prism','pool'][iteration/6%3];
     app.shell.visual.choose(scene);
     await until(()=>app.sceneWorld===scene&&app.inputReady&&app.sceneStatus.some(s=>s.id===scene&&s.active&&s.loaded&&!s.loading),'live scene '+scene);
     check(app.bus.voiceAt(pitch)&&app.looper.state==='playing','A visual switch keeps the live note and song');
     result.stages.push({scene,iteration});
    }
    await wait(100);app.noteOff(pitch);await until(()=>!app.bus.voiceAt(pitch)&&!app.activeNotes.has(pitch),'live note releases during playback');
    const elapsed=performance.now()-start;
    if(elapsed>=nextStall){
     const before=native().audio.time,stall=performance.now();while(performance.now()-stall<12000){}
     await until(()=>native().audio.time>=before+11.5,'native playback advances through frontend stall');
     result.stages.push({name:'frontend stall',elapsedMs:performance.now()-start,audioAdvanced:native().audio.time-before});nextStall+=60000;
    }
    if(performance.now()-start>=nextSave){await invoke('desktop_save');check(app.looper.state==='playing','Saving cannot pause the loop');nextSave+=60000;}
    check(!native().error&&!native().storage.error&&!native().receipts.fault,'Healthy five-minute native playback');
    result.samples.push({elapsedMs:performance.now()-start,audioTime:native().audio.time,leases:native().audio.leases,piano:structuredClone(native().audio.piano),sequence:native().receipts.lastSequence});
    iteration++;await wait(Math.min(5000,Math.max(0,300000-(performance.now()-start))));
   }
   await until(()=>native().audio.time>=audioStart+299,'five minutes of native audio clock');
   result.audioAdvanced=native().audio.time-audioStart;result.elapsedMs=performance.now()-start;result.nativeStrikes=native().receipts.voiceOn-voicesStart;
   check(result.nativeStrikes>200,'Repeated native loop and player voices');
   app.looper.stop();await until(()=>app.looper.state==='paused'&&!native().audio.held&&!app.activeNotes.size,'clean stop after five minutes');
   check(JSON.stringify(saved())===JSON.stringify(original),'Long playback and saves preserve all arrangement and music settings');
   await invoke('desktop_save');result.expected=saved();result.stages.push('five-minute native loop/player/save retirement check');
  } else if(result.phase==='preset-cycle'||result.phase==='pattern-cycle') {
   const untouched=result.phase==='pattern-cycle',end=untouched?4:20;
   check(!app.looper.notes(false).length,'Start before recording any notes');
   const tracks=document.getElementById('tracks-toggle'),repeat=document.getElementById('display-loop'),record=document.getElementById('display-record');
   if(tracks.getAttribute('aria-expanded')!=='true')tracks.click();
   const canvas=document.querySelector('.note-timeline-canvas');
   await until(()=>canvas?.clientWidth>0&&app.timeline.hit(2,9)?.ruler,'timeline ruler visible');
   const beatAt=x=>app.timeline.hit(x,9)?.beat;
   const xAt=beat=>2+(beat-beatAt(2))*50/(beatAt(52)-beatAt(2));
   if(untouched){
    check(loop().tempo===130&&loop().instruments[0]==='note-electric-piano'&&loop().instruments[1]==='note-phase-77','130 BPM, Electric piano and Phase 77');
    check(loop().document.drums.kit==='note-kit-basement','Basement kit');
    await until(()=>app.timeline.hit(xAt(1),canvas.clientHeight-6)?.foot?.label==='A1','A1 painted beneath the two empty tracks');
   }else{
    if(loop().state.loop){repeat.click();await until(()=>!loop().state.loop,'repeat off');}
    repeat.click();await until(()=>loop().state.loop,'repeat on');
    // Show more than five bars, leaving room for the ruler's buttons at the right.
    document.querySelector('.tracks-zoom-out').click();document.querySelector('.tracks-zoom-out').click();
    await until(()=>beatAt(canvas.clientWidth*.7)>20,'five bars visible');
    const box=canvas.getBoundingClientRect(),pointer=(type,x)=>canvas.dispatchEvent(new PointerEvent(type,{
     bubbles:true,cancelable:true,isPrimary:true,pointerType:'mouse',pointerId:73,button:0,buttons:type==='pointerup'?0:1,clientX:box.left+x,clientY:box.top+9
    }));
    const current=loop().state.cycle,from=current.end>current.start?xAt(current.end):xAt(.2),to=xAt(19.8);
    check(['new','end'].includes(app.timeline.hit(from,9)?.cycle),'Drag the visible cycle ruler');
    pointer('pointerdown',from);pointer('pointermove',to);pointer('pointerup',to);
   }
   const inRange=()=>loop().state.loop&&loop().state.cycle.start===0&&loop().state.cycle.end===end;
   await until(inRange,'loop enabled with the intended range');
   const pixels=()=>{
    const ctx=canvas.getContext('2d'),box=canvas.getBoundingClientRect();
    return [.125,.375,.625,.875,1.125].map(f=>Array.from(ctx.getImageData(
     Math.round(xAt(f*end)*canvas.width/box.width),Math.round(9*canvas.height/box.height),1,1).data));
   };
   // Four points across the ink plus one beyond it. The playhead can cross one sample.
   const onBar=(samples,ink)=>samples.slice(0,4).filter(p=>p.join()===ink).length>=3&&samples[4].join()!==ink;
   let firstPixels,baseInk;
   await until(()=>{
    firstPixels=pixels();baseInk=firstPixels.slice(0,4).find(p=>p[3]===255&&onBar(firstPixels,p.join()));
    return !!baseInk;
   },'The enabled loop is actually drawn between its two grips before Record');
   result.rulerPixels=[firstPixels];
   result.stages.push(untouched?'A1 and the untouched one-bar range visible before Record':'five bars drawn on the empty song ruler');
   record.click();await until(()=>record.getAttribute('aria-pressed')==='true'&&
    !app.looper.pending().some(i=>i.action==='record'),'Record acknowledged');
   check(inRange(),'Record retains the visible range');
   const strike=async midi=>{
    app.noteOn(midi,.72);await until(()=>app.activeNotes.has(midi),'strike '+midi);await wait(180);
    app.noteOff(midi);await until(()=>!app.bus.voiceAt(midi),'release '+midi);
   };
   const pitches=untouched?[60,67,64]:[60,67];await strike(pitches[0]);
   for(const pitch of pitches.slice(1)){
    await until(()=>app.looper.position>end-1&&app.looper.position<end,'playhead reaches the last beat');
    await until(()=>app.looper.position>=0&&app.looper.position<1,'playhead wraps to bar one');
    check(inRange()&&record.getAttribute('aria-pressed')==='true','The song is still recording inside its chosen range');
    await until(()=>app.looper.position>=1,'next pass underway');
    const currentPixels=pixels();result.rulerPixels.push(currentPixels);
    check(onBar(currentPixels,baseInk.join()),'The original loop ink stays visible during the new pass');
    await strike(pitch);
   }
   record.click();await until(()=>app.looper.state==='paused','stop last pass');
   const group=app.looper.takes(0)[0];
   check(group?.takes.length===pitches.length&&group.takes.at(-1).active,'Each recorded pass is a take');
   document.querySelector('.tracks-head[data-track="0"] .tracks-more').click();
   const first=()=>document.querySelector('.kit-pop [role="menuitemradio"][data-label="Take 1"]');
   await until(()=>first(),'Take 1 in the track menu');first().click();
   await until(()=>app.looper.takes(0)[0].takes[0].active,'Take 1 selected');
   result.stages.push('Record wrapped on the visible boundary and the track menu selected Take 1');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='capture') {
   app.countIn=2;await until(()=>native().audio.click.countIn===2,'two-bar count-in preference');
   if(app.trackInstrument(0)!=='note-piano')check(await app.setTrackInstrument(0,'note-piano'),'Select NOTE Piano');
   await until(()=>native().audio.instrument==='note-piano','NOTE Piano ready');
   app.looper.record();await until(()=>loop().state.countIn,'count-in indicator');
   app.looper.stop();await until(()=>app.looper.state==='empty'&&!loop().state.countIn,'cancel count-in');
   check(app.looper.notes(false).length===0,'Cancelled count-in creates no notes');result.stages.push('cancel count-in without a take');
   app.looper.record();await until(()=>loop().state.countIn,'second count-in');
   app.noteOn(60,.7);await until(()=>app.activeNotes.has(60),'audition during count-in');app.noteOff(60);
   await until(()=>!app.activeNotes.has(60),'audition released');
   await until(()=>!loop().state.countIn,'count-in complete');
   check(!app.looper.notes().some(n=>n.midi===60),'Count-in audition is excluded');
   const chord=[60,64,67];
   for(const midi of chord)app.noteOn(midi,.72);
   await until(()=>chord.every(midi=>app.activeNotes.has(midi)),'record piano chord');await wait(300);
   for(const midi of chord)app.noteOff(midi);
   await until(()=>chord.every(midi=>!app.bus.voiceAt(midi)),'piano chord released');app.looper.finish();
   await until(()=>app.looper.state==='playing','piano finish');app.looper.stop();await until(()=>app.looper.state==='paused','piano pause');
   const piano=structuredClone(loop().notes.filter(n=>n.track===0));
   check(piano.length===chord.length&&chord.every(midi=>piano.some(n=>n.midi===midi)),'One committed piano chord');
   result.stages.push('two-bar count-in excludes audition and records the piano chord');
   app.countIn=0;await until(()=>native().audio.click.countIn===0,'count-in disabled');
   check(app.looper.setCycle(0,4),'Cycle command admitted');await until(()=>loop().state.cycle.end===4,'four-beat cycle');
   if(app.looper.tracksInUse<2){
    app.looper.addTrack();await until(()=>app.looper.tracksInUse>=2,'bass track available');
   }
   app.looper.arm(1);await until(()=>app.looper.armed===1,'second target');
   check(await app.setTrackInstrument(1,'note-bass'),'Select NOTE Bass');
   await until(()=>native().audio.instrument==='note-bass','NOTE Bass ready');
   app.looper.record();await until(()=>app.looper.state==='overdubbing','cycle overdub');
   const bassNotes=()=>loop().notes.filter(n=>n.track===1);
   for(const midi of [36,40,43]){
    app.noteOn(midi,.65);await until(()=>app.activeNotes.has(midi),'bass key held '+midi);
    await until(()=>bassNotes().some(n=>n.midi===midi),'bass pass closes at cycle boundary '+midi);
    check(app.bus.voiceAt(midi),'Crossing the cycle boundary preserves the held bass key');
    app.noteOff(midi);await until(()=>!app.bus.voiceAt(midi),'bass key released '+midi);
   }
   app.looper.finish();await until(()=>app.looper.state==='playing','bass finish');app.looper.stop();await until(()=>app.looper.state==='paused','cycle pause');
   check(bassNotes().length===3&&bassNotes().every(n=>n.beat>=0&&n.beat+n.duration<=4+1e-6),'Each bass pass records its note once inside the cycle');
   const groups=app.looper.takes(1);
   check(groups.length===1&&groups[0].takes.length===3,'Three bass takes available');
   check(groups[0].takes[2].active,'Newest bass take selected after recording');
   const tracks=document.getElementById('tracks-toggle');
   if(tracks.getAttribute('aria-expanded')!=='true')tracks.click();
   const more=()=>document.querySelector('.tracks-head[data-track="1"] .tracks-more');
   await until(()=>more()?.getClientRects().length,'bass track options available');more().click();
   const first=()=>document.querySelector('.kit-pop [role="menuitemradio"][data-label="Take 1"]');
   await until(()=>first(),'first take in track menu');first().click();
   await until(()=>app.looper.takes(1)[0].takes[0].active,'first bass take selected');
   check(bassNotes().filter(n=>n.active).length===1&&bassNotes().find(n=>n.active).midi===36,'Selected take plays the first bass note');
   check(JSON.stringify(loop().notes.filter(n=>n.track===0))===JSON.stringify(piano),'Recording and switching bass takes preserves the piano chord');
   result.stages.push('three separate bass passes and Take 1 chosen in the track menu');
   app.looper.arm(0);await until(()=>app.looper.armed===0&&native().audio.instrument==='note-piano','first track selected before save');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='blackout') {
   check(!native().storage.error,'Valid saved blackout preferences');
   const before=structuredClone(saved());check(before.notes.length===24&&before.tempo===220,'Dense two-track fixture');
   app.looper.play();await until(()=>app.looper.state==='playing','native playback before blackout');
   const clock=native().audio.time,sequence=native().receipts.lastSequence;
   const start=performance.now();while(performance.now()-start<68000) {} // Private QA only: withhold every UI task and receipt.
   result.blockedMs=performance.now()-start;
   await until(()=>native().audio.time>=clock+67&&native().receipts.dropped>0&&native().receipts.resets>0,'native clock and overflow resync after blackout');
   check(app.looper.state==='playing','Visual backpressure must not stop native playback');
   check(native().receipts.lastSequence>sequence,'Native events resume');
   result.audioAdvanced=native().audio.time-clock;result.receipts=structuredClone(native().receipts);
   app.looper.stop();await until(()=>app.looper.state==='paused'&&!native().audio.held&&!app.activeNotes.size,'clean stop after resync');
   check(JSON.stringify(loop().notes)===JSON.stringify(before.notes),'Overflow cannot alter recorded notes');
   result.stages.push('68-second frontend blackout, nonfatal overflow, resync and clean stop');
   await invoke('desktop_save');result.expected=saved();
  } else if(result.phase==='tempo') {
   const bpm=document.getElementById('bpm-display'),start=loop().tempo;
   const pointer=(type,y)=>bpm.dispatchEvent(new PointerEvent(type,{bubbles:true,pointerId:91,pointerType:'mouse',button:0,buttons:type==='pointerup'?0:1,clientX:100,clientY:y}));
   pointer('pointerdown',200);pointer('pointermove',158);pointer('pointerup',158);
   await until(()=>loop().tempo===start+14&&app.readout.bpm===start+14,'original tempo drag reaches native timing and readout');
   result.stages.push('original tempo drag');
   bpm.dispatchEvent(new Event('note-edit-tempo'));const input=bpm.querySelector('input');check(input,'Original direct tempo entry');
   input.value='149';input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));
   await until(()=>loop().tempo===149&&app.readout.bpm===149,'original direct tempo entry');result.stages.push('direct tempo entry');
   for(const ms of [0,450,650,500]){if(ms)await wait(ms);document.getElementById('tap-tempo').click();}
   await until(()=>loop().tempo!==149&&app.readout.bpm===loop().tempo,'original tap tempo updates native/readout');
   // Each tap moves the tempo as native receives it: the saved snapshot waits for the last one (no change for 600 ms).
   for(let last=loop().tempo,since=performance.now();performance.now()-since<600;await wait(30))
    if(loop().tempo!==last){last=loop().tempo;since=performance.now();}
   check(app.readout.bpm===loop().tempo,'The readout shows the last tapped tempo');
   result.stages.push('tap tempo');await invoke('desktop_save');result.expected=saved();
  } else {
   app.looper.arm(0);await until(()=>app.looper.armed===0,'track 1 target');
   // QA has no personal library. Check each named family, and every stock row against the engine catalogue.
   const $=id=>document.getElementById(id),shown=id=>!$(id).closest('.panel-row').hidden;
   const panel=async(name,toggle,open)=>{
    const button=$(toggle);if(!!app.sidePanel.shows(name)!==open)button.click();
    await until(()=>app.sidePanel.shows(name)===(open?'docked':null)&&button.getAttribute('aria-expanded')===String(open),name+(open?' opens':' closes'));
   };
   await panel('sound','audio-toggle',true);
   const rows='#side-panel #instrument-buttons .kit-row > button.main[data-value]';
   await until(()=>document.querySelectorAll(rows).length===suite.ids.length,'all instrument rows');
   const ids=[...document.querySelectorAll(rows)].map(b=>b.dataset.value);
   const expectedFamilies={
    Pianos:['note-overtone','note-piano','note-organ'],
    Electric:['note-phase-77','note-electric-piano','note-reed-71','note-clav'],
    Synth:['note-synth','note-star-saw','note-parlor-poly','note-waves'],
    Strings:['note-strings','note-bass','note-pocket-bass'],
    Percussion:['note-bells']
   };
   check(JSON.stringify([...ids].sort())===JSON.stringify([...suite.ids].sort()),'Every stock instrument exactly once');
   const actual=Object.fromEntries([...document.querySelectorAll('#instrument-buttons button[data-family]')].map(b=>[
    b.dataset.family,[...document.getElementById(b.getAttribute('aria-controls')).querySelectorAll('button.main')].map(row=>row.dataset.value)
   ]));
   check(JSON.stringify(actual)===JSON.stringify(expectedFamilies),'Instruments in their playing families: '+JSON.stringify(actual));
   for(const header of document.querySelectorAll('#instrument-buttons button[data-family]')){
    const body=document.getElementById(header.getAttribute('aria-controls')),playing=native().audio.instrument;
    if(body.hidden)header.click();
    check(!body.hidden&&header.getAttribute('aria-expanded')==='true','Expand '+header.dataset.family);
    const art=body.querySelector('canvas.family-art');
    check(!art.getAnimations().length&&!body.getAnimations().length,'Static illustration in '+header.dataset.family);
    // Compare the actual lamp positions and intensities, independently of the panel's accent colour.
    const lamps=()=>art.getContext('2d').getImageData(0,0,art.width,art.height).data.filter((_,i)=>i%4===3);
    const picture=lamps();
    check(picture.some(n=>n>0),'Illustration present in '+header.dataset.family);
    await wait(180);
    const later=lamps();
    check(later.length===picture.length&&later.every((n,i)=>n===picture[i]),'Still drawing in '+header.dataset.family);
    header.click();await wait(180);
    check(body.hidden&&header.getAttribute('aria-expanded')==='false','Collapse '+header.dataset.family);
    check(native().audio.instrument===playing,'Collapsing a family leaves the voice alone');
   }
   result.instruments=ids;
   const other=app.trackInstrument(1),original=structuredClone(loop().notes),own=()=>suite.trackControls(native())[0];
   // The pad through its own handlers: press, move in steps, release (as make-workflow.js drags the square).
   const drag=async(surface,to)=>{
    const from=[.05,.05];
    surface.scrollIntoView({block:'nearest'});
    const r=surface.getBoundingClientRect(),at=([x,y])=>({clientX:r.left+x*r.width,clientY:r.top+(1-y)*r.height});
    const fire=(type,p)=>surface.dispatchEvent(new PointerEvent(type,{bubbles:true,cancelable:true,pointerId:9,button:0,buttons:type==='pointerup'?0:1,isPrimary:true,...at(p)}));
    fire('pointerdown',from);for(let n=1;n<=8;n++){fire('pointermove',[from[0]+(to[0]-from[0])*n/8,from[1]+(to[1]-from[1])*n/8]);await wait(30);}fire('pointerup',to);
   };
   for(let i=0;i<ids.length;i++) {
    const id=ids[i],row=document.querySelectorAll(rows)[i];
    const family=row.closest('.family-group').querySelector('button[data-family]');
    if(family.getAttribute('aria-expanded')==='false'){
     const playing=native().audio.instrument;
     family.click();await wait(170);
     check(native().audio.instrument===playing,'Browsing leaves the voice alone');
    }
    check(!row.disabled&&row.getClientRects().length,'Playable instrument row '+id);
    row.scrollIntoView({block:'nearest'});row.click();
    await until(()=>native().audio.instrument===id&&!native().audio.piano.preparing&&!native().audio.piano.queued,'instrument '+id);
    await until(()=>document.querySelector(rows+'[aria-pressed="true"]')?.dataset.value===id,'chosen instrument row '+id);
    check(app.trackInstrument(1)===other,'Changing '+id+' preserves second track sound');
    check(JSON.stringify(loop().notes)===JSON.stringify(original),'Changing '+id+' preserves notes');
    const declared=native().library.instruments.find(e=>e.id===id)?.controls||[];
    const output=prefs().volume,otherLevel=prefs().mixer.track1.level;
    check(shown('set-volume'),id+': Level stays');
    if(id==='note-phase-77'){
     check(!declared.length,'Phase 77 has the Sound square instead of instrument macros');
     await until(()=>$('sound-pad').hidden&&!$('sound-square').hidden,'Phase 77 shows its Sound square');
     check(shown('set-release')&&shown('set-brightness')&&['k1','k2','k3','reverb'].every(k=>!shown('set-'+k)),'Phase 77 exposes Release and Tone with its own room');
     const square=$('sound-square-plane'),fields=()=>native().soundFields.tracks[0];
     await drag(square,[.68,.48]);
     await until(()=>near(fields().attitude?.axes[0],.68,.02)&&near(fields().environment?.axes[0],.48,.02),'Phase 77 sound square');
     square.dispatchEvent(new MouseEvent('dblclick',{bubbles:true}));
     await until(()=>!fields().attitude&&!fields().environment,'Phase 77 square reset');
    }else{
     check(['pad_x','pad_y','k1','k2','k3'].every(n=>declared.some(c=>c.name===n)),id+' declares the pad and three knobs');
     await until(()=>!$('sound-pad').hidden&&$('sound-square').hidden,id+' shows its pad in place of the square');
     check(['attack','release','brightness','reverb'].every(k=>!shown('set-'+k)),id+' replaces the generic knobs');
     check(['k1','k2','k3'].every(k=>shown('set-'+k)&&$('set-'+k).getAttribute('aria-label')===declared.find(c=>c.name===k).label),id+' shows its own knob names');
     const n=i%7,pad=[.2+n*.1,.8-n*.1],knobs={k1:.15+n*.1,k2:.7-n*.05,k3:.3+n*.08};
     if(declared.some(c=>c.name==='glide'))knobs.glide=.2;
     await drag($('sound-pad-surface'),pad);for(const [k,v] of Object.entries(knobs))range('set-'+k,v);
     await until(()=>own()?.instrument===id&&near(own().values.pad_x,pad[0],.02)&&near(own().values.pad_y,pad[1],.02)&&Object.entries(knobs).every(([k,v])=>near(own().values[k],v,.006)),'pad and knobs '+id);
    }
    range('set-volume',-14);
    await until(()=>near(prefs().mixer.track0.level,-14),'armed track level '+id);
    range('set-volume',0);
    await until(()=>near(prefs().mixer.track0.level,0),'level restored '+id);
    check(prefs().volume===output&&prefs().mixer.track1.level===otherLevel,'Level isolates the armed track '+id);
    // Roll a chord with all three keys down together, including Analog synth
    // where legato can share one sounding voice across the three key lights.
    const before=native().receipts.voiceOn,off=native().receipts.voiceOff,beat=60000/loop().tempo;
    const chord=[60,64,67];
    for(const m of chord){app.noteOn(m,.7);await wait(40);}
    await until(()=>chord.every(m=>app.activeNotes.has(m)),'native chord '+id);
    await wait(beat/2);
    await until(()=>native().receipts.voiceOn>=before+3,'Native voice receipts '+id);
    for(const m of chord)app.noteOff(m);
    await until(()=>!native().audio.held&&native().receipts.voiceOff>=off+3,'native release '+id);
    await until(()=>!app.activeNotes.size,'display release '+id);
    await wait(beat); // One beat between instruments for their overlapping tails.
    result.stages.push(id==='note-phase-77'?{instrument:id,square:'moved and reset'}:{instrument:id,controls:structuredClone(own())});
   }
   const last=structuredClone(own());
   // The original Organ, chosen on purpose (as the track's menu or MCP may): its registration, chorus and rotary.
   check(await app.setTrackInstrument(0,'organ'),'Original Organ prepared');await until(()=>native().audio.instrument==='organ','organ selection');
   await until(()=>$('sound-pad').hidden&&!$('organ-registration-row').hidden&&!$('organ-chorus-row').hidden&&!$('rotary-row').hidden,'the original Organ shows its own registration, chorus and rotary, no pad');
   for(const [group,label] of [['organ-registration','Gospel'],['organ-chorus','Wide'],['rotary','Fast']]){
    const radio=[...$(group+'-buttons').querySelectorAll('[role=radio]')].find(b=>b.textContent.trim()===label);
    check(radio?.getClientRects().length,'Visible '+group+' '+label);
    radio.click();await until(()=>radio.getAttribute('aria-checked')==='true',group+' selects '+label);
   }
   await until(()=>prefs().organRegistration==='gospel'&&prefs().organChorus==='wide'&&prefs().rotary==='fast','organ controls');
   // Back to the last suite instrument, unmoved in between: its pad and knobs come back where they were.
   click('instrument-buttons',last.instrument);
   await until(()=>native().audio.instrument===last.instrument&&JSON.stringify(own())===JSON.stringify(last)&&near(parseFloat($('set-k1').value),last.values.k1,.006),'per-instrument recall');
   await panel('sound','audio-toggle',false);
   result.stages.push('per-instrument pad recall and organ controls');
   await panel('mixer','mixer-toggle',true);
   const strips={track0:{level:-9,pan:-.3,low:2,mid:-1,high:3},track1:{level:-6,pan:.35},master:{level:-3,low:-2,mid:1,high:.5}};
   for(const [channel,values] of Object.entries(strips))app.mixer.set(channel,values);
   for(const [channel,values] of Object.entries(strips))for(const [key,value] of Object.entries(values)){
    const slider=()=>$('mixer-'+channel+'-'+key);
    await until(()=>near(prefs().mixer[channel][key],value)&&slider()?.getClientRects().length&&
     (key==='level'?near(parseFloat(slider().getAttribute('aria-valuetext')),value):near(parseFloat(slider().getAttribute('aria-valuenow')),value)),'mixer '+channel+' '+key);
   }
   for(const channel of app.mixer.channels)app.mixer.meter(channel);
   await until(()=>Array.isArray(native().audio.meters)&&native().audio.meters.length===native().configuration.mixerStrips.length,'meter lane');
   app.setTempo(143);app.countIn=1;app.toggleMetronome();
   await until(()=>loop().tempo===143&&native().audio.click.countIn===1&&native().audio.click.enabled,'tempo/count-in/metronome');
   app.toggleMetronome();await until(()=>!native().audio.click.enabled,'metronome off');
   for(const label of ['Track 1 mute','Track 2 solo']){
    const button=document.querySelector('#side-panel button[aria-label="'+label+'"]');
    check(button?.getClientRects().length,'Mixer '+label);button.click();
    await until(()=>button.getAttribute('aria-pressed')==='true','Mixer latch '+label);
   }
   await panel('mixer','mixer-toggle',false);
   app.looper.quantize(0,.5);
   await until(()=>app.looper.muted(0)&&app.looper.soloed(1)&&app.looper.quantized(0)===.5,'track controls');
   app.looper.play();await until(()=>app.looper.state==='playing','play controls');
   const sequence=native().receipts.lastSequence;
   await until(()=>native().receipts.lastSequence>sequence,'native loop events while muted/soloed');
   app.looper.stop();await until(()=>app.looper.state==='paused','pause controls');
   result.stages.push('mixer/meters/tempo/click/track controls');
   await invoke('desktop_save');result.expected=saved();
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!result.diagnostics.errors.length,'No bridge errors');
  check(!native().error&&!native().storage.error&&!native().receipts.fault,'Healthy native lanes');result.success=true;
 } catch(error){result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
 await invoke('desktop_qa_finish',{value:result});
})();
