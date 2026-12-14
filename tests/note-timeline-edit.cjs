// NoteTimeline.Edit: the Tracks band's edit commands (shared by keys and pointers), run against a real NoteLooper.
// Each gesture is one looper call: one undo step, notes clamped to the loop and to 0..127, the grid from quantize.
const assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs');
const scope={};vm.createContext(scope);
const {NoteLooper} = require('./lib/audio-record.cjs').run(['src/audio/audio-transport.js','src/record/note-looper.js'],scope);
// The page modules: note-deal.ts publishes the deal on globalThis, which note-timeline.ts reads as it loads.
require('../src/ui/note-deal.js');const {Edit}=require('../src/ui/note-timeline.js').NoteTimeline;
function rig(){
  let publishes=0;
  const l=NoteLooper.create({clock:()=>0,tempo:()=>120,noteOn(){},noteOff(){},onState(){publishes++;},setTimer:()=>1,clearTimer(){}});
  // Two bars (8 beats): a chord on track 0, a line on track 1, added through the looper's own API.
  for(const [t,beat,midi,duration] of [[0,0,60,2],[0,0,64,2],[0,0,67,2],[1,0,72,.25],[1,.25,74,.25],[1,.5,76,.25]])l.addNote(t,{beat,midi,duration});
  l.setLength(8);
  const notes=()=>l.notes(),byMidi=m=>notes().find(n=>n.midi===m),steps=()=>{let n=0;while(l.canUndo){l.undo();n++;}return n;};
  return {l,notes,byMidi,steps,publishes:()=>publishes};
}
const near=(a,b)=>Math.abs(a-b)<1e-9,plain=x=>JSON.parse(JSON.stringify(x));

// The grid: a 16th, or the track's quantize.
{const {l}=rig();assert.equal(Edit.grid(l,0),.25);l.quantize(1,.5);assert.equal(Edit.grid(l,1),.5);assert.equal(Edit.grid(l,0),.25);}

// A drag's move snaps the grabbed note's start (free with alt) and counts rows as semitones.
{
  assert.deepEqual(plain((Edit.dragMove({beat:1},.6,2.4,.25,false))),{dBeat:.5,dPitch:2},'snapped to a 16th');
  const free=Edit.dragMove({beat:1},.6,-1.6,.25,true);assert(near(free.dBeat,.6)&&free.dPitch===-2,'alt moves freely');
  assert.equal(Edit.dragResize({beat:1,duration:1},.4,.25,false),1.5,'the end snaps to the grid');
  assert.equal(Edit.dragResize({beat:1,duration:1},-5,.25,false),.25,'never shorter than a grid step');
  assert(near(Edit.dragResize({beat:1,duration:1},-5,.25,true),1/32),'free: down to a 32nd');
}

// clampMove keeps every start inside [0, length) and every pitch inside 0..127, moving the group together.
{
  const notes=[{beat:.5,midi:2},{beat:7,midi:125}];
  const c=Edit.clampMove(notes,-3,-9,8);assert(near(c.dBeat,-.5)&&c.dPitch===-2,'left and down stop at the edges');
  const d=Edit.clampMove(notes,3,9,8);assert(d.dBeat<1&&d.dBeat>.99&&d.dPitch===2,'right and up stop at the edges');
  assert.deepEqual(plain((Edit.clampMove([],1,1,8))),{dBeat:0,dPitch:0});
}

// move: one call moves the whole selection, as one undo step.
{
  const r=rig(),{l}=r,chord=r.notes().filter(n=>n.track===0);
  const undoable=()=>{let n=0;const s=JSON.stringify(l.notes());while(l.canUndo){l.undo();n++;}while(l.canRedo)l.redo();assert.equal(JSON.stringify(l.notes()),s);return n;};
  const base=undoable();
  assert.equal(Edit.move(l,chord,1,2),3,'three notes changed');
  assert.deepEqual(plain(r.notes().filter(n=>n.track===0).map(n=>[n.beat,n.midi])),[[1,62],[1,66],[1,69]]);
  assert.equal(undoable(),base+1,'a move is one undo step');
  l.undo();assert.deepEqual(plain(r.notes().filter(n=>n.track===0).map(n=>[n.beat,n.midi])),[[0,60],[0,64],[0,67]],'undo puts the chord back');
  assert.equal(Edit.move(l,chord,0,0),0,'no change, no call');
  assert.equal(Edit.move(l,r.notes().filter(n=>n.track===0),-4,0),0,'held at the start: nothing to do');
}

// resize and remove: one step each; remove deletes the whole selection in one batch.
{
  const r=rig(),{l}=r,n=r.byMidi(72);
  assert.equal(Edit.resize(l,n,1),1);assert.equal(r.byMidi(72).duration,1);assert.equal(Edit.resize(l,r.byMidi(72),1),0,'same length: no call');
  l.undo();assert.equal(r.byMidi(72).duration,.25,'one undo restores the length');
  const ids=r.notes().filter(q=>q.track===1).map(q=>q.id);
  assert.equal(Edit.remove(l,ids),3);assert.equal(r.notes().filter(q=>q.track===1).length,0);
  l.undo();assert.equal(r.notes().filter(q=>q.track===1).length,3,'one undo brings the three back');
  assert.equal(Edit.remove(l,[]),0);
}

