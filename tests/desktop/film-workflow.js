// Video export in the real app window (scripts/test-desktop-film.mjs runs it). Silent (hard muted), a
// scratch data folder, the save sheet answered by NOTE_DESKTOP_QA_EXPORT_DIR. Phases (window.__noteFilmPhase):
//   sync    File → Export video… (the menu bar's item), its options step, 1080p · 30 fps, the film made with the flash hook
//           (each frame white when a note lights in it, else black: window.__noteFilmFlash) for the runner's sync check;
//           then the refusals: a second export while one runs, Signal before its save sheet; then Stop leaves nothing.
//   scenes  every visual that can be filmed, filmed at 720p · 30 fps under its own name ("Film <id>"), timed.
//   speed   the three-minute song at 1080p · 30 fps on the visual named by window.__noteFilmScene, timed.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const phase=window.__noteFilmPhase;
 const result={success:false,phase,stages:[],films:[]};window.__noteFilmProgress=result;
 const until=async(test,label,timeout=20000)=>{const start=performance.now();while(!test()){
  if(native()?.error)throw Error(native().error);if(window.NoteRecovery?.active)throw Error('Recovery interrupted '+label);
  if(performance.now()-start>timeout)throw Error('Timeout: '+label);await wait(50);
 }};
 const endedId=()=>native()?.songs?.ended?.id??0;
 /** Wait for the export started after ending `before` to end; its ending and how long it took (wall clock). */
 const ended=async(before,started,label,timeout=600000)=>{
  await until(()=>endedId()>before&&!native().songs.exporting,label,timeout);
  const e=native().songs.ended;return {...e,wall:(Date.now()-started)/1000};
 };
 const choose=async id=>{
  const app=window.__vizi;app.shell.visual.choose(id);
  const entry=id==='overflow'?'skate':id;
  await until(()=>{const s=app.sceneStatus.find(scene=>scene.id===entry);if(s?.failed)throw Error(id+': '+s.failed);return s?.active&&s.loaded&&!s.loading;},'load '+id,30000);
  await until(()=>app.sceneWorld===id,'showing '+id);await wait(800);
 };
 const progress=[];let watching=true;
 (async()=>{while(watching){const e=native()?.songs?.export;if(e&&e.phase!=='choosing')progress.push([Date.now(),e.phase,e.fraction]);await wait(250);}})();
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading&&native().songs,'native startup',60000);
  check(native().hardMuted,'Film QA is silent');
  await until(()=>native().audio.loop?.document?.layers?.length>0,'the test song',20000);
  if(phase==='sync'){
   await choose('constellation');
   window.__noteFilmFlash=true;
   // The menu bar's item: its options step opens over the scene, the last choice lit (1080p · 30 fps the first time).
   window.NoteDesktop.menu('export-video');
   await until(()=>document.querySelector('[data-kit=menuitem][data-label="1080p · 30 fps"]'),'the options step');
   const items=[...document.querySelectorAll('[data-kit=menuitem]')].map(el=>el.dataset.label);
   result.options=items;
   check(items.join()==='1080p · 30 fps,1080p · 60 fps,720p · 30 fps,720p · 60 fps','The options: '+items.join());
   check(document.querySelector('[data-kit=menuitem][data-label="1080p · 30 fps"]').getAttribute('aria-checked')==='true','1080p · 30 fps is lit first');
   const before=endedId(),started=Date.now();
   document.querySelector('[data-kit=menuitem][data-label="1080p · 30 fps"]').click();
   await until(()=>document.querySelector('dialog.export-range[open]'),'the range sheet');
   document.querySelector('.export-presets button[value=song]').click();
   document.querySelector('dialog.export-range button.primary').click();
   await until(()=>native().songs.exporting,'the export starts');
   // One at a time: a second is refused in words while this one runs.
   await until(()=>native().songs.export&&native().songs.export.phase!=='choosing','past the save sheet',20000);
   let second='';try{await window.__noteFilmExport({kind:'video',name:'Second'});}catch(error){second=String(error.message||error);}
   result.second=second;check(/One export at a time/.test(second),'A second export is refused: '+second);
   // The live visual is held under a still while it films.
   await until(()=>document.getElementById('film-still'),'the still over the visual',60000);
   const e=await ended(before,started,'the sync film');
   result.films.push({name:'sync',ended:e,progress:progress.splice(0)});
   check(e.outcome==='finished','The film finished: '+(e.message||e.outcome));
   await until(()=>!document.getElementById('film-still'),'the live visual back',5000);
   window.__noteFilmFlash=false;
   // Signal cannot be filmed: said before any save sheet.
   await choose('signal');
   let refused='';try{await window.__noteFilmExport({kind:'video',name:'Signal'});}catch(error){refused=String(error.message||error);}
   result.signal=refused;check(refused==='Signal uses clips or live video. Choose another visual for frame-by-frame video export.','Signal is refused before its save sheet: '+refused);
   check(!native().songs.exporting,'Nothing ran for Signal');
   window.NoteDesktop.menu('export-video');
   await until(()=>document.querySelector('[role=menu], [data-kit=menu]'),'the options step for Signal');
   result.signalMenu=document.querySelector('[data-kit=menuitem]')?.dataset.label;
   check(result.signalMenu==='Choose another visual'&&document.querySelector('[data-kit=menuitem]').getAttribute('aria-disabled')==='true','Signal offers no choice');
   document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));await wait(300);
   // Stop while it films: stopped, nothing saved (the runner checks the folder).
   await choose('prism');
   const b2=endedId(),s2=Date.now();
   const run=window.__noteFilmExport({kind:'video',name:'Stopped',film:{height:720,fps:30}}).catch(error=>String(error));
   await until(()=>(native().songs.export?.fraction??0)>0.3,'filming under way',120000);
   check(await invoke('desktop_export_cancel',{version:window.__noteBridgeVersion}),'Stop is taken');
   const e2=await ended(b2,s2,'the stopped film');await run;
   result.films.push({name:'stopped',ended:e2});
   check(e2.outcome==='stopped','Stopped: '+e2.outcome);
   await until(()=>!document.getElementById('film-still'),'the live visual back after Stop',5000);
  } else if(phase==='scenes'){
   const scenes=NoteScenes.list.map(s=>s.id).filter(id=>id!=='signal'&&id!=='shimmer');// both play film clips (src/core/film.ts UNFILMABLE)
   result.catalog=scenes;
   for(const id of scenes){
    await choose(id);
    const before=endedId(),started=Date.now();
    await window.__noteFilmExport({kind:'video',name:'Film '+id,film:{height:720,fps:30}});
    const e=await ended(before,started,'film '+id);
    result.films.push({name:id,ended:e,progress:progress.splice(0)});
    check(e.outcome==='finished','Film of '+id+': '+(e.message||e.outcome));
    result.stages.push(id);
   }
  } else if(phase==='speed'){
   const id=window.__noteFilmScene||'constellation';
   await choose(id);
   const before=endedId(),started=Date.now();
   await window.__noteFilmExport({kind:'video',name:'Speed '+id,film:{height:1080,fps:30}});
   const e=await ended(before,started,'the long film',900000);
   result.films.push({name:id,ended:e,progress:progress.splice(0)});
   check(e.outcome==='finished','The long film: '+(e.message||e.outcome));
  }
  result.diagnostics=window.NoteDesktop.diagnostics();
  check(!native().error&&!native().receipts.fault,'Native lanes healthy');
  result.success=true;
 }catch(error){result.error=String(error&&error.stack||error);result.environment={visibility:document.visibilityState,focus:document.hasFocus()};}
 watching=false;
 await invoke('desktop_qa_finish',{value:result});
})();
