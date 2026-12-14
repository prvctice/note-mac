// Linear drift and spin have different water drag: a ball can keep turning after
// its travel slows. Exact exponential integration is stable across frame rates.
/** A ball's drift (v), spin (w) and this frame's travel (d) and roll (r), per world axis. */
export interface BallMotion { vx: number; vz: number; wx: number; wz: number; dx: number; dz: number; rx: number; rz: number }
export function createBallMotion(): BallMotion{return {vx:0,vz:0,wx:0,wz:0,dx:0,dz:0,rx:0,rz:0};}
export function pushBall(m: BallMotion,dx: number,dz: number,dt: number,radius: number){
 dt=Math.max(.008,Math.min(.1,dt));
 const speed=Math.hypot(dx,dz)/dt,limit=speed>3?3/speed:1;
 const vx=dx/dt*limit,vz=dz/dt*limit,blend=1-Math.exp(-dt*22);
 m.vx+=(vx-m.vx)*blend;m.vz+=(vz-m.vz)*blend;
 m.wx+=(vz/radius*.85-m.wx)*blend;m.wz+=(-vx/radius*.85-m.wz)*blend;
}
export function stepBall(m: BallMotion,dt: number,held=false,paused=false){
 dt=Math.max(0,Math.min(.05,dt));
 const linear=1.6,angular=held?(paused?10:0):.65;
 const ld=Math.exp(-linear*dt),ad=Math.exp(-angular*dt);
 m.dx=held?0:m.vx*(1-ld)/linear;m.dz=held?0:m.vz*(1-ld)/linear;
 const travel=angular?(1-ad)/angular:dt;
 m.rx=m.wx*travel;m.rz=m.wz*travel;
 if(!held){m.vx*=ld;m.vz*=ld;}else if(paused){m.vx*=ad;m.vz*=ad;}
 m.wx*=ad;m.wz*=ad;
 return m;
}
