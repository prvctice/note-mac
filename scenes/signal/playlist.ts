import {SHOTS} from './shots.js';
import type {WebStorageLike} from '../../src/core/storage.js';
const key='note.signal.mix.v2';
const family=(i: number)=>SHOTS[i].family;
const category=(i: number)=>SHOTS[i].category;

// Exhaust different original takes before returning to another excerpt of one.
// Within that constraint, separate similar subjects and palettes.
export function makeShotOrder(random: () => number=Math.random,recent: number[]=[]): number[]{
 const remaining=SHOTS.map((_,i)=>i),order: number[]=[],uses=new Map<string, number>();
 while(remaining.length){
  const minimum=Math.min(...remaining.map(i=>uses.get(family(i))||0));
  const families=new Map<string, string>();
  remaining.filter(i=>(uses.get(family(i))||0)===minimum).forEach(i=>families.set(family(i),category(i)));
  const counts=new Map<string, number>();for(const c of families.values())counts.set(c,(counts.get(c)||0)+1);
  const history=[...recent,...order];let selected=-1,best=Infinity;
  for(const i of remaining){
   if((uses.get(family(i))||0)!==minimum)continue;
   const last=history.at(-1),prior=history.at(-2);
   // Do not use up all the contrasting shots and leave a tail of forest clips.
   const room=families.size-1;
   const stranded=[...counts].some(([c,n])=>n-(c===category(i)?1:0)>Math.floor((room+(c===category(i)?0:1))/2));
   const score=(stranded?5000:0)+(last!==undefined&&category(i)===category(last)?100:0)
    +(prior!==undefined&&category(i)===category(prior)?8:0)
    +(history.slice(-8).some(j=>family(j)===family(i))?1000:0)
    +history.slice(-10).filter(j=>category(j)===category(i)).length*3+random()*4;
   if(score<best){best=score;selected=i;}
  }
  order.push(selected);uses.set(family(selected),(uses.get(family(selected))||0)+1);
  remaining.splice(remaining.indexOf(selected),1);
 }
 return order;
}
const valid=(order: unknown): order is number[]=>Array.isArray(order)&&order.length===SHOTS.length&&new Set(order).size===SHOTS.length&&order.every(i=>Number.isInteger(i)&&i>=0&&i<SHOTS.length);
export function createPlaylist({storage=null,random=Math.random}: {storage?: Pick<WebStorageLike, 'getItem' | 'setItem'> | null; random?: () => number}={}){
 let order: number[],previous: number[] | null=null,next: number[] | null=null,cursor=0,saved: {version?: number; order?: unknown; cursor: number} | null | undefined; // JSON; Number.isInteger checks cursor
 try{saved=JSON.parse(storage?.getItem(key)||'null');}catch{}
 if(saved?.version===2&&valid(saved.order)&&Number.isInteger(saved.cursor)&&saved.cursor>=0&&saved.cursor<SHOTS.length){
  order=saved.order;cursor=saved.cursor;
  // A new visit picks up after the last displayed shot, rather than replaying it.
  if(cursor<order.length-1)cursor++;else{previous=order;order=makeShotOrder(random,previous.slice(-8));cursor=0;}
 }else order=makeShotOrder(random);
 function remember(){try{storage?.setItem(key,JSON.stringify({version:2,order,cursor}));}catch{}}
 function peek(direction=1): number{
  if(direction<0)return cursor>0?order[cursor-1]:(previous||order).at(-1)!;
  if(cursor<order.length-1)return order[cursor+1];
  next??=makeShotOrder(random,order.slice(-8));return next[0];
 }
 return {
  current:()=>order[cursor],position:()=>cursor,remember,peek,
  advance(direction=1){
   if(direction<0){if(cursor>0)cursor--;else{next=order;order=previous||order;previous=null;cursor=order.length-1;}}
   else if(cursor<order.length-1)cursor++;
   else{next??=makeShotOrder(random,order.slice(-8));previous=order;order=next;next=null;cursor=0;}
   remember();return order[cursor];
  }
 };
}