// add: a grid step long, on the step under the beat, inside the loop; selectable by the id it returns.
{
  const r=rig(),{l}=r;
  const id=Edit.add(l,0,3.4,70,.25);const n=r.notes().find(q=>q.id===id);
  assert(n&&n.beat===3.25&&n.duration===.25&&n.midi===70&&n.track===0,'snapped down to the 16th');
  const late=Edit.add(l,1,99,70,.5),end=r.notes().find(q=>q.id===late);assert.equal(end.beat,7.5,'held inside the loop');
  assert.equal(Edit.add(l,0,1,null,.25),null,'no row, no note');
  const {l:empty}=rig();empty.clear();assert.equal(Edit.add(empty,0,1,60,.25),null,'no loop, no note');
}

// nudge: arrows by the first note's grid and by semitone (octave with shift); one step per press; held at the edges.
{
  const r=rig(),{l}=r;l.quantize(1,.5);
  const line=()=>r.notes().filter(n=>n.track===1);
  Edit.nudge(l,line(),'ArrowRight',false);assert.deepEqual(plain(line().map(n=>n.beat)),[.5,1,1],'→ one 8th (the quantized line snaps)');
  Edit.nudge(l,line(),'ArrowUp',true);assert.deepEqual(plain(line().map(n=>n.midi)),[84,86,88],'shift ↑ an octave');
  Edit.nudge(l,line(),'ArrowDown',false);assert.deepEqual(plain(line().map(n=>n.midi)),[83,85,87]);
  l.undo();assert.deepEqual(plain(line().map(n=>n.midi)),[84,86,88],'each press is its own step');
  assert.equal(Edit.nudge(l,line(),'Enter',false),0);assert.equal(Edit.nudge(l,[],'ArrowUp',false),0);
}
// Region drags, the loop handle and the cycle: whole steps, held at the start; at least a bar.
{
  assert.equal(Edit.dragRegion(4,2.6,4,false),4,'a region drag snaps to bars');assert.equal(Edit.dragRegion(4,-9,4,false),-4,'never before bar 1');
  assert(near(Edit.dragRegion(4,2.6,4,true),2.6),'alt: free');assert.equal(Edit.dragRegion(0,1.4,1,false),1,'a beat step when zoomed in');
  assert.equal(Edit.loopTimes(8,17),2);assert.equal(Edit.loopTimes(8,-3),0);assert.equal(Edit.loopTimes(0,10),0);
  assert.deepEqual(plain(Edit.cycleBars(9,3,4)),{start:0,end:12},'drawn either way, out to whole bars');
  assert.deepEqual(plain(Edit.cycleBars(5,5.5,4)),{start:4,end:8},'at least a bar');
}

// Clips: offsets from the first start; placed as one step at a new beat, with ids back.
{
  const r=rig(),{l}=r,line=r.notes().filter(n=>n.track===1),c=Edit.clip(line);
  assert.deepEqual(plain(c.notes.map(n=>n.beat)),[0,.25,.5]);assert.equal(c.span,.75);assert.equal(c.from,0);
  let steps=0;while(l.canUndo){l.undo();steps++;}while(l.canRedo)l.redo();
  const ids=Edit.place(l,0,c.notes,4);assert.equal(ids.length,3);
  assert.deepEqual(plain(r.notes().filter(n=>ids.includes(n.id)).map(n=>[n.beat,n.track])),[[4,0],[4.25,0],[4.5,0]]);
  l.undo();assert.equal(r.notes().filter(n=>ids.includes(n.id)).length,0,'placing is one undo step');
}

// Clearing a track and deleting notes: one step each; nothing to clear, no step.
{
  const r=rig(),{l}=r;
  assert.equal(Edit.clearTrack(l,1),true);assert.equal(r.notes().filter(n=>n.track===1).length,0);
  l.undo();assert.equal(r.notes().filter(n=>n.track===1).length,3,'one undo brings the track back');
  l.clearTrack(1);assert.equal(Edit.clearTrack(l,1),false,'an empty track: nothing');
}

// Regions through the command layer: move, duplicate (its new layer), split, loop; one step each.
{
  const r=rig(),{l}=r,layerOf=t=>l.regions().find(g=>g.track===t).layer;
  assert(Edit.regionMove(l,layerOf(1),4,0));assert.deepEqual(plain(l.regions().filter(g=>g.track===0).map(g=>[g.start,g.end]).sort((a,b)=>a[0]-b[0])),[[0,4],[4,8]],'moved a bar, onto Track 1');
  l.undo();assert.deepEqual(plain(l.regions().filter(g=>g.track===1).map(g=>[g.start,g.end])),[[0,4]],'one undo puts it back');
  const dup=Edit.regionDuplicate(l,layerOf(0));assert(Number.isInteger(dup));assert.deepEqual(plain([l.regions()[dup].start,l.regions()[dup].end]),[4,8]);
  l.undo();assert.equal(Edit.regionLoop(l,layerOf(0),0),false,'no repeats, no call');
  // A live loop: the part repeats; its notes are not copied.
  assert(Edit.regionLoop(l,layerOf(0),2));assert.equal(r.notes().filter(n=>n.track===0).length,3);assert.equal(l.regions()[layerOf(0)].loopEnd,12);l.undo();
  assert.equal(Edit.regionSplit(l,layerOf(0),1),false,'a split with an empty side is refused');
}
console.log('PASS timeline edit commands: grid, drag snapping, clamping, one undo step per move/resize/remove/nudge, add inside the loop, region/loop/cycle steps, clips, clear track, region commands');
