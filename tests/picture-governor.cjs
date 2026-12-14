// The picture governor's own layer (src/core/scene-quality.ts, docs/web/WEB-SPEED.md "Picture cost pass, 2026-11-22"):
// long frames, audio pressure and the take step the picture down within a second or two; it does not flap; with
// neither it never moves (full quality is unchanged); and it publishes its level, scale and reason.
const assert=require('node:assert/strict');
const Q=require('../src/core/scene-quality.js'),Registry=require('../src/core/scene-registry.js');
const api=Q.NoteSceneQuality,owners=[];
const make=o=>{const g=api.create(o||{});owners.push(g);return g;};
const seen=[];const stop=Q.observePictureQuality(q=>seen.push(q));
// One second of 60 frames: `long` of them 80 ms (a hitch), the rest 16.7 ms (the window is 1 s of drawn frames).
function second(g,long=0){let ms=0,n=0;while(ms<1000){const d=n<long?80:16.7;g.sample(d);ms+=d;n++;}}
const seconds=(g,n,long=0)=>{for(let i=0;i<n;i++)second(g,long);};
try{
// ===== Full quality is unchanged: a healthy display, a minute of it, never moves.
{
  const g=make();const before=seen.length;
  seconds(g,60);
  assert.equal(g.scale,1);assert.equal(g.engaged,false);
  const q=Q.pictureQuality();assert.equal(q.level,'full');assert.equal(q.scale,1);assert.equal(q.hitchScale,1);assert.equal(q.reason,'none');
  assert.equal(seen.slice(before).some(s=>s.scale!==1),false,'nothing below 1 was ever published');
  // A single dropped refresh now and then (33 ms) is not a long frame (2.5x the median).
  const h=make();for(let i=0;i<60*60;i++)h.sample(i%30===0?33.4:16.7);assert.equal(h.scale,1);
  console.log('PASS full quality: a healthy minute (and single dropped refreshes) never moves the scale');
}
// ===== Long frames: steps down within about 2 s of trouble (not 9-19 s), one step per two rough windows.
{
  const g=make();seconds(g,4);assert.equal(g.scale,1);
  second(g,4);assert.equal(g.scale,1,'one rough window is not enough');
  second(g,4);assert.equal(g.scale,.9,'the second rough window in a row steps down');
  assert.equal(Q.pictureQuality().reason,'long-frames');assert.equal(Q.pictureQuality().level,'reduced');assert.equal(Q.pictureQuality().longFrames,4);
  assert.equal(g.engaged,true);
  seconds(g,8,4);assert.equal(g.scale,.5,'steady hitches reach the floor (0.1 per 2 s)');
  seconds(g,4,4);assert.equal(g.scale,.5,'and stay at the floor');
  console.log('PASS long frames: two rough seconds step down 0.1, steady trouble reaches 0.5 in 10 s');
}
// ===== No flapping: rough windows that are not consecutive never step; recovery waits for 8 calm windows.
{
  const g=make();seconds(g,4);
  for(let i=0;i<20;i++){second(g,4);second(g);second(g);}
  assert.equal(g.scale,1,'rough, calm, calm, ... never steps down');
  seconds(g,2,4);assert.equal(g.scale,.9);
  const changes=[];let last=g.scale;
  for(let i=0;i<20;i++){seconds(g,7);second(g,4);if(g.scale!==last){changes.push(g.scale);last=g.scale;}}
  assert.deepEqual(changes,[],'7 calm then 1 rough: neither up nor down');
  seconds(g,7);assert.equal(g.scale,.9);second(g);assert.equal(g.scale,.95,'the 8th calm window in a row steps up 0.05');
  assert.equal(Q.pictureQuality().reason,'recovered');
  seconds(g,8);assert.equal(g.scale,1,'and back to full');assert.equal(Q.pictureQuality().level,'full');
  console.log('PASS hysteresis: no flapping between rough and calm windows; up 0.05 after 8 calm seconds');
}
// ===== Warm-up and pauses: a scene's loading hitches (first 3 s, again after restart) and gaps over 200 ms are ignored.
{
  const g=make();seconds(g,3,4);assert.equal(g.scale,1,'the first 3 s are ignored');
  seconds(g,2,4);assert.equal(g.scale,.9);
  g.restart();seconds(g,3,4);assert.equal(g.scale,.9,'restart (a scene entered again) ignores 3 s again and keeps the scale');
  const p=make();seconds(p,4);for(let i=0;i<200;i++){p.sample(16.7);if(i%10===0)p.sample(250);}assert.equal(p.scale,1,'pauses over 200 ms are not hitches');
  const hidden=make({hidden:()=>true});seconds(hidden,10,6);assert.equal(hidden.scale,1,'a hidden page is ignored');
  console.log('PASS warm-up, restart, pauses and hidden pages are not counted');
}
// ===== Audio pressure: the picture gives way to the sound, and comes back once the audio is clear.
{
  const g=make();seconds(g,4);
  Q.reportPicturePressure({audio:'strained'});assert.equal(Q.pictureQuality().audio,'strained','the pressure is published at once');
  // One strained window steps down (with no long frames at all): the picture gives way first, within a second, before
  // the web's relief starts shedding voices (src/web/relief.js waits GRACE_SECONDS; tests/web-audio-strain.mjs).
  second(g);assert.equal(g.scale,.9,'one strained second steps down');
  assert.equal(Q.pictureQuality().reason,'audio-pressure');
  seconds(g,8);assert.equal(g.scale,.5,'while it lasts, down to the floor');
  Q.reportPicturePressure({audio:'clear'});seconds(g,7);assert.equal(g.scale,.5);second(g);assert.equal(g.scale,.55,'clear for 8 s: one step up');
  assert.equal(Q.pictureQuality().reason,'recovered');
  console.log('PASS audio pressure: down within 1 s, to the floor while it lasts, back 0.05 per 8 clear seconds');
}
// ===== Recording: sooner down (1 window, 2 long frames), later up (16 calm windows).
{
  const n=make();seconds(n,4);seconds(n,4,2);assert.equal(n.scale,1,'2 long frames a second do not step when not recording');
  Q.reportPicturePressure({take:'recording'});assert.equal(Q.pictureQuality().take,'recording');
  const g=make();seconds(g,4);second(g,2);assert.equal(g.scale,.9,'while recording one window with 2 long frames steps down');
  assert.equal(Q.pictureQuality().reason,'recording');
  second(g,4);assert.equal(g.scale,.8,'and one rough window is a step');
  assert.equal(Q.pictureQuality().reason,'recording','4 long frames, but a single rough window: a step only recording makes');
  Q.reportPicturePressure({audio:'strained'});second(g);assert.equal(g.scale,.7,'strained audio while recording: a step a second');
  assert.equal(Q.pictureQuality().reason,'audio-pressure');Q.reportPicturePressure({audio:'clear'});
  seconds(g,15);assert.equal(g.scale,.7,'15 calm seconds are not enough while recording');second(g);assert.equal(g.scale,.75);
  Q.reportPicturePressure({take:'idle'});seconds(g,8);assert.equal(g.scale,.8,'after the take, 8 calm seconds again');
  console.log('PASS recording: down after one rough second, up only after 16 calm seconds');
}
// ===== The pure layer: no allocation per frame other than its window's view; reasons are exact.
{
  const s=Q.createHitchState(),p={audio:'clear',take:'idle'};
  for(let i=0;i<180;i++)assert.equal(Q.hitchSample(s,16.7,1,p),null);
  assert.equal(s.reference,16.7);assert.equal(s.hitch,1);
  for(let w=0;w<2;w++){let ms=0,k=0;let r=null;while(ms<1000){const d=k<3?50:16.7;r=Q.hitchSample(s,d,s.hitch,p)||r;ms+=d;k++;}if(w===1)assert.equal(r,'long-frames');}
  assert.equal(s.hitch,.9);
  assert.equal(Q.hitchSample(s,0,1,p),null);assert.equal(Q.hitchSample(s,NaN,1,p),null);
  assert.throws(()=>Q.reportPicturePressure({audio:'loud'}),/no audio state/);assert.throws(()=>Q.reportPicturePressure({take:'paused'}),/no take phase/);
  console.log('PASS the hitch state machine: exact steps and reasons; unknown pressure values are refused');
}
// ===== Published: fixed modes, the film's hold, and the scene host hearing a hitch step through setRenderScale.
{
  const before=seen.length;
  const pinned=make({mode:'0.7'});assert.equal(Q.pictureQuality().level,'fixed');assert.equal(Q.pictureQuality().scale,.7);
  seconds(pinned,10,6);assert.equal(pinned.scale,.7,'a fixed mode ignores hitches');
  const off=make({mode:'off'});seconds(off,10,6);Q.reportPicturePressure({audio:'strained'});seconds(off,4);assert.equal(off.scale,1,'?quality=off stays at 1 under pressure');
  Q.reportPicturePressure({audio:'clear'});
  Q.holdSceneQuality(true);assert.equal(Q.pictureQuality().level,'held');const g=make();seconds(g,10,6);assert.equal(g.scale,1,'a film holds the scale');
  Q.holdSceneQuality(false);assert.notEqual(Q.pictureQuality().level,'held');
  assert.ok(seen.length>before,'observers hear the changes');
  let ground='a';const scales=[];const element=()=>({style:{},dataset:{},setAttribute(){},parentNode:null});
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>new Map(),mount(){},governor:()=>make({})});
  host.define({id:'a',label:'A',quality:true,load:()=>({setActive(){},frame(){},setRenderScale(s){scales.push(s);}})});
  host.mount();host.sync();api.bind(host.quality);
  const frame=ms=>host.frame(ms/1000);
  for(let i=0;i<240;i++)frame(16.7);
  for(let w=0;w<2;w++){let ms=0,k=0;while(ms<1000){const d=k<4?80:16.7;frame(d);ms+=d;k++;}}
  assert.deepEqual(scales,[.9],'the scene hears the hitch step');assert.equal(api.scale,.9,'and NoteSceneQuality.scale reads it');
  Q.setPerformanceMode(true);frame(16.7);
  assert.equal(api.scale,.7);assert.equal(scales.at(-1),.7);assert.equal(Q.pictureQuality().reason,'performance');
  Q.holdSceneQuality(true);Q.setPerformanceMode(false);frame(16.7);assert.equal(api.scale,.7);
  Q.holdSceneQuality(false);frame(16.7);assert.equal(api.scale,.9);assert.equal(scales.at(-1),.9);
  host.disposeQuality();api.bind(null);
  const garden=require('../scenes/living-garden/quality.js').createQuality(1.25);
  Q.setPerformanceMode(true);assert.equal(garden.step(.016),true);assert.equal(garden.ratio,.875);
  Q.setPerformanceMode(false);assert.equal(garden.step(.016),true);assert.equal(garden.ratio,1.25);garden.dispose();
  console.log('PASS published: fixed and held levels; the scene host passes a hitch step to setRenderScale');
}
}finally{stop();api.bind(null);Q.holdSceneQuality(false);Q.reportPicturePressure({audio:'clear',take:'idle'});for(const g of owners)g.dispose?.();}
