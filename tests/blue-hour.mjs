import assert from 'node:assert/strict';
import {reception} from '../scenes/blue-hour/response.js';
import {readScene} from '../src/desktop/song-scene.js';

for (const id of ['open-water','blue-hour']) {
  assert.deepEqual(readScene({id,subject:'night'}),{id:'blue-hour'});
}
assert.deepEqual(readScene({id:'halation',subject:'spray'}),{id:'halation',subject:'spray'});

function tap(fps,vel){
  const receiver=reception();
  receiver.on({midi:60,vel});
  receiver.off(60);
  const levels=Array.from({length:fps*3},()=>receiver.step(1/fps,0));
  const peak=Math.max(...levels);
  assert.ok(levels[0]<peak*.2,'no hard cut on the first frame');
  const when=(levels.indexOf(peak)+1)/fps;
  assert.ok(when>.24 && when<.45,'the signal takes time to drift');
  assert.equal(levels.at(-1),0,'signal returns');
  return peak;
}
const hard=tap(60,1);
assert.ok(hard>.45 && hard<.75);
assert.ok(tap(60,.1)<hard*.3);
assert.ok(tap(60,.35)<hard*.55,'a light touch leaves the ocean clear');
for(const fps of [24,30,120])assert.ok(Math.abs(tap(fps,1)-hard)<.03);

// A chord must survive a single display callback even if all the keys
// are released before the renderer sees them. The mix meter often follows.
function strike(fps,pitches,vel){
  const rx=reception();
  for(const midi of pitches){rx.on({midi,vel});rx.off(midi);}
  const values=Array.from({length:fps},(_,i)=>{
    rx.step(1/fps,i===1 ? .8 : 0);
    return rx.breaks().slice();
  });
  assert.ok(values[0].every(n=>n<vel*.4),'ease into the first frame');
  const first=values.map(a=>a[0]??0);
  const peak=Math.max(...first);
  const crest=(first.indexOf(peak)+1)/fps;
  assert.ok(crest>=.1 && crest<=.20,'the local breakup has time to form');
  assert.ok(Math.abs(peak-vel)<.025,'retain the dynamics of the input');
  assert.ok(first[Math.round(.25*fps)-1]>.55*peak,'avoid a flash on contact');
  assert.ok(first[Math.round(.5*fps)-1]<.15*peak,'leave space for the next phrase');
  assert.equal(Math.max(...values.map(a=>a.length)),new Set(pitches).size);
  assert.equal(values.at(-1).length,0,'no stuck bursts');
  rx.clear();
  assert.ok(rx.lines.every(n=>!n),'reset the receiver data');
  return Math.max(...values.flat());
}
for(const rate of [24,30,60,120]){
  assert.ok(strike(rate,[60],1)>.94);
  assert.ok(strike(rate,[60],.2)<.22);
  assert.ok(strike(rate,[41,48,57,60],.7)>.67);
}
strike(60,[60,60],1);
// The footprint belongs to the strike, even as its energy rises and
// decays. A soft key cannot inherit its loud neighbour's reach.
const mixed=reception();
[.24,1,.63,.81].forEach((vel,i)=>mixed.on({midi:60+i,vel}));
function footprint(){
  mixed.step(1/60,0);
  return mixed.breaks().map((energy,i)=>{
    const [row,,seed,peak]=mixed.lines.subarray(i*4,i*4+4);
    assert.ok(energy<=peak);
    return {row,seed,peak};
  });
}
const roots=footprint();
assert.equal(roots.length,4);
assert.ok(roots[0].peak<.35 && roots[1].peak>.98);
assert.equal(roots.filter(e=>e.seed>0).length,2,'chord uses both edges');
for(const e of roots)for(const f of roots)if(e!==f && e.seed*f.seed>0){
  assert.ok(Math.abs(e.row-f.row)>.20,'nearby strikes have distinct roots');
}
for(let i=0;i<18;i++)assert.deepEqual(footprint(),roots,'positions must not travel with the envelope');

// Native playback can deliver the meter well after the note event.
const late=reception();
late.on({midi:60,vel:.31});
for(let i=0;i<40;i++){
  late.step(1/60,i>=13 && i<22 ? .18 : 0);
  assert.ok(late.breaks().length<=1 && late.breaks().every(v=>v<.32),'late meter retriggered a soft key');
}
assert.equal(late.hits(),1);
late.step(1/60,.5);
assert.ok(late.breaks().length===1,'recorded audio can still trigger afterwards');
const receiver=reception();
assert.equal(receiver.step(1/60,0),0);
for(let i=0;i<120;i++)receiver.step(1/60,.4);
assert.equal(receiver.hits(),1,'a held level is one onset');
assert.equal(receiver.breaks().length,0,'steady audio does not keep triggering leaks');
receiver.clear();
assert.equal(receiver.interference(),0);
const barrage=Array.from({length:480},(_,i)=>{
  if(i%15===0)for(const midi of [40,52,60,64]){
    receiver.on({midi,vel:1});
    receiver.off(midi);
  }
  const signal=receiver.step(1/120,0);
  assert.ok(receiver.breaks().length<=6,'bounded even for dense chords');
  return signal;
});
assert.ok(Math.max(...barrage)<.95 && barrage.at(-1)<Math.max(...barrage)*.87,
  'repeated chords settle below the initial swell');
console.log('PASS Blue Hour song recall, note and meter response, chord adaptation and recovery');

