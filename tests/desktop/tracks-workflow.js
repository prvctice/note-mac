// The real original UI API -> native recording -> atomic files -> a new process.
// Every run is silent and gets its own data directory from the test runner.
(async () => {
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const native=()=>window.NoteDesktop?.snapshot();
  const check=(ok,label)=>{if(!ok)throw Error(label);};
  const until=async(test,label)=>{const start=performance.now();while(!test()){
    if(native()?.error)throw Error(native().error);
    if(performance.now()-start>15000)throw Error('Timeout: '+label);
    await wait(20);
  }};
  const result={success:false,phase:window.__noteTracksPhase,stages:[]};
  // Assign the same stock ids the menus use. Native selection resolves legacy ids
  // before publishing the acknowledged track instrument.
  const suite=window.__noteSuite;
  const capture=()=>{
    const loop=native().audio.loop;
    return {notes:loop.notes,regions:loop.regions,instruments:loop.instruments,quantize:loop.quantize,
      tempo:loop.tempo,length:loop.state.beats,muted:loop.state.tracks.map(t=>t.muted),soloed:loop.state.tracks.map(t=>t.soloed),
      mixer:native().audio.preferences.mixer,controls:suite.trackControls(native())};
  };
  try {
    await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized && !native().storage.loading,'native restore and input readiness');
    check(native().hardMuted,'Tracks QA must be silent');
    const app=window.__vizi;
    if(result.phase==='record') {
      app.countIn=0;app.setTempo(137);
      await window.NoteDesktop.send({type:'countIn',bars:0});
      await until(()=>native().audio.loop.tempo===137,'tempo');
      check(await app.setTrackInstrument(0,'note-piano'),'Piano selected');
      await until(()=>native().audio.instrument==='note-piano','Piano ready');
      app.looper.arm(0);app.looper.record();await until(()=>app.looper.state==='recording','first track recording');
      for(const midi of [60,64]) {
        app.noteOn(midi,.72);await until(()=>app.activeNotes.has(midi),'Piano note ready');
        await wait(230);app.noteOff(midi);await wait(90);
      }
      app.looper.finish();await until(()=>app.looper.state==='playing','first track finish');
      app.looper.stop();await until(()=>app.looper.state==='paused','first track pause');
      check(app.looper.notes().filter(n=>n.track===0).length===2,'Two Piano notes recorded');
      result.stages.push({name:'piano',notes:app.looper.notes()});
      if(app.looper.tracksInUse<2){
        app.looper.addTrack();await until(()=>app.looper.tracksInUse>=2,'second track available');
      }
      app.looper.arm(1);await until(()=>app.looper.armed===1,'arm second track');
      check(await app.setTrackInstrument(1,'note-reed-71'),'Reed 71 selected');
      await until(()=>native().audio.instrument==='note-reed-71','Reed 71 ready');
      app.looper.record();await until(()=>app.looper.state==='overdubbing','second track recording');
      for(const midi of [67,71]) {
        app.noteOn(midi,.61);await until(()=>app.activeNotes.has(midi),'Reed 71 note ready');
        await wait(180);app.noteOff(midi);await wait(100);
      }
      app.looper.finish();await until(()=>app.looper.state==='playing','second track finish');
      app.looper.stop();await until(()=>app.looper.state==='paused','second track pause');
      check([67,71].every(midi=>app.looper.notes().some(n=>n.track===1&&n.midi===midi)),'Both Reed 71 notes recorded on their own track');
      await window.__TAURI__.core.invoke('desktop_save');
      result.stages.push({name:'first-save',arrangement:capture()});
      // A normal save must leave the persistence owner open for another edit.
      app.looper.mute(0,true);app.looper.quantize(1,.25);
      await window.NoteDesktop.send({type:'mixer',strip:0,key:'level',value:-9});
      await window.NoteDesktop.send({type:'mixer',strip:1,key:'pan',value:.3});
      await until(()=>app.looper.muted(0) && app.looper.quantized(1)===.25 && native().audio.preferences.mixer?.track1?.pan===.3,'post-save edits');
      await window.__TAURI__.core.invoke('desktop_save');
      result.expected=capture();
      check(result.expected.instruments[0]==='note-piano' && result.expected.instruments[1]==='note-reed-71','Independent sound assignments');
      result.stages.push({name:'second-save',arrangement:result.expected});
    } else {
      check(app.looper.state==='paused','Reopen is paused');
      check(native().audio.held===0,'Reopen has no held voices');
      result.actual=capture();result.expected=suite.reopened(window.__noteTracksExpected);
      check(JSON.stringify(result.actual)===JSON.stringify(result.expected),'Restored notes, regions, sounds, timing, track controls and mixer match');
      check(result.actual.instruments.every(id=>suite.ids.includes(id)),'Tracks reopen on the suite: '+result.actual.instruments.join(', '));
      app.looper.mute(0,false);app.looper.play();
      await until(()=>app.looper.state==='playing','restored playback');
      const sequence=native().receipts.lastSequence;await wait(2500);
      check(native().receipts.lastSequence>sequence,'Reopened arrangement emits native playback events');
      app.looper.stop();await until(()=>app.looper.state==='paused','reopened stop');
      app.looper.mute(0,true);await until(()=>app.looper.muted(0),'restore mute after playback');
      await window.__TAURI__.core.invoke('desktop_save');
      result.stages.push({name:'reopened-playback',events:native().receipts.lastSequence-sequence});
    }
    result.diagnostics=window.NoteDesktop.diagnostics();
    check(!result.diagnostics.errors.length,'No bridge errors');
    check(!native().storage.error && !native().receipts.fault,'Storage and native event lanes healthy');
    result.success=true;
  } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
})();
