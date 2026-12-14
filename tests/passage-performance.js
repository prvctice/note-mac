const f=document.querySelector('#app'),out=document.querySelector('#report'),wait=ms=>new Promise(r=>setTimeout(r,ms));
const summarize=values=>{const sorted=[...values].sort((a,b)=>a-b);return {frames:values.length,fps:+(1000/(values.reduce((a,b)=>a+b,0)/values.length)).toFixed(1),medianMs:+sorted[Math.floor(sorted.length*.5)].toFixed(1),p95Ms:+sorted[Math.floor(sorted.length*.95)].toFixed(1),maxMs:+Math.max(...values).toFixed(1),over50ms:values.filter(v=>v>50).length,over100ms:values.filter(v=>v>100).length};};
document.querySelector('#run').onclick=async()=>{
 const button=document.querySelector('#run');button.disabled=true;let rec,stream,dest;
 try{
  const h=f.contentWindow.__vizi;await h.preparePlaying();h.setMuted(true);h.releaseAllNotes();
  const results={},native=new URLSearchParams(location.search).get('recorder')==='app';
  let before;
  results.recorder=native?'app':'vp9';
  for(const recording of [false,true]){
   out.textContent=JSON.stringify(results,null,2)+'\nSettling before '+(recording?'recording':'live')+' sample…';h.releaseAllNotes();await wait(9000);
   const chunks=[];
   if(recording&&native){before=new Set((await f.contentWindow.__vizi.library.listTakes()).map(t=>t.id));h.startRecording('video');while(!h.recordingActive)await wait(50);}
   if(recording&&!native){dest=h.ctx.createMediaStreamDestination();h.preMaster.connect(dest);stream=f.contentDocument.querySelector('#passage-canvas').captureStream(30);dest.stream.getAudioTracks().forEach(t=>stream.addTrack(t));rec=new MediaRecorder(stream,{mimeType:'video/webm;codecs=vp9,opus',videoBitsPerSecond:7000000});rec.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};rec.start();}
   out.textContent=JSON.stringify(results,null,2)+'\nMeasuring '+(recording?'recording':'live')+' for 20 seconds…';
   const intervals=[],geometry=[],exposures=[];let lastFilm=null,lastExposure=performance.now();let running=true,last=performance.now(),start=last;
   function sample(t){if(!running)return;intervals.push(t-last);last=t;const c=f.contentDocument.querySelector("#passage-canvas");if(c.dataset.filmFrame!==lastFilm){lastFilm=c.dataset.filmFrame;geometry.push(+c.dataset.geometryMs);exposures.push(t-lastExposure);lastExposure=t;}requestAnimationFrame(sample);}requestAnimationFrame(sample);
   const notes=[43,50,55,62,67,74];let i=0;
   while(performance.now()-start<20000){const n=notes[i++%notes.length];h.noteOff(n);h.noteOn(n,.82);await wait(180);}
   running=false;h.releaseAllNotes();
   results[recording?'recorded':'live']=summarize(intervals.slice(1));
   results[recording?'recorded':'live'].geometry=summarize(geometry);results[recording?'recorded':'live'].exposures=summarize(exposures.slice(1));
   if(recording&&native){h.stopRecording();let take;for(let j=0;j<400;j++){take=(await f.contentWindow.__vizi.library.listTakes()).find(t=>!before.has(t.id));if(take)break;await wait(50);}if(!take)throw Error('Take did not persist');const content=await f.contentWindow.__vizi.library.getTake(take.id);const blob=content.media;await fetch('/__passage__/study.webm',{method:'POST',body:blob});document.querySelector('#film').src=URL.createObjectURL(blob);document.querySelector('#film').hidden=false;results.bytes=blob.size;results.mime=blob.type;}
   if(recording&&!native){await new Promise(resolve=>{rec.onstop=resolve;rec.stop();});const blob=new Blob(chunks,{type:rec.mimeType});await fetch('/__passage__/study.webm',{method:'POST',body:blob});const video=document.querySelector('#film');video.src=URL.createObjectURL(blob);video.hidden=false;results.bytes=blob.size;stream.getTracks().forEach(t=>t.stop());h.preMaster.disconnect(dest);stream=dest=null;}
  }
  const c=f.contentDocument.querySelector('#passage-canvas');results.dimensions=[c.width,c.height];results.revision=c.dataset.revision;
  out.textContent=JSON.stringify(results,null,2);await fetch('/__passage__/report.json',{method:'POST',body:JSON.stringify(results)});
 }catch(e){out.textContent+='\nFAIL '+e.stack;}finally{if(rec?.state==='recording')rec.stop();stream?.getTracks().forEach(t=>t.stop());button.disabled=false;f.contentWindow.__vizi?.releaseAllNotes();}
};
