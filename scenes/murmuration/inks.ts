/* La Duelle poster inks. In each set the lit birds are a curated partner of
   the ground. The next coat enters along the painted edges as a phrase builds. */
import {inkRGB, type InkName} from '../clouds/looks-ink.js';
import {PAIRS} from '../clouds/ink-deals.js';
import {mulberry32} from '../gl/random.js';

export const COATS: readonly (readonly InkName[])[] = [
  // ground, light, shadow, second flock, return, tips
  ['royal', 'cream', 'forest', 'vermilion', 'skyblue', 'sunny'],
  ['forest', 'pink', 'navy', 'gold', 'grass', 'cream'],
  ['plum', 'gold', 'crimson', 'pink', 'hotpink', 'sunny'],
  ['crimson', 'skyblue', 'plum', 'cream', 'pink', 'gold'],
  ['navy', 'sunny', 'royal', 'hotpink', 'skyblue', 'white'],
];

function oneWind(start: number) {
  const rng = mulberry32(Math.floor(start*0x100000000));
  const order = COATS.map(names => new Float32Array(names.flatMap(inkRGB)));
  // Keep the opening image. Each other pairing gets a turn before a repeat.
  for (let i = order.length-1; i > 1; i--) {
    const j = rng.int(1,i);
    [order[i],order[j]] = [order[j],order[i]];
  }
  const openings = order.map((_, i) => [i===0 ? 1 : 0, i===order.length-1 ? 1 : 0]);
  return (played: number) => {
    const page = Math.floor(played/8), t = Math.max(0, (played%8-5.75)/2.25);
    const n = page%order.length;
    return {from:order[n], to:order[(n+1)%order.length], cobalt:openings[n], mix:t*t*(3-2*t)};
  };
}

// Shader modes 0–3 are individual scores. Flow moves between them.
const moods = ['one-wind', 'brass', 'paper-moon', 'after-hours', 'flow'];
export function moodIndex(settings: unknown) {
  const mood = (settings as {murmurationMood?: unknown} | null)?.murmurationMood;
  return typeof mood === 'string' ? Math.max(0, moods.indexOf(mood)) : 0;
}

// Paper, body of the light cel, counter colour, cut edge, reflected light, wet light.
// The two broad masses make a Duelle pairing. Each phrase hands a colour to the next.
const racks: readonly (readonly (readonly InkName[])[])[]=[
 [
  ['vermilion','cream','royal','sunny','pink','sunny'],
  ['sunny','skyblue','royal','vermilion','gold','vermilion'],
  ['navy','cream','sunny','hotpink','royal','sunny'],
  ['hotpink','skyblue','navy','sunny','crimson','sunny'],
  ['pink','cream','royal','vermilion','skyblue','sunny'],
 ],[
  ['pink','cream','forest','crimson','skyblue','crimson'],
  ['cream','pink','forest','vermilion','gold','crimson'],
  ['cream','skyblue','royal','vermilion','skyblue','vermilion'],
  ['skyblue','cream','crimson','pink','cream','pink'],
  ['pink','skyblue','crimson','forest','cream','forest'],
 ],[
  ['navy','skyblue','gold','skyblue','plum','gold'],
  ['plum','pink','gold','cream','crimson','gold'],
  ['plum','cream','pink','skyblue','navy','skyblue'],
  ['forest','skyblue','pink','gold','royal','gold'],
  ['forest','cream','skyblue','pink','navy','pink'],
 ]
];
export function inks(start:number) {
 const classic=oneWind(start);
 const wheel=racks.map(rack=>rack.map(spec=>{
   const [ground, , partner]=spec;
   if(!PAIRS[ground].includes(partner)) throw new Error('Invalid pair '+ground+' / '+partner);
   return new Float32Array(spec.flatMap(inkRGB));
 }));
 // Flow shares the same musical clock and eight-beat phrasing as the
 // original. A rest lets the last change settle, then holds the paper.
 const old=(page:number)=>{
   const coat=classic(8*page);
   return {mode:0,ink:coat.from,opening:coat.cobalt[0]};
 };
 const spot=(mode:number,step:number)=>({mode,ink:wheel[mode-1][step],opening:0});
 const book=[
   old(0),old(1),spot(2,1),spot(1,0),spot(3,0),
   spot(3,1),spot(2,0),spot(1,4),spot(1,1),spot(2,2),
   spot(3,2),old(2),spot(2,3),spot(1,3),spot(3,3)
 ];
 return (played:number,index=0)=>{
   if(index===4){
     const n=Math.floor(played/8)%book.length;
     const from=book[n],to=book[(n+1)%book.length];
     const u=Math.min(1,Math.max(0,(played%8-5.75)/2.25));
     const weight=from.mode===to.mode ? u*u*(3-2*u) : u;
     return {from:from.ink,to:to.ink,mode:from.mode,incoming:to.mode,
       mix:weight,cobalt:[from.opening,to.opening]};
   }
   if(!index)return {...classic(played),mode:0,incoming:0};
   const row=wheel[index-1], page=Math.floor(played/8);
   const u=Math.min(1,Math.max(0,(played%8-5.75)/2.25));
   return {from:row[page%row.length],to:row[(page+1)%row.length],mix:u*u*(3-2*u),cobalt:[0,0],mode:index,incoming:index};
 };
}
