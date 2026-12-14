// The colour deal (note-deal.js): eight hand-curated deals, each readable on the Display's panel with its
// neighbours apart, and six track pairs (one per track a desktop song can use) that read as solid blocks on the band
// with readable letters, every two apart; the first two exactly as approved.
const assert=require('node:assert/strict');
const warnings=[],store=new Map();
const context={location:{search:''},
  sessionStorage:{getItem:k=>store.has(k)?store.get(k):null,setItem:(k,v)=>store.set(k,String(v))}};
// The deal is remembered through the app's storage layer (storage.ts displayDeal) over this fake sessionStorage.
const {createStorage}=require('./lib/core.cjs').storage;context.NoteStorage=createStorage({session:()=>context.sessionStorage});
// src/ui/note-deal.ts: each page (here a stand-in with its location and storage) gets its own deal.
require('./lib/core.cjs');const {createNoteDeal}=require('../src/ui/note-deal.js');
const load=page=>{const warn=console.warn;console.warn=m=>warnings.push(m);try{return createNoteDeal(page);}finally{console.warn=warn;}};
// Tracks 1 and 2 of each deal, as approved on 2026-11-09 (they never change).
const APPROVED={sunny:[['sunny','royal'],['skyblue','navy']],sky:[['skyblue','navy'],['pink','royal']],gold:[['gold','offblack'],['skyblue','navy']],
  hot:[['hotpink','offblack'],['sunny','royal']],grass:[['grass','offblack'],['pink','forest']],pink:[['pink','royal'],['sunny','offblack']],
  night:[['gold','offblack'],['pink','royal']],poster:[['hotpink','offblack'],['skyblue','navy']]};
