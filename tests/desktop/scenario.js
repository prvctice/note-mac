/* Finite integration exercise of the original app API in a silent, incognito
   native WebView. These notes traverse the same native bus as real inputs. */
(async () => {
  const results={stages:[],success:false}, wait=ms=>new Promise(r=>setTimeout(r,ms));
  const until=async (test,label,timeout=12000)=>{const start=performance.now();for(;;){const error=window.NoteDesktop?.snapshot()?.error;if(error)throw Error('Native engine: '+error);if(test())return;if(performance.now()-start>timeout)throw Error('Timed out: '+label);await wait(20);}};
  const check=(ok,label)=>{if(!ok)throw Error(label);};
  try {
    await until(()=>window.__vizi?.inputReady && window.NoteDesktop?.snapshot().ready,'startup');
    const app=window.__vizi, native=()=>window.NoteDesktop.snapshot();
    check(native().hardMuted,'QA must be locked silent');
    // The default Rhodes opens on the suite's Electric piano (tests/desktop/suite.js).
    await until(()=>native().audio.instrument === window.__noteSuite.to('rhodes') && native().audio.loop.tempo === app.tempo,'startup settings');
    results.stages.push({name:'startup',scene:app.sceneWorld,instrument:native().audio.instrument,tempo:app.tempo});
    for(const id of ['piano','lofi']) {
      check(await app.setTrackInstrument(0,id),'UI instrument selection '+id);
      await until(()=>native().audio.instrument===id,'native selected '+id);
      const before=native().receipts.lastSequence;
      for(const midi of [60,64,67])app.noteOn(midi,.7);
      await until(()=>app.activeNotes.size===3 && native().audio.piano.loaded>0,'Piano/Felt voices');
      await wait(500);
      results.stages.push({name:id,held:native().audio.held,piano:native().audio.piano,events:native().receipts.lastSequence-before,uiSound:app.readout.sound});
      for(const midi of [60,64,67])app.noteOff(midi);
      await until(()=>app.activeNotes.size===0 && native().audio.held===0,'note releases');
      await wait(400);
    }
    results.coldNotes=window.NoteDesktop.diagnostics().busRequestToVoiceReceiptMs;
    for(let n=0;n<12 && app.sceneWorld!=='constellation';n++){app.shell.step(1);await until(()=>app.inputReady,'scene switch');await wait(80);}
    check(app.sceneWorld==='constellation','Original Three.js scene selected');
    app.noteOn(72,.8);await until(()=>app.activeNotes.has(72),'Three.js note receipt');await wait(500);app.noteOff(72);
    await until(()=>!app.activeNotes.size,'Three.js release');
    results.stages.push({name:'threejs',scene:app.sceneWorld,status:app.sceneStatus,stats:app.sceneStats('constellation')});
    await wait(700);
    for(let i=0;i<30;i++) {
      const midi=60+i%12;app.noteOn(midi,.6);await until(()=>app.activeNotes.has(midi),'warm note');
      await wait(45);app.noteOff(midi);await until(()=>!app.activeNotes.has(midi),'warm release');
    }
    results.warmedNotes=window.NoteDesktop.diagnostics().busRequestToVoiceReceiptMs;
    app.countIn=0;
    await window.NoteDesktop.send({type:'countIn',bars:0});
    app.looper.record();await until(()=>app.looper.state==='recording','native record');
    app.noteOn(60,.65);await wait(450);app.noteOff(60);await wait(250);app.looper.finish();
    await until(()=>app.looper.state==='paused' || app.looper.state==='playing','native finish');app.looper.stop();
    await until(()=>app.looper.state==='paused','native stop');
    check(app.looper.notes().length>0,'Native track notes reach original timeline');
    results.stages.push({name:'tracks',state:app.looper.state,notes:app.looper.notes(),layers:app.looper.layerCount});
    app.looper.play();await until(()=>app.looper.state==='playing','native loop playback');
    const beforeBusy=native().audio.time, startBusy=performance.now();
    while(performance.now()-startBusy<700) {} // A bounded test of UI-thread independence.
    await until(()=>native().audio.time>beforeBusy+.6,'audio continues while UI is busy');
    results.stages.push({name:'ui-busy',audioAdvanced:native().audio.time-beforeBusy,blockedMs:performance.now()-startBusy});
    app.looper.stop();await until(()=>app.looper.state==='paused','playback stop');
    app.noteOn(65,.8);await until(()=>app.activeNotes.has(65),'held before release');app.releaseAllNotes();
    await until(()=>native().audio.held===0 && !app.activeNotes.size,'release all');
    results.scenes=[];
    for(let i=0;i<11;i++) {
      const scene=app.sceneWorld;
      const states=app.sceneStatus, status=states.find(s=>s.id===scene) || states.find(s=>s.active);
      results.scenes.push({scene,status:status||null,recovery:window.NoteRecovery?.active,
        visibleCanvases:[...document.querySelectorAll('canvas')].filter(c=>c.getClientRects().length).map(c=>({id:c.id,width:c.width,height:c.height}))});
      app.shell.step(1);await until(()=>app.inputReady,'scene catalog '+scene);await wait(250);
    }
    results.apiPresence={webAudio:typeof AudioContext,worklet:typeof AudioWorkletNode,midi:typeof navigator.requestMIDIAccess,
      microphone:typeof navigator.mediaDevices?.getUserMedia,mediaRecorder:typeof MediaRecorder,
      captureStream:typeof HTMLCanvasElement.prototype.captureStream,indexedDB:typeof indexedDB};
    app.noteOn(65,.8);await until(()=>app.activeNotes.has(65),'held note at close');
    results.closeHeld=true;
    results.diagnostics=window.NoteDesktop.diagnostics();
    check(!results.diagnostics.errors.length,'No bridge errors');check(!native().error && !native().receipts.fault,'Native queues healthy');
    results.success=true;
  }catch(error){results.error=String(error);results.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:results});
})();
