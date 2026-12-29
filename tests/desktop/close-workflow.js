// Actual native window close, including an unfinished held recording and
// recoverable file failures. Only private QA directories are modified.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
 const native=()=>window.NoteDesktop?.snapshot();
 const check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){
   if(native()?.error)throw Error(native().error);
   if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(30);
 }};
 const close=action=>invoke('desktop_qa_close',{action});
 const result={success:false,phase:window.__noteClosePhase};let blocked=false;
 // One finished note, recorded as a new song.
 const strike=async midi=>{
   const app=window.__vizi;app.countIn=0;await window.NoteDesktop.send({type:'countIn',bars:0});app.looper.record();
   await until(()=>app.looper.state==='recording','recording');app.noteOn(midi,.7);await until(()=>native().audio.held>0,'played note');await wait(300);
   app.noteOff(midi);await until(()=>native().audio.held===0,'released note');app.looper.finish();
   await until(()=>app.looper.state==='playing','finished take');app.looper.stop();await until(()=>app.looper.state==='paused','stopped');
   check(app.looper.notes().length===1&&app.looper.notes()[0].midi===midi,'One recorded note');
 };
 try {
   await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized && !native().storage.loading,'native startup');
   check(native().hardMuted,'Close QA must be silent');const app=window.__vizi;
   if(result.phase.startsWith('held-record')) {
     const instrument=result.phase.endsWith('piano')?'note-piano':result.phase.endsWith('organ')?'note-organ':'glass';
     check(await app.setTrackInstrument(0,instrument),instrument+' ready');app.countIn=0;result.instrument=instrument;
     await window.NoteDesktop.send({type:'countIn',bars:0});app.looper.record();
     await until(()=>app.looper.state==='recording','recording');app.noteOn(60,.7);
     await until(()=>native().audio.held>0,'held input');await wait(450);
     result.heldAtClose=native().audio.held;result.recordingAtClose=app.looper.state;
   } else if(result.phase.startsWith('held-reopen')) {
     check(app.looper.state==='paused','Held recording restores paused');
     check(native().audio.held===0,'No held voice after reopen');
     const notes=app.looper.notes();check(notes.length===1 && notes[0].midi===60 && notes[0].duration>.5,'One complete held note was committed');
     result.notes=notes;
   } else if(result.phase==='pending-load') {
     // The legacy Piano selection migrates to the stock synth, including for a full-keyboard song.
     await until(()=>native().audio.instrument===window.__noteSuite.to('glass'),'the suite takes over the saved selection');
     check(native().audio.piano.loaded===0,'Pending-load case starts with a cold native sample cache');
     const captured=await window.NoteDesktop.captureLoop();
     const replacement={version:2,length:8,muted:[false,false],soloed:[false,false],quantize:[0,0],instruments:['piano','glass'],layers:[
       {track:0,notes:Array.from({length:30},(_,i)=>({id:i+101,midi:21+i*3,velocity:.7,beat:0,duration:1}))},
       {track:1,notes:[{id:201,midi:76,velocity:.7,beat:1,duration:1}]}]};
     await window.NoteDesktop.loadLoop(replacement,151,{revision:captured.revision,settingsRevision:captured.settingsRevision});
     const after=await window.NoteDesktop.captureLoop();
     check(after.document?.layers[0].notes.length===30,'Migrated piano song reached the native host');
     check(native().audio.piano.loaded===0&&native().audio.piano.queued===0,'Synthesized Piano uses no sampled files');
   } else if(result.phase==='pending-timeout') {
     app.noteOn(84,.7);await until(()=>native().audio.held>0,'held input before unresponsive close');
     result.heldBeforeClose=native().audio.held;
     const requested=close('close'),start=performance.now();while(performance.now()-start<6500){}
     result.frontendBlockedMs=performance.now()-start;await requested;
     check((await close('status')).phase==='decision','Unresponsive interface cannot silently allow close');
     await until(()=>native().audio.held===0,'native held input releases without frontend tasks');
     check(!native().error,'A close timeout cannot stop the music owner');
     await close('keepOpen');await until(()=>native().ready&&window.NoteDesktop.diagnostics().closeRequest===null,'Keep open clears native and frontend close fences');
     await window.NoteDesktop.send({type:'tempo',bpm:151});await until(()=>native().audio.loop.tempo===151,'edit after interface timeout');
     result.recoveredTempo=151;
   } else if(result.phase==='pending-close') {
     // The ordinary FIFO has not started draining this turn. A native close
     // must not overtake the final UI intent merely because it has no receipt.
     void window.NoteDesktop.send({type:'edit',revision:native().audio.loop.revision,action:{kind:'edit',edits:[{id:1,midi:61}]}}).catch(()=>{});
     void window.NoteDesktop.send({type:'tempo',bpm:151}).catch(()=>{});
     result.pendingAtClose=window.NoteDesktop.diagnostics().pendingCommands;
     check(result.pendingAtClose>=2,'An acknowledged edit and later UI command are still pending');
     result.requestedTempo=151;
   } else if(result.phase.endsWith('aside')) {
     // A song NOTE cannot read or use is kept in the songs folder, and NOTE starts with an empty one that saves.
     check(native().audio.loop.tempo===137,'A song set aside cannot partially apply 220 BPM over restored 137 BPM');
     check(app.looper.state==='empty'&&!app.looper.snapshot(),'A song set aside does not become an arrangement');
     check(!native().storage.error&&!native().storage.needsDecision&&!native().error,'Saving goes on');
     result.notice=native().storage.notice;
     check(result.notice?.includes('could not be read')&&result.notice.includes('starts empty')&&result.notice.includes('songs folder, under “unreadable”'),'The notice says what happened and where the file is: '+result.notice);
     app.setTempo(149);await until(()=>native().audio.loop.tempo===149,'tempo of the new song');
     await strike(62);
     await invoke('desktop_save');check(!native().storage.error,'The new song saves');
   } else {
     // A song file NOTE cannot get at (no permission) stays where it is. New music cannot be saved over it.
     const unreachable=result.phase.startsWith('unreachable');
     if(unreachable) {
       check(app.looper.state==='empty'&&!app.looper.snapshot(),'An unreachable song is not an arrangement');
       await until(()=>!!native().storage.error,'the unreachable song is told');
       await strike(62);
     } else {await invoke('desktop_qa_storage_fault',{blocked:true});blocked=true;}
     app.setTempo(149);app.looper.mute(0,false);
     await until(()=>!!native().storage.error,'visible save failure');
     check(!native().error && !window.NoteRecovery?.active,'A file error does not stop the music owner');
     await close('close');
     for(let n=0;n<300;n++) {const value=await close('status');if(value.phase==='decision')break;await wait(30);}
     check((await close('status')).phase==='decision','Failed close keeps the window for a decision');
     result.saveError=native().storage.error;
     if(result.phase==='failure-keep') {
       await close('keepOpen');await until(()=>native().ready,'editing reopened');
       app.setTempo(151);await until(()=>native().audio.loop.tempo===151,'edit after cancelled close');
       if(blocked) {await invoke('desktop_qa_storage_fault',{blocked:false});blocked=false;}
       await invoke('desktop_save');result.recoveredTempo=151;
     } else {
       if(blocked) {await invoke('desktop_qa_storage_fault',{blocked:false});blocked=false;}
       result.success=true;result.diagnostics=window.NoteDesktop.diagnostics();
       // Writes results and requests another real close; the existing decision
       // remains pending until the shared handler receives our explicit choice.
       await invoke('desktop_qa_finish',{value:result});
       if(result.phase==='failure-ui')return; // The real native dialog is inspected through the OS.
       await close(result.phase==='failure-retry'?'retry':'discard');return;
     }
   }
   result.success=true;result.diagnostics=window.NoteDesktop.diagnostics();
 } catch(error) {
   result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();
   if(blocked) {try{await invoke('desktop_qa_storage_fault',{blocked:false});}catch{}}
   try {if((await close('status')).phase==='decision')await close('keepOpen');}catch{}
 }
 await invoke('desktop_qa_finish',{value:result});
})();
