(async()=>{
 const cfg=__CONFIG__;
 const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
 const send=m=>window.NoteDesktop.send(m);
 const snap=()=>window.NoteDesktop?.snapshot(), midi=()=>snap()?.midi;
 const sleep=ms=>new Promise(r=>setTimeout(r,ms)), now=()=>Math.round(performance.now());
 const result={success:false,mode:cfg.mode,stages:[]};
 const note=n=>midi()?.held?.some(p=>p[0]===n);
 const off=()=>!midi().held.length&&!midi().sustain&&!midi().pedalled.length&&!snap().audio.held;
 const picked=id=>midi().input?.name===cfg.name&&midi().input?.id===String(id);
 const listed=id=>midi().devices.some(d=>d.name===cfg.name&&d.id===String(id));
 const check=(x,label)=>{if(!x) throw Error(label)};
 const sample=()=>({enabled:midi()?.enabled,connected:midi()?.input?.name===cfg.name,id:midi()?.input?.id,
   own:midi()?.devices?.filter(d=>d.name===cfg.name)?.map(d=>d.id),messages:midi()?.messages,held:midi()?.held,
   pedal:midi()?.sustain,voices:snap()?.audio?.held,err:midi()?.error});
 let seq=0,pending=null,lastPosted=0,start=now();
 async function post(){
    lastPosted=now();
    await invoke("desktop_diagnostic",{value:{hotplug:pending}});
 }
 async function command(cmd,arg=0) {
    pending={token:cfg.token,seq:++seq,cmd,arg};
    window.__noteEditProgress={hotplug:pending};
    start=now();
    await post();
 }
 async function until(fn,label,ms=4500) {
   const t=now();
   while(!fn()){
     if (snap()?.error)throw Error(snap().error);
     if(now()-t>ms)throw Error('Timed out: '+label);
     if(pending && now()-lastPosted>100)await post();
     await sleep(20);
   }
   result.stages.push({label,ms:now()-start,...sample()});
 }
 async function strike(n){
   await command("press",n);
   await until(()=>note(n)&&snap().audio.held>0,'new MIDI note '+n,1700);
   await command("release",n);
   await until(off,'release '+n,1700);
 }
 async function hold(n){
   await command('press',n);
   await until(()=>note(n)&&snap().audio.held>0,'hold '+n,1700);
   await command('pedal',1);
   await until(()=>midi().sustain&&note(n),'held pedal',1700);
 }
 try{
   await until(()=>window.__vizi?.inputReady&&snap()?.audio?.initialized&&!snap().storage.loading,'startup',24000);
   check(snap().hardMuted,'QA must be hard muted');
   check(!midi().input&&!midi().enabled,'fresh QA must not attach to hardware');
   await send({type:'midiConnect',chosen:{id:'',name:cfg.name}});
   await until(()=>midi().enabled&&midi().chosen?.name===cfg.name&&!midi().input,'waiting for named keyboard before arrival');
   await sleep(650);
   await command('up',cfg.uid);
   await until(()=>picked(cfg.uid)&&listed(cfg.uid),'attach after launch');
   await strike(60);
   await hold(61);
   await command('down');
   await until(()=>!midi().input&&!listed(cfg.uid)&&off()&&midi().enabled,'unplug clears note and pedal and waits');
   await command('up',cfg.uid);
   await until(()=>picked(cfg.uid)&&listed(cfg.uid),'same ID after visible unplug');
   await strike(62);
   await command('down');
   await until(()=>!midi().input&&!listed(cfg.uid)&&off()&&midi().enabled,'second unplug');
   await command('up',cfg.next);
   await until(()=>picked(cfg.next)&&listed(cfg.next),'same name, different ID');
   await strike(63);
   if(cfg.mode==='offline'){
     await hold(65);
     await command('offline',1);
     await until(()=>!midi().input&&off(),'offline clears held state');
     await command('offline',0);
     await until(()=>picked(cfg.next),'offline keyboard returns');
     await strike(66);
   }else if(cfg.mode==='rapid'||cfg.mode==='rescan'){
     // Immediately after automatic discovery the next poll is still far away.
     await hold(65);
     await command('replace',cfg.next);
     if(cfg.mode==='rescan'){
       await sleep(300);
       await send({type:'midiRefresh'});
     }
     await until(()=>picked(cfg.next)&&off(),'replacement cleared old key, pedal and voice');
     await strike(66);
   }else if(cfg.mode==='rapid-idle'){
     await command('replace',cfg.next);
     await sleep(1550);
     check(picked(cfg.next),'device should still be selected');
     await strike(67);
   }
   await send({type:'midiDisconnect'});
   await until(()=>!midi().enabled&&!midi().input&&off(),'manual disconnect');
   await command('replace',cfg.next);
   await sleep(1150);
   check(!midi().enabled&&!midi().input,'manual disconnect must stay off');
   check(!midi().overflows,'no ingress overflow');
   check(!snap().receipts.fault,'audio callback fault');
   result.success=true;
 }catch(e){result.error=String(e);result.last=sample();result.stack=e.stack}
 try{if(midi()?.enabled)await send({type:'midiDisconnect'})}catch{}
 await invoke("desktop_qa_finish",{value:result});
})();
