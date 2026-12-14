// Sound fields in the packaged app, silently. Attitudes and environments are how instruments are authored (the owner,
// Claude through note-mcp, a script), not player controls: without the hidden pro flag (NOTE_PRO=1) the app shows
// none of them. The track's instrument word opens its own menu, and the Sound panel is Instrument alone (no Sampler on
// desktop, where the sampler cannot work, so no one-tab bar either). The engine
// keeps them: a song's sound is set through the bridge (as the MCP server or a script would) on a worn cassette, its
// field moved, a knob turned and kept through a later move, the song's environment and Track 2's own; saved; then a
// new process restores all of it, values included, and still describes the chains it plays, with no interface.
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
  const sound=()=>native().soundFields;
  const act=action=>window.__TAURI__.core.invoke('desktop_command',{version:native().version,message:{type:'soundFields',action}});
  const describe=track=>act({kind:'describe',track});
  const param=(view,id)=>view.parameters.find(p=>p.id===id);
  const shape=()=>({song:sound().song,tracks:sound().tracks});
  const shown=n=>!!n&&n.getClientRects().length>0;
  // No sound-fields interface anywhere: no page, no field, no knob rack; the word opens a menu; Sound is Instrument alone.
  const noInterface=async()=>{
    // The Sound panel's square (Clean ↔ Worn, Close ↔ Far) is for everyone; the page, its fields and knobs are not.
    check(!$('#sound-page')&&!document.querySelector('.sound-page,#tracks-band .sound-plane,.sound-rack'),'No sound page without the pro flag');
    if(!document.body.classList.contains('tracks-open'))$('#tracks-toggle').click();
    await until(()=>document.body.classList.contains('tracks-open'),'band open');
    const word=$('.tracks-head[data-track="0"] .tracks-instrument'),menu=$('#tracks-band .tracks-menu');
    check(word.getAttribute('aria-haspopup')==='menu','The instrument word opens a menu');
    word.click();
    await until(()=>!menu.hidden&&word.getAttribute('aria-expanded')==='true','the instrument menu');
    check(shown(menu.querySelector('.tracks-kind'))&&shown(menu.querySelector('.tracks-menu-grid')),'MIDI · Audio and the instruments');
    check(!/Attitude|Environment/.test(menu.textContent),'The menu names no field');
    word.click();await until(()=>menu.hidden,'the menu closes');
    $('#audio-toggle').click();
    await until(()=>$('#panel-audio').classList.contains('open'),'the Sound panel');
    // The sampler needs the browser's microphone and audio graph, which the desktop page lacks: no Sampler card or tab.
    // A row of one tab offers no choice, so it hides and the title Sound names the panel; Instrument is what shows.
    const nav=$('#panel-audio .field-header .menu-tabs'),tabs=[...nav.querySelectorAll('[role=tab]')].map(b=>b.textContent.trim());
    check(JSON.stringify(tabs)===JSON.stringify(['Instrument']),'Sound lists Instrument alone: '+tabs.join(' · '));
    check($('#panel-audio-page-4').hidden&&!shown($('#panel-audio-page-4')),'No Sampler on desktop');
    check(nav.hidden&&!shown(nav),'A single tab shows no tab bar');
    check($('#panel-audio .field-header h2').textContent.trim()==='Sound','The title names the panel');
    const instrument=$('#panel-audio-page-0');
    check(instrument.classList.contains('menu-current')&&shown(instrument)&&shown($('#instrument-buttons')),'The Instrument card shows, without a tab bar');
    check(!/Attitude|Environment/.test($('#panel-audio .space-stage').textContent),'The panel names no field');
    $('#sound-close').click();await until(()=>!$('#panel-audio').classList.contains('open'),'the panel closes');
  };
  const result={success:false,phase:window.__noteSoundPhase,stages:[]};
  try {
    await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized && !native().storage.loading && sound(),'native restore, input readiness and sound fields');
    check(native().hardMuted,'Sound QA must be silent');
    check(sound().characters.length>=11,'The engine lists the characters');
    check(!/[?&]pro=1/.test(location.search),'A QA launch has no pro flag');
    await noInterface();
    const hf='attitude.deck.hf_loss';
    if(result.phase==='run') {
      // Sound actions have their own lane: a control sent after four chain descriptions does not wait for them. Each
      // lane keeps one command in flight, so the first description is already on its way beside the control and may
      // be answered first; a shared lane would answer the control after all four.
      const order=[],send=message=>window.NoteDesktop.send(message);
      const described=[0,1,2,3].map(()=>send({type:'soundFields',action:{kind:'describe',track:0}}).then(()=>order.push('sound')));
      await send({type:'countIn',bars:0});order.push('input');await Promise.all(described);
      check(order.indexOf('input')<order.length-1,'A sound action never holds the input lane: '+order.join(','));
      // Authored through the bridge, as note-mcp or a script would.
      await act({kind:'choose',track:0,field:'attitude',character:'worn-cassette'});
      await until(()=>sound().tracks[0].attitude?.character==='worn-cassette','worn cassette chosen');
      let view=await describe(0);
      check(view.parameters.filter(p=>p.field==='attitude').length>30,'Every parameter of the chain');
      await act({kind:'axes',track:0,field:'attitude',x:.85,y:.6});
      await until(()=>Math.abs(sound().tracks[0].attitude.axes[0]-.85)<.02,'the field moved');
      view=await describe(0);
      check(param(view,hf).value===param(view,hf).fieldValue && param(view,hf).mapped,'The top end follows the field');
      const followed=param(view,hf).value;
      {const {min,max}=param(view,hf);await act({kind:'set',track:0,id:hf,value:min*Math.pow(max/min,.98)});} // 98% of the knob's travel
      await until(()=>sound().tracks[0].attitude.parameters?.[hf]>20000,'the knob is set');
      await act({kind:'axes',track:0,field:'attitude',x:.2,y:.3});
      await until(()=>Math.abs(sound().tracks[0].attitude.axes[0]-.2)<.02,'the field moved again');
      view=await describe(0);
      check(param(view,hf).overridden && param(view,hf).value>20000 && param(view,hf).fieldValue>followed,'A set knob outlives a later move of the field');
      // The song's environment, then Track 2's own.
      await act({kind:'choose',track:null,field:'environment',character:'seventies-plate'});
      await until(()=>sound().song?.character==='seventies-plate','song environment');
      await act({kind:'choose',track:1,field:'environment',character:'small-wood-room'});
      await until(()=>sound().tracks[1].environment?.character==='small-wood-room','Track 2’s own room');
      // The interface still shows none of it.
      await noInterface();
      // The song keeps it.
      await until(()=>JSON.stringify(native().audio.loop.document?.sound?.tracks)===JSON.stringify(sound().tracks),'the document keeps the sound');
      check(native().audio.loop.document.version===3,'A song with sound fields is version 3');
      await window.__TAURI__.core.invoke('desktop_save');
      result.expected={...shape(),hf:param(await describe(0),hf)};
      result.stages.push({name:'authored-saved',sound:shape()});
    } else {
      // A song that saved sound fields opens and plays them, with no interface.
      result.expected=window.__noteSoundExpected;
      await until(()=>JSON.stringify(shape())===JSON.stringify({song:result.expected.song,tracks:result.expected.tracks}),'restored sound fields',20000);
      const view=await describe(0),p=param(view,hf);
      check(p.overridden && Math.abs(p.value-result.expected.hf.value)<1e-6,'The turned knob is restored');
      check(view.fields.some(f=>f.field==='attitude'),'Track 1 plays through its attitude chain');
      const song=await describe(null);
      check(song.fields.some(f=>f.field==='environment') && song.parameters.length>0,'The song plays through its environment');
      const own=await describe(1);
      check(own.fields.some(f=>f.field==='environment'),'Track 2 plays through its own room');
      result.actual=shape();
      result.stages.push({name:'restored',sound:result.actual});
    }
    result.diagnostics=window.NoteDesktop.diagnostics();
    check(!result.diagnostics.errors.length,'No bridge errors: '+result.diagnostics.errors.join(' | '));
    check(!native().storage.error && !native().receipts.fault,'Storage and native event lanes healthy');
    result.success=true;
  } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
})();
