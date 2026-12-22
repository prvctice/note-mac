// Original timeline command surface -> typed FIFO -> shared Rust edits/history.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
 const native=()=>window.NoteDesktop?.snapshot();
 const check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){
   if(native()?.error)throw Error(native().error);
   if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);
 }};
 const result={success:false,phase:window.__noteEditPhase,stages:[]};
 window.__noteEditProgress=result;
 const data=()=>{const l=native().audio.loop;return {notes:l.notes,regions:l.regions,takes:l.takes,instruments:l.instruments,quantize:l.quantize,tempo:l.tempo,length:l.state.beats};};
 // The seed names Piano and Felt (scripts/test-desktop-edits.mjs): it opens on the suite's Piano, each track at its old
 // sound's pad position (the engine's table, through tests/desktop/suite.js).
 const suite=window.__noteSuite,pads=()=>JSON.stringify(suite.trackControls(native()).slice(0,2));
 const opened=['piano','lofi'].map(suite.to),openedPads=JSON.stringify(['piano','lofi'].map(suite.controls));
 try {
  await until(()=>window.__vizi?.timeline && native()?.audio?.initialized && !native().storage.loading,'native timeline ready');
  check(native().hardMuted,'Edit QA must be silent');const app=window.__vizi,view=app.timeline;
  if(result.phase==='reopen') {
   check(app.looper.state==='paused','Edited document restores paused');
   result.actual=data();check(JSON.stringify(result.actual)===JSON.stringify(window.__noteEditExpected),'Edited notes, regions, takes and assignments survive process reopen');
  } else {
   const initial=structuredClone(data()), before=initial.notes.filter(n=>n.active!==false);
   const ids=[before.find(n=>n.track===0).id,before.find(n=>n.track===1).id];
   view.select({kind:'notes',ids});check(view.run('nudge:ArrowUp').done,'Original timeline nudge admitted');
   await until(()=>ids.every(id=>app.looper.notes(false).find(n=>n.id===id)?.midi===before.find(n=>n.id===id).midi+1),'two-track grouped nudge');
   app.looper.undo();await until(()=>JSON.stringify(data().notes)===JSON.stringify(initial.notes),'one Undo restores both tracks');
   app.looper.redo();await until(()=>ids.every(id=>app.looper.notes(false).find(n=>n.id===id)?.midi===before.find(n=>n.id===id).midi+1),'Redo grouped edit');
   result.stages.push('grouped nudge/undo/redo');
   const stale=await window.NoteDesktop.send({type:'edit',revision:0,action:{kind:'delete',ids}});
   check(stale.accepted===false,'Stale edit refused');check(!native().error,'Stale edit is nonfatal');
   result.stages.push('stale revision rejected');
   // The UI clipboard remains the shared Rust planner; native assigns new IDs.
   view.select({kind:'notes',ids:[ids[0]]});check(view.run('copy').done,'Copy note');
   const count=app.looper.notes(false).length;check(view.run('paste').done,'Paste note');
   await until(()=>app.looper.notes(false).length===count+1 && view.selection().ids.some(id=>!initial.notes.some(n=>n.id===id)),'acknowledged pasted selection');
   result.stages.push('note copy/paste with native IDs');
   // Immediate Undo cannot overtake a typed edit in the shared FIFO.
   const note=app.looper.notes(false).find(n=>n.id===ids[0]), pitch=note.midi;
   const edit=app.looper.commitTimeline({kind:'edit',edits:[{id:note.id,midi:pitch+1}]},app.looper.revision);
   app.looper.undo();await edit;await until(()=>app.looper.notes(false).find(n=>n.id===note.id)?.midi===pitch,'FIFO edit then Undo');
   result.stages.push('immediate Undo follows edit');
   await until(()=>view.can('duplicate'),'timeline settles');
   view.select({kind:'region',layer:0});check(view.run('duplicate').done,'Original region duplicate');
   const oldRegions=initial.regions.length;
   await until(()=>app.looper.regions().length===oldRegions+1 && view.selection().kind==='region' && view.selection().layer!==0,'acknowledged region duplication');
   await until(()=>view.can('copy'),'region settles');check(view.run('copy').done,'Original region copy');
   await until(()=>view.can('paste'),'region clipboard acknowledged');const regionCount=app.looper.regions().length;
   check(view.run('paste').done,'Original region paste');await until(()=>app.looper.regions().length===regionCount+1,'pasted full region');
   result.stages.push('region duplicate/copy/paste');
   await until(()=>view.can('copy'),'region paste settles');
   check(app.looper.chooseTake(1,1),'Original take menu action');
   await until(()=>app.looper.takes(1).some(g=>g.group===1&&g.takes.some(t=>t.take===1&&t.active)),'native take choice');
   result.stages.push('take choice');
   // Do not wait for the 100 ms state lane between these gestures. The capture
   // is a completed native FIFO read, and coalescing cannot erase either tempo.
   const prior=window.NoteDesktop.send({type:'tempo',bpm:143});
   const captured=window.NoteDesktop.captureLoop();
   const later=window.NoteDesktop.send({type:'tempo',bpm:137});
   await prior;const receipt=await captured;await later;
   check(receipt.tempo===143,'Ordered capture includes earlier native commands and excludes later gestures');
   await until(()=>data().tempo===137,'later tempo reaches the read model');
   check(JSON.stringify(receipt.document)===JSON.stringify(app.looper.snapshot()),'Ordered capture preserves the complete arrangement');
   result.stages.push('ordered native capture between coalescible tempo gestures');
   await invoke('desktop_save');result.expected=data();
   check(new Set(result.expected.notes.map(n=>n.id)).size===result.expected.notes.length,'Unique saved note IDs');
   check(result.expected.instruments[0]===opened[0] && result.expected.instruments[1]===opened[1] && pads()===openedPads,'Track assignments preserved: each old sound\'s suite instrument and pad: '+pads());
  }
  const snapshot=app.looper.snapshot(),setup=app.captureSetup();
  check(snapshot&&snapshot.instruments[0]===opened[0]&&snapshot.instruments[1]===opened[1],'Native public snapshot preserves string instrument IDs');
  await until(()=>pads()===openedPads,'each track keeps its pad position');
  check(JSON.stringify(setup.loop)===JSON.stringify(snapshot),'Original setup capture includes the complete native loop');
  const stable=JSON.stringify(app.looper.snapshot());snapshot.layers[0].notes[0].midi=1;setup.loop.instruments[0]='changed';
  check(JSON.stringify(app.looper.snapshot())===stable,'Captured documents cannot mutate the live native arrangement');
  result.stages.push('public native loop/setup capture and mutation isolation');
  const ordered=await window.NoteDesktop.captureLoop();
  check(JSON.stringify(ordered.document)===stable,'Ordered native capture agrees with the settled public document');
  check(ordered.revision===native().audio.loop.revision,'Capture identifies its native document revision');
  result.stages.push('native capture revision receipt');
  result.diagnostics=window.NoteDesktop.diagnostics();check(!result.diagnostics.errors.length,'No bridge errors');
  check(!native().error && !native().storage.error && !native().receipts.fault,'Native edit/storage lanes healthy');result.success=true;
 } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
 await invoke('desktop_qa_finish',{value:result});
})();
