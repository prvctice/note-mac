// Make your own, in the packaged app, silently. The runner wrote a recording of plucked single notes
// (porch_pluck.wav); this drops it through the call a real drop on the window makes (desktop_qa_drop → Maker::dropped,
// as WindowEvent::DragDrop does). One quiet line says it is capturing, then "Captured · Porch pluck"; the new
// instrument is selected for the armed track (the Sound panel shows it chosen), and plays (the runner checks its pitch in the
// diagnostic capture). Then the square: dragged to Worn · Far and to Clean · Close through its own pointer handlers,
// the same note each time (the runner checks the rendered sound changed), and the song saves it. The reopen restores
// the instrument, the track's sound and the square's point.
(async () => {
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const native=()=>window.NoteDesktop?.snapshot();
  const check=(ok,label)=>{if(!ok)throw Error(label);};
  const until=async(test,label,ms=15000)=>{const start=performance.now();while(!test()){
    if(native()?.error)throw Error(native().error);
    if(performance.now()-start>ms)throw Error('Timeout: '+label);
    await wait(20);
  }};
  const $=selector=>document.querySelector(selector);
  const result={success:false,phase:window.__noteMakePhase,stages:[],notes:[]};
  const sound=()=>native().soundFields;
  const capture=()=>native().instrumentCapture;
  const entry=id=>native().library?.instruments.find(e=>e.id===id);
  const openSound=async()=>{
    if(!$('#panel-audio').classList.contains('open'))$('#audio-toggle').click();
    await until(()=>$('#panel-audio').classList.contains('open')&&$('#instrument-buttons button'),'the Sound panel');};
  const square=()=>$('#sound-square'),plane=()=>$('#sound-square-plane');
  // Where the square's point is drawn ([worn, far]).
  const point=()=>{const d=plane().querySelector('.sound-dot');return [parseFloat(d.style.left)/100,1-parseFloat(d.style.top)/100];};
  // A drag on the square through its own handlers: press at `from`, move in steps, release at `to`.
  const drag=async(from,to)=>{
    const r=plane().getBoundingClientRect(),at=([x,y])=>({clientX:r.left+x*r.width,clientY:r.top+(1-y)*r.height});
    const fire=(type,p)=>plane().dispatchEvent(new PointerEvent(type,{bubbles:true,cancelable:true,pointerId:7,button:0,buttons:type==='pointerup'?0:1,isPrimary:true,...at(p)}));
    fire('pointerdown',from);
    for(let i=1;i<=10;i++){fire('pointermove',[from[0]+(to[0]-from[0])*i/10,from[1]+(to[1]-from[1])*i/10]);await wait(30);}
    fire('pointerup',to);
  };
  // A note from the keyboard; its approximate frame in the capture (the runner finds the onset near it).
  const app=()=>window.__vizi;
  const play=async(midi,label,ms=700)=>{
    const clock=native().audio;
    const frame=Math.round(clock.time*clock.sampleRate);
    app().noteOn(midi,.72);await until(()=>app().activeNotes.has(midi),'note '+midi);
    await wait(ms);app().noteOff(midi);await wait(1500);
    result.notes.push({label,midi,frame,rate:clock.sampleRate});
  };
  const near=(a,b,e=.03)=>Math.abs(a-b)<e;
  try {
    await until(()=>app()?.inputReady && native()?.audio?.initialized && !native().storage.loading && sound() && native().library,'native restore, input readiness, sound fields and the library');
    check(native().hardMuted,'Make-your-own QA must be silent');
    check(!/[?&]pro=1/.test(location.search),'A QA launch has no pro flag');
    await window.NoteDesktop.send({type:'countIn',bars:0});
    if(result.phase==='record') {
      app().looper.arm(0);await until(()=>app().looper.armed===0,'arm track 1');
      // The song's Piano opened on the suite's Piano: its own pad and three knobs stand in the square's place.
      await openSound();
      check(native().audio.loop.instruments[0]===window.__noteSuite.to('piano'),'The old Piano song opens on the suite: '+native().audio.loop.instruments[0]);
      await until(()=>!$('#sound-pad').hidden&&square()&&square().hidden,'A suite instrument shows its pad, not the square');
      check(!$('#sound-page')&&!document.querySelector('#tracks-band .sound-plane'),'No sound page without the pro flag');
      check(!sound().tracks[0].attitude&&!sound().tracks[0].environment,'Untouched, the track has no sound of its own');
      $('#sound-close').click();await until(()=>!$('#panel-audio').classList.contains('open'),'the panel closes');
      result.stages.push({name:'pad-shown'});
      // Drop the recording.
      const before=capture()?.revision||0;
      await window.__TAURI__.core.invoke('desktop_qa_drop',{paths:[window.__noteMakeRecording]});
      await until(()=>capture()?.revision>before&&capture().working,'the capture starts');
      check(capture().line==='Capturing Porch pluck…','The working line: '+capture().line);
      await until(()=>$('#scene-status')?.textContent===capture().line,'the line on the scene');
      result.stages.push({name:'capturing',line:capture().line});
      await until(()=>!capture().working,'the capture finishes',150000);
      check(capture().line==='Captured · Porch pluck'&&capture().instrument==='porch-pluck','The result: '+JSON.stringify(capture()));
      await until(()=>$('#scene-status')?.textContent==='Captured · Porch pluck','the result on the scene');
      const made=entry('porch-pluck');
      check(made&&made.status==='ready'&&made.playing&&made.family==='sampled'&&made.zones>=3,'Listed and playing: '+JSON.stringify(made));
      check(native().library.characters.some(c=>c.id==='porch-pluck-attitude'),'Its attitude is a library character');
      // Selected for the track you play, and the Sound panel shows it.
      await until(()=>native().audio.instrument==='porch-pluck'&&native().audio.loop.instruments[0]==='porch-pluck','selected for track 1',20000);
      check(!$('#panel-audio').classList.contains('open'),'Nothing opens over the scene');
      await openSound();
      await until(()=>$('#instrument-buttons button.active')?.textContent.includes('Porch pluck'),'the Sound panel shows it chosen');
      check($('#instrument-description').textContent==='Made from porch_pluck.wav, sampled from 5 notes.','Its line: '+$('#instrument-description').textContent);
      check($('#panel-audio .instrument-editor .space-subtitle').textContent==='Porch pluck','The panel names it');
      // A capture has no player controls: the square is there, under the instrument, with its four words and one point.
      await until(()=>square()&&!square().hidden&&$('#sound-pad').hidden,'The square shows under the instrument');
      const words=[...square().querySelectorAll('.sound-pole')].map(w=>w.textContent.trim()).sort();
      check(JSON.stringify(words)===JSON.stringify(['Clean','Close','Far','Worn']),'Four pole words: '+words);
      check(square().querySelectorAll('.sound-dot').length===1,'One point');
      check(!sound().tracks[0].environment&&!$('#set-reverb').closest('.panel-row').hidden,'Reverb shows while the track plays into the song room');
      result.stages.push({name:'captured',entry:made,line:capture().line});
      // It plays at pitch: on two of its zones' roots and between them.
      for(const midi of [60,67,62])await play(midi,'pitch');
      // The square starts from its own attitude; the plain note first, then Worn · Far, then Clean · Close.
      await play(64,'plain',900);
      const own=sound().characters.find(c=>c.id==='porch-pluck-attitude');
      check(own&&near(point()[0],own.axes[0],.01),'The point starts where its own attitude does: '+point()+' '+JSON.stringify(own?.axes));
      await drag([.5,.5],[.95,.95]);
      await until(()=>sound().tracks[0].attitude&&sound().tracks[0].environment&&near(sound().tracks[0].attitude.axes[0],.95)&&near(sound().tracks[0].environment.axes[0],.95),'the drag reaches the engine',8000);
      check(sound().tracks[0].attitude.character==='porch-pluck-attitude','The square moves the instrument\'s own attitude: '+sound().tracks[0].attitude.character);
      await until(()=>near(point()[0],.95)&&near(point()[1],.95),'the point stays where it was let go');
      check($('#set-reverb').closest('.panel-row').hidden,'In a room of its own, the track no longer hears the Reverb knob, so it steps aside');
      await play(64,'worn-far',900);
      await drag([.95,.95],[.05,.05]);
      await until(()=>near(sound().tracks[0].attitude.axes[0],.05)&&near(sound().tracks[0].environment.axes[0],.05),'the second drag',8000);
      await play(64,'clean-close',900);
      result.stages.push({name:'square',sound:sound().tracks[0]});
      // Keys nudge it too.
      plane().focus();plane().dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowRight',bubbles:true,cancelable:true}));
      await until(()=>near(sound().tracks[0].attitude.axes[0],.07,.005),'an arrow nudges it');
      // The song keeps it.
      await until(()=>JSON.stringify(native().audio.loop.document?.sound?.tracks?.[0])===JSON.stringify(sound().tracks[0]),'the document keeps the sound');
      await window.__TAURI__.core.invoke('desktop_save');
      result.expected={instrument:native().audio.loop.instruments[0],sound:sound().tracks[0],point:point()};
    } else {
      result.expected=window.__noteMakeExpected;
      await until(()=>native().audio.loop?.instruments[0]==='porch-pluck','the song names the instrument');
      await until(()=>entry('porch-pluck')?.playing,'the library plays it again',20000);
      await until(()=>JSON.stringify(sound().tracks[0])===JSON.stringify(result.expected.sound),'the track\'s sound is restored',20000);
      await openSound();
      await until(()=>!square().hidden&&near(point()[0],result.expected.point[0],.005)&&near(point()[1],result.expected.point[1],.005),'the square\'s point is restored');
      await play(64,'reopened',900);
      result.actual={instrument:native().audio.loop.instruments[0],sound:sound().tracks[0],point:point()};
      result.stages.push({name:'restored',actual:result.actual});
    }
    result.diagnostics=window.NoteDesktop.diagnostics();
    check(!result.diagnostics.errors.length,'No bridge errors: '+result.diagnostics.errors.join(' | '));
    check(!native().storage.error&&!native().receipts.fault,'Storage and native event lanes healthy');
    result.success=true;
  } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
})();
