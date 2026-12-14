// Scene host: lazy loading, routing, error isolation and retry, plus the real
// main loop surviving a scene that throws.
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Registry=require('../src/core/scene-registry.js');
const flush=()=>new Promise(r=>setImmediate(r));
const element=()=>({style:{},dataset:{},setAttribute(k,v){this[k]=v;},parentNode:null});

function setup(){
  const logs=[],held=new Map(),dom=[];let ground='cloud';
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>held,mount:c=>dom.push(c),log:(m,e)=>logs.push([m,e&&e.message])});
  return {host,logs,held,dom,go:g=>{ground=g;host.sync();}};
}
// A scene on the contract: noteOn(note) takes the note object.
function fake(name,calls,extra={}){
  return Object.assign({active:false,setActive(v){this.active=v;calls.push(name+':active:'+v);},
    frame(t){calls.push(name+':frame');},noteOn(n){calls.push(name+':on:'+n.midi+':'+n.positioned+(n.continuous?':c':''));},noteOff(m){calls.push(name+':off:'+m);},move(m){calls.push(name+':move:'+m);}},extra);
}

(async()=>{
 // Lazy loading, activation, routing.
 {
  const {host,held,dom,go}=setup(),calls=[];let loads=0;
  host.define({id:'sync',label:'Sync',load:h=>{loads++;assert.equal(h.canvas.id,'sync-canvas');assert.equal(typeof h.settings,'function');assert.equal(h.quality.cap(1.5),1.5);return fake('sync',calls);}});
  host.define({id:'walk',label:'Walk',grounds:['walk','dance'],load:()=>fake('walk',calls,{noteOff:undefined,noteOn:n=>calls.push('walk:note:'+n.midi+':'+n.note.tag)})});
  host.define({id:'film',label:'Film',replay:'enter',awaitReady:true,canvas:{role:'img'},load:async()=>fake('film',calls,{ready:Promise.resolve()})});
  host.mount();
  assert.equal(dom.length,3);assert.equal(dom[2].role,'img');
  assert.equal(host.frame(.016),false,'core scenes keep the frame');
  host.sync();assert.equal(loads,0,'nothing loads until opened');
  go('sync');assert.equal(loads,1);assert.deepEqual(calls.splice(0),['sync:active:true']);
  assert.equal(host.frame(.016),true);host.noteOn({midi:60,vel:.5,x:.1,y:.2,positioned:false});host.move(60,.3,.4);host.noteOff(60);
  assert.deepEqual(calls.splice(0),['sync:frame','sync:on:60:false','sync:move:60','sync:off:60']);
  go('dance');assert.equal(host.isActive('walk'),true,'one entry can own several grounds');
  host.noteOn({midi:61,note:{tag:'x'}});assert.deepEqual(calls.splice(0),['sync:active:false','walk:active:true','walk:note:61:x']);
  held.set(64,{vel:.6,x:.5,y:.5});go('film');await flush();
  assert.deepEqual(calls.splice(0),['sync:active:false','walk:active:false','film:active:true','film:on:64:true'],'held notes replay once the scene is ready');
  go('cloud');go('film');
  assert.deepEqual(calls.splice(0).filter(c=>c.startsWith('film')),['film:active:false','film:active:true','film:on:64:false'],'re-entering replays held notes');
  host.noteOff(64);assert.deepEqual(calls.sort(),['film:off:64','sync:off:64'],'note-offs reach every loaded scene; scenes without noteOff are skipped');
  assert.equal(host.action('film','missing'),undefined);assert.equal(host.instance('film').active,true);
  assert.equal(await host.loaded('film'),host.instance('film'));assert.equal(host.loaded('nope'),null);
  console.log('PASS lazy loading, activation, held-note replay, routing and multi-ground entries');
 }

 // A scene that throws is isolated: logged once, skipped, reloaded on return.
 {
  const {host,logs,go}=setup(),calls=[];let loads=0,boom=true;
  host.define({id:'bad',label:'Bad',load:()=>{loads++;return fake('bad',calls,{frame(){calls.push('bad:frame');if(boom)throw new Error('frame boom');}});}});
  host.define({id:'good',label:'Good',load:()=>fake('good',calls)});
  host.mount();go('good');go('bad');calls.length=0;
  for(let i=0;i<5;i++)assert.equal(host.frame(.016),true);
  assert.equal(calls.filter(c=>c==='bad:frame').length,1,'a failed scene is not called again');
  assert.equal(logs.length,1);assert.match(logs[0][0],/Scene "bad" failed in frame/);assert.equal(logs[0][1],'frame boom');
  host.noteOn({midi:60,vel:1});host.noteOff(60);
  assert.ok(calls.includes('good:off:60'),'other scenes still receive note-offs');
  assert.ok(!calls.includes('bad:on:60:undefined'),'the failed scene receives nothing');
  assert.equal(host.state().find(s=>s.id==='bad').failed,'frame');
  host.sync();assert.equal(loads,1,'staying on a failed scene does not reload it');
  boom=false;go('good');go('bad');assert.equal(loads,2,'returning reloads it once');
  calls.length=0;host.frame(.016);assert.deepEqual(calls,['bad:frame']);assert.equal(logs.length,1);
  console.log('PASS a throwing scene is logged once, skipped, and reloaded when you return');
 }

 // Load failures: synchronous throw and async rejection; note and setActive throws.
 {
  const {host,logs,go}=setup(),calls=[];let tries=0;
  host.define({id:'throws',label:'Throws',load:()=>{tries++;throw new Error('no webgl');}});
  host.define({id:'rejects',label:'Rejects',load:()=>Promise.reject(new Error('404'))});
  host.define({id:'notes',label:'Notes',load:()=>fake('notes',calls,{noteOn(){throw new Error('note boom');}})});
  host.mount();
  go('throws');go('throws');assert.equal(tries,1);assert.deepEqual(logs.splice(0),[['Throws could not load','no webgl']]);
  assert.equal(host.canvas('throws').dataset.error,'no webgl');
  go('rejects');await flush();assert.deepEqual(logs.splice(0),[['Rejects could not load','404']]);
  await assert.rejects(host.loaded('rejects'),/404/);
  go('throws');assert.equal(tries,2,'a failed load retries on return');logs.length=0;
  go('notes');host.noteOn({midi:60,vel:1});assert.match(logs[0][0],/failed in noteOn/);assert.equal(host.frame(.016),true);
  console.log('PASS load, note and activation failures are contained');
 }

 // Teardown: only the active scene and the two most recent stay warm. Disposed
 // scenes release their own resources and lose their context on a canvas that
 // is replaced, never reused.
 {
  const lost=[],warnings=[],listeners=new Map();
  const glElement=()=>{const c=element();c.getContext=()=>({isContextLost:()=>lost.includes(c),getExtension:()=>({loseContext(){lost.push(c);}})});c.addEventListener=(n,f)=>listeners.set(c,(listeners.get(c)||{}))&&(listeners.get(c)[n]=f);return c;};
  let ground='cloud';const loads={},disposals={};let release=null;
  const host=Registry.create({document:{createElement:glElement},warm:2,ground:()=>ground,held:()=>new Map(),mount(){},log(){},warn:m=>warnings.push(m)});
  const go=g=>{ground=g;host.sync();};
  for(const id of ['a','b','c','d']) host.define({id,label:id,load:h=>{loads[id]=(loads[id]||0)+1;h.canvas.getContext('webgl2');return {setActive(){},frame(){},dispose(){disposals[id]=(disposals[id]||0)+1;}};}});
  host.define({id:'late',label:'Late',load:h=>{h.canvas.getContext('webgl2');return new Promise(r=>release=r);}});
  host.mount();
  const first=host.canvas('a');
  go('a');go('b');go('c');assert.deepEqual(host.state().filter(s=>s.loaded).map(s=>s.id),['a','b','c']);
  go('d');assert.deepEqual(host.state().filter(s=>s.loaded).map(s=>s.id),['b','c','d'],'the least recent scene is disposed');
  assert.equal(disposals.a,1);assert.notEqual(host.canvas('a'),first,'a disposed scene gets a fresh canvas');assert.deepEqual(lost,[first]);
  go('cloud');assert.equal(host.state().filter(s=>s.loaded).length,2,'a core scene counts toward the warm set: two others stay warm');
  go('a');assert.equal(loads.a,2,'returning to a disposed scene loads it fresh');assert.equal(disposals.b,1);
  for(const id of Object.keys(loads))assert.ok(!lost.includes(host.canvas(id)),'a lost context is never on a canvas in use');
  // A load still pending when the scene goes cold is disposed when it arrives.
  const lateCanvas=host.canvas('late');let lateActive=0,lateDisposed=0;
  go('late');go('a');go('b');go('c');release({setActive(){lateActive++;},frame(){},dispose(){lateDisposed++;}});await flush();
  assert.equal(lateActive,0,'a superseded load is never attached');assert.equal(lateDisposed,1);assert.ok(lost.includes(lateCanvas));
  assert.ok(host.state().filter(s=>s.loaded).length<=3);
  // A context lost while showing reloads on the next frame; a replaced canvas is ignored.
  const shown=host.canvas('c');listeners.get(shown).webglcontextlost();assert.equal(warnings.length,1);
  host.frame(.016);assert.notEqual(host.canvas('c'),shown);assert.equal(loads.c,3);
  listeners.get(shown).webglcontextrestored();host.frame(.016);assert.equal(loads.c,3,'events from a replaced canvas are ignored');
  // An inactive scene that lost its context is released and loads fresh on return.
  listeners.get(host.canvas('b')).webglcontextlost();go('b');assert.equal(host.instance('b')!==null,true);assert.equal(warnings.length,2);
  // A kept scene (one drawing surface per page) is never disposed for being cold and does not take a warm slot.
  let pageLoads=0;host.define({id:'page',label:'Page',gl:false,keep:true,load:()=>{pageLoads++;return {setActive(){},frame(){}};}});host.mount();
  go('page');for(const id of ['a','b','c','d','a','b'])go(id);
  assert.equal(pageLoads,1);assert.ok(host.instance('page'));assert.equal(host.state().filter(s=>s.loaded&&s.id!=='page').length,3);
  console.log('PASS warm set of three, disposal with context release on replaced canvases, superseded loads and context-loss reloads; kept scenes stay');
 }

 // The real main loop (src/core/frame-loop.ts) keeps requesting frames, running the keyboard/audio path, while the
 // active scene throws on every frame; the take's film copies every frame.
 {
  const {createFrameLoop}=require('../src/core/frame-loop.js');
  const raf=[],logs=[];let ground='skate',stats=0,captures=0,audio=0,before=0,resized=0;const steps=[];
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>new Map(),mount(){},log:(m,e)=>logs.push(m)});
  let frames=0;
  host.define({id:'skate',label:'Dance Floor',load:()=>({setActive(){},frame(){frames++;if(frames>=3)throw new TypeError("Cannot read properties of undefined (reading 'frame')");}})});
  host.mount();host.sync();
  let halted=false;
  const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>halted,before:()=>before++,resize:()=>resized++,expression:dt=>steps.push(dt),
   scene:seconds=>host.frame(seconds),stats:()=>stats++,after:()=>captures++});
  loop.start();raf.shift()(0);
  for(let t=16;t<=1600;t+=16){const f=raf.shift();assert.ok(f,'the loop must keep requesting frames');f(t);audio++;}
  assert.equal(frames,3,'the throwing scene is not called after it fails');
  assert.equal(raf.length,1);assert.equal(stats,100);assert.equal(captures,100);assert.equal(audio,100);assert.equal(before,100);assert.equal(resized,100);
  assert.equal(loop.now,1600);assert.equal(loop.dt,.016);assert.ok(steps.every(dt=>dt>=0&&dt<=1/30),'dt is clamped to 1/30');
  assert.equal(logs.length,1);assert.match(logs[0],/Scene "skate" failed in frame/);
  ground='cloud';host.sync();ground='skate';host.sync();frames=0;raf.shift()(1616);assert.equal(frames,1,'switching away and back reloads the scene');
  // A long gap (a background tab) is one 1/30 s step for the clock, the whole gap for the scene.
  let seen=null;const gap=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){},expression(){},scene:s=>{seen=s;},stats(){},after(){}});
  raf.length=0;gap.frame(1000);gap.frame(3000);assert.equal(gap.dt,1/30);assert.equal(seen,2);
  // Halted (?audioOnly, the recovery screen): no scene frame, no next frame asked for; the film still copies once.
  halted=true;raf.length=0;captures=0;frames=0;loop.frame(1700);assert.equal(raf.length,0);assert.equal(frames,0);assert.equal(captures,1);
  console.log('PASS the main loop survives a scene that throws every frame (100 frames, 1 log), clamps its clock and stops when halted');
 }

 // The cap: about 60 pictures a second, evenly spaced, on 60/120/144/240 Hz callback timestamps; dt is the real time
 // since the last drawn frame; skipped callbacks draw nothing and copy nothing.
 {
  const {createFrameLoop,framesPerPicture}=require('../src/core/frame-loop.js');
  assert.deepEqual([60,75,90,100,120,144,165,240,360].map(hz=>framesPerPicture(1000/hz)),[1,1,1,1,2,2,2,4,6]);
  assert.equal(framesPerPicture(8.45),2,'a 120 Hz screen measured a little slow still draws every 2nd');
  assert.equal(framesPerPicture(0),1);assert.equal(framesPerPicture(NaN),1);
  for(const [hz,every] of [[60,1],[120,2],[144,2],[240,4]]){
   const raf=[],drawn=[],steps=[];let copies=0;
   const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){},expression:dt=>steps.push(dt),
    scene:s=>drawn.push(s),stats(){},after:()=>copies++});
   const period=1000/hz;let t=1000;loop.start();raf.shift()(t);
   const callbacks=hz*4;
   for(let i=0;i<callbacks;i++){t+=period;const f=raf.shift();assert.ok(f,'the loop keeps asking at '+hz+' Hz');f(t);}
   assert.equal(raf.length,1);
   // After the estimate settles (the first few callbacks draw each time), the cadence is exactly every Nth refresh.
   const settled=drawn.slice(10);
   for(const s of settled)assert.ok(Math.abs(s*1000-every*period)<1e-6,hz+' Hz: every drawn frame is '+every+' refreshes apart (got '+s*1000+' ms)');
   assert.equal(loop.every,every);assert.ok(Math.abs(loop.refresh-period)<1e-6);
   const rate=settled.length/(settled.reduce((a,b)=>a+b,0));assert.ok(Math.abs(rate-hz/every)<.01,hz+' Hz draws '+rate+' a second');
   assert.equal(copies,drawn.length,'the take copies drawn frames only');
   assert.ok(steps.slice(10).every(dt=>Math.abs(dt-every*period/1000)<1e-9),'dt is the real time since the last drawn frame');
  }
  // A dropped refresh at 120 Hz does not shift the cadence: the late callback draws, the next one waits a full frame.
  {
   const raf=[],drawn=[];const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){},expression(){},scene:s=>drawn.push(s*1000),stats(){},after(){}});
   const p=1000/120;loop.start();raf.shift()(0);let t=0;for(let i=0;i<40;i++){t+=p;raf.shift()(t);}
   drawn.length=0;t+=p*3;raf.shift()(t);t+=p;raf.shift()(t);t+=p;raf.shift()(t);t+=p;raf.shift()(t);
   assert.equal(drawn.length,2);assert.ok(Math.abs(drawn[1]-2*p)<1e-6,'back on the even cadence after a drop');
  }
  // A film drives frames itself: frame() always draws, whatever the cap.
  {
   const raf=[];let n=0;const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){},expression(){},scene:()=>n++,stats(){},after(){}});
   loop.start();raf.shift()(0);for(let t=1;t<=40;t++)raf.shift()(t*1000/240);n=0;for(let t=0;t<10;t++)loop.frame(20000+t*1000/240);assert.equal(n,10);
  }
  // Halted while skipping: no more frames are asked for.
  {
   const raf=[];let halted=false;const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>halted,before(){},resize(){},expression(){},scene(){},stats(){},after(){}});
   loop.start();raf.shift()(0);let t=0;for(let i=0;i<20;i++){t+=1000/240;raf.shift()(t);}halted=true;t+=1000/240;raf.shift()(t);assert.equal(raf.length,0);
  }
  console.log('PASS the frame cap draws every 1st/2nd/2nd/4th refresh at 60/120/144/240 Hz, evenly, with real dt, and films draw every frame');
 }

 // A throw in any unprotected step is reported once and the loop carries on asking for frames.
 {
  const {createFrameLoop}=require('../src/core/frame-loop.js');
  for(const step of ['before','resize','expression','scene','stats']){
   const raf=[],reports=[];let scenes=0,afters=0;
   const o={requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){},expression(){},scene(){scenes++;},stats(){},after:()=>afters++,
    report:(name,error)=>reports.push([name,error.message])};
   const real=o[step];o[step]=function(...args){real.apply(this,args);throw new Error(step+' boom');};
   const loop=createFrameLoop(o);loop.start();raf.shift()(0);
   for(let t=16;t<=1600;t+=16){const f=raf.shift();assert.ok(f,step+': the loop must keep asking for frames');f(t);}
   assert.equal(raf.length,1);assert.deepEqual(reports,[[step,step+' boom']],step+' is reported once');
   assert.equal(afters,100,step+': the take still copies every frame');
   assert.equal(scenes,100,step+': the scene still draws every frame');
   assert.equal(loop.now,1600);
  }
  // Without a report hook the default goes to console.error, once; a report hook that throws cannot stop the loop.
  {
   const raf=[],errors=[];const original=console.error;console.error=(...a)=>errors.push(a[0]);
   try{const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){throw new Error('x');},resize(){},expression(){},scene(){},stats(){},after(){}});
    loop.start();raf.shift()(0);for(let t=16;t<=160;t+=16)raf.shift()(t);}finally{console.error=original;}
   assert.equal(errors.length,1);assert.match(errors[0],/frame step "before" failed/);assert.equal(raf.length,1);
   const loop=createFrameLoop({requestFrame:f=>raf.push(f),halted:()=>false,before(){},resize(){throw new Error('y');},expression(){},scene(){},stats(){},after(){},report(){throw new Error('report boom');}});
   raf.length=0;loop.start();raf.shift()(0);for(let t=16;t<=160;t+=16)raf.shift()(t);assert.equal(raf.length,1);
  }
  console.log('PASS a throw in before/resize/expression/scene/stats is reported once and the loop keeps drawing');
 }

 // Load failures reach the one notice hook: once, with the scene id and its grounds; never for frame failures.
 {
  const notices=[],logs=[];let ground='cloud',fail=true,loads=0,late=null;
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>new Map(),mount(){},log:(m,e)=>logs.push(m),
   onLoadError:(id,error,grounds)=>notices.push([id,error.message,grounds])});
  const go=g=>{ground=g;host.sync();},calls=[];
  host.define({id:'film',label:'Film',load:async()=>{loads++;if(fail)throw new TypeError('Failed to fetch dynamically imported module');return fake('film',calls);}});
  host.define({id:'walk',label:'Walk',grounds:['walk','dance'],load:()=>{const s=fake('walk',calls);s.ready=new Promise((_,reject)=>{late=reject;});s.ready.catch(()=>{});return s;}});
  host.define({id:'boom',label:'Boom',load:()=>fake('boom',calls,{frame(){throw new Error('frame boom');}})});
  host.mount();
  go('film');await flush();host.sync();await flush();for(let i=0;i<3;i++)host.frame(.016);
  assert.deepEqual(notices,[['film','Failed to fetch dynamically imported module',['film']]],'a rejected load notifies exactly once');
  assert.equal(loads,1,'staying does not retry');assert.equal(host.state().find(s=>s.id==='film').failed,'load');
  assert.equal(host.canvas('film').dataset.error,'Failed to fetch dynamically imported module');
  fail=false;go('cloud');go('film');await flush();
  assert.equal(loads,2,'returning retries');assert.equal(notices.length,1,'a successful retry adds no notice');
  assert.equal(host.state().find(s=>s.id==='film').failed,null);assert.ok(host.instance('film'),'the retried scene is live');
  calls.length=0;host.frame(.016);host.noteOn({midi:60,vel:1});assert.deepEqual(calls,['film:frame','film:on:60:undefined'],'and receives calls again');
  go('cloud');go('film');await flush();assert.equal(loads,2,'a loaded scene stays loaded');assert.equal(notices.length,1);
  go('dance');late(new Error('three.module.js 404'));await flush();await flush();
  assert.deepEqual(notices[1],['walk','three.module.js 404',['walk','dance']],'a scene whose assets arrive later reports through the same hook, naming every ground');
  host.frame(.016);go('walk');await flush();assert.equal(notices.length,2);
  go('boom');host.frame(.016);host.frame(.016);
  assert.equal(notices.length,2,'a failure after loading is logged, not announced');assert.match(logs.at(-1),/Scene "boom" failed in frame/);
  const throwing=Registry.create({document:{createElement:element},ground:()=>'x',held:()=>new Map(),mount(){},log:(m)=>logs.push(m),onLoadError:()=>{throw new Error('hook');}});
  throwing.define({id:'x',label:'X',load:()=>{throw new Error('sync load');}});throwing.mount();throwing.sync();
  assert.match(logs.at(-1),/Scene "x" load notice failed/,'a throwing hook is contained');
  // The app's table routes the hook to the scene notice (scene-notice.js), with the failed scene's grounds.
  {
   const failed=[],table=require('./lib/scene-table.cjs')({settings:{ground:'overflow'},notice:{failed:(grounds,error)=>failed.push([grounds,error.message])},
    globals:{skate:{create:()=>{throw new Error('Dance Floor boom');}}}});
   table.mount();table.sync();
   assert.deepEqual(failed,[[['overflow'],'Dance Floor boom']],'the table hands load failures to NoteSceneNotice.failed(grounds, error)');
  }
  console.log('PASS scene load failures call the notice hook once per failed load, retry on return, and stay silent for frame failures');
 }

 // A scene that fails while shown is tried again on its own after ~2 s, then 6 s, then 20 s, on a fresh canvas; an
 // automatic retry of a failed load adds no second notice; after the attempts it waits for the player, as before.
 {
  const notices=[],logs=[];let ground='cloud',boom=true,loadFail=true,frames=0,loads=0;
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>new Map(),mount(){},log:(m)=>logs.push(m),
   onLoadError:(id)=>notices.push(id)});
  const go=g=>{ground=g;host.sync();};
  host.define({id:'shaky',label:'Shaky',load:()=>fake('shaky',[],{frame(){frames++;if(boom)throw new Error('frame boom');}})});
  host.define({id:'offline',label:'Offline',load:()=>{loads++;if(loadFail)throw new Error('offline');return fake('offline',[]);}});
  host.mount();go('shaky');
  const run=(seconds,n)=>{for(let i=0;i<n;i++)host.frame(seconds);};
  run(.016,1);assert.equal(frames,1);const first=host.canvas('shaky');
  run(.016,100);assert.equal(frames,1,'paused for the back-off');
  run(.016,30);assert.equal(frames,2,'tried again after 2 s');assert.notEqual(host.canvas('shaky'),first,'on a fresh canvas');
  boom=false;run(.25,25);assert.ok(frames>3,'the third attempt draws and keeps drawing');assert.equal(host.state().find(s=>s.id==='shaky').failed,null);
  assert.equal(logs.length,2);
  go('offline');assert.deepEqual(notices,['offline']);assert.equal(loads,1);
  run(.25,9);assert.equal(loads,2,'the load is tried again after 2 s');assert.deepEqual(notices,['offline'],'no second notice for an automatic retry');
  run(.25,25);run(.25,81);assert.equal(loads,4);run(.25,200);assert.equal(loads,4,'three automatic attempts, then it waits for the player');
  loadFail=false;go('cloud');go('offline');assert.equal(loads,5);assert.ok(host.instance('offline'),'returning loads it');
  console.log('PASS a failed scene is retried while shown after 2 s, 6 s and 20 s, without a second load notice, then waits for the player');
 }

 // The legacy() adapter: positional noteOn, custom note calls, actions, pointer claims, film frames, stats, late ready.
 {
  const {host,held,go}=setup(),calls=[];let created=0;
  const old=()=>({setActive(v){calls.push('old:active:'+v);},frame(){},noteOn(m,v,x,y,p,c){calls.push(['on',m,v,x,y,p,c].join(':'));},noteOff(m){calls.push('off:'+m);},
   move(m,x,y){calls.push('move:'+m+':'+x+':'+y);},clear(){calls.push('clear');return 'cleared';},stats:{n:1},beginSpin(x){return x>.5;},moveSpin(){calls.push('spin');},endSpin(){calls.push('end');}});
  host.define({id:'old',label:'Old',replay:'enter',load:Registry.legacy(h=>{created++;assert.ok(h.canvas);return old();},{actions:['clear'],
   pointer:{down:(s,x,y,e)=>e.pointerType==='mouse'&&s.beginSpin(x,y),move:s=>s.moveSpin(),up:s=>s.endSpin()},filmFrame:(s,c)=>c.dataset.filmFrame})});
  host.define({id:'walk',label:'Walk',load:Registry.legacy(async()=>({setActive(){},frame(){},noteOn(m,note){calls.push('walk:'+m+':'+note.tag);}}),{notes:(s,n)=>s.noteOn(n.midi,n.note)})});
  host.mount();held.set(62,{vel:.5,x:.25,y:.75});go('old');
  assert.deepEqual(calls.splice(0),['old:active:true','on:62:0.5:0.25:0.75:true:'],'a replay on load is positioned');
  host.noteOn({midi:60,vel:.7,x:.1,y:.2,positioned:false,continuous:true});host.move(60,.3,.4);host.noteOff(60);
  assert.deepEqual(calls.splice(0),['on:60:0.7:0.1:0.2:false:true','move:60:0.3:0.4','off:60']);
  assert.equal(host.action('old','clear'),'cleared');assert.equal(host.action('old','beginSpin',1),undefined,'only listed methods are actions');
  assert.deepEqual(host.stats('old'),{n:1});
  assert.equal(host.pointer(.9,.5,{pointerType:'touch'}),null,'touch plays through');
  const claim=host.pointer(.9,.5,{pointerType:'mouse'});assert.ok(claim);claim.move(.8,.5);claim.up();assert.deepEqual(calls.splice(0),['clear','spin','end']);
  assert.equal(host.pointer(.1,.5,{pointerType:'mouse'}),null,'a scene may decline the pointer');
  host.canvas('old').dataset.filmFrame='7';assert.equal(host.capture().frame(),null,'display cadence has no film frames');
  go('walk');await flush();host.noteOn({midi:61,note:{tag:'t'}});assert.ok(calls.includes('walk:61:t'),'custom note calls');
  calls.length=0;go('old');assert.deepEqual(calls.splice(0).filter(c=>c.startsWith('on')),['on:62:0.5:0.25:0.75:false:'],'re-entry replays even when setActive returns nothing');
  assert.equal(created,1);
  console.log('PASS legacy() adapts positional scenes: notes, replay, actions, pointer claims, stats');
 }

 // Film capture cadence, ready() for awaitReady scenes, no context created to be lost, and the abort signal.
 {
  let ground='film',release;const signals=[],made=[];
  const el=()=>{const c=element();c.getContext=t=>{made.push(t);return {getExtension:()=>({loseContext(){made.push('lost');}}),isContextLost:()=>false};};return c;};
  const host=Registry.create({document:{createElement:el},ground:()=>ground,held:()=>new Map(),mount(){},log(){}});
  host.define({id:'film',label:'Film',capture:{cadence:'film'},awaitReady:true,load:h=>{signals.push(h.signal);return Registry.legacy(()=>({ready:new Promise(r=>release=r),setActive(){},frame(){}}),{filmFrame:(s,c)=>c.dataset.filmFrame})(h);}});
  host.define({id:'idle',label:'Idle',load:h=>{signals.push(h.signal);return {setActive(){},frame(){},noteOn(){}};}});
  host.mount();host.sync();
  assert.equal(host.ready(),false,'an awaitReady scene is not ready while its assets load');
  release();await flush();await flush();assert.equal(host.ready(),true);
  host.canvas('film').dataset.filmFrame='12';const cap=host.capture();assert.equal(cap.cadence,'film');assert.equal(cap.frame(),'12');assert.equal(cap.canvas,host.canvas('film'));
  ground='idle';host.sync();host.dispose('film');
  assert.deepEqual(made,[],'disposing a scene that never made a context creates none');
  assert.equal(signals[0].aborted,true,'a disposed instance is aborted');assert.equal(signals[1].aborted,false);
  console.log('PASS film capture cadence, awaitReady readiness, no throwaway contexts, abort on dispose');
 }

 // The app's real table (src/core/scenes.ts): every catalog scene has an entry, labelled from the catalog; the specifics live in the table.
 {
  const settings={ground:'passage'},host=require('./lib/scene-table.cjs')({settings});host.mount();
  const catalog=require('./lib/scene-table.cjs').catalog();
  const ids=host.state().map(s=>s.id);
  for(const scene of catalog.list){
   settings.ground=scene.id;const e=host.active();
   assert.ok(e,scene.id+' has a table entry');
   if(e.core)continue; // Galaxy draws on the page's own canvas
   assert.equal(host.canvas(e.id).role,'img');assert.equal(host.canvas(e.id)['aria-label'],e.id===scene.id?scene.name+'. '+scene.tagline+'. '+scene.howTo:host.canvas(e.id)['aria-label']);
  }
  for(const g of ['dark','light','water','cloud']){settings.ground=g;const e=host.active();assert.ok(e&&e.id==='cloud'&&e.core&&e.keep,'Galaxy renders the '+g+' ground');}
  host.sync();assert.ok(host.instance('cloud'),'Galaxy loads like any scene');assert.equal(host.canvas('cloud'),host.surface,'on the page\'s own canvas');
  settings.ground='passage';assert.equal(host.capture().cadence,'film','Night Passage records each film exposure once');
  settings.ground='prism';assert.equal(host.capture().cadence,'display');
  assert.ok(['pool','passage','constellation','signal','aquarium','garden','prism','skate','cloud'].every(id=>ids.includes(id)));
  // Pool: its own entry, out of the warm set and kept (as when it ran beside every scene), on the canvas it always had.
  settings.ground='pool';const pool=host.active();
  assert.equal(pool.id,'pool');assert.equal(pool.gl,false);assert.equal(pool.keep,true);assert.equal(pool.awaitReady,true);
  assert.equal(host.canvas('pool').id,'shared-pool-canvas');assert.match(host.canvas('pool').style,/z-index:1;display:none/);
  // ?sharedPool=0: no Pool entry; Galaxy draws the Pool ground.
  const simple=require('./lib/scene-table.cjs')({settings:{ground:'pool'},pool:false});simple.mount();
  assert.equal(simple.active().id,'cloud','without Pool, Galaxy draws the Pool ground');assert.ok(!simple.state().some(s=>s.id==='pool'));
  console.log('PASS the src/core/scenes.ts table covers the catalog scenes (Pool included), labels canvases from the catalog and declares capture cadence');
 }

 // The warm set is bounded everywhere: the active scene and three recent ones on capable machines, two on constrained ones.
 {
  const {createSceneHost}=require('../src/core/scenes.js');
  for(const [constrained,expected] of [[false,3],[true,2]]){
   let warm=null;const spy={create:o=>{warm=o.warm;return Registry.create(o);},legacy:Registry.legacy};
   const surface={id:'light-canvas',style:{},dataset:{}};
   createSceneHost({registry:spy,catalog:require('./lib/scene-table.cjs').catalog(),quality:null,document:{createElement:element},constrained,qualityMode:null,
    hidden:()=>false,ground:()=>'cloud',held:()=>new Map(),mount(){},settings:()=>({ground:'cloud'}),notes:()=>new Map(),expression:()=>null,tempo:()=>100,
    surface,galaxy:()=>({setActive(){},frame(){},noteOn(){},noteOff(){},dispose(){}}),pool:true,page:{},instrument:()=>({}),notice:()=>null,log(){},warn(){}});
   assert.equal(warm,expected,(constrained?'constrained':'capable')+' machines keep '+expected+' recent scenes warm');
  }
  console.log('PASS the warm set is bounded: three recent scenes on capable machines, two on constrained ones');
 }

 // Pool loads only when it shows: its module is imported on entering it, created with the host (the playing surface
 // included), attached once its meshes are in, and kept when it is left.
 {
  const settings={ground:'prism'},imported=[];let release,created=null,active=[];
  const poolScene={ready:new Promise(r=>release=r),frame(){},noteOn(){},noteOff(){},setActive(on){active.push(on);},dispose(){}};
  const host=require('./lib/scene-table.cjs')({settings,globals:{prism:{create:()=>({setActive(){},frame(){}})}},
   importScene:p=>{imported.push(p);return Promise.resolve({create:h=>{created=h;return poolScene;}});}});
  host.mount();host.sync();await flush();
  assert.deepEqual(imported,[],'nothing imported while another scene shows');
  settings.ground='pool';host.sync();await flush();
  assert.deepEqual(imported,['scenes/shared-pool/scene.js?v=logo-drag-1'],'Pool imports its catalog module when it first shows');
  assert.equal(created.canvas,host.canvas('pool'));assert.equal(created.surface,host.surface,'Pool gets the playing surface');
  assert.equal(host.ready(),false,'not ready while its meshes load');assert.deepEqual(active,[]);
  release();await flush();await flush();
  assert.equal(host.ready(),true);assert.deepEqual(active,[true]);
  settings.ground='prism';host.sync();settings.ground='pool';host.sync();await flush();
  assert.equal(imported.length,1,'kept: returning to Pool does not import it again');assert.deepEqual(active,[true,false,true]);
  console.log('PASS Pool imports its module only when it shows, gets the playing surface, attaches once ready and is kept');
 }

 // An adopted element (Galaxy's #light-canvas) is never replaced or released; the scene reloads on it.
 {
  const {host,go}=setup(),page={id:'light-canvas',style:{},dataset:{}};let loads=0,boom=true;
  host.define({id:'core',label:'Core',grounds:['dark'],core:true,keep:true,element:()=>page,load:h=>{loads++;assert.equal(h.canvas,page);return {setActive(){},frame(){if(boom)throw new Error('x');}};}});
  host.mount();go('dark');assert.equal(host.canvas('core'),page);host.frame(.016);assert.equal(host.state()[0].failed,'frame');
  assert.equal(page.dataset.error,'x');boom=false;go('cloud');go('dark');assert.equal(loads,2);assert.equal(host.canvas('core'),page,'the page element stays');assert.equal(page.role,undefined);assert.equal(page.dataset.error,undefined,'its error mark is cleared');
  console.log('PASS an adopted element stays in place through failure and reload');
 }
 // Galaxy stands in: it draws (and a film films it) while Pool loads or could not load, and for a ground no scene
 // renders. settled() is ready or could not load (what the tour waits for). Leaving a loading scene cancels it.
 {
  const calls=[],galaxy={setActive(){},frame(){calls.push('galaxy');},noteOn(){},noteOff(){},dispose(){}};
  const table=(importScene,settings={ground:'prism'})=>{const host=require('./lib/scene-table.cjs')({settings,galaxy,importScene,
   globals:{prism:{create:()=>({setActive(){},frame(){calls.push('prism');}})}}});host.mount();host.sync();return {host,settings,go:g=>{settings.ground=g;host.sync();}};};
  let release,made=0;
  const pool={ready:new Promise(r=>release=r),setActive(){},frame(){calls.push('pool');},noteOn(){},dispose(){calls.push('pool:dispose');}};
  let {host,go}=table(()=>Promise.resolve({create:()=>{made++;return pool;}}));
  go('pool');
  assert.equal(host.drawing().id,'cloud');assert.equal(host.frame(.016),true);assert.deepEqual(calls.splice(0),['galaxy'],'Galaxy draws while Pool loads');
  assert.equal(host.capture().canvas,host.surface,'and is what a film films');assert.equal(host.settled(),false);
  await flush();release();await flush();await flush();
  assert.equal(host.drawing().id,'pool');host.frame(.016);assert.deepEqual(calls.splice(0),['pool'],'Pool draws once ready');
  assert.equal(host.capture().canvas,host.canvas('pool'));assert.equal(host.settled(),true);
  go('bogus');assert.equal(host.active(),null);assert.equal(host.drawing().id,'cloud');
  assert.equal(host.frame(.016),true);assert.deepEqual(calls.splice(0),['galaxy'],'a ground no scene renders: Galaxy draws it');
  // Could not load: Galaxy draws, the notice is told, the tour may move on.
  ({host,go}=table(()=>Promise.reject(new Error('offline'))));
  go('pool');await flush();await flush();
  assert.equal(host.state().find(s=>s.id==='pool').failed,'load');
  assert.equal(host.ready(),false);assert.equal(host.settled(),true,'settled: it could not load');
  host.frame(.016);assert.deepEqual(calls.splice(0),['galaxy'],'Galaxy draws a Pool that could not load');
  // Left before its module arrived: cancelled; the module that arrives makes nothing, and returning loads afresh.
  let arrive;made=0;
  ({host,go}=table(()=>new Promise(r=>arrive=r)));
  go('pool');assert.equal(host.state().find(s=>s.id==='pool').loading,true);
  go('prism');assert.deepEqual((({loaded,loading})=>[loaded,loading])(host.state().find(s=>s.id==='pool')),[false,false],'left while loading: cancelled');
  arrive({create:()=>{made++;return pool;}});await flush();await flush();
  assert.equal(made,0,'a cancelled scene is not made');assert.equal(host.state().find(s=>s.id==='pool').loaded,false);
  go('pool');assert.equal(host.state().find(s=>s.id==='pool').loading,true,'returning loads it afresh');
  console.log('PASS Galaxy stands in for a loading or failed Pool and an unknown ground (frame and film), settled() counts a failure, leaving a loading scene cancels it');
 }
})().catch(e=>{console.error(e);process.exitCode=1;});
