// Quiet viewing, a slow wash, then drainage. Lanes arrive slightly apart.
export function lensWash(time: number,lane=0){
  const cycle=Math.floor(Math.max(0,time)/44),phase=Math.max(0,time)%44;
  const onset=8+lane*.9+Math.sin(cycle*2.17)*1.5;
  const smooth=(x: number)=>{x=Math.max(0,Math.min(1,x));return x*x*(3-2*x);};
  return smooth((phase-onset)/6)*(1-smooth((phase-onset-13)/10));
}
// Connected drainage paths on glass. Each pocket holds water until its contact
// line releases; overflow feeds the next pocket instead of spawning a new drop.
export function createLensRain(count=12) {
  let seed=9127,nextImpact=1.5,dropIndex=0;
  const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296;};
  const paths=Array.from({length:4},(_,p)=>{
    const phase=random()*6.28,base=[.14,.40,.67,.87][p];
    return Array.from({length:9},(_,i)=>({
      x:base+Math.sin(i*.72+phase)*.035+Math.sin(i*1.63+phase)*.012,
      y:1.08-i*.15,volume:.25+random()*.35,
      capacity:.45+random()*.42,open:false,width:.012,flux:0
    }));
  });
  const trails=Array.from({length:32},()=>({x:0,y:0,x2:0,y2:0,width:0,width2:0,age:0,life:1}));
  // Raindrops on the glass. Small beads cling; heavier drops hold, then break
  // loose and run, leaving a thinning wet trail and sweeping up beads they cross.
  const drops=Array.from({length:count},(_,i)=>({x:-1,y:0,r:.005,age:-100,speed:0,phase:random()*6.28,kind:i%2,life:2,hold:0,x0:-1,top:-1,squash:1,lobe:0,tilt:0,depth:1}));
  function land(x: number,y: number,r: number){
    let d=drops.find(o=>o.age<0);
    if(!d)d=drops.reduce((a,b)=>b.kind===0&&b.life-b.age<a.life-a.age?b:a,drops.find(o=>o.kind===0)||drops[0]);
    const runner=r>.02;
    // No two drops alike: each gets its own squash, lobes, lean and thickness.
    Object.assign(d,{x,y,r,age:0,speed:0,life:runner?30:4+random()*6,kind:runner?1:0,hold:.5+random()*2.2,x0:x,top:y,
      phase:random()*6.28,squash:.72+random()*.5,lobe:.03+random()*random()*.16,tilt:(random()-.5)*1.2,depth:.55+random()*.45});
    return d;
  }
  function splash(strength=.7){
    if(random()>.35+.5*strength)return;
    land(.06+random()*.88,.2+random()*.76,.005+random()**2*(.012+.03*strength));
  }
  function step(dt: number,time: number,energy=0,rain=.16){
    if(dt<=0)return drops;
    nextImpact-=dt*Math.min(3,Math.max(0,rain)/.16);
    if(nextImpact<=0){
      const p=Math.floor(random()*4),row=1+Math.floor(random()*6),node=paths[p][row];
      const d=land(Math.min(.97,Math.max(.03,node.x+(random()-.5)*.5)),Math.min(1,Math.max(.12,node.y+(random()-.5)*.2)),.004+random()**3*.042);
      node.volume+=.2+d.r*15;nextImpact=.35+random()*.7;
      dropIndex++;
    }
    for(const d of drops){if(d.age<0)continue;d.age+=dt;
      if(d.kind===0){
        // A bead spreads, creeps a little, and slowly dries away.
        d.speed=.004*Math.max(0,d.age-.35)*(d.r/.012);d.y-=d.speed*dt;
        if(d.age>d.life){d.age=-100;d.x=-1;}
        continue;
      }
      // A heavy drop holds on its contact line, then gravity wins; it stutters as it runs.
      if(d.age<d.hold)continue;
      const stutter=.55+.45*Math.sin(d.age*5.3+d.phase)*Math.sin(d.age*2.1+d.phase*1.7);
      d.speed=Math.min(.32,d.speed+dt*(.1+d.r*5)*Math.max(.15,stutter));
      d.y-=d.speed*dt*Math.max(.2,stutter);d.x+=Math.sin(d.y*23+d.phase)*.012*d.speed*dt;
      d.r=Math.max(.012,d.r-dt*.0015);
      if(d.y<-.12){d.age=-100;d.x=-1;d.top=-1;}
    }
    // Drops that touch pull together into one; a running drop sweeps up what it crosses.
    // Enough water in one place tips a bead into a runner.
    for(const a of drops){if(a.age<0)continue;
      for(const b of drops){if(b===a||b.age<0||(b.kind===1&&a.kind!==1))continue;
        const reach=a.kind===1&&a.age>=a.hold?a.r*1.25:(a.r+b.r)*.75;
        if(Math.hypot((b.x-a.x)*1.6,b.y-a.y)<reach){
          const va=a.r**3,vb=b.r**3;a.x=(a.x*va+b.x*vb)/(va+vb);if(a.kind===0)a.y=(a.y*va+b.y*vb)/(va+vb);
          a.r=Math.min(.045,Math.cbrt(va+vb));a.lobe=Math.min(.2,a.lobe+.04);b.age=-100;b.x=-1;b.top=-1;
          if(a.kind===0&&a.r>.02){a.kind=1;a.life=30;a.hold=a.age+.3+random()*.8;a.top=a.y;a.x0=a.x;}}}}
    for(let p=0;p<paths.length;p++){
      const nodes=paths[p];
      nodes[0].volume+=dt*(.18+.19*(.5+.5*Math.sin(time*.37+p*2.3))+.2*energy);
      const out=nodes.map(n=>{
        if(n.volume>n.capacity)n.open=true;
        if(n.volume<n.capacity*.38)n.open=false;
        // Hysteresis makes pooling followed by a short gravity-driven release.
        return Math.min(n.volume/dt,n.open?(.3+(n.volume-n.capacity*.35)*2.4):n.volume*.045);
      });
      for(let i=0;i<nodes.length;i++){
        const n=nodes[i];n.volume=Math.max(0,n.volume+dt*((i?out[i-1]:0)-out[i]));n.flux=out[i];
        const wanted=.007+Math.sqrt(n.volume)*.035+Math.min(.018,out[i]*.018);
        n.width+=(wanted-n.width)*(1-Math.exp(-dt*7));
        if(i<8){const b=nodes[i+1],t=trails[p*8+i];Object.assign(t,{x:n.x,y:n.y,x2:b.x,y2:b.y,width:n.width,width2:b.width,age:0});}
      }
    }
    // Shared endpoints must have identical widths to avoid beads at segment joins.
    for(let p=0;p<4;p++)for(let i=0;i<8;i++)trails[p*8+i].width2=paths[p][i+1].width;
    return drops;
  }
  return {step,splash,trails,paths};
}
