// tscompare.mjs <ref.json> <eng.json>: two-stage errors per register and role
import fs from 'node:fs';
const [a,b]=process.argv.slice(2).map(f=>JSON.parse(fs.readFileSync(f)));
const key=r=>`${r.key}/${r.layer}/${r.n}`; const E=new Map(b.map(r=>[key(r),r]));
const groups={};
for (const r of a) { const e=E.get(key(r)); if(!e) continue;
  const reg = r.key<45?'bass A0-G#2':r.key<69?'mid A2-G#4':r.key<87?'upper A4-D6':'top Eb6-A7';
  for (const g of [reg+' '+(r.role==='held-out'?'held-out':'fitted'), 'ALL '+(r.role==='held-out'?'held-out':'fitted')]) {
    const G=groups[g]??={sp:[],sa:[],kn:[],l0:[],tot:[]};
    if (isFinite(r.sp)&&isFinite(e.sp)) G.sp.push(e.sp-r.sp);
    if (isFinite(r.sa)&&isFinite(e.sa)) G.sa.push(e.sa-r.sa);
    if (isFinite(r.knee)&&isFinite(e.knee)) G.kn.push(e.knee-r.knee);
    if (isFinite(r.l0)&&isFinite(e.l0)) G.l0.push(e.l0-r.l0);
    // the level at 0.4 s, by the two lines: the measure of "sustains flat"
    const at=(x)=>x.l0+Math.max(x.sp*0.37, (isFinite(x.knee)?x.knee:-99)+(isFinite(x.sa)?x.sa*0.37:-99));
    if (isFinite(at(r))&&isFinite(at(e))) G.tot.push(at(e)-at(r));
  }
}
const st=v=>{ if(!v.length) return '   -   '; const m=v.reduce((s,x)=>s+x,0)/v.length; const mad=v.reduce((s,x)=>s+Math.abs(x),0)/v.length; return `${m.toFixed(1).padStart(6)} |${mad.toFixed(1).padStart(5)}|`;};
console.log('group                       n   prompt dB/s  after dB/s   knee dB     L0 dB      L(0.4s) dB   (mean |mean abs|, engine - recording)');
for (const [g,G] of Object.entries(groups).sort()) console.log(g.padEnd(26), String(G.sp.length).padStart(3), st(G.sp), st(G.sa), st(G.kn), st(G.l0), st(G.tot));
