// The instrument library through the real UI bridge, silently: a sampled
// instrument the runner wrote into the library folder appears in a track's
// instrument menu, plays from the keyboard and records like a built-in; the
// runner changes it on disk while the app runs (it updates live) and adds a
// broken one (reported with its path, not offered); the song saves the
// instrument's id. The reopen runs without the instrument: the track plays
// the stock Piano with its notes kept, and NOTE says so.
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
  // The bridge version the page speaks (17 introduced the instrument library; 18 the stock suite's player controls).
  const listing=()=>window.__TAURI__.core.invoke('desktop_command',{version:native().version,message:{type:'library'}});
  const entry=id=>native().library?.instruments.find(e=>e.id===id);
  // Tell the runner where the workflow is (it acts on the library folder).
  // (the QA probe repeats it in its own diagnostics, which share the file).
  const stage=async name=>{window.__noteLibraryStage=name;await window.__TAURI__.core.invoke('desktop_diagnostic',{value:{stage:name,libraryWorkflow:name}});};
  const result={success:false,phase:window.__noteLibraryPhase,stages:[]};
  const capture=()=>{
    const loop=native().audio.loop;
    return {instruments:loop.instruments,notes:loop.notes.filter(n=>n.track===0).length,tempo:loop.tempo};
  };
  const heads=()=>[...document.querySelectorAll('.tracks-head .tracks-instrument')];
  // The instrument word opens the band's small instrument menu (the sound page exists only with the hidden pro flag).
  const menuItems=()=>[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')];
  const offered=name=>menuItems().find(b=>b.dataset.label===name);
  const openMenu=async t=>{
    if(!document.body.classList.contains('tracks-open'))document.getElementById('tracks-toggle').click();
    heads()[t].click();
    await until(()=>menuItems().length>0,'instrument menu opens');};
  const closeMenu=async()=>{
    document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
    if(menuItems().length)heads()[0].click();await until(()=>!menuItems().length,'menu closes',3000).catch(()=>{});};
  // The Sound panel's instrument rows: the stock suite in its families, then the player's own under Custom.
  const panelWords=()=>[...document.querySelectorAll('#side-panel #instrument-buttons .kit-row > button.main[data-value]')];
  const shown=()=>window.__vizi.sidePanel.shows('sound')==='docked';
  const openSound=async()=>{
    if(!shown())document.getElementById('audio-toggle').click();
    await until(()=>shown()&&panelWords().length>0,'the Sound panel');};
  const closeSound=async()=>{if(shown())document.getElementById('audio-toggle').click();await until(()=>!shown(),'the Sound panel closes');};
  try {
    await until(()=>window.__vizi?.inputReady && native()?.audio?.initialized && !native().storage.loading,'native restore and input readiness');
    check(native().hardMuted,'Library QA must be silent');
    const app=window.__vizi;
    await until(()=>native().library,'the library is published');
    if(result.phase==='record') {
      await until(()=>entry('plucked')?.status==='ready','the library instrument loads',20000);
      const listed=await listing();
      const plucked=listed.instruments.find(e=>e.id==='plucked');
      // Listed from its definition: its recordings load when something plays it.
      check(plucked && plucked.family==='sampled' && plucked.playing && plucked.zones===0 && plucked.bytes===0,'Listed: '+JSON.stringify(plucked));
      check(plucked.words.includes('plucked') && plucked.description.length>0,'It carries its words and description');
      check(listed.root.endsWith('session-data'),'The QA library is the run\'s own folder: '+listed.root);
      result.stages.push({name:'listed',instrument:plucked});
      app.countIn=0;await send({type:'countIn',bars:0});
      app.setTempo(120);await until(()=>native().audio.loop.tempo===120,'tempo');
      app.looper.arm(0);await until(()=>app.looper.armed===0,'arm track 1');
      // The Sound panel offers it after the suite, chooses it for the track you play and speaks for it.
      await openSound();
      const own=panelWords().find(b=>b.textContent.includes('Plucked test'));
      check(own?.closest('.is-library') && !own.disabled,'The Sound panel offers the library instrument');
      const suiteIds=window.__noteSuite.ids;
      check(JSON.stringify(panelWords().slice(0,suiteIds.length).map(b=>b.dataset.value).sort())===JSON.stringify([...suiteIds].sort()),'The suite stays first in the Sound panel');
      own.click();
      await until(()=>native().audio.instrument==='plucked' && native().audio.loop.instruments[0]==='plucked','the panel chooses it for track 1');
      await until(()=>panelWords().find(b=>b.getAttribute('aria-pressed')==='true')?.textContent.includes('Plucked test'),'the panel marks it');
      await until(()=>entry('plucked').zones===2&&entry('plucked').bytes>0,'chosen, its two recordings load');
      check(document.querySelector('#side-panel .instrument-editor .space-subtitle').textContent==='Plucked test','The panel names it');
      check(document.getElementById('instrument-description').textContent===plucked.description,'The panel gives its own description');
      panelWords().find(b=>b.dataset.value==='note-piano').click();
      await until(()=>native().audio.loop.instruments[0]==='note-piano','back to a suite instrument');
      await closeSound();
      result.stages.push({name:'sound-panel'});
      // The track's own instrument menu offers it after the suite.
      await openMenu(0);
      const item=offered('Plucked test');
      check(item && !item.disabled && item.getAttribute('aria-disabled')!=='true','The menu offers the library instrument');
      // The suite stands in the old built-ins' place, as in the Sound panel (the old ones stay playable by id only).
      const stock=menuItems().map(b=>b.dataset.label).filter(l=>!['MIDI','Audio'].includes(l)).slice(0,window.__noteSuite.ids.length);
      const suiteNames=window.__noteSuite.ids.map(id=>entry(id)?.name);
      check(JSON.stringify([...stock].sort())===JSON.stringify([...suiteNames].sort()),'The suite stays first in the menu: '+JSON.stringify(stock));
      check(!['Grand piano','Glass','Felt','Rhodes'].some(offered),'The old built-ins are not offered');
      item.click();
      await until(()=>native().audio.loop.instruments[0]==='plucked','track 1 plays it');
      await until(()=>native().audio.instrument==='plucked','the selection follows the armed track');
      await until(()=>heads()[0].textContent.includes('Plucked test'),'the header names it');
      // Record it from the keyboard like a built-in.
      app.looper.record();await until(()=>app.looper.state==='recording','recording');
      for(const midi of [57,60,64]) {
        app.noteOn(midi,.72);await until(()=>app.activeNotes.has(midi),'note '+midi);
        await wait(260);app.noteOff(midi);await wait(160);
      }
      app.looper.finish();await until(()=>app.looper.state==='playing','finish');
      await wait(1200);
      app.looper.stop();await until(()=>app.looper.state==='paused','pause');
      check(capture().notes===3,'Three notes recorded: '+capture().notes);
      result.stages.push({name:'recorded',arrangement:capture()});
      // The runner retunes it on disk while the app runs.
      const before=entry('plucked').generation;
      await stage('change');
      await until(()=>entry('plucked')?.name==='Plucked, retuned' && entry('plucked').generation>before && entry('plucked').status==='ready','the change installs live',20000);
      await until(()=>heads()[0].textContent.includes('Plucked, retuned'),'the header follows the new name');
      app.noteOn(60,.7);await until(()=>app.activeNotes.has(60),'a note on the new version');await wait(300);app.noteOff(60);await wait(200);
      result.stages.push({name:'changed',generation:entry('plucked').generation});
      // A broken instrument is reported with its path and not offered.
      await stage('broken');
      await until(()=>entry('broken-one')?.status==='error','the broken instrument is reported',20000);
      const broken=entry('broken-one');
      check(broken.errors[0].path==='$.voice.sources[0].zones[0].root_key','Its error names the JSON path: '+JSON.stringify(broken.errors));
      check(!broken.playing,'It does not play');
      await openMenu(0);
      const disabled=menuItems().find(b=>b.dataset.label==='broken-one'||b.dataset.label.includes('Broken'));
      check(disabled && (disabled.disabled || disabled.getAttribute('aria-disabled')==='true'),'The menu shows it as not playing');
      await closeMenu();
      await openSound();
      const quiet=panelWords().find(b=>b.textContent.includes('broken-one')||b.textContent.includes('Broken'));
      check(quiet && quiet.disabled && quiet.title,'The Sound panel shows it as not playing: '+(quiet&&quiet.title));
      await closeSound();
      result.stages.push({name:'broken',errors:broken.errors});
      await window.__TAURI__.core.invoke('desktop_save');
      result.expected=capture();
      check(result.expected.instruments[0]==='plucked','The song stores the library id');
    } else {
      check(app.looper.state==='paused','Reopen is paused');
      check(!entry('plucked'),'The instrument is gone from the library');
      const saved=window.__noteSuite.reopened(window.__noteLibraryExpected);
      result.expected={...saved,instruments:['note-piano',...saved.instruments.slice(1)]};
      await until(()=>JSON.stringify(result.actual=capture())===JSON.stringify(result.expected),'the song reopens on the Piano, its notes kept');
      await until(()=>heads()[0].textContent.includes(entry('note-piano').name),'the header names what plays');
      await until(()=>native().library.notice?.text.includes('plucked'),'it says which instrument is missing');
      result.stages.push({name:'said',notice:native().library.notice.text});
      app.looper.play();await until(()=>app.looper.state==='playing','playback without the instrument');
      await wait(2200);
      app.looper.stop();await until(()=>app.looper.state==='paused','stop');
      await window.__TAURI__.core.invoke('desktop_save');
      result.stages.push({name:'reopened-without-the-instrument'});
    }
    result.diagnostics=window.NoteDesktop.diagnostics();
    check(!result.diagnostics.errors.length,'No bridge errors: '+JSON.stringify(result.diagnostics.errors));
    check(!native().storage.error && !native().receipts.fault,'Storage and native event lanes healthy');
    result.success=true;
  } catch(error) {result.error=String(error);result.diagnostics=window.NoteDesktop?.diagnostics();}
  await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
})();