const D=load(context),{INK,PAIRS,DEALS,ROLES,NEIGHBOURS,PANEL,BAND,contrast,labelTint,holds}=D;
assert.equal(warnings.length,0,'no deal may break its rules: '+warnings.join('; '));
assert(DEALS.length>=6&&DEALS.length<=10,'six to ten hand-curated deals');
assert.equal(new Set(DEALS.map(d=>d.id)).size,DEALS.length,'deal ids are unique');
assert(contrast('#ffffff','#141414')>18&&Math.abs(contrast('#3e9b41','#141414')-5.24)<.01,'contrast is the WCAG ratio');
for(const d of DEALS){
  assert.deepEqual([...holds(d)],[],d.id+' holds');
  for(const r of ROLES){assert(d[r]!=='vermilion',d.id+': vermilion is record\'s');assert(contrast(INK[d[r]],PANEL)>=4.5,d.id+': '+r+' below 4.5:1');}
  assert(labelTint(INK[d.labels])<=.62,d.id+': labels need too strong a tint to read at 3:1');
  NEIGHBOURS.forEach((r,i)=>{if(i)assert.notEqual(d[r],d[NEIGHBOURS[i-1]],d.id+': '+r+' shares its neighbour\'s ink');});
  for(const r of ['on','loop','metronome'])assert(contrast(INK[d[r]],D.face(INK[d[r]]))>=3,d.id+': '+r+' reads on its lit face');
  assert.equal(d.tracks.length,6,d.id+': six track pairs');
  assert.deepEqual(d.tracks.slice(0,2),APPROVED[d.id],d.id+': Tracks 1 and 2 keep their approved pairs');
  for(const [bg,fg] of d.tracks){
    assert(PAIRS[bg]&&PAIRS[bg].includes(fg),d.id+': '+bg+'/'+fg+' is a La Duelle pair');
    assert(contrast(INK[fg],INK[bg])>=4.5,d.id+': '+bg+'/'+fg+' letters read at 4.5:1');
    for(const band of BAND)assert(contrast(INK[bg],band)>=3,d.id+': '+bg+' reads as a block on '+band);
    assert.notEqual(bg,'vermilion',d.id+': vermilion is record\'s');
  }
  const rgb=h=>[1,3,5].map(i=>parseInt(h.slice(i,i+2),16)),dist=(a,b)=>Math.hypot(...rgb(INK[a]).map((v,i)=>v-rgb(INK[b])[i]));
  d.tracks.forEach(([a],i)=>d.tracks.slice(0,i).forEach(([b],j)=>assert(dist(a,b)>=100,d.id+': Track '+(i+1)+' ('+a+') is clearly apart from Track '+(j+1)+' ('+b+')')));
  for(const [bg] of d.tracks)assert(!['cream','white'].includes(bg),d.id+': cream and white are the playhead\'s and the ring\'s');
  // The ring (note-timeline.ts: sunny, or white beside a sunny block) is the same over six tracks as over the first two.
  assert.equal(d.tracks.some(([bg])=>bg==='sunny'),d.tracks.slice(0,2).some(([bg])=>bg==='sunny'),d.id+': a later block never changes the ring');
  assert(!d.tracks.slice(2).some(([bg])=>bg==='grass'),d.id+': a later block is never the Drums lane\'s first pattern ink (grass)');
  assert(d.tracks.some(([bg])=>ROLES.some(r=>d[r]===bg)),d.id+': a track echoes the Display');
}
// Rules catch a bad deal: a clashing neighbour, an unreadable label ink, a muddy block, an uncurated pair.
const bad=Object.assign({},DEALS[0],{sound:DEALS[0].visual,labels:'grass',tracks:[['skyblue','navy'],['royal','sunny'],['pink','royal'],['grass','offblack']]});
const broken=holds(bad).join('; ');
for(const rule of ['shares its neighbour','labels need','royal does not read'])assert(broken.includes(rule),'holds() must report: '+rule+' ('+broken+')');
assert(holds(Object.assign({},DEALS[0],{tracks:[['sunny','pink'],['skyblue','navy'],['pink','royal'],['grass','offblack']]})).some(b=>b.includes('not a curated pair')),'uncurated pairs are refused');
// Four pairs, every two apart, no cream or white block, no later sunny taking the ring.
assert(holds(Object.assign({},DEALS[0],{tracks:DEALS[0].tracks.slice(0,2)})).some(b=>b.includes('6 track pairs')),'two pairs are too few');
assert(holds(Object.assign({},DEALS[0],{tracks:[...DEALS[0].tracks.slice(0,3),['pink','offblack']]})).some(b=>b.includes('Track 4 is too like Track 3')),'a later pair too like another is refused');
assert(holds(Object.assign({},DEALS[0],{tracks:[...DEALS[0].tracks.slice(0,3),['cream','royal']]})).some(b=>b.includes('cream is the playhead')),'a cream block is refused');
assert(holds(Object.assign({},DEALS[0],{tracks:[...DEALS[0].tracks.slice(0,3),['grass','offblack']]})).some(b=>b.includes('the Drums lane')),'a later grass block is refused');
assert(holds(Object.assign({},DEALS[1],{tracks:[...DEALS[1].tracks.slice(0,3),['sunny','royal']]})).some(b=>b.includes('take the ring')),'a later sunny block is refused where the first two have none');
// The per-load choice: ?deal pins; otherwise never last load's deal, remembered for the next.
const pinned=D.deal('gold');assert.equal(pinned.id,'gold');assert.equal(pinned.ink('visual'),INK.white);
assert.deepEqual(JSON.parse(JSON.stringify(pinned.tracks)),[{bg:INK.gold,fg:INK.offblack,name:'gold/offblack'},{bg:INK.skyblue,fg:INK.navy,name:'skyblue/navy'},
  {bg:INK.pink,fg:INK.royal,name:'pink/royal'},{bg:INK.hotpink,fg:INK.offblack,name:'hotpink/offblack'},
  {bg:INK.teal,fg:INK.offblack,name:'teal/offblack'},{bg:INK.violet,fg:INK.offblack,name:'violet/offblack'}]);
assert.equal(D.deal(3).id,DEALS[3].id,'an index pins too');
for(let i=0;i<20;i++){
  const last=store.get('note.display-deal.v1'),fresh=load({location:{search:''},NoteStorage:context.NoteStorage});
  const id=fresh.current.id;if(i)assert.ok(last,'the last deal is remembered');assert.notEqual(id,last,'a load never repeats the last deal');assert.equal(fresh.current.id,id,'one deal per load');
}
{const fresh=load({location:{search:'?deal=night'},NoteStorage:context.NoteStorage});assert.equal(fresh.current.id,'night','?deal= pins the page\'s deal');}
console.log('PASS note deal: '+DEALS.length+' curated deals; Display inks readable, labels a quiet 3:1 tint, neighbours apart; six track pairs (the first two as approved) curated, letters 4.5:1, blocks 3:1 on the band, every two apart, echoing the Display; per-load choice never repeats, ?deal pins');
