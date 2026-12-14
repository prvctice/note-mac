// Scene quality governor: Living Garden's policy is its original stepper, number for number;
// the shared governor stays at 1 on a healthy display, engages after slow windows, recovers slowly.
const assert=require('node:assert/strict');
const api=require('../src/core/scene-quality.js').NoteSceneQuality,Registry=require('../src/core/scene-registry.js');
const owners=[],Q={...api,get scale(){return api.scale;},controller(...args){const c=api.controller(...args);owners.push(c);return c;},create(...args){const c=api.create(...args);owners.push(c);return c;}};
try{

// Living Garden's quality.js before it became a policy, verbatim but for its headroom line (1/55 s, was 1/65 s: under the
// 60-a-second frame cap a capped frame is headroom).
function original(maxRatio=1.25){
  let ratio=maxRatio,seconds=0,frames=0,warmup=3,fastWindows=0;
  return {get ratio(){return ratio;},step(dt){
    if(!Number.isFinite(dt)||dt<=0||dt>.2)return false;
    if(warmup>0){warmup-=dt;return false;}
    seconds+=dt;frames++;if(seconds<2)return false;
    const average=seconds/frames;seconds=0;frames=0;const before=ratio;
    if(average>1/48){ratio=Math.max(.65,ratio-.15);fastWindows=0;}
    else if(average<1/55){if(++fastWindows>=4){ratio=Math.min(maxRatio,ratio+.10);fastWindows=0;}}
    else fastWindows=0;
    return ratio!==before;
  }};
}
let seed=7;const rand=()=>(seed=(seed*16807)%2147483647)/2147483647;
for(const max of [1.25,1,.9]){
  const a=original(max),b=Q.controller('garden',max);
  for(let i=0;i<20000;i++){
    const phase=Math.floor(i/1500)%3,dt=rand()<.002?.5:phase===0?1/30+rand()*.01:phase===1?1/90:1/60+rand()*.004;
    assert.equal(b.step(dt),a.step(dt));assert.equal(b.ratio,a.ratio);
  }
}
console.log('PASS the garden policy reproduces Living Garden\'s stepper exactly');

// Whole frames: the 3 s warmup, then n 2 s windows of one frame interval.
const warm=(g,ms)=>{for(let i=0;i<Math.ceil(3000/ms);i++)g.sample(ms);};
const win=(g,ms,n=1)=>{for(let i=0;i<n*Math.ceil(2000/ms);i++)g.sample(ms);};
{
  const g=Q.create({});warm(g,16.7);win(g,16.7,30);assert.equal(g.scale,1);assert.equal(g.engaged,false,'a healthy display never engages');
  win(g,19,15);assert.equal(g.scale,1,'mildly long frames under 1.3x refresh change nothing');
  win(g,33.4,2);win(g,16.7);win(g,33.4,2);assert.equal(g.scale,1,'slow windows must be consecutive to engage');
  win(g,33.4);assert.equal(g.engaged,true,'the third slow window in a row engages');assert.equal(g.scale,.9);
  win(g,33.4,15);assert.equal(g.scale,.5,'scale bottoms out at 0.5');
  win(g,16.7,3);assert.equal(g.scale,.5,'recovery waits for four fast windows');win(g,16.7);assert.equal(g.scale,.55);
  win(g,16.7,100);assert.equal(g.scale,1,'and climbs back to 1');
}
{
  const g=Q.create({constrained:true});warm(g,16.7);win(g,33.4);assert.equal(g.scale,.9,'constrained devices are engaged from the start');
  const h=Q.create({constrained:true});for(let i=0;i<85;i++)h.sample(33.4);assert.equal(h.scale,1,'the first 3 s are ignored');
  const hidden=Q.create({constrained:true,hidden:()=>true});warm(hidden,33.4);win(hidden,33.4,10);assert.equal(hidden.scale,1,'hidden pages are ignored');
  const gaps=Q.create({constrained:true});warm(gaps,16.7);win(gaps,250,10);assert.equal(gaps.scale,1,'gaps over 200 ms are ignored');
  const hz120=Q.create({});warm(hz120,8.33);win(hz120,8.33,5);win(hz120,16.7,3);assert.equal(hz120.scale,.9,'the budget follows a 120 Hz display');
}
{
  assert.equal(Q.create({mode:'off'}).scale,1);const pinned=Q.create({mode:'0.7'});warm(pinned,50);win(pinned,50,10);assert.equal(pinned.scale,.7);
  assert.equal(Q.create({mode:'0.2'}).scale,.5);assert.equal(Q.create({mode:'auto'}).mode,'auto');
}
console.log('PASS the shared governor: 1 on healthy displays, engages after 3 slow windows (at once on constrained devices), slow recovery, overrides');

// The scene host feeds the active quality scene's own governor; other scenes stay at 1.
{
  let ground='a';const scales=[],element=()=>({style:{},dataset:{},setAttribute(){},parentNode:null});
  const host=Registry.create({document:{createElement:element},ground:()=>ground,held:()=>new Map(),mount(){},
    governor:()=>Q.create({constrained:true})});
  let cap=null;
  host.define({id:'a',label:'A',quality:true,load:h=>{cap=h.quality;return {setActive(){},frame(){},setRenderScale(s){scales.push(s);}};}});
  host.define({id:'b',label:'B',load:h=>({setActive(){},frame(){}})});
  host.mount();host.sync();Q.bind(host.quality);
  for(let i=0;i<300;i++)host.frame(.0334);
  assert.ok(host.quality.scale<1&&Q.scale===host.quality.scale,'the bound scale is the active scene\'s');
  assert.deepEqual(scales.slice(0,2),[.9,.8],'the scene hears each change');assert.equal(cap.cap(1.5),1.5*cap.scale);
  ground='b';host.sync();assert.equal(Q.scale,1,'a scene without a governor renders at 1');
  for(let i=0;i<300;i++)host.frame(.0334);ground='a';host.sync();const kept=host.quality.scale;
  host.frame(.0334);assert.equal(host.quality.scale,kept,'re-entry restarts the warmup and keeps the scale');
  host.disposeQuality();
  console.log('PASS the host feeds only the active quality scene, reports changes and binds NoteSceneQuality.scale');
}

}finally{Q.bind(null);for(const owner of owners)owner.dispose?.();}
