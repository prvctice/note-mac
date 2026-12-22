const assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs');
const {run} = require('./lib/audio-record.cjs');
const scope={};vm.createContext(scope);const {NoteLooper} = run(['src/audio/audio-transport.js', 'src/record/note-looper.js'], scope);
let time=0,bpm=120,tick,state,ons=0,offs=0;const held=new Set();
// meter 1: a bar is one beat, so these scheduling checks run on short loops.
const loop=NoteLooper.create({meter:()=>1,clock:()=>time,tempo:()=>bpm,noteOn(m){assert(!held.has(m));held.add(m);ons++;},noteOff(m){held.delete(m);offs++;},onState:s=>state=s,setTimer:fn=>(tick=fn,1),clearTimer:()=>tick=null});
function advance(seconds){for(let n=0;n<Math.round(seconds*100);n++){time+=.01;if(tick)tick();}}
loop.record();advance(1);assert(state.waiting);assert.equal(loop.beat,null,'no beat while waiting for the first note');loop.capture(true,60,.4);advance(.25);
assert.equal(loop.length,0);assert(Math.abs(loop.beat-.5)<.03,'the first take has a running beat');loop.capture(false,60);advance(.2);loop.finish();
assert.equal(loop.length,1);assert.equal(loop.layerCount,1);assert(held.has(60),'first phrase starts on downbeat');
advance(10);assert(ons>=20,'phrase repeats');assert(held.size<=1);
loop.record();loop.capture(true,64,.8);advance(.2);loop.capture(false,64);loop.finish();assert.equal(loop.layerCount,2);
advance(1);loop.undo();assert.equal(loop.layerCount,1);assert(!held.has(64));
loop.record();loop.capture(true,67,.9);advance(.1);loop.undo();assert.equal(loop.layerCount,1);assert.equal(loop.state,'playing');
loop.stop();assert.equal(held.size,0);assert.equal(loop.state,'paused');loop.play();bpm=60;advance(2);assert.equal(loop.state,'playing');
time+=2;tick();assert.equal(loop.state,'paused');assert.equal(held.size,0,'stall releases owned notes');
loop.clear();assert.equal(loop.layerCount,0);assert.equal(loop.length,0);loop.record();loop.stop();assert.equal(loop.state,'empty');
// Same pitch on different overdubs must remain held until both durations end.
bpm=120;loop.record();loop.capture(true,60,.6);advance(.35);loop.capture(false,60);advance(.14);loop.finish();
loop.record();advance(.1);loop.capture(true,60,.8);advance(.3);loop.capture(false,60);loop.finish();loop.stop();loop.locate(0);loop.play();
advance(.36);assert(held.has(60));advance(.06);assert(!held.has(60));loop.clear();assert.equal(held.size,0);
// The first take sets the length in whole bars: 4 beats by default, the grid's meter when given; stop() commits the same way.
{
  let t=0,tk=null;const mk=meter=>NoteLooper.create({...(meter?{meter}:{}),clock:()=>t,tempo:()=>120,noteOn(){},noteOff(){},onState(){},setTimer:fn=>(tk=fn,1),clearTimer:()=>tk=null});
  const go=s=>{for(let n=0;n<Math.round(s*100);n++){t+=.01;if(tk)tk();}};
  const take=(l,seconds,end)=>{l.record();l.capture(true,60,.7);go(seconds);l.capture(false,60);end(l);return l.length;};
  assert.equal(take(mk(),.3,l=>l.finish()),4,'a short first take is one 4-beat bar, not one beat');
  assert.equal(take(mk(),2.2,l=>l.finish()),8,'4.4 beats round up to two bars');
  assert.equal(take(mk(),1.95,l=>l.finish()),4,'just under a bar stays one bar');
  assert.equal(take(mk(()=>3),2,l=>l.finish()),6,'meter 3: 4 beats round up to two 3-beat bars');
  assert.equal(take(mk(),.3,l=>l.stop()),4,'stop() commits a first take in whole bars');
  assert.equal(take(mk(()=>0),.3,l=>l.finish()),4,'a missing or nonsense meter falls back to 4');
}
console.log('PASS looper: first-note start, beat boundary, repeat, overdub, overlapping pitch, undo, pause, tempo change, interruption and cleanup');
// A note that extends over the seam plays its wrapped tail, and undo keeps phase.
// Seed that actual duration: cycle recording closes a take at its exact boundary,
// so the take does not rely on a late timer tick extending it.
bpm=120;loop.load({version:2,length:1,layers:[
  {track:0,notes:[{beat:0,duration:.2,midi:60,velocity:.6}]}]});
