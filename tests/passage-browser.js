const frame=document.querySelector('#app'),report=document.querySelector('#report');
const wait=ms=>new Promise(r=>setTimeout(r,ms)),app=()=>frame.contentWindow.__vizi,canvas=()=>frame.contentDocument.querySelector('#passage-canvas');
const log=s=>{report.textContent+=s+'\n';},check=(ok,s)=>{if(!ok)throw Error(s);log('PASS '+s);};
async function ready(){for(let i=0;i<150;i++){if(app()&&canvas()?.dataset.ready==='true')return app();await wait(100);}throw Error('Scene did not load');}
async function save(name,body){const r=await fetch('/__passage__/'+name,{method:'POST',body});if(!r.ok)throw Error('Save failed '+name);}
async function capture(name){const blob=await new Promise(resolve=>frame.contentWindow.requestAnimationFrame(()=>canvas().toBlob(resolve)));if(!blob)throw Error('Empty capture');await save(name,blob);log('SAVED '+name);}
document.querySelector('#capture').onclick=()=>capture('idle.png');
document.querySelector('#played').onclick=()=>capture('played.png');
document.querySelector('#chord').onclick=async()=>{const h=await ready();await h.preparePlaying();[43,50,55,62,67,74].forEach(n=>h.noteOn(n,.8));};
document.querySelector('#release').onclick=()=>app().releaseAllNotes();
document.querySelector('#stock').onchange=async e=>{const h=await ready();h.applySceneSettings('passage',{...h.getSceneSettings('passage'),passageStock:e.target.value});};
document.querySelector('#run').onclick=async()=>{
 const button=document.querySelector('#run');button.disabled=true;report.textContent='';
 let recorder,stream,destination;const h=await ready(),original=h.getSceneSettings('passage');
 try{
  await h.preparePlaying();h.setMuted(true);h.releaseAllNotes();
  h.applySceneSettings('passage',{...original,passageStock:'metro',passageShutter:.64});
  await wait(8500);check(+canvas().dataset.trails===0,'Silence has no shutter trails');
  check(canvas().dataset.ready==='true'&&!canvas().dataset.error,'Night Passage loads');
  const time=+canvas().dataset.time;await wait(600);check(+canvas().dataset.time>time+.3,'Traffic moves in silence');check(canvas().dataset.composition==='original-cityscape'&&+canvas().dataset.lightSources===69,'Original light-city composition restored without photographic or modeled backdrop');await capture('idle.png');
  destination=h.ctx.createMediaStreamDestination();h.preMaster.connect(destination);stream=canvas().captureStream(30);destination.stream.getAudioTracks().forEach(t=>stream.addTrack(t));
  const chunks=[];recorder=new MediaRecorder(stream,{mimeType:'video/webm;codecs=vp9,opus',videoBitsPerSecond:7000000});recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};recorder.start();
  h.noteOn(43,.25);await wait(500);const gentleRush=+canvas().dataset.rush;h.noteOff(43);await wait(8500);
  h.noteOn(43,.9);await wait(90);check(+canvas().dataset.attack>.2&&+canvas().dataset.shutter>.1,'Note attack opens the shutter within 90 ms');await wait(410);check(+canvas().dataset.energy>.1&&+canvas().dataset.trails===5,'A bass note opens one five-light exposure family');check(canvas().dataset.sharpTraffic==='exposed','Every moving traffic light shares the musical shutter');h.noteOff(43);
  [48,55,60,64,67,72].forEach(n=>h.noteOn(n,.8));await wait(750);check(canvas().dataset.held==='6'&&+canvas().dataset.trails>=35,'A chord sustains six musical exposure families');await capture('metro.png');check(+canvas().dataset.rush>gentleRush+.15,'Hard chords build more camera motion than a gentle note');const firstBuild=+canvas().dataset.build;await wait(3500);check(+canvas().dataset.build>firstBuild+.06,'Holding a chord continues to develop the exposure');log('PLAYED '+canvas().dataset.fps+' fps');h.releaseAllNotes();
  const phrase=[48,55,60,64,67,72,67,64,45,52,57,60,64,69,64,60,41,48,53,57,60,65,60,57,43,50,55,59,62,67,62,55];
  for(let i=0;i<phrase.length;i++){
   const note=phrase[i];h.noteOn(note,.44+(i%4)*.12);setTimeout(()=>h.noteOff(note),900);await wait(260);
  }
  // A crescendo should reshape the whole city, not just brighten straight lanes.
  const earlyBend=+canvas().dataset.bend;
  for(let bar=0;bar<10;bar++){
   for(const n of [43,50,55,62,67,74]){h.noteOff(n);h.noteOn(n,.65+bar*.03);await wait(90);}
   await wait(180);
  }
  await wait(1000);
  check(+canvas().dataset.build>.90&&+canvas().dataset.bend>.85,'A sustained crescendo opens the full curved exposure');
  check(+canvas().dataset.bend>=earlyBend,'Curvature builds through the musical crescendo');
  await capture('played.png');await wait(1000);h.releaseAllNotes();await wait(100);check(canvas().dataset.held==='0','All notes release after a dense phrase');
  const releaseClock=canvas().dataset.releaseClock;
  check(canvas().dataset.releasePose==='held'&&+canvas().dataset.frozenTrails>0,'Released exposures keep their captured shape');
  await wait(500);check(canvas().dataset.releaseClock===releaseClock,'Release fades the exposure without rewinding the camera path');
  const recoveringBase=+canvas().dataset.baseVisibility;check(recoveringBase>.28&&recoveringBase<.95,'Traffic returns gradually while streaks are still fading');
  await wait(3000);check(+canvas().dataset.baseVisibility>recoveringBase&&+canvas().dataset.baseVisibility>.90&&+canvas().dataset.trails>0,'Original traffic is visible before exposure tails expire');
  h.audioPulse(3,.8,.3,.6);await wait(160);check(+canvas().dataset.energy>.1,'Imported audio drives the exposure');h.clearAudioPulses();await wait(500);check(canvas().dataset.sharpTraffic==='exposed','Musical exposure remains active through its release tail');
  const count=+canvas().dataset.trails;for(let i=0;i<100;i++){h.noteOn(36+i%48,.85);h.noteOff(36+i%48);}await wait(100);check(+canvas().dataset.trails<=96,'Dense input keeps a bounded trail count');
  for(const stock of ['sodium','nocturne','metro']){h.applySceneSettings('passage',{...original,passageStock:stock});await wait(650);check(canvas().dataset.stock===stock,'Film stock '+stock+' applies');await capture(stock+'.png');}
  h.noteOn(60,.75);h.applySceneSettings('pool',h.getSceneSettings('pool'));await wait(250);check(canvas().style.display==='none','Leaving suspends Night Passage');
  h.applySceneSettings('passage',original);await wait(350);check(canvas().style.display==='block'&&canvas().dataset.held==='1','Returning restores a held note');h.releaseAllNotes();
  const setup=h.captureSetup();check(setup.settings.ground==='passage'&&setup.settings.passageStock===original.passageStock,'Saved setups include scene and film settings');
  await wait(9000);check(+canvas().dataset.energy<.025&&canvas().dataset.held==='0'&&+canvas().dataset.trails===0,'Release returns to a quiet exposure');
  check(+canvas().dataset.shutter===0&&+canvas().dataset.bend===0,'Silence fully closes the optical shutter and settles the distortion');
  check(canvas().getContext('webgl2').getError()===0,'No WebGL errors');
  await new Promise(resolve=>{recorder.onstop=resolve;recorder.stop();});const blob=new Blob(chunks,{type:recorder.mimeType});check(blob.size>100000,'Motion and audio encoded');await save('study.webm',blob);
  const v=document.querySelector('#film');v.src=URL.createObjectURL(blob);v.hidden=false;
  await new Promise((resolve,reject)=>{v.onloadedmetadata=resolve;v.onerror=reject;});check(v.videoWidth>0&&v.videoHeight>0,'Recorded movie decodes');
  log('MEASURED '+canvas().dataset.fps+' fps');log('PASS ALL');await save('report.json',JSON.stringify({report:report.textContent,dataset:{...canvas().dataset},dimensions:[canvas().width,canvas().height],bytes:blob.size}));
 }catch(error){log('FAIL '+error.stack);if(recorder?.state==='recording')recorder.stop();}
 finally{stream?.getTracks().forEach(t=>t.stop());if(destination)h.preMaster.disconnect(destination);h.releaseAllNotes();h.applySceneSettings('passage',original);button.disabled=false;}
};

// A deliberately musical build, rather than an instantaneous input stress.
document.querySelector('#build').onclick=async()=>{
 const button=document.querySelector('#build');button.disabled=true;
 const h=await ready();await h.preparePlaying();h.releaseAllNotes();
 const chord=[43,50,55,62,67,74];
 try{
  for(let bar=0;bar<14;bar++){
   for(const n of chord){h.noteOff(n);h.noteOn(n,Math.min(.95,.25+bar*.055));await wait(90);}
   await wait(180);
  }
  await wait(900);await capture('played.png');log('BUILD development '+canvas().dataset.build+' / rush '+canvas().dataset.rush+' / '+canvas().dataset.fps+' fps');
 }finally{button.disabled=false;}
};
