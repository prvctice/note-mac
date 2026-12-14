// fit-two-stage.mjs <ref.json> <law.json>: the two-stage laws from the
// recordings' fitted keys (held-out keys are never used).
// Each of ln(-prompt dB/s), ln(-after dB/s) and the knee (dB) is
//   g(key) + c v,   v = log2(f / 1 kHz),
// g a curve through the fitted keys (each key's power-weighted median over its partials
// and layers, after the frequency term; linear between them, flat past the
// ends), c one slope in frequency for the whole keyboard. Alternated to
// convergence.
import fs from 'node:fs';
const rows=JSON.parse(fs.readFileSync(process.argv[2])).filter(r=>r.role==='fitted');
// weighted median (weights: each partial's power at the strike, so the
// partials that carry the note's sound decide its key's value)
const wmed=(v,w)=>{const o=v.map((x,i)=>[x,w[i]]).sort((a,b)=>a[0]-b[0]); const tot=o.reduce((s,x)=>s+x[1],0); let acc=0; for(const [x,wi] of o){acc+=wi; if(acc>=tot/2) return x;} return o.at(-1)[0];};
function fit(sel,val){
  const pts=rows.filter(r=>isFinite(val(r))&&isFinite(r.f)&&sel(r)).map(r=>({k:r.key,v:Math.log2(r.f/1000),y:val(r),w:10**(r.l0/10)}));
  const keys=[...new Set(pts.map(p=>p.k))].sort((a,b)=>a-b);
  let c=0, g={};
  for(let it=0;it<20;it++){
    for(const k of keys){ const q=pts.filter(p=>p.k===k); g[k]=wmed(q.map(p=>p.y-c*p.v), q.map(p=>p.w)); }
    // slope: least squares of (y - g) on v, trimmed
    const r=pts.map(p=>({v:p.v, y:p.y-g[p.k]}));
    const sv=r.reduce((s,p)=>s+p.v,0)/r.length, sy=r.reduce((s,p)=>s+p.y,0)/r.length;
    c=r.reduce((s,p)=>s+(p.v-sv)*(p.y-sy),0)/r.reduce((s,p)=>s+(p.v-sv)**2,0);
  }
  const res=pts.map(p=>p.y-g[p.k]-c*p.v); const sd=Math.sqrt(res.reduce((s,x)=>s+x*x,0)/res.length);
  return {g, c, sd, n:pts.length};
}
const P=fit(r=>r.sp<-1, r=>Math.log(-r.sp)), A=fit(r=>r.sa<-0.3&&r.sa>-80, r=>Math.log(-r.sa)), K=fit(r=>r.knee<=0&&r.knee>-70, r=>r.knee);
const law={prompt:P, after:A, knee:K};
fs.writeFileSync(process.argv[3], JSON.stringify(law,null,1));
const at=(F,k)=>{const ks=Object.keys(F.g).map(Number).sort((a,b)=>a-b); if(k<=ks[0]) return F.g[ks[0]]; if(k>=ks.at(-1)) return F.g[ks.at(-1)]; let i=0; while(ks[i+1]<k) i++; const a=ks[i],b=ks[i+1]; return F.g[a]+(F.g[b]-F.g[a])*(k-a)/(b-a);};
console.log('frequency slopes: prompt', P.c.toFixed(3), 'after', A.c.toFixed(3), 'knee', K.c.toFixed(2), '; residual sd', P.sd.toFixed(2), A.sd.toFixed(2), K.sd.toFixed(1));
console.log('key: prompt dB/s at 1 kHz / after / knee dB');
console.log(Object.keys(P.g).map(k=>`${k}: ${(-Math.exp(at(P,k))).toFixed(0)}/${(-Math.exp(at(A,k))).toFixed(1)}/${at(K,k).toFixed(0)}`).join('  '));
