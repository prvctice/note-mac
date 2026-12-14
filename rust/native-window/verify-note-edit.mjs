// Reconcile the actual native gesture, controller, audio-clock and storage run.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const r=JSON.parse(readFileSync(process.argv[2],'utf8')), restored=r.qa.mode==='NotesRestore';
assert(restored || r.qa.mode==='Notes');
assert(r.device.hardMuted && !r.device.monitorEnabled);
assert.equal(r.completion.reason,'window-close');assert.equal(r.looper.disposed,true);
assert(r.persistence.enabled && r.persistence.savedLatest && r.persistence.threadJoined);
assert.equal(r.persistence.failures,0);
assert(r.events.some(e=>e.kind==='loop-note-on'),'Recorded/edited parts are played.');
const ui=r.window.ui;
assert.equal(ui.paper.error,null);assert.equal(ui.paper.received,ui.paper.consumed);
assert.equal(ui.paper.received,r.window.visualLane.received);
const edits=r.events.filter(e=>e.kind==='loop-edit');
assert(edits.every(e=>e.accepted && e.revision===e.currentRevision));
assert.deepEqual(edits.map(e=>e.notes),restored?[]:[1,2,1]);
assert.equal(ui.noteOns,restored?0:2);assert.equal(ui.noteOffs,restored?0:2);
const notes=r.looper.notes;
assert.deepEqual(notes.map(n=>[n.track,n.midi]),[[0,51],[1,51]]);
assert.equal(notes[0].beat,1);assert.deepEqual(r.looper.quantize,[0,0]);
if(restored){assert(r.persistence.restored);assert.equal(r.persistence.written,0);}
else {
  // Committed snapshots, independent of the transient preview geometry.
  const paused=ui.loopStates.filter(s=>s.mode==='paused' && s.timing.length===2);
  const states=paused.filter((s,i)=>!i || JSON.stringify(s.timing)!==JSON.stringify(paused[i-1].timing));
  assert.equal(states.length,6,'Original, single move, grouped move, resize, undo, redo; cancelled drag adds none.');
  const [original,moved,grouped,resized,undo,redo]=states.map(s=>s.timing);
  const a=original[0],b=original[1];assert.equal(a.midi,48);assert.equal(b.midi,50);
  assert.equal(moved[0].beat,.5);assert.equal(moved[0].midi,50);assert.equal(moved[0].duration,a.duration);
  assert.deepEqual(moved[1],b);
  assert.equal(grouped[0].beat,1);assert.equal(grouped[0].midi,51);
  assert(Math.abs(grouped[1].beat-(b.beat+.5))<1e-12);assert.equal(grouped[1].midi,51);
  assert.equal(grouped[1].duration,b.duration);assert.equal(grouped[0].duration,a.duration);
  const end=Math.round((grouped[0].beat+a.duration+.5)/.25)*.25;
  assert.equal(resized[0].duration,end-grouped[0].beat);
  assert.deepEqual(resized[1],grouped[1]);assert.deepEqual(undo,grouped);assert.deepEqual(redo,resized);
  assert.deepEqual(notes,resized);
  for(let i=0;i<2;i++)assert.equal(notes[i].velocity,original[i].velocity);
  const inputs=r.window.inputEvents, first=inputs.find(e=>e.command==='On(48)'),second=inputs.find(e=>e.command==='On(50)'),arm=inputs.find(e=>e.command==='Loop(Arm(1.0))');
  const rate=r.looper.tempo/60;
  assert(Math.abs(a.duration-(arm.audioTime-first.audioTime)*rate)<.02);
  assert(Math.abs(b.beat-(second.audioTime-first.audioTime)*rate)<.02);
  const actions=ui.injectedInput;
  const action=name=>{const row=actions.find(e=>e.action===name);assert(row,'Native action '+name);return row;};
  assert.deepEqual(action('marquee-escape-down').selectedBefore,[a.id,b.id]);
  assert.equal(action('marquee-escape-down').marqueeBefore.moved,true);
  assert.deepEqual(action('marquee-cancel-up').selectedBefore,[a.id]);
  assert.equal(action('marquee-cancel-up').marqueeBefore,null);
  assert.deepEqual(action('marquee-select-up').selectedBefore,[a.id,b.id]);
  assert.equal(action('marquee-select-up').marqueeBefore.moved,true);
  assert.equal(ui.tracksLayout.marquee,null);
  if(r.window.screenshot){
    const capture=ui.marqueeScreenshot;assert(capture&&r.window.marqueeScreenshot);
    const layout=capture.requestedLayout,m=layout.marquee;
    assert(m.moved);assert.deepEqual(layout.selected,[a.id,b.id]);
    const x0=Math.min(m.from[0],m.to[0]),x1=Math.max(m.from[0],m.to[0]),y0=Math.min(m.from[1],m.to[1]),y1=Math.max(m.from[1],m.to[1]);
    assert(layout.noteRects.length===2&&layout.noteRects.every(n=>n.rect.x>=x0&&n.rect.y>=y0&&n.rect.x+n.rect.width<=x1&&n.rect.y+n.rect.height<=y1));
  }
  for(const kind of ['move','group','resize','cancel']){
    const down=actions.find(e=>e.action===`note-${kind}-down`),drag=actions.find(e=>e.action===`note-${kind}-drag`);
    assert(down && drag);assert(Math.abs(drag.point[0]-down.point[0]-.5*down.pixelsPerBeat)<1e-4);
  }
  assert(actions.some(e=>e.action==='note-escape-down'));assert(actions.some(e=>e.action==='note-cancel-up'));
  assert.equal(ui.tracksLayout.dragging,false);
}
console.log(`PASS native ${r.qa.mode}: musical pointer deltas, single/group move, resize, batch history, cancel, unchanged durations/velocity, playback and saved cleanup.`);