loop.addNote(0,{beat:.8,duration:.5,midi:67,velocity:.8});
loop.play();assert(held.has(67),'wrapped note sounds at the start');advance(.16);assert(!held.has(67),'wrapped note releases at its recorded time');advance(.25);assert(held.has(67),'wrapped note attacks near the end');
loop.undo();assert(Math.abs(state.beat-.82)<1e-8,'undo preserves loop phase');assert(!held.has(67));loop.clear();
console.log('PASS loop seam sustain and phase-preserving undo');
// Two tracks: arm routes recording, a flip mid-overdub commits the pass, mute and clearTrack keep held notes honest.
const plain=x=>JSON.parse(JSON.stringify(x));
bpm=120;assert.equal(loop.armed,0);loop.arm(1);assert.equal(state.armed,1);
loop.record();loop.capture(true,60,.4);advance(.25);loop.capture(false,60);advance(.2);loop.finish();
assert.equal(loop.layerCount,1);assert.equal(loop.snapshot().layers[0].track,1,'first loop lands on the armed track');
loop.arm(0);assert.equal(loop.state,'playing');loop.record();loop.capture(true,64,.6);advance(.1);loop.capture(false,64);
loop.arm(1);assert.equal(loop.state,'overdubbing','flip keeps overdubbing');assert.equal(loop.layerCount,2,'flip commits the pass');
loop.capture(true,67,.7);advance(.1);loop.capture(false,67);loop.finish();
assert.deepEqual(plain(loop.snapshot().layers.map(l=>l.track)),[1,0,1]);assert.deepEqual(plain(loop.trackInfo()),[{notes:1,layers:1,muted:false,soloed:false},{notes:2,layers:2,muted:false,soloed:false}]);
assert.deepEqual(plain(state.tracks),plain(loop.trackInfo()));
// notes(): cached until the loop changes; the pass being recorded adds draft and open notes.
const flat=loop.notes();assert.equal(loop.notes(),flat,'same array while nothing changes');advance(.3);assert.equal(loop.notes(),flat);
assert.deepEqual(plain(flat.map(n=>[n.midi,n.track,n.layer])),[[60,1,0],[64,0,1],[67,1,2]]);
loop.record();loop.capture(true,72,.5);advance(.1);let live=loop.notes();const open=live.find(n=>n.open);
assert.equal(live.length,4);assert.equal(open.midi,72);assert.equal(open.track,1);assert.equal(open.layer,3);assert(Math.abs(open.duration-.2)<.03,'open note grows with time');
loop.capture(false,72);live=loop.notes();assert(live[3].draft&&!live[3].open);loop.undo();assert.deepEqual(plain(loop.notes()),plain(flat),'the overdub undone, the notes are as they were');
// Cycle recording: a wrap keeps the pass so far as a take, closing held notes into it; undo mid-overdub ends the recording and takes all of it back; redo returns it.
loop.record();loop.capture(true,74,.5);advance(1);assert(!loop.notes().some(n=>n.open),'a wrap closes held notes into the kept take');
loop.undo();assert.equal(loop.layerCount,3);loop.redo();assert.equal(loop.layerCount,4,'the take is back');assert.equal(loop.notes().at(-1).midi,74);
loop.clear();assert.equal(loop.notes().length,0);
console.log('PASS looper tracks: arm routing, overdub track flip, notes() cache with draft and open notes');
{
  let t2=null,changes=0;const on=new Set(),log=[];
  const two=NoteLooper.create({clock:()=>time,tempo:()=>bpm,noteOn(m){assert(!on.has(m),'double note-on '+m);on.add(m);log.push(m);},noteOff(m){on.delete(m);},onState:s=>state=s,onChange:()=>changes++,setTimer:fn=>(t2=fn,2),clearTimer:()=>t2=null});
  const step=s=>{for(let n=0;n<Math.round(s*100);n++){time+=.01;if(t2)t2();}};
  const n=(beat,duration,midi)=>({beat,duration,midi,velocity:.5});
  assert(two.load({version:2,length:4,layers:[{track:0,notes:[n(0,4,60)]},{track:1,notes:[n(0,4,64),n(1,.5,67)]}],muted:[false,false]}));
  two.play();assert(on.has(60)&&on.has(64),'sustained notes on both tracks');
  two.mute(1,true);assert(two.muted(1)&&state.tracks[1].muted);assert(!on.has(64),'muting releases the track at once');assert(on.has(60));
  log.length=0;step(4);assert(!log.includes(67)&&!log.includes(64),'muted track is not scheduled');assert(on.has(60));
  two.mute(1,false);assert(on.has(64),'unmuting brings the sustained note back');step(2.2);assert(log.includes(67),'unmuted track plays again');
  two.mute(0,true);two.arm(0);assert(!two.muted(0),'arming unmutes');two.mute(1,true);two.arm(1);two.record();assert(!two.muted(1),'recording into a muted track unmutes it');two.undo();
  changes=0;two.clearTrack(1);assert.equal(two.layerCount,1);assert(!on.has(64));assert(on.has(60));assert.equal(two.state,'playing');assert.equal(changes,1);
  two.clearTrack(1);assert.equal(changes,1,'clearing an empty track changes nothing');
  two.load({version:2,length:4,layers:[{track:1,notes:[n(0,1,64)]},{track:0,notes:[n(2,1,60)]}]});assert(!two.canUndo);two.undo();assert.deepEqual(plain(two.snapshot().layers.map(l=>l.track)),[1,0],'a song just opened has nothing to undo');two.deleteNote(two.notes().find(n=>n.track===0).id);
  two.play();two.clearTrack(1);assert.equal(two.state,'empty');assert.equal(two.layerCount,0);assert.equal(on.size,0);assert.equal(t2,null);
}
console.log('PASS looper tracks: mute releases and skips, unmute resyncs, arm/record unmute, clearTrack, undo across tracks');
// Loop off: playback plays through once and stops at the end of the length, holding its position there;
// overdubbing still loops, and finishing it plays on to the end of that pass. Loop on (the default) repeats.
{
  let t=0,tk=null,st=null;const on=new Set();
  const l=NoteLooper.create({meter:()=>1,clock:()=>t,tempo:()=>120,noteOn(m){on.add(m);},noteOff(m){on.delete(m);},onState:s=>st=s,setTimer:fn=>(tk=fn,3),clearTimer:()=>tk=null});
  const go=s=>{for(let n=0;n<Math.round(s*100);n++){t+=.01;if(tk)tk();}};
  assert.equal(l.loop,true,'loop is on by default');assert.equal(l.position,0,'an empty looper stands at 0');
  l.record();assert.equal(l.position,0,'waiting for the first note stands at 0');l.capture(true,60,.6);go(.2);assert(Math.abs(l.position-.4)<.03,'the first take counts up');
  l.capture(false,60);go(.2);l.finish();assert.equal(l.length,1);go(1.6);assert.equal(l.state,'playing','loop on repeats');
  l.setLoop(false);assert.equal(l.loop,false);l.stop();l.play();go(.1);assert.equal(l.state,"playing");assert(on.has(60));go(.2);
  go(.3);assert.equal(l.state,'paused','loop off stops at the end of the length');assert.equal(on.size,0,'and releases its notes');
  assert.equal(l.position,1,'a finished pass holds at the end');assert.equal(st.state,'paused');
  l.play();assert.equal(l.position,0,'play starts again from the top');
  // Loop off, an overdub is linear: it runs on past the end and the pass extends the length in whole bars.
  l.record();go(1.7);assert.equal(l.state,'overdubbing','an overdub runs on past the end with loop off');assert(Math.abs(l.position-3.4)<.03,'linear: the position does not wrap');
  assert.equal(l.length,1,'the length grows when the pass is committed');l.capture(true,64,.5);go(.1);l.capture(false,64);
  l.finish();assert.equal(l.length,4,'3.6 beats round up to whole bars');assert(Math.abs(plain(l.snapshot()).layers[1].notes[0].beat-3.4)<.03,'the note keeps its beat');
  assert.equal(l.state,'playing');assert(Math.abs(l.position-3.6)<.03,'finishing plays on from where it stands');go(.6);assert.equal(l.state,'paused','then stops at the new end');assert.equal(l.position,4);
  l.setLoop(true);l.play();go(2.2);assert.equal(l.state,'playing','loop back on repeats again');assert(l.position<1);
  l.stop();const held=l.position;go(1);assert.equal(l.position,held,'a stopped loop keeps its place');l.clear();assert.equal(l.position,0,'clear goes back to 0');
  const off=NoteLooper.create({loop:false,clock:()=>t,tempo:()=>120,noteOn(){},noteOff(){},onState(){},setTimer:fn=>(tk=fn,4),clearTimer:()=>tk=null});assert.equal(off.loop,false,'loop:false option');
}
console.log('PASS looper loop toggle: loop off plays once and holds at the end, a linear overdub extends the length, position follows');
// Shared rig for the timeline API: meter 4, 120 bpm (2 beats a second), a fake clock and timer.
function rig(extra={}){
  const r={t:0,tk:null,on:new Set(),log:[],changes:0};
  r.l=NoteLooper.create({clock:()=>r.t,tempo:()=>120,noteOn(m){assert(!r.on.has(m),'double note-on '+m);r.on.add(m);r.log.push(m);},noteOff(m){r.on.delete(m);},onState:s=>r.st=s,onChange:()=>r.changes++,
    setTimer:fn=>(r.tk=fn,5),clearTimer:()=>r.tk=null,...extra});
  r.go=s=>{for(let n=0;n<Math.round(s*100);n++){r.t+=.01;if(r.tk)r.tk();}};
  return r;
}
const nt=(beat,duration,midi)=>({beat,duration,midi,velocity:.5}),near=(a,b,m)=>assert(Math.abs(a-b)<.03,m+': '+a+' vs '+b);
// quantize: starts snap to the grid from the played beats, lengths stay, off restores, the grid persists.
{
  const r=rig(),{l}=r,beats=t=>plain(l.notes().filter(n=>n.track===t).map(n=>n.beat));
  l.load({version:2,length:8,layers:[{track:0,notes:[nt(.1,.2,60),nt(1.3,.2,62),nt(2.62,.2,64),nt(7.9,.2,65)]},{track:1,notes:[nt(.3,.2,70)]}]});
  assert.equal(l.quantized(0),0,'off by default');r.changes=0;
  l.quantize(0,1);assert.deepEqual(beats(0),[0,1,3,0],'1/4: snapped to the nearest beat; one pushed onto the end wraps to 0 while looping');
  assert.equal(l.quantized(0),1);assert.deepEqual(beats(1),[.3],'the other track is untouched');assert.equal(r.changes,1);
  assert.deepEqual(plain(l.notes().filter(n=>n.track===0).map(n=>[n.raw,n.duration])),[[.1,.2],[1.3,.2],[2.62,.2],[7.9,.2]],'raw keeps the played beat, durations kept');
  assert.equal(l.notes().find(n=>n.track===1).raw,undefined,'unquantized notes carry no raw');
  l.quantize(0,.25);assert.deepEqual(beats(0),[0,1.25,2.5,0],'1/16 snaps from raw, not from the last grid');
  l.setLoop(false);l.quantize(0,.5);assert.deepEqual(beats(0),[0,1.5,2.5,7.5],'loop off: pushed onto the end it stays on the last grid line');
  const snap=plain(l.snapshot());assert.deepEqual(snap.quantize,[.5,0],'the grid is saved');assert.equal(snap.layers[0].notes[3].raw,7.9,'raw is saved');
  l.quantize(0,'7');l.quantize(0,.3);l.quantize(2,1);assert.equal(l.quantized(0),.5,'unknown grids and tracks are ignored');
  l.quantize(0,null);assert.deepEqual(beats(0),[.1,1.3,2.62,7.9],'off restores the exact timing');assert.equal(l.quantized(0),0);
  assert(l.notes().every(n=>n.raw===undefined));assert(!('raw' in plain(l.snapshot()).layers[0].notes[0]));
  // Round trip: a saved quantized loop comes back quantized and can still go back to its played timing.
  const {l:b}=rig();assert(b.load(snap));assert.equal(b.quantized(0),.5);assert.deepEqual(plain(b.notes().filter(n=>n.track===0).map(n=>n.beat)),[0,1.5,2.5,7.5]);
  b.quantize(0,0);assert.deepEqual(plain(b.notes().filter(n=>n.track===0).map(n=>n.beat)),[.1,1.3,2.62,7.9]);
  const S=NoteLooper.sanitize,base={version:2,length:4,layers:[{track:0,notes:[{...nt(1,.5,60),raw:1.1}]}]};
  assert.deepEqual(plain(S(base).quantize),[0,0],'a missing grid is off');assert.equal(S(base).layers[0].notes[0].raw,undefined,'raw on an unquantized track is dropped');
  assert.deepEqual(plain(S({...base,quantize:[3,.25]}).quantize),[0,.25],'an unknown grid is off');assert.equal(S({...base,quantize:'x'}),null);
  assert.equal(S({...base,quantize:[1,0]}).layers[0].notes[0].raw,1.1);assert.equal(S({...base,quantize:[1,0],layers:[{track:0,notes:[{...nt(1,.5,60),raw:NaN}]}]}),null,'a bad raw is refused');
}
{
  // While playing the sounding notes follow the grid at once; a pass recorded into a quantized track is snapped too.
  const r=rig(),{l}=r;l.load({version:2,length:4,layers:[{track:0,notes:[nt(.2,1,60)]}]});l.play();assert(!r.on.has(60),'not sounding yet at beat 0');
  l.quantize(0,1);assert(r.on.has(60),'quantized onto the downbeat, it sounds now');
  r.go(.75);l.record();l.capture(true,64,.5);r.go(.1);l.capture(false,64);l.finish();
  const pass=l.notes().find(n=>n.midi===64);assert.equal(pass.beat,2,'the new pass snaps to the track grid');near(pass.raw,1.5,'and keeps its played beat');
  l.clear();assert.equal(l.quantized(0),0,'clear resets the grids');
}
console.log('PASS looper quantize: 1/4 1/8 1/16 snap from raw, end wrap/clamp, off restores, resync while playing, new passes snapped, persisted');
// regions(): one block per layer (an older song's parts open as whole bars around their notes, D5), each with its
// key, cached; the pass being recorded adds a live one up to the playhead.
{
  const r=rig(),{l}=r;
  l.load({version:2,length:8,layers:[{track:0,notes:[nt(1.2,.5,60),nt(2,1,62)]},{track:1,notes:[nt(5.5,3,64)]}]});
  const rg=l.regions();assert.deepEqual(plain(rg),[{track:0,layer:0,start:0,end:4,moveLimits:[0,4092],reach:4,bar:4,repeatLimit:256,group:null,take:null,takeCount:1,active:true,key:1},{track:1,layer:1,start:4,end:8,moveLimits:[-4,4088],reach:8.5,bar:4,repeatLimit:256,group:null,take:null,takeCount:1,active:true,key:2}],'whole bars, clamped to the length');
  assert.equal(l.regions(),rg,'same array while nothing changes');
  l.arm(1);l.play();r.go(2.5);l.record();r.go(.5);let live=l.regions().at(-1);
  assert.equal(l.regions().length,3);assert.equal(live.live,true);assert.equal(live.track,1);assert.equal(live.layer,2);assert.equal(live.start,4,'from the bar the pass began in');near(live.end,6,'to the playhead');
  r.go(1.5);live=l.regions().at(-1);assert.equal(live.start,0,'after a wrap the next pass starts at the loop start');near(live.end,1,'and runs to the playhead');
  l.finish();assert(!l.regions().some(x=>x.live),'no live region after the pass');l.stop();
  const f=rig().l;f.record();assert.deepEqual(plain(f.regions()),[{track:0,layer:0,start:0,end:0,moveLimits:[0,0],reach:0,bar:4,repeatLimit:0,group:null,take:1,takeCount:1,active:true,live:true,key:0}],'the first take waits at 0');
  f.capture(true,60,.5);f.capture(false,60);
}
{
  const r=rig(),{l}=r;l.record();l.capture(true,60,.5);r.go(.6);near(l.regions()[0].end,1.2,'the first take grows from 0');l.capture(false,60);l.finish();
  // D1: the part ends on the beat after its last note (released at 1.2), not at the bar the song rounds to.
  assert.deepEqual(plain(l.regions()),[{track:0,layer:0,start:0,end:2,moveLimits:[0,4094],reach:2,bar:4,repeatLimit:256,group:null,take:null,takeCount:1,active:true,key:1}]);assert.equal(l.length,4);l.clear();
}
console.log('PASS looper regions: a stored span per layer, cached, live pass from its bar to the playhead, from the loop start after a wrap');
// setLength: whole bars, 1 bar to LIMITS.beats; notes past the end are kept, silent, and come back when it grows.
{
  const r=rig(),{l}=r;l.load({version:2,length:8,layers:[{track:0,notes:[nt(1,.5,60),nt(6,.5,62)]}]});r.changes=0;
  l.setLength(4.4);assert.equal(l.length,4,'rounds to whole bars');assert.equal(r.changes,1);assert.equal(l.notes().length,2,'notes past the end are kept');
  l.play();r.go(4.2);assert(r.log.includes(60)&&!r.log.includes(62),'notes past the end are not played');
  const snap=plain(l.snapshot());assert.equal(snap.length,4);assert.equal(snap.layers[0].notes.length,2);assert(NoteLooper.sanitize(snap),'a shortened loop still saves');
  // The part keeps its span past the shorter end (every part stores one), as an authored part always did.
  assert.deepEqual(plain(l.regions()[0]),{track:0,layer:0,start:0,end:8,moveLimits:[0,4088],reach:8,bar:4,repeatLimit:256,group:null,take:null,takeCount:1,active:true,key:1});
  l.setLength(8);r.log.length=0;r.go(4.2);assert(r.log.includes(62),'lengthening brings them back');
  l.locate(6.2);assert(r.on.has(62));l.setLength(4);assert(!r.on.has(62),'shrinking past the playhead releases');assert(l.position<4);
  l.setLength(0);assert.equal(l.length,4,'at least one bar');l.setLength(1e9);assert.equal(l.length,NoteLooper.LIMITS.beats,'at most the limit');
  const {l:e}=rig();e.setLength(8);assert.equal(e.length,8,'the end grip can set the length before the first note');
}
console.log('PASS looper setLength: whole bars, bounds, past-the-end notes silent but kept and saved, growing restores them');
// Linear tape with loop off: stop() mid-pass commits the extension; turning loop off mid-run folds into this pass.
{
  const r=rig({loop:false}),{l}=r;l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,.5,60)]}]});
  l.play();r.go(1.5);l.record();r.go(1.5);near(l.position,6,'runs on past the end');assert(!r.log.slice(1).includes(60),'nothing past the end is played');
  near(l.regions().at(-1).end,6,'the live region runs past the end');l.capture(true,67,.5);r.go(.2);l.stop();
  assert.equal(l.length,8,'stop commits the extension in whole bars');near(l.notes().find(n=>n.midi===67).beat,6,'at its beat');near(l.position,6.4,'paused where it stood');
  l.locate(5.8);l.play();assert.equal(l.state,'playing');r.go(.2);assert(r.log.includes(67),'the new note plays in the extended length');r.go(1);assert.equal(l.state,'paused','and stops at the new end');
  const q=rig(),{l:k}=q;k.load({version:2,length:4,layers:[{track:0,notes:[nt(0,.5,60)]}]});k.play();q.go(5.3);
  k.setLoop(false);assert.equal(k.state,'playing','loop off after many passes plays on in this one');near(k.position,2.6,'same place');q.go(.8);assert.equal(k.state,'paused','to the end');
}
console.log('PASS looper linear tape: overdub past the end extends on stop/finish, loop off mid-run folds into this pass');
// locate: paused, play() starts there; running, the sounding notes follow at once; clear and load start from 0.
{
  const r=rig(),{l}=r;l.locate(2);assert.equal(l.position,0,'nothing to locate in an empty looper');
  l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,1,60),nt(2,1,62)]}]});assert.equal(l.position,0,'load stands at 0');
  l.locate(2.5);assert.equal(l.position,2.5,'paused: the position moves');assert.equal(r.on.size,0,'and nothing sounds');
  l.play();assert(r.on.has(62)&&!r.on.has(60),'play starts at the located beat');near(l.position,2.5,'there');
  l.locate(.25);assert(r.on.has(60)&&!r.on.has(62),'running: the notes follow at once');near(l.position,.25,'moved');
  r.go(.5);near(l.position,1.25,'and plays on from there');l.stop();const at=l.position;l.play();near(l.position,at,'play resumes where it stopped');
  l.locate(9);assert.equal(l.position,0,'at or past the end: 0');l.locate(-3);assert.equal(l.position,0);
  l.record();l.capture(true,72,.5);r.go(.2);l.locate(3);assert(!l.notes().some(n=>n.open),'locating mid-overdub closes held notes');
  const held=l.notes().find(n=>n.midi===72);near(held.beat,0,'where they began');near(held.duration,.4,'when it moved');l.capture(false,72);l.finish();
  l.stop();l.clear();l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]});l.play();assert(r.on.has(60),'after clear and load play starts at 0');l.clear();
}
console.log('PASS looper locate: paused and running, clamp, resume after stop, mid-overdub, 0 after clear/load');
// Note ids: every committed note has one, unique in the looper, saved and loaded; sanitize fills in missing ones.
{
  const r=rig(),{l}=r;l.record();l.capture(true,60,.5);r.go(.2);l.capture(false,60);l.capture(true,62,.5);r.go(.2);l.capture(false,62);l.finish();
  l.record();l.capture(true,64,.5);r.go(.1);l.capture(false,64);l.capture(true,65,.5);assert(l.notes().filter(n=>n.draft||n.open).every(n=>n.id===undefined),'a pass under way has no ids yet');
  r.go(.1);l.capture(false,65);l.finish();
  const ids=plain(l.notes().map(n=>n.id));assert.deepEqual(ids,[1,2,3,4],'committed notes get ids');assert.deepEqual(plain(l.snapshot().layers.flatMap(x=>x.notes.map(n=>n.id))),ids,'and save them');
  const {l:b}=rig();b.load(l.snapshot());assert.deepEqual(plain(b.notes().map(n=>n.id)),ids,'loaded with their ids');assert.equal(b.addNote(0,{beat:1,midi:70}),5,'new ids go above them');
  const S=NoteLooper.sanitize,n0=nt(0,1,60);
  assert.deepEqual(plain(S({version:2,length:4,layers:[{track:0,notes:[{...n0,id:7},{...n0,id:7},{...n0,id:'x'},n0]}]}).layers[0].notes.map(n=>n.id)),[7,8,9,10],'repeated, bad and missing ids are filled in above the others');
  l.stop();l.clear();
}
console.log('PASS looper note ids: committed only, saved, loaded, filled in by sanitize');
// editNote / deleteNote / addNote: clamped, quantize-aware, nothing left hanging, saved.
{
  const r=rig(),{l}=r,get=id=>l.notes().find(n=>n.id===id);
  l.load({version:2,length:4,layers:[{track:0,notes:[{...nt(0,2,60),id:1},{...nt(2,1,62),id:2}]}]});l.play();assert(r.on.has(60));r.changes=0;
  assert(l.editNote(1,{midi:64}));assert(!r.on.has(60)&&r.on.has(64),'a new pitch swaps the sounding note at once');assert.equal(r.changes,1);
  l.editNote(1,{beat:1});assert(!r.on.has(64),'moved off the playhead, it stops');assert.equal(get(1).beat,1);assert.equal(get(1).raw,undefined);
  assert.equal(l.editNote(99,{midi:1}),false);assert.equal(l.editNote(2,{}),false,'nothing to change');assert.equal(l.editNote(2,{midi:'x'}),false);
  l.editNote(2,{midi:300,duration:0,beat:-5});assert.deepEqual(plain([get(2).midi,get(2).duration,get(2).beat]),[127,.02,0],'clamped');
  l.editNote(2,{beat:1e9});assert(get(2).beat<NoteLooper.LIMITS.beats);
  l.quantize(0,1);l.editNote(2,{beat:2.3});assert.equal(get(2).beat,2,'on a quantized track the edit snaps');assert.equal(get(2).raw,2.3,'raw is the edited beat');
  l.quantize(0,.5);assert.equal(get(2).beat,2.5,'re-quantize snaps from the edit');l.quantize(0,0);assert.equal(get(2).beat,2.3,'off goes back to the edit');
  assert.equal(plain(l.snapshot()).layers[0].notes[0].midi,64,'edits are saved');
  l.locate(1.1);assert(r.on.has(64));assert(l.deleteNote(1));assert(!r.on.has(64),'deleting a sounding note releases it');assert.equal(l.deleteNote(1),false);
  assert(l.deleteNote(2));assert.equal(l.state,'empty','the last note empties the looper');assert.equal(r.tk,null);assert.equal(r.on.size,0);
  const id=l.addNote(1,{beat:5,midi:67,duration:.5,velocity:2});assert.equal(l.length,8,'an empty looper gets whole bars around the note');assert.equal(l.state,'paused');
  assert.deepEqual(plain(l.notes().map(n=>[n.id,n.track,n.layer,n.beat,n.velocity])),[[id,1,0,5,1]]);
  l.addNote(1,{beat:1,midi:69});assert.equal(l.layerCount,1,'a track with notes takes them into its newest layer');l.addNote(0,{beat:2,midi:48});assert.equal(l.layerCount,2,'a new track gets a layer');
  assert.equal(l.addNote(2,{beat:1,midi:60}),null);assert.equal(l.addNote(0,{midi:60}),null);
  l.quantize(1,1);const q=l.addNote(1,{beat:2.6,midi:71});assert.equal(get(q).beat,3);assert.equal(get(q).raw,2.6,'a note added to a quantized track snaps');
  l.locate(2.95);l.play();const p=l.addNote(0,{beat:2.9,midi:50,duration:1});assert(r.on.has(50),'a note added under the playhead sounds');l.deleteNote(p);assert(!r.on.has(50));l.clear();
  const {l:e}=rig();e.record();assert.equal(e.addNote(0,{beat:0,midi:60}),null,'not during the first take');e.stop();
}
console.log('PASS looper note edits: edit/delete/add clamp, snap on quantized tracks, resync without hung notes, empty and new loops');
// History: passes, edits, deletes, adds, quantize, clearTrack and setLength undo and redo; mutes and solos stay out.
{
  const r=rig(),{l}=r,snaps=[],keep=()=>snaps.push(plain(l.snapshot()));
  assert.equal(l.canUndo,false);assert.equal(l.canRedo,false);
  l.record();l.capture(true,60,.5);r.go(.3);l.capture(false,60);l.finish();keep();
  l.arm(1);l.record();l.capture(true,64,.5);r.go(.2);l.capture(false,64);l.finish();keep();
  l.quantize(1,.5);keep();l.editNote(2,{midi:65,duration:1.5});keep();l.addNote(0,{beat:3,midi:55});keep();l.deleteNote(1);keep();
  l.setLength(8);keep();l.clearTrack(1);keep();
  const muted=l.muted(0);l.mute(0,true);l.solo(1,true);assert(l.canUndo&&!l.canRedo);
  for(let i=snaps.length-1;i>0;i--){l.undo();assert.deepEqual({...plain(l.snapshot()),muted:undefined,soloed:undefined},{...snaps[i-1],muted:undefined,soloed:undefined},'undo step '+i);}
  assert(l.muted(0)!==muted&&l.soloed(1),'undo leaves mutes and solos alone');l.mute(0,false);l.solo(1,false);
  assert.equal(l.state,'playing','undo keeps playing');l.undo();assert.equal(l.state,'empty','undoing the first take empties');assert.equal(r.on.size,0);assert(!l.canUndo&&l.canRedo);
  for(let i=0;i<snaps.length;i++){l.redo();assert.deepEqual(plain(l.snapshot()),snaps[i],'redo step '+i);}
  assert.equal(l.canRedo,false);assert.equal(l.state,'paused','redo out of empty arrives paused');
  l.undo();l.undo();assert(l.canRedo);l.addNote(0,{beat:1,midi:72});assert.equal(l.canRedo,false,'a new change drops the redo steps');
  l.play();l.record();assert(l.canUndo);assert.equal(l.canRedo,false,'no redo while recording');l.undo();assert.equal(l.state,'playing','undo still drops a pass under way');
  // Undo while sounding swaps notes without hanging any.
  l.clear();l.load({version:2,length:4,layers:[{track:0,notes:[{...nt(0,4,60),id:1}]}]});l.play();l.editNote(1,{midi:61});assert(r.on.has(61));
  l.undo();assert(r.on.has(60)&&!r.on.has(61),'undo resyncs');l.redo();assert(r.on.has(61)&&!r.on.has(60),'redo resyncs');
  // Capped at 100 steps; load drops the history, clear is a step in it.
  for(let i=1;i<=105;i++)l.editNote(1,{beat:i/1000});for(let i=0;i<100;i++)l.undo();assert.equal(l.notes()[0].beat,.005,'only the last 100 steps undo');
  l.load(l.snapshot());assert(!l.canUndo&&!l.canRedo);l.undo();assert.equal(l.layerCount,1,'a song just opened has nothing to undo');assert(!l.canRedo);
  l.clear();assert.equal(l.state,'empty');assert(l.canUndo);l.undo();assert.equal(l.layerCount,1,'the cleared song is back');l.redo();assert.equal(l.state,'empty');
}
console.log('PASS looper history: undo/redo across passes, edits, deletes, adds, quantize, clearTrack, setLength; mutes/solos excluded; cap; resync');
// Solo: while any track is soloed the others are silent; separate from mute; saved.
{
  const r=rig(),{l}=r;l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,4,60)]},{track:1,notes:[nt(0,4,64)]}]});l.play();r.changes=0;
  l.solo(1);assert(l.soloed(1)&&!r.on.has(60)&&r.on.has(64),'solo silences the other track');assert.deepEqual(plain(l.trackInfo().map(t=>t.soloed)),[false,true]);assert.deepEqual(plain(r.st.tracks[1].soloed),true);
  l.solo(0);assert(r.on.has(60)&&r.on.has(64),'two soloed tracks both play');l.solo(1,false);assert(r.on.has(60)&&!r.on.has(64));
  l.mute(0,true);assert(!r.on.has(60),'mute still wins');assert(l.soloed(0));l.mute(0,false);l.solo(0,false);assert(r.on.has(60)&&r.on.has(64),'no solos: all play');
  l.solo(2);l.solo(0,false);assert.equal(r.changes,6,'no-ops and bad tracks change nothing');
  l.solo(1);const snap=plain(l.snapshot());assert.deepEqual(snap.soloed,[false,true],'solos are saved');
  const {l:b}=rig();b.load(snap);assert(b.soloed(1)&&!b.soloed(0));
  const S=NoteLooper.sanitize,base={version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]};
  assert.deepEqual(plain(S(base).soloed),[false,false],'missing solos mean none');assert.equal(S({...base,soloed:'x'}),null);
  l.clear();assert(!l.soloed(1),'clear drops solos');
}
console.log('PASS looper solo: silences the others, separate from mute, resyncs, saved and sanitized');
// batch / editNotes: many note changes are one history step with one replay, publish and onChange.
{
  let publishes=0;const r=rig({onState:()=>publishes++}),{l}=r;
  l.load({version:2,length:4,layers:[{track:0,notes:[{...nt(0,4,60),id:1},{...nt(0,4,62),id:2},{...nt(2,1,64),id:3}]}]});l.play();
  const before=plain(l.snapshot());r.changes=0;publishes=0;
  const out=l.batch(()=>{l.editNote(1,{midi:61});assert.equal(r.changes,0,'nothing is told until the end');assert(r.on.has(60),'or replayed');
    assert.equal(l.notes().find(n=>n.id===1).midi,61,'notes() sees the change inside');l.deleteNote(2);l.batch(()=>l.addNote(0,{beat:0,midi:67,duration:2}));return 'done';});
  assert.equal(out,'done');assert.equal(r.changes,1,'one onChange');assert.equal(publishes,1,'one publish');assert(r.on.has(61)&&r.on.has(67)&&!r.on.has(60)&&!r.on.has(62),'one resync at the end, nothing hung');
  const after=plain(l.snapshot());l.undo();assert.deepEqual(plain(l.snapshot()),before,'one undo takes the whole batch back');assert(r.on.has(60)&&r.on.has(62)&&!r.on.has(61)&&!r.on.has(67));
  l.redo();assert.deepEqual(plain(l.snapshot()),after,'and one redo brings it back');
  r.changes=0;l.batch(()=>{});assert.equal(r.changes,0);l.undo();assert.deepEqual(plain(l.snapshot()),before,'an empty batch adds no step');l.redo();
  // Emptying and refilling inside one batch; a throw still closes the step.
  l.batch(()=>{for(const n of [...l.notes()])l.deleteNote(n.id);assert.equal(l.state,'empty');l.addNote(1,{beat:1,midi:70});});
  assert.equal(l.layerCount,1);assert.equal(r.on.size,0);l.undo();assert.deepEqual(plain(l.snapshot()),after);
  assert.throws(()=>l.batch(()=>{l.editNote(1,{beat:1});throw new Error('x');}));assert.equal(l.notes().find(n=>n.id===1).beat,1,'kept');l.undo();assert.equal(l.notes().find(n=>n.id===1).beat,0);
  // editNotes
  r.changes=0;assert.equal(l.editNotes([{id:1,beat:2},{id:3,midi:66,duration:.5},{id:99,midi:1},null,{id:3}]),2,'counts the notes changed');assert.equal(r.changes,1);
  assert.deepEqual(plain(l.notes().filter(n=>n.id!==2&&n.id!==67).map(n=>[n.id,n.beat,n.midi])).filter(x=>x[0]===1||x[0]===3),[[1,2,61],[3,2,66]]);
  l.undo();assert.equal(l.notes().find(n=>n.id===1).beat,0);assert.equal(l.notes().find(n=>n.id===3).midi,64,'one undo for the lot');
  assert.equal(l.editNotes([]),0);l.clear();
}
console.log('PASS looper batch: one step, one resync/publish/onChange, nested, empty, throw; editNotes');
// Robustness: setLoop publishes; the loop turned on mid linear overdub keeps the tape pass; the history is bounded;
// undoing a first take keeps the history; deleting every note mid overdub keeps the pass running; notes(false)/pass().
{
  const r=rig(),{l}=r;let publishes=0;const s=rig({onState:x=>{publishes++;s.st=x;}});
  // setLoop publishes, with the loop in the state.
  s.l.setLoop(false);assert.equal(publishes,1,'setLoop publishes');assert.equal(s.st.loop,false);s.l.setLoop(false);assert.equal(publishes,1,'a no-op does not');
  s.l.setLoop(true);assert.equal(s.st.loop,true);
  // Loop on during a linear overdub: the tape pass is kept (the length grows to whole bars) and the overdub goes on, looping.
  l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]});l.setLoop(false);l.play();r.go(1);l.record();r.go(1.5);
  assert.equal(l.state,'overdubbing');near(l.position,5,'linear past the end');l.capture(true,64,.6);r.go(.1);l.capture(false,64);
  l.setLoop(true);assert.equal(l.loop,true);assert.equal(l.layerCount,2,'the tape pass is kept');assert.equal(l.length,8,'and the length grows to whole bars');
  assert.equal(l.state,'overdubbing','the overdub goes on');assert(l.notes(false).some(n=>n.midi===64&&Math.abs(n.beat-5)<.05),'the note keeps its beat');
  l.capture(true,65,.6);r.go(.1);l.capture(false,65);l.finish();assert.equal(l.layerCount,3);l.stop();l.clear();
  // notes(false) is the committed array (same identity); pass() is the pass alone.
  l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]});const committed=l.notes(false);assert.equal(l.pass().length,0);
  l.play();l.record();l.capture(true,62,.6);r.go(.1);assert.equal(l.notes(false),committed,'notes(false) keeps its identity while a pass records');
  assert.deepEqual(plain(l.pass()).map(n=>[n.midi,!!n.open]),[[62,true]],'pass(): the held input');assert.equal(l.notes().length,2,'notes() adds the pass');
  l.capture(false,62);assert.deepEqual(plain(l.pass()).map(n=>[n.midi,!!n.draft]),[[62,true]],'pass(): the draft');
  // Deleting every committed note mid overdub keeps the loop and the pass; the pass kept, its notes are the loop.
  r.changes=0;assert(l.deleteNote(committed[0].id));assert.equal(l.state,'overdubbing','the pass runs on');assert.equal(l.layerCount,0);assert.equal(l.length,4);
  assert(!r.on.has(60),'the deleted note is not played');r.go(.5);assert.equal(l.state,'overdubbing');
  l.finish();assert.equal(l.layerCount,1,'the pass is kept');assert.equal(l.state,'playing');assert.deepEqual(plain(l.notes()).map(n=>n.midi),[62]);
  // ... and when that pass keeps nothing, the loop empties (stop and finish alike), the history kept.
  l.record();for(const n of [...l.notes()])l.deleteNote(n.id);assert.equal(l.state,'overdubbing');l.stop();assert.equal(l.state,'empty');assert.equal(l.length,0);assert.equal(r.on.size,0);
  assert(l.canUndo);l.undo();assert.equal(l.layerCount,1,'undo brings the deleted note back');
  l.play();l.record();l.batch(()=>{for(const n of [...l.notes(false)])l.deleteNote(n.id);});assert.equal(l.state,'overdubbing','a batch emptying the loop mid overdub');
  assert.equal(r.on.size,0,'and nothing it deleted keeps sounding');r.go(1);assert.equal(r.on.size,0);l.undo();assert.equal(l.state,'empty','undoing that overdub empties');
  // Undoing a first take keeps the history from before it.
  l.undo();assert.equal(l.layerCount,1);l.stop();for(const n of [...l.notes()])l.deleteNote(n.id);assert.equal(l.state,'empty');
  l.record();l.capture(true,70,.5);r.go(.1);l.undo();assert.equal(l.state,'empty','undo drops the take');assert(l.canUndo,'the history stays');l.undo();assert.equal(l.layerCount,1,'and still steps back');
  l.clear();
}
{
  // The history keeps at most HISTORY.steps steps and HISTORY.notes notes across them, oldest first; the newest stays.
  const {HISTORY}=NoteLooper,r=rig(),{l}=r,big=Math.ceil(HISTORY.notes/8);
  l.load({version:2,length:16,layers:[{track:0,notes:Array.from({length:big},(_,i)=>nt((i%1600)/100,.01,40+i%40))}]});
  for(let i=0;i<20;i++)l.addNote(1,{beat:i%16,midi:60,duration:.5});
  let steps=0;while(l.canUndo&&steps<200){l.undo();steps++;}
  assert(steps<20&&steps>=6,'a big loop keeps fewer steps: '+steps);
  const s=rig();s.l.load({version:2,length:16,layers:[{track:0,notes:[nt(0,1,60)]}]});
  for(let i=0;i<150;i++)s.l.addNote(1,{beat:i%16,midi:61+i%20,duration:.25});
  for(let i=0;i<HISTORY.steps;i++)s.l.undo();assert.equal(s.l.notes().length,1+150-HISTORY.steps,'a small loop keeps HISTORY.steps steps');
  s.l.redo();assert.equal(s.l.notes().length,2+150-HISTORY.steps,'and redoes them');
}
console.log('PASS looper robustness: setLoop publishes, loop on mid tape keeps the pass, notes(false)/pass(), emptied overdub, take undo keeps history, bounded history');
// Cycle recording: each wrap of a looping overdub keeps a take; the newest plays; chooseTake; one undo for all.
{
  const r=rig(),{l}=r,cycle=2; // a 4-beat loop is 2 s at 120 bpm
  l.load({version:2,length:4,layers:[{track:0,notes:[{...nt(0,.5,48),id:1}]}]});l.arm(1);l.play();l.record();
  const hit=(m,at)=>{r.go(at);l.capture(true,m,.6);r.go(.2);l.capture(false,m);};
  hit(60,.25);r.go(cycle-.45);                                   // pass 1 → take 1 at the wrap
  const g=l.takes(1)[0].group;assert(g>0);assert.deepEqual(plain(l.takes(1)[0].takes),[{take:1,layer:1,notes:1,active:false}],'kept as a take, silent while the group records');
  assert(!l.notes(false).some(n=>n.midi===60),'not drawn as active');assert.equal(l.notes({all:true}).find(n=>n.midi===60).take,1);
  r.log.length=0;hit(62,.25);r.go(cycle-.45);
  r.go(cycle);                                                   // pass 3: no notes, not kept
  assert(!r.log.includes(60)&&!r.log.includes(62),'earlier takes stay silent while recording');assert(r.log.includes(48),'the rest of the loop plays');
  hit(64,.25);const live=l.regions().at(-1);assert.deepEqual(plain([live.group,live.take,live.takeCount,live.live]),[g,3,3,true],'the live pass is the next take');
  l.finish();assert.equal(l.state,'playing');
  assert.deepEqual(plain(l.takes(1)),[{group:g,takes:[{take:1,layer:1,notes:1,active:false},{take:2,layer:2,notes:1,active:false},{take:3,layer:3,notes:1,active:true}]}],'the newest take is active');
  assert.deepEqual(plain(l.takes(0)),[]);
  assert.deepEqual(plain(l.notes(false).map(n=>n.midi)),[48,64],'only active takes are drawn');const act=l.notes(false),all=l.notes({all:true});
  assert.equal(l.notes(false),act);assert.equal(l.notes({all:true}),all,'each mode keeps its array');assert.notEqual(act,all);assert.equal(all.length,4);
  assert.deepEqual(plain(all.filter(n=>n.group).map(n=>[n.midi,n.take,n.active])),[[60,1,false],[62,2,false],[64,3,true]]);
  assert.deepEqual(plain(l.regions().slice(1).map(x=>[x.group,x.take,x.takeCount,x.active])),[[g,1,3,false],[g,2,3,false],[g,3,3,true]]);
  assert.deepEqual(plain([l.regions()[0].group,l.regions()[0].takeCount,l.regions()[0].active]),[null,1,true]);
  r.log.length=0;r.go(cycle+.1);assert(r.log.includes(64)&&!r.log.includes(60)&&!r.log.includes(62),'only the active take plays');
  // chooseTake: a history step, resyncs at once.
  l.locate(.6);assert(!r.on.has(60));assert(l.chooseTake(g,1));assert(r.on.has(60),'the chosen take sounds now');
  assert.deepEqual(plain(l.notes(false).map(n=>n.midi)),[48,60]);
  assert.equal(l.chooseTake(g,1),false,'already active');assert.equal(l.chooseTake(g,9),false);assert.equal(l.chooseTake(999,1),false);
  l.undo();assert.equal(l.takes(1)[0].takes[2].active,true,'undo puts the choice back');assert(!r.on.has(60));l.redo();assert.equal(l.takes(1)[0].takes[0].active,true);
  // Saved and loaded with their groups.
  const snap=plain(l.snapshot());assert.deepEqual(snap.layers.slice(1).map(x=>[x.group,x.take,x.active]),[[g,1,true],[g,2,false],[g,3,false]]);
  const {l:b}=rig();b.load(snap);assert.deepEqual(plain(b.takes(1)),plain(l.takes(1)),'takes round-trip');
  // One undo takes the whole recording back.
  l.undo();l.undo();assert.equal(l.layerCount,1,'undo removes the whole group');assert.deepEqual(plain(l.takes(1)),[]);l.redo();assert.equal(l.takes(1)[0].takes.length,3);
  l.stop();
}
{
  // A recording that keeps one pass is a plain layer; undo mid-recording ends it and takes its takes back, redo returns them.
  const r=rig(),{l}=r;l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,.5,48)]}]});l.play();
  l.record();l.capture(true,60,.5);r.go(.2);l.capture(false,60);r.go(2);r.go(2);l.finish();
  assert.equal(l.layerCount,2);assert.deepEqual(plain(l.takes(0)),[],'one take kept: a plain layer');assert(!('group' in plain(l.snapshot()).layers[1]));
  l.record();l.capture(true,62,.5);r.go(.2);l.capture(false,62);r.go(2);l.capture(true,64,.5);r.go(.2);l.capture(false,64);r.go(2);l.capture(true,65,.5);
  l.undo();assert.equal(l.state,'playing');assert.equal(l.layerCount,2);assert.deepEqual(plain(l.takes(0)),[]);
  l.redo();assert.deepEqual(plain(l.takes(0)[0].takes.map(t=>[t.take,t.active])),[[1,false],[2,false],[3,true]],'the takes are back, the one under way too');
  const g=l.takes(0)[0].group;l.record();l.capture(true,67,.5);r.go(.2);l.capture(false,67);r.go(2);l.capture(true,69,.5);r.go(.2);l.capture(false,69);l.finish();
  assert(l.takes(0)[1].group>g,'a new recording is a new group');
  // Loop off: no takes (a linear overdub).
  l.setLoop(false);l.stop();l.locate(0);l.play();l.record();l.capture(true,71,.5);r.go(.2);l.capture(false,71);r.go(2.5);l.finish();assert.equal(l.takes(0).length,2);
  l.clear();
  const S=NoteLooper.sanitize,L=(group,take,active)=>({track:0,group,take,active,notes:[nt(0,1,60)]});
  assert.deepEqual(plain(S({version:2,length:4,layers:[L(3,1,false),L(3,2,false)]}).layers.map(x=>x.active)),[false,true],'no active take: the newest');
  assert.deepEqual(plain(S({version:2,length:4,layers:[L(3,1,true),L(3,2,true)]}).layers.map(x=>x.active)),[false,true],'two active: the last');
  assert.deepEqual(plain(S({version:2,length:4,layers:[L(3,1,true),L(-1,2,true),L(4,1,false)]}).layers.map(x=>x.group)),[null,null,null],'a bad group or a lone take is a plain layer');
}
console.log('PASS looper takes: a take per wrap, silent while recording, newest active, chooseTake, notes({all}), regions, one undo, saved, sanitized');
// Host callbacks carry the track; held notes are per track and pitch, so the same pitch on two tracks never cuts off.
{
  const calls=[],on=new Set(),r=rig({noteOn(m,v,at,t){calls.push(['on',m,t]);assert(!on.has(t+':'+m),'double note-on');on.add(t+':'+m);},noteOff(m,at,t){calls.push(['off',m,t]);on.delete(t+':'+m);}});
  const {l}=r;l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,4,60)]},{track:1,notes:[nt(0,1,60),nt(2,1,60)]}]});l.play();
  assert.deepEqual(plain(calls),[['on',60,0],['on',60,1]],'both tracks sound the same pitch');calls.length=0;
  r.go(.55);assert.deepEqual(plain(calls),[['off',60,1]],'track 1 ends its note; track 0 keeps its own');assert(on.has('0:60'));calls.length=0;
  r.go(.5);assert.deepEqual(plain(calls),[['on',60,1]]);calls.length=0;l.mute(0,true);assert.deepEqual(plain(calls),[['off',60,0]],'muting one track releases only it');
  calls.length=0;l.stop();assert.deepEqual(plain(calls),[['off',60,1]]);assert.equal(on.size,0);l.clear();
}
console.log('PASS looper host callbacks: noteOn/noteOff carry the track; one pitch on two tracks is held per track');
// Per-track instrument ids: saved with the loop, published, not undone.
{
  let pubs=0;const r=rig({onState:()=>pubs++}),{l}=r;assert.equal(l.instrument(0),null,'null: the global instrument');
  l.setInstrument(1,'rhodes');assert.equal(l.instrument(1),'rhodes');assert(pubs>0);assert.equal(r.changes,0,'nothing to save while empty');
  l.load({version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]});assert.equal(l.instrument(1),null,'a loaded loop brings its own');
  r.changes=0;pubs=0;l.setInstrument(0,'pad');assert.equal(r.changes,1);assert.equal(pubs,1);l.setInstrument(0,'pad');assert.equal(r.changes,1,'no change, no save');
  l.setInstrument(1,'');assert.equal(l.instrument(1),null);l.setInstrument(2,'x');l.setInstrument(1,42);assert.equal(l.instrument(1),null);
  l.addNote(0,{beat:1,midi:62});l.setInstrument(1,'bass');l.undo();assert.equal(l.instrument(1),'bass','undo leaves instruments alone');
  const snap=plain(l.snapshot());assert.deepEqual(snap.instruments,['pad','bass']);const {l:b}=rig();b.load(snap);assert.equal(b.instrument(0),'pad');
  l.clear();assert.equal(l.instrument(0),'pad','clear keeps the track instruments');
  const S=NoteLooper.sanitize,base={version:2,length:4,layers:[{track:0,notes:[nt(0,1,60)]}]};
  assert.deepEqual(plain(S(base).instruments),[null,null]);assert.deepEqual(plain(S({...base,instruments:[5,'x']}).instruments),[null,'x']);assert.equal(S({...base,instruments:'x'}),null);
}
console.log('PASS looper instruments: per-track ids, published, saved only with a loop, not undone, sanitized');
// Regions as objects: move, delete, duplicate, split, loop, copy/paste, deleteNotes; one undo step each; the song grows.
{
  const r=rig(),{l}=r,at=i=>plain(l.notes({all:true}).filter(n=>n.layer===i).map(n=>n.beat)),base=()=>l.load({version:2,length:8,layers:[
    {track:0,notes:[{...nt(1,.5,60),id:1},{...nt(2.5,1,62),id:2}]},{track:1,notes:[{...nt(4,1,64),id:3}]}]});
  const undoable=(name,fn)=>{const before=plain(l.snapshot());fn();assert.notDeepEqual(plain(l.snapshot()),before,name+' changes');l.undo();assert.deepEqual(plain(l.snapshot()),before,name+' is one undo step');l.redo();};
  base();r.changes=0;
  undoable('move',()=>assert.equal(l.regionMove(0,{dBeat:4}),true));assert.deepEqual(at(0),[5,6.5]);assert.equal(r.changes,3);
  l.regionMove(0,{dBeat:-20});assert.deepEqual(at(0),[1,2.5],'clamp the whole part at 0, preserving its opening rest');assert.deepEqual(plain([l.regions()[0].start,l.regions()[0].end]),[0,4]);
  assert.equal(l.regionMove(0,{dBeat:0}),false,'no move');assert.equal(l.regionMove(9,{dBeat:1}),false);
  l.regionMove(0,{dBeat:9,track:1});assert.deepEqual(at(0),[10,11.5]);assert.equal(l.regions()[0].track,1,'across tracks');assert.deepEqual(plain([l.regions()[0].start,l.regions()[0].end]),[9,13]);assert.equal(l.length,16,'the song covers the full part including its trailing rest');
  base();l.quantize(1,1);l.regionMove(0,{dBeat:.3,track:1});assert.deepEqual(at(0),[1,3],'onto a quantized track: snapped');
  l.regionMove(0,{track:0});assert.deepEqual(at(0),[1,3],'onto an unquantized one: as it sounds');assert(l.notes().every(n=>n.raw===undefined||n.track===1));
  base();undoable('duplicate',()=>assert.equal(l.regionDuplicate(0),2));assert.deepEqual(at(2),[5,6.5],'right after the region');
  assert(new Set(l.notes().map(n=>n.id)).size===l.notes().length,'copies get new ids');
  l.regionDuplicate(0,{to:9.1,track:1});assert.deepEqual(at(3),[10.1,11.6],'exactly where asked (no bar rounding), on another track');assert.equal(l.regions()[3].track,1);assert.equal(l.length,16);
  base();undoable('split',()=>assert.equal(l.regionSplit(0,2),true));assert.deepEqual([at(0),at(1),at(2)],[[1],[2.5],[4]],'the right part right after');
  assert.equal(l.regionSplit(0,.5),false,'nothing on the left');assert.equal(l.regionSplit(0,9),false,'nothing on the right');
  base();l.editNote(1,{duration:3});l.regionSplit(0,2);assert.deepEqual(at(0),[1],'a note crossing the split stays whole on the left');
  // A live loop: the part repeats to its loop end and every repeat plays it as it is; no note is copied.
  base();undoable('loop',()=>assert.equal(l.regionLoop(0,3),true));assert.deepEqual(at(0),[1,2.5],'the part keeps its own notes');assert.equal(l.regions()[0].loopEnd,16);assert.equal(l.length,16);
  assert.equal(l.regionLoop(0,3),false,'already looping there');assert.equal(l.regionLoop(0,0),true,'0 ends the loop');assert.equal(l.regions()[0].loopEnd,undefined);
  l.undo();assert.equal(l.regions()[0].loopEnd,16);l.undo();assert.equal(l.length,8,'undo brings the length back');
  base();undoable('delete',()=>assert.equal(l.regionDelete(1),true));assert.equal(l.layerCount,1);l.regionDelete(0);assert.equal(l.state,'empty');l.undo();assert.equal(l.layerCount,1);
  base();const clip=l.regionsCopy([0,1,0]);assert.equal(clip.regions.length,2);assert.deepEqual(plain(clip.regions.map(x=>[x.track,x.start,x.end])),[[0,0,4],[1,4,8]]);
  assert.equal(JSON.parse(JSON.stringify(clip)).kind,'note-regions','plain data');
  undoable('paste',()=>assert.deepEqual(plain(l.regionsPaste(clip,{beat:8.2,track:1})),[2,3]));assert.deepEqual([at(2),at(3)],[[9.2,10.7],[12.2]],'exactly where asked: the editor snaps to its grid');
  assert.deepEqual(plain(l.regions().slice(2).map(x=>x.track)),[1,1],'the top track lands on track, the others keep their offset (clamped)');assert.equal(l.length,20);
  l.locate(4.5);assert.deepEqual(plain(l.regionsPaste(clip)),[4,5]);assert.deepEqual(at(4),[5.5,7],'default: the playhead');
  assert.equal(l.regionsPaste({kind:'x'}),null);assert.equal(l.regionsPaste(null),null);assert.equal(l.regionsCopy([7]),null);
  const {l:e}=rig();assert.deepEqual(plain(e.regionsPaste(clip,{beat:0})),[0,1]);assert.equal(e.state,'paused');assert.equal(e.length,8,'an empty looper gets the song');
  base();undoable('deleteNotes',()=>assert.equal(l.deleteNotes([1,3,99]),2));assert.deepEqual(plain(l.notes().map(n=>n.id)),[2]);
  base();l.batch(()=>{l.regionMove(0,{dBeat:4});l.regionDuplicate(1);});l.undo();assert.deepEqual(plain(l.snapshot()),plain((base(),l.snapshot())),'a batch of region edits is one step');
  // Playing: a region moved under the playhead sounds at once; one moved away stops.
  base();l.play();r.go(.55);assert(r.on.has(60));l.regionMove(0,{dBeat:4});assert(!r.on.has(60),'moved away: released');l.regionMove(0,{dBeat:-4});assert(r.on.has(60),'moved back under the playhead: sounding');l.stop();
  // A take group moves, splits, loops, deletes, duplicates and copies as a complete folder.
  const T=(take,active,midi)=>({track:1,group:5,take,active,notes:[nt(0,.5,midi),nt(2,.5,midi)]});
  l.load({version:2,length:8,layers:[T(1,false,60),T(2,true,62)]});
  l.regionMove(1,{dBeat:4});assert.deepEqual([at(0),at(1)],[[4,6],[4,6]],'every take moves');
  const movedFolder=plain(l.snapshot()),folderClip=l.regionsCopy([0,1]);assert.equal(folderClip.version,2);assert.equal(folderClip.regions.length,2);assert.deepEqual(folderClip.regions.map(r=>r.active),[false,true]);
  assert.equal(l.regionDuplicate(0),3,'the active layer of the duplicated folder is returned');assert.deepEqual(plain(l.notes({all:true}).filter(n=>n.layer===2).map(n=>n.midi)),[60,60]);assert.deepEqual(plain(l.notes({all:true}).filter(n=>n.layer===3).map(n=>n.midi)),[62,62]);assert.equal(l.regions()[2].group,l.regions()[3].group);assert.notEqual(l.regions()[2].group,5);
  l.undo();assert.deepEqual(plain(l.snapshot()),movedFolder,'the complete duplicated folder is one undo step');
  l.regionSplit(0,5);assert.equal(l.takes(1).length,2,'a split group is two groups');assert.deepEqual(plain(l.takes(1).map(g=>g.takes.map(t=>t.active))),[[false,true],[false,true]]);
  l.regionLoop(0,1);assert.deepEqual([at(0),at(1)],[[4],[4]]);assert.deepEqual(plain(l.regions().slice(0,2).map(r=>r.loopEnd)),[6,6],'every take loops at the exact one-beat split-part width');
  l.regionDelete(1);assert.equal(l.takes(1).length,1,'deleting a take\'s region deletes its group');l.clear();
}
console.log('PASS looper regions: move (clamp, tracks, grids), delete, duplicate, split, loop, copy/paste, deleteNotes; one step each; song grows; takes as a group');
// The cycle: whole bars, saved; looping, playback stays inside it; off, plays to the song end; the song grows to cover it.
{
  const r=rig(),{l}=r;l.load({version:2,length:16,layers:[{track:0,notes:[nt(0,1,48),nt(4,1,60),nt(9,1,64)]}]});
  assert.deepEqual(plain(l.cycle),{start:0,end:16},'follows the song by default');assert(!('cycle' in plain(l.snapshot())));
  assert.equal(l.setCycle(4.4,5),true);assert.deepEqual(plain(l.cycle),{start:4,end:8},'whole bars, at least one');assert.equal(l.position,4,'the playhead goes into the cycle');
  assert.deepEqual(plain(r.st.cycle),{start:4,end:8});
  l.play();assert(r.on.has(60));r.go(6.1);assert(!r.log.includes(48)&&!r.log.includes(64),'only the cycle plays');assert(r.log.filter(m=>m===60).length>=3,'and it wraps');
  assert(l.position>=4&&l.position<8);
  l.locate(1);assert.equal(l.position,4,'looping, a locate outside the cycle goes to its start');l.locate(6);near(l.position,6,'inside it');
  l.setLoop(false);near(l.position,6,'loop off keeps the song beat');r.log.length=0;r.go(1.6);assert(r.log.includes(64),'and plays on past the cycle');r.go(4);assert.equal(l.state,'paused','to the song end');
  l.setLoop(true);assert.equal(l.position,4);l.locate(5);l.stop();
  assert.equal(l.setCycle(12,24),true);assert.equal(l.length,24,'the song grows to cover the cycle');
  const snap=plain(l.snapshot());assert.deepEqual(snap.cycle,[12,24]);const {l:b}=rig();b.load(snap);assert.deepEqual(plain(b.cycle),{start:12,end:24},'saved');
  l.setLength(8);assert.deepEqual(plain(l.cycle),{start:4,end:8},'a shorter song pulls the cycle in');l.undo();assert.deepEqual(plain(l.cycle),{start:12,end:24},'and undo puts it back');
  assert.equal(l.setCycle(),true);assert.deepEqual(plain(l.cycle),{start:0,end:24},'null follows the song again');assert.equal(l.setCycle(),false);
  const S=NoteLooper.sanitize,base={version:2,length:8,layers:[{track:0,notes:[nt(0,1,60)]}]};
  assert.equal(S({...base,cycle:[4,12]}).cycle,undefined,'a cycle past the song is dropped');assert.deepEqual(plain(S({...base,cycle:[4,8]}).cycle),[4,8]);
  // Overdubbing in a cycle: takes per wrap, notes on song beats.
  l.clear();l.load({version:2,length:16,layers:[{track:0,notes:[nt(0,1,48)]}]});l.setCycle(8,12);l.arm(1);l.play();l.record();
  r.go(.25);l.capture(true,70,.5);r.go(.1);l.capture(false,70);r.go(2);l.capture(true,72,.5);r.go(.1);l.capture(false,72);l.finish();
  near(l.notes({all:true}).find(n=>n.midi===70).beat,8.5,'a take in the cycle');assert.equal(l.takes(1)[0].takes.length,2,'a take per cycle wrap');l.clear();
  assert.equal(l.setCycle(0,4),true,'a cycle can be set before the first note');
  assert.deepEqual(plain(l.cycle),{start:0,end:4});
}
console.log('PASS looper cycle: whole bars, playback inside it and wrapping, locate, loop off plays on, song grows, setLength pulls it in, undo, saved, takes in it');
// Count-in on any record from a stop: an overdub from a paused loop counts in before the record position; running, it punches in.
{
  const clicks=[],ons=[],r=rig({countIn:()=>1,click:(when,accent,beat,count)=>clicks.push({beat,count}),noteOn:(m,v,at)=>ons.push({m,at}),noteOff(){}}),{l}=r;
  l.load({version:2,length:8,layers:[{track:0,notes:[nt(0,8,48)]}]});l.locate(4);const t0=r.t;l.record();
  assert.equal(l.state,'overdubbing');assert.equal(l.countIn,true);assert.equal(l.position,4,'the count-in stands on the record position');assert.equal(r.st.countIn,true);
  r.go(1.5);assert.deepEqual(plain(ons.map(o=>o.m)),[48],'the loop is handed over once');assert(Math.abs(ons[0].at-(t0+2))<1e-9,'to sound when the bar of count-in ends: no notes during it');
  l.capture(true,72,.5);r.go(.6);assert.equal(l.countIn,false);near(l.position,4.2,'then the loop runs from the record position');l.capture(false,72);
  assert.deepEqual(plain(clicks.slice(0,5).map(c=>[c.beat,c.count])),[[0,true],[1,true],[2,true],[3,true],[4,false]],'a bar of count-in clicks, then the loop\'s');
  l.finish();near(l.notes().find(n=>n.midi===72).beat,4,'struck in the count-in: on the record position');
  // Running: punch in at once.
  l.record();assert.equal(l.countIn,false,'from a running loop: no count-in');l.finish();
  // Stopping in a count-in keeps the record position; finishing in it plays from there.
  l.stop();l.locate(2);l.record();r.go(.5);l.stop();assert.equal(l.position,2);assert.equal(l.state,'paused');
  l.record();r.go(.5);l.finish();assert.equal(l.state,'playing');near(l.position,2,'finished in the count-in: plays from the record position');l.stop();
  // Undo in a count-in drops the pass and plays from the record position.
  l.locate(1);l.record();l.undo();assert.equal(l.state,'playing');near(l.position,1,'undo in the count-in');l.clear();
}
console.log('PASS looper count-in: an overdub from a stop counts in before the record position (clicks only), punch-in when running, stop/finish/undo in it');
