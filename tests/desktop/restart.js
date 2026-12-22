// A held native Piano voice encounters the existing device-fault test seam.
// CUA clicks the original recovery screen's Reload button. The second process
// must initialize and play again, then close with reconciled native ownership.
(async () => {
  const wait=ms=>new Promise(r=>setTimeout(r,ms));
  const until=async test=>{const start=performance.now();while(!test()){if(performance.now()-start>12000)throw Error('Restart QA timed out');await wait(20);}};
  try {
    await until(()=>window.__vizi?.inputReady && window.NoteDesktop?.snapshot().audio?.initialized);
    const app=window.__vizi;
    if(!window.__noteDesktopAfterRestart && !window.NoteDesktop.snapshot().audio.loop.instruments.every(id=>id===null))throw Error('Startup assigned an unintended track sound');
    if(!await app.setTrackInstrument(0,'note-piano'))throw Error('Piano did not load');
    app.noteOn(60,.7);await until(()=>app.activeNotes.has(60));
    if(!window.__noteDesktopAfterRestart) {
      await window.__TAURI__.core.invoke('desktop_qa_fault');
      await until(()=>window.NoteRecovery?.active);
      return; // The real Reload control is exercised by CUA.
    }
    await wait(250);app.noteOff(60);await until(()=>!app.activeNotes.size);
    await window.__TAURI__.core.invoke('desktop_qa_finish',{value:{success:true,restarted:true,diagnostics:window.NoteDesktop.diagnostics()}});
  } catch(error) {
    await window.__TAURI__.core.invoke('desktop_qa_finish',{value:{success:false,error:String(error),diagnostics:window.NoteDesktop?.diagnostics()}});
  }
})();
