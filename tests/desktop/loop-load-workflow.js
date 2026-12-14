// Completed native loop replacement through the retained looper adapter. The
// named Library/setup transaction remains deliberately disabled.
(async()=>{
 const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms)),native=()=>window.NoteDesktop?.snapshot();
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args),check=(ok,label)=>{if(!ok)throw Error(label);};
 const until=async(test,label)=>{const start=performance.now();while(!test()){
  if(native()?.error)throw Error(native().error);if(performance.now()-start>20000)throw Error('Timeout: '+label);await wait(25);
 }};
 const result={success:false,phase:window.__noteLoopLoadPhase,stages:[]};window.__noteLoopLoadProgress=result;
 const stable=value=>JSON.stringify(value,(_key,item)=>item&&typeof item==='object'&&!Array.isArray(item)?Object.fromEntries(Object.keys(item).sort().map(key=>[key,item[key]])):item);
 const data=()=>({preferences:native().audio.preferences,document:window.__vizi.looper.snapshot(),tempo:native().audio.loop.tempo});
 try {
  await until(()=>window.__vizi?.inputReady&&native()?.audio?.initialized&&!native().storage.loading,'native startup');
  check(native().hardMuted&&!native().storage.error,'Silent healthy native load fixture');const app=window.__vizi;
  if(result.phase==='reopen'){
   check(app.looper.state==='paused','Loaded arrangement reopens paused');
   result.actual=data();check(stable(result.actual)===stable(window.__noteLoopLoadExpected),'Loaded arrangement and settings reopen exactly');
  } else {
   const original=app.looper.snapshot(),captured=await window.NoteDesktop.captureLoop();
   check(Number.isInteger(captured.settingsRevision),'Capture includes an ordered native settings revision');
   await window.NoteDesktop.send({type:'tempo',bpm:149});await until(()=>native().audio.loop.tempo===149,'newer tempo');
   const changed=data();let error='';
   try {await window.NoteDesktop.loadLoop(original,151,{revision:captured.revision,settingsRevision:captured.settingsRevision});}catch(value){error=String(value);}
   check(error.includes('music changed')&&stable(data())===stable(changed),'Stale load preserves newer settings and complete arrangement');
   for(const kind of ['schema','instrument','tempo']){
    const before=data(),guard=await window.NoteDesktop.captureLoop(),invalid=structuredClone(original);
    if(kind==='schema')invalid.version=99;if(kind==='instrument')invalid.instruments[0]='Sampler (website)';
    let rejected=false;
    try {await window.NoteDesktop.loadLoop(invalid,kind==='tempo'?999:151,{revision:guard.revision,settingsRevision:guard.settingsRevision});}catch(_){rejected=true;}
    check(rejected&&stable(data())===stable(before),kind+' refusal preserves complete music');
   }
   result.stages.push('ordered revision guard and invalid schema/instrument/tempo preserve the prior music');
   const replacement={version:2,length:8,cycle:[0,8],muted:[false,false],soloed:[false,false],quantize:[0,.25],instruments:['piano','lofi'],layers:[
    {track:0,span:[0,4],notes:[{id:101,midi:21,velocity:.72,beat:0,duration:1},{id:102,midi:108,velocity:.7,beat:2,duration:1}]},
    {track:1,span:[0,8],notes:[{id:103,midi:76,velocity:.62,beat:1,duration:2}]}]};
   const aborted=new AbortController();aborted.abort();let abortError='';
   try {await app.looper.loadAsync(replacement,{tempo:151,signal:aborted.signal});}catch(value){abortError=value.name;}
   check(abortError==='AbortError'&&stable(data())===stable(changed),'Aborted native adapter leaves current music unchanged');
   check(await app.looper.loadAsync(replacement,{tempo:151}),'Async looper returns completed success');
   check(app.looper.state==='paused'&&native().audio.loop.tempo===151,'Replacement is paused at its own tempo');
   // An old Piano/Felt song loads on the suite's Piano at their pad positions (a song with sound fields is version 3; the
   // old Piano opens at rest, so its track keeps no controls).
   const suite=window.__noteSuite,opened={...replacement,version:3,instruments:replacement.instruments.map(suite.to),
    sound:{tracks:replacement.instruments.map(id=>suite.controls(id)?{controls:suite.controls(id)}:{})}};
   check(stable(app.looper.snapshot())===stable(opened),'Complete two-track replacement is visible before success: '+stable(app.looper.snapshot()));
   check(app.looper.load(replacement)===false,'Synchronous API does not claim an asynchronous native success');
   result.stages.push('explicit async looper -> prepared Piano/Felt resources -> completed replacement and visible document');
   const seen=[],unwatch=app.bus.subscribe({name:'native loaded-score QA',voiceOn:event=>{if(event.owner.startsWith('loop:'))seen.push({midi:event.midi,owner:event.owner,at:event.at});}});
   app.looper.play();await until(()=>app.looper.state==='playing'&&seen.some(e=>e.midi===21)&&seen.some(e=>e.midi===108)&&seen.some(e=>e.midi===76),'loaded arrangement plays through native owners');
   app.looper.stop();await until(()=>app.looper.state==='paused','loaded tracks stop');unwatch();
   check(app.ctx===null&&seen.every(event=>Number.isFinite(event.at)),'Native audio-time notes without a browser audio graph');
   app.noteOn(84,.7);await until(()=>!!app.bus.voiceAt(84),'live input after native replacement');app.noteOff(84);await until(()=>!app.bus.voiceAt(84),'live release');
   result.stages.push('loaded two-track native playback and subsequent live input');result.events=seen;
   await invoke('desktop_save');result.expected=data();
  }
  result.diagnostics=window.NoteDesktop.diagnostics();check(!result.diagnostics.errors.length,'No unexpected bridge errors');
  check(!native().error&&!native().storage.error&&!native().receipts.fault,'Healthy native replacement lanes');result.success=true;
 }catch(error){result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
 await invoke('desktop_qa_finish',{value:result});
})();
