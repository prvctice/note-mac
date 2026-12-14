import assert from 'node:assert/strict';
import {SHOTS} from '../scenes/signal/shots.js';
import {createPlaylist,makeShotOrder} from '../scenes/signal/playlist.js';
function seeded(n){return()=>((n=Math.imul(n,1664525)+1013904223>>>0)/4294967296);}
for(let seed=1;seed<=100;seed++){
 const order=makeShotOrder(seeded(seed));
 assert.equal(new Set(order).size,66,'Every shot appears exactly once');
 assert.equal(new Set(order.slice(0,48).map(i=>SHOTS[i].family)).size,48,'All originals precede alternate excerpts');
 assert(new Set(order.slice(0,12).map(i=>SHOTS[i].category)).size>=5,'Opening has a wide range of subjects');
 for(let i=1;i<48;i++)assert.notEqual(SHOTS[order[i]].category,SHOTS[order[i-1]].category,'Neighboring originals contrast');
 const data=new Map(),storage={getItem:k=>data.get(k),setItem:(k,v)=>data.set(k,v)};
 const p=createPlaylist({storage,random:seeded(seed)});p.remember();const first=p.current();
 const visited=[first];for(let i=1;i<66;i++){const preload=p.peek();visited.push(p.advance());assert.equal(p.current(),preload,'Preload and actual cut agree');}
 assert.equal(new Set(visited).size,66,'Playback completes the entire collection before repeating');
 const next=p.peek();assert.notEqual(SHOTS[next].family,SHOTS[p.current()].family,'New pass avoids repeating the last original');
 const restored=createPlaylist({storage,random:seeded(seed+200)});assert.equal(restored.position(),0,'Reload across cycle boundary starts a fresh pass');
 p.advance();const current=p.current();p.advance(-1);assert.equal(p.current(),visited.at(-1),'Back crosses into the previous pass');p.advance();assert.equal(p.current(),current,'Forward retraces the same next pass');
 p.advance();const expected=p.peek();const reload=createPlaylist({storage,random:seeded(seed+400)});assert.equal(reload.current(),expected,'Reload continues after the last displayed shot');
}
const broken=createPlaylist({storage:{getItem:()=>'{invalid',setItem:()=>{throw Error('blocked');}},random:seeded(9)});broken.remember();broken.advance();assert(Number.isInteger(broken.current()));
for(const s of SHOTS){assert(s.start>=0&&s.end>s.start);assert(s.minHold<s.end-s.start);assert(s.end-s.start<=5.51);}
console.log('PASS 100 shuffled passes: all 66 shots, 48 originals first, varied opening, contrasting neighbors, preloading, wrap/back, reload continuation and unavailable storage');
