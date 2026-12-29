// Audio tracks through the real UI, silently, with a file standing in for the
// microphone (NOTE_DESKTOP_INPUT_FILE): a Piano part on track 1; Track 2 made
// audio, its input set (the first pair, Left only), armed and recorded from its
// own menu, input sheet and header (the input open only while an audio track is armed or
// recording); each audio take counts in a bar with the count-in off (the
// looper's floor); a second take Record opens by itself; save, then a new
// process restores both.
(async () => {
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const native=()=>window.NoteDesktop?.snapshot();
  const check=(ok,label)=>{if(!ok)throw Error(label);};
  const until=async(test,label,ms=15000)=>{const start=performance.now();while(!test()){
    if(native()?.error)throw Error(native().error);
    if(performance.now()-start>ms)throw Error('Timeout: '+label);
    await wait(20);
  }};
  const send=message=>window.NoteDesktop.send(message);
  const $=selector=>document.querySelector(selector);
  const audio=()=>native().audioTracks;
  // The bridge version the page speaks (16 introduced audio tracks).
  const peaks=async id=>window.__TAURI__.core.invoke('desktop_command',{version:native().version,message:{type:'audioPeaks',id}}).catch(()=>null);
  const result={success:false,phase:window.__noteAudioPhase,stages:[]};
  const capture=()=>{
    const loop=native().audio.loop;
    return {regions:loop.regions.map(r=>({track:r.track,start:r.start,end:r.end,audio:r.audio||null})),
      notes:loop.notes.length,kinds:(loop.document?.kinds)||['midi','midi'],version:loop.document?.version,tempo:loop.tempo};
  };
  try {
    await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized && !native().storage.loading && audio(),'native restore, input readiness and audio tracks');
    check(native().hardMuted,'Audio QA must be silent');
    const app=window.__vizi;
    if(result.phase==='record') {
      app.countIn=0;await send({type:'countIn',bars:0});
      app.setTempo(120);await until(()=>native().audio.loop.tempo===120,'tempo');
      check(await app.setTrackInstrument(0,'note-piano'),'Piano selected');
      app.looper.arm(0);app.looper.record();await until(()=>app.looper.state==='recording','piano recording');
      for(const midi of [60,64,67]) {
        app.noteOn(midi,.7);await until(()=>app.activeNotes.has(midi),'Piano note');
        await wait(260);app.noteOff(midi);await wait(240);
      }
      app.looper.finish();await until(()=>app.looper.state==='playing','piano finish');
      app.looper.stop();await until(()=>app.looper.state==='paused','piano pause');
      // Everything about the audio track through the track's own menu and input sheet, at the window's ordinary size:
      // Track 2's instrument word opens its menu (no sound page without the hidden pro flag), MIDI and Audio first;
      // once it is an audio track the word opens its input sheet instead.
      check(innerWidth>700,'A desktop-sized window: '+innerWidth);
      if(!document.body.classList.contains('tracks-open'))$('#tracks-toggle').click();
      await until(()=>document.body.classList.contains('tracks-open'),'band open');
      check(!$('#sound-page')&&!document.querySelector('.sound-page'),'No sound page without the pro flag');
      const menu=()=>$('.kit-pop.tracks-band-menu [role=menu]'),sheet=()=>$('.kit-pop.tracks-sheet[data-kind=input]'),shown=n=>!!n&&n.getClientRects().length>0;
      const items=()=>[...(menu()?.querySelectorAll('[role^=menuitem]')||[])],item=label=>items().find(i=>i.dataset.label===label);
      const word$=$(`.tracks-head[data-track="1"] .tracks-instrument`);
      check(word$.getAttribute('aria-haspopup')==='menu','The instrument word opens a menu');
      const openMenu=async t=>{
        const opener=$(`.tracks-head[data-track="${t}"] .tracks-instrument`);
        if(!shown(menu())||opener.getAttribute('aria-expanded')!=='true')opener.click();
        await until(()=>shown(menu())&&opener.getAttribute('aria-expanded')==='true'&&menu().getAttribute('aria-label')==='Instrument · Track '+(t+1),'Track '+(t+1)+' instrument menu');
        check(items()[0]?.dataset.label==='MIDI'&&items()[0].getAttribute('aria-checked')==='true'&&items()[1]?.dataset.label==='Audio'&&items()[1].getAttribute('aria-checked')==='false','MIDI and Audio stand first, MIDI checked');
      };
      const openSheet=async()=>{
        word$.click();
        await until(()=>shown(sheet())&&word$.getAttribute('aria-expanded')==='true','the input sheet');
        check(sheet().getAttribute('role')==='dialog'&&!shown(menu()),'The input is a dialog, not a menu');
      };
      // A MIDI part cannot become audio while it holds notes: the menu says so and the kind stays.
      await openMenu(0);
      check(item('Piano')?.getAttribute('aria-checked')==='true'&&item('Electric piano')&&item('Bass'),'A MIDI track\'s menu offers the instruments, its own checked');
      item('Audio').click();await wait(300);
      check(audio().tracks[0].kind==='midi','A track with notes keeps its kind');
      await openMenu(1);
      item('Audio').click();
      await until(()=>audio().tracks[1].kind==='audio','track 2 becomes audio');
      check(audio().input.simulated,'The microphone is replaced by the test file');
      await until(()=>audio().input.devices.length>0,'inputs listed');
      // Choosing Audio closes the menu: the header holds Arm, Monitor and the level (the word reopens the input's sheet).
      await until(()=>!menu(),'Audio closes the menu');
      await until(()=>/Mono 1/.test(word$.textContent)&&word$.getAttribute('aria-haspopup')==='dialog','The word names the input: '+word$.textContent);
      const head1=$('.tracks-head[data-track="1"]');
      check(shown(head1.querySelector('.tracks-arm'))&&shown(head1.querySelector('.tracks-monitor'))&&!head1.querySelector('.tracks-level').hidden,'The header shows Arm, Monitor and the level');
      check(!audio().input.open,'Nothing opens the input but Arm or Record');
      await openSheet();
      const kinds=()=>[...sheet().querySelectorAll('.tracks-kind [role=radio]')];
      check(kinds().map(b=>b.textContent.trim()).join(',')==='MIDI,Audio'&&kinds()[1].getAttribute('aria-checked')==='true','The sheet starts with MIDI · Audio, Audio chosen');
      // Channels are the device's pairs (Inputs 1–2, …), then what the track takes from the pair: Stereo · Left only ·
      // Right only. The first pair, Stereo, then Left only: each side reaches the engine and the header word, which
      // names Left only of the first pair Mono 1.
      const track2=()=>audio().tracks[1],pairs=()=>sheet().querySelector('.kit-picker[aria-label^="Input pair"]');
      const side=text=>[...sheet().querySelectorAll('.tracks-input-sides [role=radio]')].find(b=>b.textContent.trim()===text);
      const chosen=text=>side(text)?.getAttribute('aria-checked')==='true';
      check(sheet().querySelector('.kit-picker[aria-label^="Input device"]'),'The sheet offers the device');
      pairs().click();
      const pair=()=>$('.kit-pop [role=menu][aria-label="Input pair"] [data-label="Inputs 1–2"]');
      await until(()=>shown(pair()),'the pairs');pair().click();
      await until(()=>track2().firstChannel===0&&pairs().getAttribute('aria-label')==='Input pair: Inputs 1–2','the first pair chosen');
      check(shown(sheet()),'Choosing a pair leaves the sheet open');
      check(shown(side('Stereo'))&&shown(side('Left only'))&&shown(side('Right only')),'Stereo · Left only · Right only under the pair');
      side('Stereo').click();
      await until(()=>track2().source==='stereo'&&chosen('Stereo')&&/Stereo/.test(word$.textContent),'Stereo from the first pair: '+word$.textContent);
      side('Left only').click();
      await until(()=>track2().source==='mono1'&&track2().firstChannel===0&&chosen('Left only')&&/Mono 1/.test(word$.textContent),'Left only of the first pair is Mono 1: '+word$.textContent);
      check(!audio().input.open,'Choosing channels does not open the input');
      check(sheet().querySelector('.tracks-input-trim')&&sheet().querySelector('.tracks-input-gain')&&sheet().querySelector('.tracks-input-monitor'),'Gain, Monitor and Latency trim are in the sheet');
      // Esc closes the sheet back to the word.
      const closeSheet=async()=>{
        sheet().querySelector('.tracks-input-monitor').focus();
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}));
        await until(()=>!sheet()&&word$.getAttribute('aria-expanded')==='false'&&document.activeElement===word$,'Esc closes the sheet back to the word');
      };
      await closeSheet();
      head1.querySelector('.tracks-monitor').click();
      await until(()=>audio().tracks[1].monitor,'monitor on');
      // Arm on the header opens the input for its track.
      const arm=t=>$(`.tracks-head[data-track="${t}"] .tracks-arm`);
      arm(1).click();
      await until(()=>audio().input.open&&app.looper.armed===1,'Arm opens the input');
      await until(()=>arm(1).getAttribute('aria-pressed')==='true','Arm is lit');
      // The record target moving to a MIDI track closes it (nothing lit, nothing listening).
      $('.tracks-head[data-track="0"] .tracks-name').click();
      await until(()=>app.looper.armed===0&&!audio().input.open&&!audio().input.armed,'selecting a MIDI track closes the input');
      check(arm(1).getAttribute('aria-pressed')==='false','Arm is unlit');
      // Nothing else opens it either without an audio target: the engine refuses, with a notice.
      await send({type:'audioArm',enabled:true});
      await until(()=>/Choose an audio track/.test(audio().notice||''),'opening the input needs an audio track');
      await wait(200);check(!audio().input.open&&!audio().input.armed,'The refused input stays closed');
      // With the MIDI track armed, Track 2's Arm arms it alongside (one pass records both); its Arm again drops it.
      arm(1).click();
      await until(()=>audio().input.open&&app.looper.armed===0&&app.looper.withAudio===1,'Arm alongside the MIDI track');
      await until(()=>arm(1).getAttribute('aria-pressed')==='true','Arm alongside is lit');
      arm(1).click();
      await until(()=>app.looper.armed===0&&app.looper.withAudio==null&&!audio().input.open,'Arm again drops the alongside track');
      // Choosing Track 2 makes it the only target, and its Arm opens the input for it alone.
      $('.tracks-head[data-track="1"] .tracks-name').click();
      await until(()=>app.looper.armed===1,'Track 2 is the record target');
      if(!audio().input.open)arm(1).click();
      await until(()=>audio().input.open&&app.looper.armed===1&&app.looper.withAudio==null,'armed again');
      check(!arm(1).disabled&&arm(1).getAttribute('aria-pressed')==='true','Arm can close it');
      // The count-in is off (above), yet an audio take counts in a bar: the looper's floor, so the level shows first.
      app.looper.record();await until(()=>app.looper.state==='overdubbing'&&app.looper.countIn,'an audio take counts in a bar with the count-in off');
      await until(()=>audio().recording,'take begins');
      const id=audio().recording;
      // While the take records, its input cannot change: the controls are disabled, and a refused command (sent raw,
      // as an older page might) is a notice; the session and the take carry on.
      await until(()=>arm(1).disabled,'Arm is locked while recording');
      await openSheet();
      const held=b=>!!b&&(b.disabled||b.getAttribute('aria-disabled')==='true');
      await until(()=>held(sheet().querySelector('.kit-picker[aria-label^="Input device"]'))&&held(pairs()),'The input device and its pair are locked while recording');
      check(['Stereo','Left only','Right only'].every(t=>held(side(t))||held(side(t).closest('[role=radiogroup]'))),'What it takes from the pair is locked while recording');
      await closeSheet();
      await send({type:'audioArm',enabled:false});
      await until(()=>/Finish recording/.test(audio().notice||''),'the refusal is a notice');
      await send({type:'audioDevice',deviceId:'no-such-input'});
      await wait(300);
      check(!native().error && !native().done && audio().recording===id && audio().input.open,'The session and the take carry on');
      await until(()=>!app.looper.countIn,'the count-in ends',6000);
      await wait(2300);
      app.looper.finish();await until(()=>app.looper.state==='playing','audio finish');
      await until(()=>audio().takes.some(t=>t.id===id&&t.state==='ready'),'take written and loaded',20000);
      check(!audio().notice,'The refusal ends with the take');
      check(audio().input.open,'The armed track keeps its input after the take');
      const take=audio().takes.find(t=>t.id===id);
      check(take.seconds>1.5,'The take holds the recording: '+take.seconds);
      const region=native().audio.loop.regions.find(r=>r.audio?.id===id);
      check(region && region.track===1,'The take is an audio part on track 2');
      const p=await peaks(id);
      check(p && p.max.length>100 && Math.max(...p.max)>.2,'The take has a waveform with the input in it');
      await wait(1500);
      check(audio().input.xruns===0 && audio().input.droppedFrames===0,'No dropped input');
      app.looper.stop();await until(()=>app.looper.state==='paused','audio pause');
      // Arm again closes it.
      arm(1).click();await until(()=>!audio().input.open&&!audio().input.armed,'input closes');
      // Record on the audio track without Arm opens the input for that take only.
      app.looper.record();await until(()=>audio().recording&&audio().recording!==id,'a second take begins');
      const second=audio().recording;
      check(audio().input.open,'Record opened the input');
      // It counts in its bar too; the take is timed from the downbeat, so Finish never lands inside the count-in.
      await until(()=>!app.looper.countIn,'the second count-in ends',6000);
      await wait(1500);
      app.looper.finish();await until(()=>audio().takes.some(t=>t.id===second&&t.state==='ready'),'second take written',20000);
      await until(()=>!audio().input.open,'the input closes after a take Record opened');
      app.looper.stop();await until(()=>app.looper.state==='paused','second pause');
      await window.__TAURI__.core.invoke('desktop_save');
      result.expected=capture();result.take={id,seconds:take.seconds,peaks:p.max.length};
      check(result.expected.version===3 && result.expected.kinds[1]==='audio','Saved as a v3 loop with an audio track');
      result.stages.push({name:'recorded',arrangement:result.expected,take:result.take,latency:audio().latency});
    } else {
      check(app.looper.state==='paused','Reopen is paused');
      result.actual=capture();result.expected=window.__noteAudioExpected;
      check(JSON.stringify(result.actual)===JSON.stringify(result.expected),'Restored parts, kinds and audio takes match');
      const id=result.actual.regions.find(r=>r.audio)?.audio.id;
      await until(()=>audio().takes.some(t=>t.id===id&&t.state==='ready'),'restored take loads',20000);
      const p=await peaks(id);
      check(p && p.max.length>100,'Restored take has its waveform');
      app.looper.play();await until(()=>app.looper.state==='playing','restored playback');
      await wait(2500);
      app.looper.stop();await until(()=>app.looper.state==='paused','reopened stop');
      await window.__TAURI__.core.invoke('desktop_save');
      result.stages.push({name:'reopened-playback',take:id});
    }
    result.diagnostics=window.NoteDesktop.diagnostics();
    check(!result.diagnostics.errors.length,'No bridge errors: '+JSON.stringify(result.diagnostics.errors));
    check(!native().storage.error && !native().receipts.fault,'Storage and native event lanes healthy');
    result.success=true;
  } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
})();
