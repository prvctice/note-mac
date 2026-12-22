import type {SceneRegistryNote} from '../../src/core/scene-registry.js';
import {HalationResponse} from '../halation/response.js';

const follow=(v:number,to:number,dt:number,rise:number,fall:number)=>
  v+(to-v)*-Math.expm1(-dt/(to>v?rise:fall));

export function reception(){
  const music=new HalationResponse();
  let strength=0,interference=0,edge=0,pending=0,hits=0;
  let adaptation=0,charge=0;
  let bed=0,previous=0,ceiling=.35,guard=0;
  const unit=(x:number)=>Math.max(0,Math.min(1,x));
  // Keep the slower whole-picture response below, but preserve the
  // velocity and trigger time of every attack for local signal damage.
  const events:{midi:number; row:number; age:number; peak:number; seed:number}[]=[];
  // Receiver uniforms: edge position, instantaneous strength, signed seed (side), peak.
  // The geometry uses the peak so it never slides in as the attack swells.
  const lines=new Float32Array(6*4);
  let serial=0, meterHold=0;
  function strike(midi:number, velocity:number){
    const peak=unit(velocity);
    if(peak<.025)return;
    const existing=events.find(e=>e.midi===midi && e.age<.018);
    if(existing){existing.peak=Math.max(existing.peak,peak);return;}
    if(events.length===6){
      // Don't cut an attack short or fill the frame on drum rolls.
      if(events[0].age<.22)return;
      events.shift();
    }
    // Separate the roots of simultaneous leaks along the two edges.
    // Derive positions from the performance so Film can replay it.
    const id=++serial;
    const a=Math.sin(id*9.831)*31507.329;
    let side=a-Math.floor(a)<.5 ? -1 : 1;
    let balance=0;
    for(const e of events)if(e.age<.18)balance+=Math.sign(e.seed);
    if(balance)side=-Math.sign(balance);
    const seed=side*id;
    let row=0, gap=-1;
    for(let j=0;j<12 && gap<.31;j++){
      const r=Math.sin(id*17.713+j*21.73)*43758.5453;
      const candidate=.07+.86*(r-Math.floor(r));
      let space=1;
      for(const e of events){
        if(Math.sign(e.seed)===side)space=Math.min(space,Math.abs(e.row-candidate));
      }
      if(space>gap){row=candidate;gap=space;}
    }
    events.push({midi,row,age:0,peak,seed});
  }
  function updateLines(dt:number){
    for(const e of events)e.age+=dt;
    while(events.length && events[0].age>=.64)events.shift();
    lines.fill(0);
    for(let i=0;i<events.length;i++){
      const {row,age,seed,peak}=events[i];
      // Let the picture start to give on contact. Bright grains arrive
      // a few fields apart in a chord, then dissolve into the slower drift.
      const rise=.164-.027*peak+.018*Math.sin(3.7*seed);
      const u=unit(age/rise), fall=Math.max(0,age-rise);
      const envelope=u*u*(3-2*u)*Math.exp(-(32-11*peak)*fall*fall);
      lines[4*i]=row;
      lines[4*i+1]=peak*envelope;
      lines[4*i+2]=seed;
      lines[4*i+3]=peak;
    }
  }
  return {
    clear(){
      music.clear();
      events.length=0; lines.fill(0); serial=meterHold=0;
      adaptation=charge=strength=interference=edge=pending=bed=previous=guard=0;
      ceiling=.35;
    },
    on(note:SceneRegistryNote){
      music.on(note);
      // A quiet upper key and a drum tap both have an attack. A key may
      // be released in the same display frame, so keep its velocity here.
      if(note.vel>0){
        pending=Math.max(pending,unit(note.vel));
        strike(note.midi,note.vel);
      }
    },
    off(midi:number){music.off(midi);},
    step(dt:number,level:number){
      music.step(dt,level);
      // The host's post-mix meter also sees recorded audio with no key
      // events. Compare each new reading with both the previous sample and
      // the body of this phrase. A sustained chord has one leading edge.
      ceiling=Math.max(.13,level,ceiling*Math.exp(-dt/2.8));
      const energy=unit((level-.004)/(ceiling*1.14));
      const rise=(level-Math.max(previous,bed))/(bed+.042);
      // A key's level can arrive over 200 ms later, after the visual
      // attack has peaked. Keep following the level, but don't invent
      // a second, louder strike from the same key's delayed meter.
      guard=pending>0 ? .38 : Math.max(0,guard-dt);
      const onset=guard>0 ? 0 : unit((rise-.072)*2.5)*unit(energy*2.52);
      // A track with no key events can still break sync on its transients.
      meterHold=Math.max(0,meterHold-dt);
      if(onset>.18 && meterHold===0){strike(-1,onset);meterHold=.12;}
      updateLines(dt);
      bed=follow(bed,level,dt,.16,.23);
      previous=level;
      const attack=Math.max(pending,onset);
      if(attack>.16)hits++;
      pending=0;
      // Catch the strike, then let the tuner drift out of lock. The
      // energy from a short tap keeps charging the receiver after key-up.
      // A longer running average makes room for notes in a dense phrase.
      edge=Math.max(attack,edge);
      const held=unit(.65*music.body+.59*music.low+.48*music.air);
      const steps=Math.max(1,Math.ceil(dt*120)), h=dt/steps;
      for(let i=0;i<steps;i++){
        strength=follow(strength,Math.max(energy,held),h,.155,.32);
        adaptation=follow(adaptation,edge,h,.48,.70);
        const excitation=2.44*edge/(1+4.6*adaptation)+.26*strength;
        charge=follow(charge,excitation,h,.13,.245);
        interference=follow(interference,Math.min(1,charge),h,.148,.291);
        edge*=Math.exp(-h/.195);
      }
      if(edge<.001 && interference<.009)interference=0;
      return interference;
    },
    lines,
    breaks:()=>events.map((_,i)=>lines[4*i+1]),
    interference:()=>interference,
    hits:()=>hits,
    attack:()=>edge
  };
}
