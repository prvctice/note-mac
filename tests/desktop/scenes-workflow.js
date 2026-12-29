// Original scene chooser/renderers while the native Rust Tracks owner plays.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const result={success:false,phase:window.__noteScenesPhase,stages:[],scenes:[]};window.__noteScenesProgress=result;
 const until=async(test,label,timeout=20000)=>{const start=performance.now();while(!test()){
  if(native()?.error)throw Error(native().error);if(window.NoteRecovery?.active)throw Error('Recovery interrupted '+label);
  if(performance.now()-start>timeout)throw Error('Timeout: '+label);await wait(25);
 }};
 const frames=()=>Promise.race([
  new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))),
  wait(15000).then(()=>{throw Error('The WebView did not present animation frames');})
 ]);
 const data=()=>{const a=native().audio,l=a.loop;return{preferences:a.preferences,document:l.document,notes:l.notes,regions:l.regions,takes:l.takes,instruments:l.instruments,quantize:l.quantize,tempo:l.tempo};};
 // The native music lane publishes the saved mix's scene separately from the complete loop document.
 const saved=()=>({...data(),scene:native().audio.scene});
 const readStats=id=>Object.fromEntries(Object.entries(window.__vizi.sceneStats(id)||{}).map(([key,value])=>[key,typeof value==='function'?value():value]));
 const canvasFor=id=>document.getElementById(id==='pool'?'shared-pool-canvas':id==='cloud'?'light-canvas':id==='overflow'?'skate-canvas':id+'-canvas');
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading,'native startup');
  const app=window.__vizi;check(native().hardMuted,'Scene QA is silent');check(app.ctx===null,'No browser synth context');
  if(result.phase==='reopen'){
   check(app.looper.state==='paused'&&!native().audio.held,'Clean paused reopen');
   const expected=window.__noteScenesExpected;
   await until(()=>native().audio.scene?.id===expected.scene.id&&app.sceneWorld===expected.scene.id,'restore saved visual');
   result.actual=saved();check(JSON.stringify(result.actual)===JSON.stringify(expected),'Scene switching preserves the complete saved arrangement and visual');
  }else{
   const original=structuredClone(data());result.catalog=NoteScenes.list.map(scene=>scene.id);
   check(result.catalog.join(' ')==='murmuration constellation shimmer static halation blue-hour cumulus aquarium garden pool passage signal cloud prism overflow phosphor-cat','The 16 visuals, in order: '+result.catalog.join(' '));
   const names=NoteScenes.list.map(scene=>scene.name.trim());
   check(names.every(Boolean)&&new Set(names).size===16,'All 16 visual names are distinct');
   const observer={on:[],off:[],moves:[]},unsubscribe=app.bus.subscribe({name:'scene catalog QA',lightOn:(_note,e)=>observer.on.push(e),lightOff:(_note,midi,at)=>observer.off.push({midi,at}),move:(midi,x,y,at)=>observer.moves.push({midi,x,y,at})});
   app.looper.play();await until(()=>app.looper.state==='playing','native loop playback');
   const visit=async(id,pass)=>{
    result.pendingScene={id,pass,stage:'loading'};
    app.noteOn(76,.68);await until(()=>app.bus.voiceAt(76)&&app.activeNotes.has(76),'held player note before '+id);
    const clock=native().audio.time,sequence=native().receipts.lastSequence;
    check(app.shell.visual.state().scenes.some(scene=>scene.id===id),'Visual panel lists '+id);app.shell.visual.choose(id);
    const entryId=id==='overflow'?'skate':id;
    await until(()=>{const state=app.sceneStatus.find(scene=>scene.id===entryId);if(state?.failed)throw Error(id+': '+state.failed);return state?.active&&state.loaded&&!state.loading;},'load '+id,30000);
    await until(()=>app.sceneWorld===id&&app.inputReady,'active '+id);result.pendingScene.stage='animation frames';await frames();
    check(app.looper.state==='playing'&&app.bus.voiceAt(76),'Scene switch preserves transport and held player');
    result.pendingScene.stage='paint';
    await until(()=>{const c=canvasFor(id);return c&&c.width>1&&c.height>1&&c.getClientRects().length;},'Original renderer surface '+id);
    const canvas=canvasFor(id);
    const before=readStats(entryId);
    result.pendingScene.stage='native note';
    app.noteOn(79,.75);await until(()=>app.bus.voiceAt(79)&&app.activeNotes.has(79),'fresh native note in '+id);await frames();
    // Dance Floor loads its renderer asynchronously. A visible canvas can precede its first frame with the note.
    result.pendingScene.stage='note response';
    if(id==='pool')await until(()=>readStats(entryId).lit>before.lit,'Native note lights original Pool water');
    if(['constellation','signal','passage','garden'].includes(id))await until(()=>Number(canvas.dataset.held)>0,'Native held notes reach '+id);
    if(id==='prism')await until(()=>readStats(entryId).held>0,'Native held notes reach Prism');
    if(id==='overflow')await until(()=>{const s=readStats(entryId);return s.ready&&s.held>0&&s.mode==='overflow';},'Native notes reach original world '+id);
    const stats=readStats(entryId),dataset={...canvas.dataset};
    app.noteOff(79);app.noteOff(76);await until(()=>!app.bus.voiceAt(79)&&!app.bus.voiceAt(76),'native player release in '+id);await frames();
    check(app.looper.state==='playing'&&native().audio.time>clock,'Native loop advances across '+id);
    check(native().receipts.lastSequence>sequence,'Native events continue across '+id);
    check(!native().error&&!native().receipts.fault&&!window.NoteRecovery?.active,'Healthy '+id);
    const row={id,pass,entryId,status:app.sceneStatus.find(scene=>scene.id===entryId),canvas:{id:canvas.id,width:canvas.width,height:canvas.height,dataset},stats,audioAdvanced:native().audio.time-clock};
    result.scenes.push(row);result.stages.push(pass+': '+id);
    result.pendingScene=null;
   };
   for(const id of result.catalog)await visit(id,'cold');
   for(const id of [...result.catalog].reverse())await visit(id,'warm');
   app.looper.stop();await until(()=>app.looper.state==='paused'&&!native().audio.held&&!app.activeNotes.size,'clean native stop');unsubscribe();
   check(JSON.stringify(data())===JSON.stringify(original),'Scene browsing and player audition preserve notes, regions, takes and music preferences');
   check(observer.on.length>0&&observer.off.length>0&&observer.on.every(e=>Number.isFinite(e.at))&&observer.off.every(e=>Number.isFinite(e.at)),'Original scene listeners receive audio timestamps');
   result.noteEdges={on:observer.on.length,off:observer.off.length};
   await until(()=>native().audio.scene?.id===app.sceneWorld,'selected visual reached the song');
   await invoke('desktop_save');result.expected=structuredClone(saved());
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!result.diagnostics.errors.length,'No native bridge/listener errors');
  check(!native().error&&!native().receipts.fault,'Native scene lanes healthy');result.success=true;
 }catch(error){result.error=String(error);result.environment={visibility:document.visibilityState,focus:document.hasFocus()};result.diagnostics=window.NoteDesktop?.diagnostics();}
 await invoke('desktop_qa_finish',{value:result});
})();
