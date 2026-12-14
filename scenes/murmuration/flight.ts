/* A flight is always under way. The player changes how the birds turn,
   which wings catch the light and how much of that light stays in the air. */
import {mulberry32} from '../gl/random.js';
import type {SceneRegistryNote} from '../../src/core/scene-registry.js';

const {sin, cos, exp, min, max, PI} = Math;
const clamp = (x: number, lo = 0, hi = 1) => min(hi, max(lo, x));
const unit = (x: number | undefined, other: number) => x != null && Number.isFinite(x) ? clamp(x) : other;

// The long axis of each pass follows the sky. The centre line, speed in
// film heights, signed offset and span are spaced by hand like an exposure sheet.
const solos = [
  // centre, speed, lane, half span, leading value, number of companions
  [-.21,.481, .19,.112,1,3],
  [1.97,.417, .066,.170,3,3],
  [4.38,.464,-.132,.132,2,1],
  [5.84,.397, .062,.179,3,2],
  [7.97,.366, .317,.088,1,4],
  [9.85,.419,-.251,.111,3,2],
  [11.50,.452,-.018,.169,3,4],
  [13.77,.403, .08,.127,2,2],
  [16.21,.441,-.119,.204,3,2],
  [18.64,.487, .27,.105,1,3],
  [20.25,.438, .081,.157,3,3],
  [21.65,.545,-.351,.09,0,1],
  [23.87,.466, .02,.185,2,2],
  [25.91,.52, .22,.108,1,4],
  [27.39,.45,-.149,.185,3,3],
  [29.14,.44, .096,.118,2,2],
  [31.44,.45,-.058,.177,3,2],
];
// Dark passages crop the frame before, during and just after a lit flight.
const eclipses = [
  [.30,.956,.301,.569], [3.46,1.024,.231,.668], [5.84,.97,.39,.375],
  [8.37,1.38,.142,.765], [10.91,.96,.307,.536], [11.88,1.04,-.404,.404],
  [14.57,1.01,-.235,.609], [17.76,1.266,.143,.808], [21.27,.985,-.385,.413],
  [22.74,1.25,.414,.64], [24.60,.885,-.12,.355], [26.11,1.29,.074,.72],
  [28.10,1.04,-.306,.464], [30.16,1.19,.196,.567], [32.16,.962,.375,.414],
];
const NEAR=solos.reduce((n,s)=>n+1+s[5],0)+eclipses.length+24;
export {NEAR};
export const COUNT=NEAR+142, STRIDE=16;
const LENGTH=33.4;
const wrap=(x:number,n:number)=>x-n*Math.floor(x/n+.5);
interface Call {
  id: number; x: number; y: number; goalX: number; goalY: number;
  strength: number; weight: number; age: number; release: number; pulse: boolean;
}

