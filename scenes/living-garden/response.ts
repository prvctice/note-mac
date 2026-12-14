// Immediate musical gestures are independent of the slower falling-water simulation.
/** One note's wave across the garden: where (0..1 screen), its age in seconds, strength and register (0 low..1 high). */
export interface ResponseWave { x: number; y: number; age: number; strength: number; register: number }
/** The gesture step() returns: overall energy, the last note's tone (pitch class / 12), the live waves and the low/mid/high voice mix. */
export interface MusicalGesture { energy: number; tone: number; waves: ResponseWave[]; voices?: number[] }
export function createMusicalResponse() {
  const held=new Map<number | string, {strength: number; register: number}>(),waves: ResponseWave[]=[];
  let energy=0,tone=.5;
  function press(id: number | string,pitch: number,velocity=0.7,x=.5,y=.5){
    const strength=Math.max(.05,Math.min(1,velocity));
    const register=Math.max(0,Math.min(1,(pitch-48)/36));
    held.set(id,{strength,register});tone=((pitch%12)+12)%12/12;
    waves.unshift({x,y,age:0,strength,register});if(waves.length>8)waves.pop();
    energy=Math.min(1,Math.max(energy,strength)+.15);
  }
  function release(id: number | string){held.delete(id);}
  function releaseAll(){held.clear();}
  function step(dt: number): MusicalGesture{
    for(const wave of waves)wave.age+=dt;
    while(waves.length&&waves.at(-1)!.age>4)waves.pop();
    const attack=waves.reduce((sum,w)=>sum+w.strength*Math.exp(-w.age*1.65),0);
    const sustain=Math.min(.6,[...held.values()].reduce((a,b)=>a+b.strength*.28,0));
    energy=Math.min(1,attack+sustain);
    const voices=[0,0,0];
    function add(register: number,strength: number){voices[0]+=strength*Math.max(0,1-register*2);voices[1]+=strength*(1-Math.abs(register*2-1));voices[2]+=strength*Math.max(0,register*2-1);}
    for(const w of waves)add(w.register,w.strength*Math.exp(-w.age*1.65));
    for(const h of held.values())add(h.register,h.strength*.28);
    const total=Math.max(1,voices.reduce((a,b)=>a+b,0));
    return {energy,tone,waves,voices:voices.map(v=>v/total)};
  }
  return {press,release,releaseAll,step};
}