// Start with the three visible layers. Neither downloading nor seeking one layer
// should race the other two layers' queued clips for the first picture.
{
  const {installFakeMedia} = await import('./lib/fake-media.mjs');
  const {Reels} = await import('../scenes/blue-hour/reels.js');
  installFakeMedia();
  const settle = () => new Promise(resolve => setImmediate(resolve));
  const requests = [], fetch = globalThis.fetch;
  globalThis.fetch = async url => {
    requests.push(url.pathname.split('/').at(-1));
    return {ok: true, blob: async () => new Blob(['video'])};
  };
  const first = ['04.mp4', '07.mp4', '02.mp4'];
  const reels = new Reels();
  try {
    await settle();
    assert.deepEqual(requests, first);
    for (const layer of reels.layers) layer.current.video.arrive();
    await settle();
    reels.layers[1].current.video.fire('seeked');
    await settle();
    assert.deepEqual(requests, first, 'one current clip still seeking');
    reels.layers[2].current.video.fire('seeked');
    await reels.ready;
    assert.equal(reels.source(), '04+07+02');
    assert.deepEqual(requests, [...first, '08.mp4', '01.mp4', '06.mp4'], 'preload in first dissolve order');
    await settle();
    const layer = reels.layers[2];
    layer.next.video.arrive();
    await settle();
    layer.current.video.currentTime = 8.9;
    reels.live();
    assert.equal(layer.overlap, true);
    assert.equal(layer.next.video.paused, false);
    layer.next.video.currentTime = 3.1;
    reels.live();
    assert.equal(reels.source(), '04+07+08');
    assert.equal(layer.next.index, 2, 'advance immediately queues a replacement');
    requests.length = 0;
    const cancelled = new Reels();
    await settle();
    cancelled.dispose();
    await assert.rejects(cancelled.ready, /could not read a video frame/);
    assert.deepEqual(requests, [], 'an abandoned opening never starts its next clips, and a second visit reads no opening clip again');
    // A response already in flight can still finish after disposal.
    requests.length = 0;
    const late = new Reels();
    late.dispose();
    await late.ready;
    assert.deepEqual(late.times(), [0, 0, 0], 'no late seeks wait for events on disposed videos');
    assert.deepEqual(requests, []);
  } finally {
    reels.dispose();
    globalThis.fetch = fetch;
  }
  console.log('PASS Blue Hour opening priority, next dissolve and cancellation');
}

// The film player on stand-in clips and a manual clock. A lost connection or
// a refused play() is tried again, less and less often, until it works.
{
  const {Reels}=await import('../scenes/blue-hour/reels.js');
  const kept={document:globalThis.document,fetch:globalThis.fetch,now:performance.now,make:URL.createObjectURL,free:URL.revokeObjectURL};
  let now=0,requests=0,plays=0,offline=false,refuse=false;
  const clips=new Set();
  class Clip extends EventTarget {
    paused=true; ended=false; playbackRate=1; defaultPlaybackRate=1; at=0;
    get currentTime(){return this.at;}
    set currentTime(t){this.at=t;queueMicrotask(()=>this.dispatchEvent(new Event('seeked')));}
    set src(_){queueMicrotask(()=>this.dispatchEvent(new Event('loadeddata')));}
    removeAttribute(){} load(){} pause(){this.paused=true;}
    async play(){
      plays++;
      if(refuse)throw Object.assign(Error('Refused'),{name:'NotAllowedError'});
      this.paused=false;
    }
  }
  try {
    globalThis.document={createElement(){const clip=new Clip();clips.add(clip);return clip;}};
    globalThis.fetch=async()=>{
      requests++;
      if(offline)throw TypeError('Failed to fetch');
      return {ok:true,blob:async()=>new Blob(['x'])};
    };
    URL.createObjectURL=()=>'blob:clip'; URL.revokeObjectURL=()=>{};
    performance.now=()=>now;
    const reels=new Reels();
    const settle=()=>new Promise(r=>setImmediate(r));
    const run=async seconds=>{
      for(let i=0;i<seconds*60;i++){
        reels.live();
        now+=1000/60;
        for(const clip of clips)if(!clip.paused)clip.at+=clip.playbackRate/60;
        await settle();
      }
    };
    await reels.ready;await settle();
    await run(5);
    const steady=requests;
    offline=true;
    await run(60);
    assert.ok(requests>steady+3 && requests<steady+30,'a lost connection is retried a few times, not every frame: '+(requests-steady));
    offline=false;
    const stuck=reels.source();
    await run(40);
    assert.notEqual(reels.source(),stuck,'the pictures change again once the connection is back');
    refuse=true;
    for(const clip of clips)clip.pause();
    plays=0;
    await run(10);
    assert.ok(plays>=6 && plays<40,'a refused clip is asked again a few times: '+plays);
    refuse=false;
    await run(20);
    const before=reels.times(),shown=reels.source();
    await run(.5);
    assert.ok(reels.times().every((t,i)=>t!==before[i]||reels.source()!==shown),'every layer moves again');
    reels.dispose();
  } finally {
    Object.assign(globalThis,{document:kept.document,fetch:kept.fetch});
    performance.now=kept.now;URL.createObjectURL=kept.make;URL.revokeObjectURL=kept.free;
  }
}
console.log('PASS Blue Hour recovers from a lost connection and a refused play');