export function flight() {
  const rng = mulberry32(7919);
  const live = new Float32Array(STRIDE * COUNT);
  const calls: Call[] = [];
  let strike = 0, played = 0;
  let time = 0, swell = 0, breath = 0, drift = 0, current = 0;
  let accent=0, lastOn=-10;
  let aim = .5, height = .5, lean = 0, pressure = 0;
  function noteOn(n: SceneRegistryNote) {
    if (!Number.isFinite(n.midi)) return;
    const pitch = .5+.5*Math.tanh((n.midi-62)/20), pulse = !!n.continuous;
    const x = unit(n.positioned ? n.x : undefined, .115 + pitch * .77);
    const y = unit(n.positioned ? n.y : undefined, .69 - pitch * .32);
    const prev = calls.find(c => c.id === n.midi && c.release < 0);
    if (prev) prev.release = 0;
    const velocity = unit(n.vel,.65);
    if (calls.length === 48) {
      const old = calls.findIndex(c => c.release >= 0);
      calls.splice(max(0,old),1);
    }
    strike = max(strike, velocity * (pulse ? .34 : 1));
    if (!pulse) {
      const paired=time-lastOn<.094;
      accent=paired ? min(1,max(velocity,accent)+.20) : velocity;
      if (!paired) lastOn=time;
    }
    calls.push({id: n.midi, x, y, goalX:x, goalY:y, weight:0,
      strength:(.22+.78*velocity)*(pulse ? .38 : 1), age:0, release:-1, pulse});
  }

  // A shared gust is carried through the flock. Its reach depends on touch.
  // Hold the lift after the leading edge of the gust has gone past.
  function gust(b: {heat:number; turn:number; lift:number}, x:number, y:number, dt:number) {
    let heat = 0, turn = 0, lift = 0;
    for (const c of calls) {
      const dx=x-c.x, dy=y-c.y;
      const r=Math.hypot(dx,dy*.63), reach=.13+.39*c.strength;
      const local=c.weight*exp(-r*r/(reach*reach));
      const edge=r-.82*c.age;
      const wave=c.weight*exp(-edge*edge*49-c.age*1.7);
      heat+=local+wave;
      turn+=wave+local*dx;
      lift+=local*dy+.13*wave;
    }
    b.turn+=(Math.tanh(turn)-b.turn)*(1-exp(-dt*6));
    b.lift+=(Math.tanh(lift)-b.lift)*(1-exp(-dt*5));
    b.heat+=(Math.tanh(heat)-b.heat)*(1-exp(-dt*16));
  }

  function part(at:number,speed:number,lane:number,span:number,tone:number,kind:number,phase:number) {
    const seed=rng.range(0,2*PI);
    return {at,speed,lane,span,tone,kind,phase,seed,
      yaw:rng.range(-.32,.32),rate:rng.range(1.03,1.43),bias:rng.range(.0,1.),
      turn:0,heat:0,lift:0,last:-1,px:0,py:0,prevQ:-10,angle:0};
  }
  const cast: ReturnType<typeof part>[]=[];
  for(const [at,speed,lane,span,tone,n] of solos){
    cast.push(part(at,speed,lane,span,tone,2,rng()*2));
    const above=rng()>.5 ? -1 : 1;
    for(let i=0;i<n;i++){
      const offset=[.38,.69,-.31,.94][i]*rng.range(.81,1.22);
      const across=above*[.115,-.076,.144,.21][i]*rng.range(.74,1.32);
      const size=span*[.714,.44,.35,.242][i];
      const value=i===0 && tone>=2 ? (tone===3?2:3) : i===1 ? 1 : 0;
      cast.push(part(at+offset,speed*rng.range(.88,1.01),lane+across,size,value,1,rng()*3));
    }
  }
  for(const [at,speed,lane,span] of eclipses)
    cast.push(part(at,speed,lane,span,0,3,rng()*3));
  for(let i=0;i<24;i++) cast.push(part(rng()*8.5,rng.range(.308,.603),rng.range(-.56,.57),rng.range(.061,.176),i%6===2 ? 1 : 0,0,rng()*3));
  // Stagger the medium flight when it meets the rising pair.
  const flock0=solos.reduce((n,b)=>n+b[5]+1,0)+eclipses.length;
  cast[flock0+6].at+=.94;
  cast[flock0+6].span*=.7;
  cast[flock0+10].at-=1.98;
  cast[flock0+10].span*=.68;
  cast[flock0+15].lane+=.085;
  cast[flock0+15].span*=.81;
  cast[flock0+20].at+=.92;
  cast[flock0+20].span*=.74;
  cast[flock0+22].at+=.28;
  cast[flock0+22].lane+=.053;
  cast[7].at-=.17;
  cast[flock0+22].span*=.82;
  // Far flights run in scalloped threads. One side of a stream may dip out
  // of sight for many drawings at a time behind ridges of paint.
  for(let k=0;k<8;k++) {
    const lane=[-.36,.267,-.037,.349,.073,-.198,.428,-.498][k];
    const speed=rng.range(.201,.30);
    const n=k<6?18:17;
    for(let i=0;i<n;i++) {
      const u=i/n;
      const offset=(.054+u*.083)*sin(4.8*u+k*3)+rng.range(-.062,.062);
      const at=k*1.633+(u-.5)*4.25+rng.range(-.2,.2)+.32*cos(u*8.48+k*2.52);
      cast.push(part(at,speed,lane+offset,rng.range(.009,.043),rng()>.72?1:0,-1,rng()*3));
    }
  }
  // Strong attacks get three different drawings. The middle one
  // carries the greatest distortion. Short notes leave the brush wet.
  let cut=0;
  function fly(aspect:number,dt:number) {
    const film=Math.floor(time*24+.0001);
    const age=Math.floor((time-lastOn)*24+.0001);
    cut=(age===0?.64:age===1?1:age===2?.56:age===3?.24:age===4?.07:0)*accent**1.52;
    const a=.55+.32*sin(.29*current)-.24*sin(.43*current-.4);
    const ca=cos(a), sa=sin(a);
    const aperture=min(aspect,1), widen=max(1,aspect/1.78);
    for(let i=0;i<cast.length;i++) {
      const b=cast[i], s=b.seed, j=i*STRIDE;
      const far=b.kind<0, close=b.kind===3, hero=b.kind===2;
      const cycle=b.kind>0 ? LENGTH : far ? 11.46 : 8.50;
      const speed=b.speed*widen;
      const qx=wrap(drift-b.at,cycle)*speed;
      if (Math.abs(qx)>2.22*widen) {
        live[j+2]=0; b.prevQ=-10; b.last=-1; b.heat=b.turn=b.lift=0; continue;
      }
      const wave=2.45*qx+.57*current;
      const ripple=4.8*qx-1.11*current;
      const swing=(far?.041:hero?.062:.047)*sin(3.1*qx+s+current*.34);
      const lane=b.lane*(.963+.197*breath)+swing+.041*lean;
      const qy=lane-.159*sin(wave)-.034*cos(ripple);
      const targetX=ca*qx-sa*qy, targetY=sa*qx+ca*qy;
      const restart=b.last<0 || Math.abs(b.prevQ-qx)>.74;
      const longitudinal=qx-b.prevQ;
      b.prevQ=qx;
      const slope=-.437*cos(wave)+.134*sin(ripple);
      const axis=a+Math.atan(slope);
      const follow=1-exp(-dt*9);
      // Align every stride with the local stroke. A bird can overtake,
      // bank or coast, but its forward speed never changes sign.
      if(restart) {b.px=targetX; b.py=targetY; b.angle=axis;}
      else {
        const vx=cos(axis),vy=sin(axis);
        const dx=targetX-b.px,dy=targetY-b.py;
        const along=clamp((dx*vx+dy*vy)*follow+longitudinal*(1.-follow),longitudinal*.77,longitudinal*1.26);
        const cross=clamp((dy*vx-dx*vy)*follow,-along*.275,along*.275);
        b.px+=vx*along-vy*cross;
        b.py+=vy*along+vx*cross;
        b.angle+=(axis+Math.atan2(cross,along)-b.angle)*follow;
      }
      const x=.5+b.px/aspect, y=.5-b.py;
      gust(b,x,y,dt);
      // Hold the distance covered as well as the pose. Fast cuts go
      // to ones. Elsewhere each group shares a pattern of twos and threes.
      const step=close?film:Math.floor((film+(i%2))*.5);
      if (!restart && b.last===step) continue;
      b.last=step;
      const poseTick=Math.floor((film+(i%2))/2);
      const rhythm=poseTick%9;
      const beat=poseTick-(rhythm===6?1:0)+(rhythm===3?.24:0);
      const cycleWing=close ? (b.phase+3.55+qx*.21+.34*(qx-.71*Math.tanh(qx/.71)))%3 :
        (beat/12*b.rate*(far?1.27:1.)+b.phase+4.5)%3;
      const phase=cycleWing<1.96?cycleWing%1:0;
      const sizeCurve=close?.70+.38*exp(-2.72*(qx+.22*cos(s))**2):
        .82+.24*cos(2.4*qx+s)+.114*b.heat;
      const span=aperture*b.span*sizeCurve;
      const light=clamp(.16+.1*breath+.25*pressure+.53*b.heat+.27*strike);
      const turn=.45*cos(2.73*qx+s+current*.42)+.31*b.turn;
      const previous=live[j+2];
      live[j]=x; live[j+1]=y; live[j+2]=1.26/span;
      live[j+3]=light;
      live[j+4]=b.yaw+.27*sin(s+qx*2.85+.51*current);
      live[j+5]=-.086*cos(s+.64*current)-.08*b.turn;
      live[j+6]=-1.24+turn*(hero?1.27:far?1.51:.96);
      live[j+7]=phase;
      live[j+8]=b.tone;
      live[j+9]=.62+.17*b.bias+.17*light;
      live[j+10]=-b.angle;
      live[j+11]=s;
      // Screen direction and local spacing for dry brush cuts.
      const stepLength=(1+.19*swell)*speed/24;
      live[j+12]=x-cos(b.angle)*stepLength/aspect;
      live[j+13]=y+sin(b.angle)*stepLength;
      live[j+14]=restart?live[j+2]:previous;
      live[j+15]=phase;
    }
  }

  function advance(dt: number, bpm: number, aspect: number) {
    const follow = 1 - exp(-dt * 24);
    let energy = 0, xSum = 0, ySum = 0, mass = 0;
    for (let i = calls.length - 1; i >= 0; i--) {
      const c = calls[i];
      c.x += (c.goalX - c.x) * follow; c.y += (c.goalY - c.y) * follow;
      c.age += dt;
      if (c.pulse && c.age >= .13 && c.release < 0) c.release = 0;
      if (c.release >= 0) c.release += dt;
      if (c.release > 2.4) { calls.splice(i, 1); continue; }
      c.weight = c.strength * (1 - exp(-c.age * 13)) * exp(-max(0, c.release - .1) * 2.45);
      xSum+=c.x*c.weight; ySum+=c.y*c.weight; mass+=c.weight;
      energy += c.strength * exp(-max(0, c.release) * 2);
    }
    if (mass > .01) {
      // The centroid of a chord moves a single current, regardless of note order.
      const speed = 1-exp(-dt*8);
      aim += (xSum/mass-aim)*speed; height += (ySum/mass-height)*speed;
    }
    const target = Math.tanh(mass*.94);
    pressure += (target-pressure)*(1-exp(-dt*(target>pressure ? 9 : 2.6)));
    lean += ((aim-.5)*2*pressure-lean)*(1-exp(-dt*3.6));
    swell += (1 - exp(-energy) - swell) * (1 - exp(-dt * 4));
    // A chord opens the whole flight more slowly than the individual turns.
    // Let the space close on a longer exhale, even after the last note lifts.
    breath += (swell - breath) * (1 - exp(-dt * (swell > breath ? 1.7 : .66)));
    strike *= exp(-dt * 2.95);
    const beats = dt * (Number.isFinite(bpm) ? clamp(bpm, 40, 220) : 100) / 60;
    time += dt;
    // A sustained phrase brings up the next colour. Let a transition
    // already in progress finish even when the last note is released.
    played += beats * (played%8 >= 5.75 ? 1 : min(1,1.23*swell));
    // The paint keeps flowing in silence. Dense playing quickens it gradually.
    current += dt * (.64 + .41*breath);
    drift += dt * (1 + .19 * swell);
    fly(aspect, dt);
  }
  return {
    get slash(){return cut;},
    live, advance, noteOn,
    get played() { return played; }, get attack() { return strike; }, get current() {return current;},
    get time() {return time;}, get energy() {return breath;},
    get x() {return aim;}, get y() {return height;}, get pressure() {return pressure;},
    noteOff(id: number) { for (const c of calls) if (c.id === id && c.release < 0) c.release = 0; },
    move(id: number, x: number, y: number) {
      for (const c of calls) if (c.id === id && c.release < 0) { c.goalX = unit(x, c.goalX); c.goalY = unit(y, c.goalY); }
    },
    clear() { calls.length=0; strike=pressure=lean=accent=cut=0; lastOn=-10; },
  };
}
