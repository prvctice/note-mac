const frame=document.getElementById('app'),report=document.getElementById('report'),exports=document.getElementById('exports');
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const app=()=>frame.contentWindow.__vizi;
const canvas=()=>frame.contentDocument.getElementById('signal-canvas');
const log=s=>{report.textContent+=s+'\n';report.scrollTop=report.scrollHeight;};
const check=(x,s)=>{if(!x)throw Error(s);log('PASS '+s);};
const chord=[36,43,48,51,55,58,62,67,74,79];
const play=()=>{app().applySceneSettings('signal',app().getSceneSettings('signal'));chord.forEach(n=>app().noteOn(n,.95));};
document.getElementById('hold').onclick=play;
document.getElementById('release').onclick=()=>app().releaseAllNotes();
function download(blob,name,label){const a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=name;a.textContent=label;exports.append(a);return a;}
function capture(name){return new Promise(resolve=>canvas().toBlob(blob=>{download(blob,name+'.png',name);const img=new Image();img.src=URL.createObjectURL(blob);document.getElementById('proof').append(img);resolve();}));}
document.getElementById('capture').onclick=()=>capture('signal-live-'+Date.now());
function sample(){const c=canvas(),gl=c.getContext('webgl2');const data=new Uint8Array(64*64*4);gl.readPixels(Math.floor(c.width/2)-32,Math.floor(c.height/2)-32,64,64,gl.RGBA,gl.UNSIGNED_BYTE,data);let sum=0;for(let i=0;i<data.length;i+=4)sum+=data[i]+data[i+1]+data[i+2];return {data,sum,error:gl.getError()};}
document.getElementById('run').onclick=async()=>{
 const button=document.getElementById('run');button.disabled=true;report.textContent='';
 try{
  const host=app();await host.preparePlaying();host.setMuted(true);host.releaseAllNotes();
  host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalBreakup:.85,signalMemory:.85,signalMode:'flow',signalSource:'portfolio'});
  await wait(3300);check(!canvas().dataset.error,'Scene and all shaders load');
  const d=frame.contentDocument,w=frame.contentWindow,initialWidth=frame.style.width,initialHeight=frame.style.height,initialHidden=d.body.classList.contains('kb-min');
  const metro=d.getElementById('rail-metronome');
  check(!metro.hidden&&w.getComputedStyle(metro).display!=='none','Metronome is visible in the main controls');
  const metroBefore=host.metronomeOn;metro.click();check(host.metronomeOn!==metroBefore&&metro.getAttribute('aria-pressed')===String(host.metronomeOn),'Visible metronome toggles the actual clock');metro.click();
  try{
   for(const width of [1440,800,390,320]){
    frame.style.width=width+'px';frame.style.height='844px';
    for(const hidden of [false,true]){
     if(d.body.classList.contains('kb-min')!==hidden)d.getElementById('kb-collapse').click();
     await wait(1000);
     const c=canvas().getBoundingClientRect(),rim=d.getElementById('instrument-rim').getBoundingClientRect(),rail=d.getElementById('instrument-rail').getBoundingClientRect();
     check(['left','right','top','bottom'].every(edge=>Math.abs(c[edge]-rim[edge])<1.5)&&w.getComputedStyle(canvas()).clipPath.includes('28px'),'Signal fits the rounded frame at '+width+'px / keys '+(hidden?'hidden':'shown'));
     check(c.bottom<=rail.top+1&&rail.left>=0&&rail.right<=width+1&&d.getElementById('instrument-rail').scrollWidth<=rail.width+1,'Footage clears controls and rail fits at '+width+'px');
    }
   }
  }finally{frame.style.width=initialWidth;frame.style.height=initialHeight;if(d.body.classList.contains('kb-min')!==initialHidden)d.getElementById('kb-collapse').click();await wait(1000);}
  const idle=sample();check(idle.sum>10000&&idle.error===0,'Canvas contains image pixels with no GL errors');
  await capture('signal-rest');
  const stream=canvas().captureStream(30),chunks=[];
  const recorder=new MediaRecorder(stream,{mimeType:'video/webm;codecs=vp9',videoBitsPerSecond:6000000});recorder.ondataavailable=e=>chunks.push(e.data);recorder.start();
  play();await wait(250);const hit=sample();let delta=0;for(let i=0;i<hit.data.length;i++)delta+=Math.abs(hit.data[i]-idle.data[i]);
  check(delta/hit.data.length>5,'Dense chord materially transforms the image ('+(delta/hit.data.length).toFixed(1)+' mean byte difference)');
  check(Number(canvas().dataset.held)===10,'Ten simultaneous notes reach Signal');await capture('signal-chord');
  await wait(1500);check(Number(canvas().dataset.visualEnergy)<.17,'Held chord recovers after its initial impact');
  for(let i=0;i<16;i++){const n=48+(i*7)%36;host.noteOn(n,.55+(i%3)*.2);await wait(80);host.noteOff(n);}await wait(500);
  host.releaseAllNotes();await wait(3300);check(canvas().dataset.held==='0','Release clears every held note');check(Number(canvas().dataset.energy)<.04,'Image energy settles after release');
  await new Promise(resolve=>{recorder.onstop=resolve;recorder.stop();});stream.getTracks().forEach(t=>t.stop());const clip=new Blob(chunks,{type:recorder.mimeType});check(clip.size>50000,'Visual recording contains encoded frames ('+Math.round(clip.size/1024)+' KB)');download(clip,'signal-playtest.webm','Download live playtest');
  for(let i=0;i<18;i++){host.audioPulse(2,.4,.4,.45);await wait(120);}
  check(Number(canvas().dataset.energy)>.20&&Number(canvas().dataset.energy)<.4,'Soft song meter stays reactive without accumulating into maximum mosh');
  host.clearAudioPulses();await wait(200);check(canvas().dataset.held==='0','Song gestures clear when playback stops');
  const still=await (await fetch('../scenes/signal/assets/collection/c01-1.jpg')).blob();await host.loadSignalMedia(new File([still],'test-image.jpg',{type:'image/jpeg'}));await wait(300);check(canvas().dataset.source==='test-image.jpg','Local image loading');
  let invalid=false;try{await host.loadSignalMedia(new File(['bad'],'bad.txt',{type:'text/plain'}));}catch{invalid=true;}check(invalid&&canvas().dataset.source==='test-image.jpg','Invalid files preserve the previous source');
  await host.loadSignalMedia(new File([clip],'test-video.webm',{type:'video/webm'}));await wait(600);check(canvas().dataset.source==='test-video.webm','Recorded video loads as a looping media source');
  const videoA=sample();await wait(700);const videoB=sample();check(videoA.sum!==videoB.sum,'Loaded video advances through frames');
  for(const mode of ['rupture','terminal','flow']){host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalMode:mode});await wait(200);check(canvas().dataset.mode===mode,'Treatment '+mode+' renders');}
  host.applySceneSettings('pool',host.getSceneSettings('pool'));await wait(200);check(canvas().style.display==='none','Switching scene hides Signal and releases notes');host.applySceneSettings('signal',host.getSceneSettings('signal'));await wait(300);check(canvas().style.display==='block','Signal resumes after switching back');
  host.noteOn(60,.8);host.applySceneSettings('pool',host.getSceneSettings('pool'));host.applySceneSettings('signal',host.getSceneSettings('signal'));await wait(200);check(Number(canvas().dataset.held)===1,'A held note is restored when returning to Signal');host.releaseAllNotes();
  host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalSource:'portfolio'});host.resetSignalMedia();await wait(200);check(canvas().dataset.source.startsWith('Mosh mix · shot '),'Built-in media restores');check(sample().error===0,'No GL errors after all media and scene changes');
  for(const source of ['portfolio']){
   host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalSource:source});host.resetSignalMedia();await wait(2500);
   check(canvas().dataset.footage==='true'&&Number(canvas().dataset.cut)>.9&&!canvas().dataset.mediaError,source+' footage decodes');
   const before=canvas().dataset.mediaTime;await wait(400);check(before!==canvas().dataset.mediaTime,source+' footage advances');
   await capture('signal-'+source+'-rest');play();await wait(1300);await capture('signal-'+source+'-played');host.releaseAllNotes();check(sample().error===0,source+' chord has no GL errors');
  }
  host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalSource:'portfolio'});host.resetSignalMedia();await wait(2500);
  const firstShot=Number(canvas().dataset.shot),totalShots=Number(canvas().dataset.shotCount);
  check(canvas().dataset.source.startsWith('Mosh mix · shot ')&&canvas().dataset.footage==='true','Playlist resumes its shuffled position');
  host.advanceSignalMedia(-1);await wait(900);check(Number(canvas().dataset.shot)===(firstShot-1+totalShots)%totalShots&&canvas().dataset.footage==='true','Previous navigates the shuffled order');
  host.advanceSignalMedia(1);await wait(900);check(Number(canvas().dataset.shot)===firstShot,'Next returns to the prior position');
  host.advanceSignalMedia(1);await wait(900);const continuedShot=Number(canvas().dataset.shot);check(continuedShot===(firstShot+1)%totalShots,'Next advances the shuffled playlist');
  host.applySceneSettings('pool',host.getSceneSettings('pool'));await wait(200);host.applySceneSettings('signal',host.getSceneSettings('signal'));await wait(300);check(Number(canvas().dataset.shot)===continuedShot,'Mix keeps its shot across scene changes');
  await capture('signal-portfolio-rest');play();await wait(1200);await capture('signal-portfolio-played');host.releaseAllNotes();
  log('MEASURED '+canvas().dataset.fps+' fps / '+canvas().dataset.cpuMs+' ms CPU per frame');log('PASS ALL');
 }catch(error){log('FAIL '+error.stack);}finally{app()?.releaseAllNotes();button.disabled=false;}
};
