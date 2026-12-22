// Audio tracks through the real UI, silently, with a file standing in for the
// microphone (NOTE_DESKTOP_INPUT_FILE): a Piano part on track 1; Track 2 made
// audio, its input set (the first pair, Left only), armed and recorded from its
// own menu and header (the input open only while an audio track is armed or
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
  const word=(selector,text)=>{const b=[...document.querySelectorAll(selector)].find(b=>b.textContent.trim()===text);check(b,'No '+text);b.click();};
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
      // Everything about the audio track through the track's own menu, at the window's ordinary size: Track 2's
      // instrument word opens its menu (no sound page without the hidden pro flag); MIDI · Audio first, then the input in
      // the instruments' place.
      check(innerWidth>700,'A desktop-sized window: '+innerWidth);
      if(!document.body.classList.contains('tracks-open'))$('#tracks-toggle').click();
      await until(()=>document.body.classList.contains('tracks-open'),'band open');
      check(!$('#sound-page')&&!document.querySelector('.sound-page'),'No sound page without the pro flag');
      const menu=()=>$('#tracks-band .tracks-menu'),shown=n=>!!n&&n.getClientRects().length>0;
      const word$=$(`.tracks-head[data-track="1"] .tracks-instrument`);
      check(word$.getAttribute('aria-haspopup')==='menu','The instrument word opens a menu');
      const openMenu=async t=>{
        const opener=$(`.tracks-head[data-track="${t}"] .tracks-instrument`);
        if(menu().hidden||opener.getAttribute('aria-expanded')!=='true')opener.click();
        await until(()=>!menu().hidden&&opener.getAttribute('aria-expanded')==='true','Track '+(t+1)+' instrument menu');
        await until(()=>shown(menu().querySelector('.tracks-kind')),'MIDI · Audio in the menu');
      };
      // A MIDI part cannot become audio while it holds notes: the menu says so and the kind stays.
      await openMenu(0);
      check(shown(menu().querySelector('.tracks-menu-grid')),'A MIDI track\'s menu offers the instruments');
      word('#tracks-band .tracks-menu .tracks-kind .tracks-menu-item','Audio');await wait(300);
      check(audio().tracks[0].kind==='midi','A track with notes keeps its kind');
      await openMenu(1);
      word('#tracks-band .tracks-menu .tracks-kind .tracks-menu-item','Audio');
      await until(()=>audio().tracks[1].kind==='audio','track 2 becomes audio');
      check(audio().input.simulated,'The microphone is replaced by the test file');
      await until(()=>audio().input.devices.length>0,'inputs listed');
      // Choosing Audio closes the menu: the header holds Arm, Monitor and the level (the word reopens the input menu).
      await until(()=>menu().hidden,'Audio closes the menu');
      await until(()=>/Mono 1/.test(word$.textContent),'The word names the input: '+word$.textContent);
      const head1=$('.tracks-head[data-track="1"]');
      check(shown(head1.querySelector('.tracks-arm'))&&shown(head1.querySelector('.tracks-monitor'))&&!head1.querySelector('.tracks-level').hidden,'The header shows Arm, Monitor and the level');
      check(!audio().input.open,'Nothing opens the input but Arm or Record');
      // The input menu is a dialog under the same MIDI · Audio; Monitor is no longer in it.
      await openMenu(1);
      await until(()=>shown(menu().querySelector('.tracks-audio'))&&menu().getAttribute('role')==='dialog','the input panel in the menu');
      check(!shown(menu().querySelector('.tracks-menu-grid')),'An audio track offers no instruments');
      check(![...menu().querySelectorAll('button')].some(b=>b.textContent.trim()==='Monitor'),'Monitor is on the header, not in the input menu');
      // Channels are the device's pairs (Inputs 1–2, …), then what the track takes from the pair: Stereo · Left only ·
      // Right only. The first pair, Stereo, then Left only: each side reaches the engine and the header word, which
      // names Left only of the first pair Mono 1.
      const pairs='#tracks-band .tracks-menu .tracks-audio .tracks-audio-pairs .tracks-menu-item',sides='#tracks-band .tracks-menu .tracks-audio .tracks-audio-sides .tracks-menu-item';
      const track2=()=>audio().tracks[1],checked=(selector,text)=>[...document.querySelectorAll(selector)].find(b=>b.textContent.trim()===text)?.getAttribute('aria-checked')==='true';
      word(pairs,'Inputs 1–2');
      await until(()=>track2().firstChannel===0&&checked(pairs,'Inputs 1–2'),'the first pair chosen');
      check(shown(menu().querySelector('.tracks-audio-sides')),'Stereo · Left only · Right only under the pair');
      word(sides,'Stereo');
      await until(()=>track2().source==='stereo'&&checked(sides,'Stereo')&&/Stereo/.test(word$.textContent),'Stereo from the first pair: '+word$.textContent);
      word(sides,'Left only');
      await until(()=>track2().source==='mono1'&&track2().firstChannel===0&&checked(sides,'Left only')&&/Mono 1/.test(word$.textContent),'Left only of the first pair is Mono 1: '+word$.textContent);
      check(!audio().input.open,'Choosing channels does not open the input');
      check(menu().querySelector('.tracks-audio-latency'),'Latency is in the input panel');
      // Esc closes the menu back to the word.
      menu().querySelector('.tracks-audio .tracks-menu-item').focus();
      document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
      await until(()=>menu().hidden,'Esc closes the menu');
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
      // The Devices card cannot open it either without an audio target.
      check($('#audio-input-connect').disabled,'Connect needs an audio track');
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
      check(!$('#audio-input-connect').disabled,'Connect can disconnect it');
      // The count-in is off (above), yet an audio take counts in a bar: the looper's floor, so the level shows first.
      app.looper.record();await until(()=>app.looper.state==='overdubbing'&&app.looper.countIn,'an audio take counts in a bar with the count-in off');
      await until(()=>audio().recording,'take begins');
      const id=audio().recording;
      // While the take records, its input cannot change: the controls are disabled, and a refused command (sent raw,
      // as an older page might) is a notice; the session and the take carry on.
      await until(()=>arm(1).disabled,'Arm is locked while recording');
      check($('#audio-input-connect').disabled && $('#audio-input-device').disabled,'The Devices card is locked while recording');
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
