/* Shared surface math keeps rendered cushion dents and character contact aligned. */
export const MOUND_RADIUS=24;
export const MOUND_HEIGHT=6;
/** A dent in the cushion: where a body landed, how hard, and how long ago (seconds). */
export interface Impact {x:number;z:number;strength:number;age:number}
/** What stepRoll moves: a body rolling down the mound (side: which way it was pushed off). */
export interface RollBody {x:number;z:number;vx:number;vz:number;side:number;angle:number}
export type Cushion=ReturnType<typeof createCushion>;
export function createCushion(){
  const impacts:Impact[]=[];
  function hit(x:number,z:number,strength=1){if(impacts.length>=8)impacts.shift();impacts.push({x,z,strength,age:0});}
  function height(x:number,z:number){
    let y=6*(Math.sqrt(Math.max(.001,1-(x*x+z*z)/576))-1);
    for(const p of impacts){const r=Math.hypot(x-p.x,z-p.z);y-=p.strength*Math.exp(-p.age*2.9)*Math.cos(p.age*9)*Math.exp(-r*r/5.5)*.24;}
    return y;
  }
  function update(dt:number){for(let i=impacts.length-1;i>=0;i--){impacts[i].age+=dt;if(impacts[i].age>2.8)impacts.splice(i,1);}}
  return {impacts,hit,height,update,clear(){impacts.length=0;}};
}
export function stepRoll(body:RollBody,dt:number,height:(x:number,z:number)=>number){
  const gx=(height(body.x+.1,body.z)-height(body.x-.1,body.z))/.2;
  const gz=(height(body.x,body.z+.1)-height(body.x,body.z-.1))/.2;
  body.vx+=(-gx*9+body.side*2.4)*dt;
  body.vz+=(-gz*4+.22)*dt;
  const oldX=body.x,oldZ=body.z;body.x+=body.vx*dt;body.z+=body.vz*dt;
  body.angle+=Math.hypot(body.x-oldX,body.z-oldZ)/1.1;
}
export const cushionGLSL=`uniform vec4 cushionHits[8];
float cushionHeight(vec2 p){
  float h=6.*(sqrt(max(.001,1.-dot(p,p)/576.))-1.);
  for(int i=0;i<8;i++){vec4 hit=cushionHits[i];float r=length(p-hit.xy);
    h-=hit.w*exp(-hit.z*2.9)*cos(hit.z*9.)*exp(-r*r/5.5)*.24;
  }return h;
}
`;
