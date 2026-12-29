// Native preferences/document/mute receipt at one gesture-FIFO position.
// This is not atomic capture of frontend presentation.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){
  if(native()?.error)throw Error(native().error);if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);
 }};
 const stable=value=>JSON.stringify(value,(_key,item)=>item&&typeof item==='object'&&!Array.isArray(item)?Object.fromEntries(Object.keys(item).sort().map(key=>[key,item[key]])):item);
 const result={success:false,phase:window.__noteMusicCapturePhase,stages:[]};window.__noteMusicCaptureProgress=result;
 const data=()=>({preferences:native().audio.preferences,document:window.__vizi.looper.snapshot(),tempo:native().audio.loop.tempo});
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading,'native startup');
  check(native().hardMuted&&!native().storage.error,'Silent healthy music-capture fixture');const app=window.__vizi;
  if(result.phase==='reopen'){
   check(app.looper.state==='paused','Reopen does not autoplay');
   check(!native().audio.click.enabled,'Reopen retains the existing click-off startup policy');
   result.actual=data();check(stable(result.actual)===stable(window.__noteMusicCaptureExpected),'Captured and subsequently edited native music reopens exactly');
   // The page's preferences leave out the tempo, the count-in, the click switch and volume, and loop playback: each is published once in its own field.
   const captured=await window.NoteDesktop.captureMusic(),{bpm,countIn,metronomeOn,metronomeVolume,loopPlayback,...shared}=captured.preferences;
   // A track without a room amount of its own leaves it out of the capture (it hears its instrument's); the page shows 0.
   for(const strip of Object.values(shared.mixer))if('pan' in strip&&!('reverb' in strip))Object.assign(strip,{reverb:0,reverbAdded:false});
   // Name what differs: a field added to one side alone is a preference the page cannot show, or a capture that misses one.
   const page=result.actual.preferences,differs=[...new Set([...Object.keys(shared),...Object.keys(page)])].filter(key=>stable(shared[key])!==stable(page[key]));
   check(!differs.length,'Fresh-process capture reads native preferences: '+differs.map(key=>key+' '+stable(shared[key])+' / '+stable(page[key])).join(', '));
   check(bpm===native().audio.loop.tempo&&countIn===native().audio.click.countIn,'Fresh-process capture reads the engine\'s tempo and count-in');
   check(metronomeVolume===native().audio.click.volume,'Fresh-process capture reads the click volume on its dedicated channel');
   check(captured.preferences.metronomeOn===false,'Fresh-process live capture reads the disabled click');
  } else {
   const original=app.looper.snapshot();
   const firstTempo=window.NoteDesktop.send({type:'tempo',bpm:143});
   const firstMixer=window.NoteDesktop.send({type:'mixer',strip:0,key:'level',value:-9});
   const capturing=window.NoteDesktop.captureMusic();
   const laterTempo=window.NoteDesktop.send({type:'tempo',bpm:137});
   const laterMixer=window.NoteDesktop.send({type:'mixer',strip:0,key:'level',value:-6});
   const [,,captured]=await Promise.all([firstTempo,firstMixer,capturing,laterTempo,laterMixer]);
   await until(()=>native().audio.loop.tempo===137&&native().audio.preferences.mixer.track0.level===-6,'later native gestures');
   check(captured.arrangement.tempo===143&&captured.preferences.bpm===143&&captured.preferences.mixer.track0.level===-9,'One capture cannot mix earlier and later tempo/mixer revisions');
   check(captured.arrangement.settingsRevision<native().audio.revision,'Native capture retains the earlier settings revision');
   check(stable(captured.arrangement.document)===stable(original),'Complete native two-track document captured');
   check(captured.muted&&captured.hardMuted,'Native output lock captured');
   result.orderedCapture=structuredClone(captured);
   const enabling=window.NoteDesktop.send({type:'click',action:'set',enabled:true});
   const clicking=window.NoteDesktop.captureMusic();
   const disabling=window.NoteDesktop.send({type:'click',action:'set',enabled:false});
   const [,clickCapture]=await Promise.all([enabling,clicking,disabling]);
   await until(()=>!native().audio.click.enabled,'later click-off gesture');
   check(clickCapture.preferences.metronomeOn===true,'Live capture remembers the enabled metronome at its FIFO position');
   check((await window.NoteDesktop.captureMusic()).preferences.metronomeOn===false,'Later capture reads the disabled metronome');
   result.clickCapture=clickCapture;result.stages.push('live metronome on -> ordered immutable capture -> metronome off');
   captured.preferences.mixer.track0.level=6;captured.arrangement.document.layers[0].notes[0].midi=99;
   check(native().audio.preferences.mixer.track0.level===-6&&stable(app.looper.snapshot())===stable(original),'Mutating a captured object cannot change native music or its UI mirror');
   result.stages.push('gesture FIFO -> completed preferences/document/mute receipt -> later gestures; detached values');
   await window.NoteDesktop.send({type:'tempo',bpm:137});await until(()=>native().audio.loop.tempo===137,'final tempo');
   // Track 2 gets a room amount and a low cut of its own: both are captured and reopen (the capture leaves them out only while they are off).
   await window.NoteDesktop.send({type:'mixer',strip:1,key:'reverb',value:.4});await window.NoteDesktop.send({type:'mixer',strip:1,key:'lowCut',value:120});
   await until(()=>native().audio.preferences.mixer.track1.reverb===.4&&native().audio.preferences.mixer.track1.lowCut===120,'track 2 room and low cut');
   const roomed=(await window.NoteDesktop.captureMusic()).preferences.mixer;
   check(roomed.track1.reverb===.4&&roomed.track1.reverbAdded===true&&roomed.track1.lowCut===120&&!('reverb' in roomed.track0),'The capture holds the room and low cut a track was given, and only those: '+stable(roomed));
   await window.NoteDesktop.send({type:'click',action:'set',enabled:true});
   await until(()=>native().audio.click.enabled,'click enabled before saving');
   await invoke('desktop_save');result.expected=data();
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!result.diagnostics.errors.length,'No unexpected bridge errors');
  check(!native().error&&!native().storage.error&&!native().receipts.fault&&app.ctx===null,'Healthy native capture lanes without a browser audio graph');result.success=true;
 }catch(error){result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
 await invoke('desktop_qa_finish',{value:result});
})();
