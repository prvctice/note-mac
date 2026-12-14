// Native regression: frozen animation frames, throwing scene hooks, gesture
// pressure, lifecycle release and a real same-process WebView reload.
(async () => {
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const native=()=>window.NoteDesktop?.snapshot();
  const check=(condition,label)=>{if(!condition)throw Error(label);};
  const until=async (test,label)=>{const start=performance.now();while(!test()){
    if(native()?.error)throw Error(native().error);
    if(performance.now()-start>15000)throw Error('Timeout: '+label);
    await wait(20);
  }};
  let result={success:false};
  try {
    await until(()=>window.__vizi?.inputReady && native().audio?.initialized,'ready');
    check(native().hardMuted,'Hardening QA must be silent');
    if(sessionStorage.getItem('note-hardening-reload')) {
      result=JSON.parse(sessionStorage.getItem('note-hardening-reload'));
      await until(()=>native().audio.held===0,'page reload releases player');
      await wait(300);check(!native().error && !native().done,'Reload preserves the running native session');
      result.reloadReleased=true;result.success=true;
      result.diagnostics=window.NoteDesktop.diagnostics();
      await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});return;
    }
    const app=window.__vizi;
    check(await app.setTrackInstrument(0,'glass'),'Glass ready');
    const originalFrame=window.requestAnimationFrame;
    let suppressedFrames=0;
    window.requestAnimationFrame=()=>{suppressedFrames++;return 0;};
    const clock=[];
    const unsubscribe=app.bus.subscribe({name:'intentional QA failure',
      voiceOn(){throw Error('intentional scene voice error');},
      lightOn(){throw Error('intentional scene light error');},
      lightOff(){throw Error('intentional scene release error');},
      move(){throw Error('intentional scene movement error');}});
    app.bus.subscribe({name:'QA clocks',lightOn:(_n,e)=>clock.push(e.at),lightOff:(_n,_m,at)=>clock.push(at),move:(_m,_x,_y,at)=>clock.push(at)});
    app.noteOn(57,.65);await until(()=>app.activeNotes.has(57),'notes without frames');
    const voice=app.bus.voiceAt(57), promises=[];
    for(let i=0;i<1000;i++) {
      app.bus.drag({source:'canvas',midi:57,voice,x:.2+i/2000,y:.5,dx:0,dy:0,bend:.5});
      promises.push(window.NoteDesktop.send({type:'sound',attack:.01,release:.1,brightness:.8,volume:.6,reverb:.2}));
      promises.push(window.NoteDesktop.send({type:'mixer',strip:0,key:'level',value:-i/1000}));
    }
    await Promise.all(promises);
    await until(()=>native().receipts.moves>0,'native movement');
    app.noteOff(57);await until(()=>!app.activeNotes.size && native().audio.held===0,'release without frames');
    check(clock.length>=3 && clock.every(Number.isFinite),'Voice/light/move audio timestamps');
    check(!window.NoteRecovery?.active,'Scene exception did not trigger recovery');
    check(window.NoteDesktop.diagnostics().coalescedCommands>=2900,'Gesture burst was coalesced');
    unsubscribe();result.sceneErrorsIsolated=true;result.timestamps=clock;result.coalesced=window.NoteDesktop.diagnostics().coalescedCommands;
    app.countIn=0;await window.NoteDesktop.send({type:'countIn',bars:0});
    app.looper.record();await until(()=>app.looper.state==='recording','record');
    app.noteOn(60,.7);await wait(220);app.noteOff(60);await wait(120);app.looper.finish();
    await wait(80);app.looper.stop();await until(()=>app.looper.state==='paused','finish');
    app.looper.play();await until(()=>app.looper.state==='playing','loop playback');
    window.dispatchEvent(new Event('blur'));
    Object.defineProperty(document,'hidden',{value:true,configurable:true});
    document.dispatchEvent(new Event('visibilitychange'));
    await wait(300);
    delete document.hidden;
    check(app.looper.state==='playing','Blur and hidden page preserve loop playback');
    result.backgroundPlaybackPreserved=true;
    const before=native().audio.time, sequence=native().receipts.lastSequence;
    await wait(10000);
    // On a sleeping/locked Mac, WebKit may suspend all JS timers. Its first
    // resumed continuation can precede an outstanding IPC reply. Judge the
    // audio clock after fresh delivery, not the pre-suspension read model.
    result.cachedAudioAfterWait=native().audio.time;
    await until(()=>native().audio.time>before+9,'fresh audio receipt after frozen frames');
    check(native().audio.time>before+9,'Audio continues without animation frames');
    check(native().receipts.lastSequence>sequence,'Native events consumed without animation frames');
    check(!native().error && !native().receipts.fault,'Background playback healthy');
    result.frozenFrames={suppressedFrames,audioAdvanced:native().audio.time-before,events:native().receipts.lastSequence-sequence};
    app.looper.stop();await until(()=>native().audio.held===0,'loop voices released');
    app.noteOn(61,.7);await until(()=>native().audio.held>0,'hold before pagehide');
    window.dispatchEvent(new Event('pagehide'));
    await until(()=>native().audio.held===0,'pagehide release');result.pagehideReleased=true;
    window.requestAnimationFrame=originalFrame;
    app.noteOn(63,.7);await until(()=>native().audio.held>0,'hold before reload');
    sessionStorage.setItem('note-hardening-reload',JSON.stringify(result));
    location.reload();
  } catch(error) {
    result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();
    await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
  }
})();
