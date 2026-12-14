// Pass 5 measurement tool (with wav.mjs, bands.mjs): node harm.mjs rec|<tag>
// writes harm-<tag>.json; hammer-partials.json is its recording output, rounded.
// harm.mjs: per sampled key and layer, each partial's energy 20-150 ms after the strike (bins within
// +-W Hz of the partial), the same bins' floor (130 ms ending 0.7 s before the file's end), and the
// residual (non-partial) energy per third-octave band. Recording or engine renders (tag; with
// VOICE=1 the render-lab.sh voice renders p8/n/<tag>-voice-<k>-<L>.wav).
import fs from 'fs'; import {readWav} from './wav.mjs'; import {strike, CENTRES} from './bands.mjs';
const W=new URL('../../../../../', import.meta.url).pathname.replace(/%20/g, ' ');
const A=JSON.parse(fs.readFileSync(W+'rust/instrument-lab/data/piano-study/bake/analysis.json'));
const by={}; for(const t of A) (by[t.midi]??={})[t.layer]=t;
function fft(re,im){const n=re.length;for(let i=1,j=0;i<n;i++){let b=n>>1;for(;j&b;b>>=1)j^=b;j^=b;if(i<j){[re[i],re[j]]=[re[j],re[i]];[im[i],im[j]]=[im[j],im[i]];}}
 for(let len=2;len<=n;len<<=1){const a=-2*Math.PI/len,wr=Math.cos(a),wi=Math.sin(a);for(let i=0;i<n;i+=len){let cr=1,ci=0;for(let k=0;k<len/2;k++){const ur=re[i+k],ui=im[i+k],vr=re[i+k+len/2]*cr-im[i+k+len/2]*ci,vi=re[i+k+len/2]*ci+im[i+k+len/2]*cr;re[i+k]=ur+vr;im[i+k]=ui+vi;re[i+k+len/2]=ur-vr;im[i+k+len/2]=ui-vi;const t=cr*wr-ci*wi;ci=cr*wi+ci*wr;cr=t;}}}}
function spec(w,on,len){ const N=8192; const P=new Float64Array(N/2);
  for(const c of w.ch.slice(0,2)){ const re=new Float64Array(N),im=new Float64Array(N); for(let i=0;i<len;i++) re[i]=(c[on+i]??0)*(0.5-0.5*Math.cos(2*Math.PI*(i+0.5)/len));
    fft(re,im); for(let k=0;k<N/2;k++) P[k]+=(re[k]**2+im[k]**2)/2; } return {P, df:w.rate/N}; }
export function partialsOf(k){ const t=by[k][11]; const f0=t.series.f0_hz, B=t.series.b; const pk=new Map(t.series.peaks.map(p=>[p[0],p[1]]));
  const out=[]; for(let n=1;n<=120;n++){ const hz=pk.get(n)??n*f0*Math.sqrt(1+B*n*n); if(hz>16000) break; out.push({n,hz}); } return out; }
export function measure(path, k){ const w=readWav(path); const on=strike(w)+Math.round(0.02*w.rate), len=Math.round(0.13*w.rate);
  const S=spec(w,on,len), F=spec(w,w.ch[0].length-len-Math.round(0.7*w.rate),len);
  const ps=partialsOf(k); const used=new Uint8Array(S.P.length); const Wd=Math.max(20, 0); const parts=[];
  const sp=ps.length>1? ps[1].hz-ps[0].hz : 1e9;
  for(const p of ps){ const half=Math.min(Wd, 0.45*sp); let e=0,f=0; for(let b=Math.max(1,Math.floor((p.hz-half)/S.df)); b<=Math.ceil((p.hz+half)/S.df) && b<S.P.length; b++){ e+=S.P[b]; f+=F.P[b]; used[b]=1; }
    // the same width midway to the next partial: the attack's noise between partials
    const mid=p.hz+0.5*sp; let g=0; for(let b=Math.max(1,Math.floor((mid-half)/S.df)); b<=Math.ceil((mid+half)/S.df) && b<S.P.length; b++) g+=S.P[b];
    parts.push({n:p.n, hz:p.hz, y:10*Math.log10(e+1e-30), floor:10*Math.log10(f+1e-30), between:10*Math.log10(g+1e-30)}); }
  const res=new Array(CENTRES.length).fill(0), rfl=new Array(CENTRES.length).fill(0);
  for(let b=1;b<S.P.length;b++){ if(used[b]) continue; const i=Math.round(3*Math.log2(b*S.df/31.25)); if(i>=0&&i<CENTRES.length){res[i]+=S.P[b]; rfl[i]+=F.P[b];} }
  return {parts, res:res.map(x=>10*Math.log10(x+1e-30)), resFloor:rfl.map(x=>10*Math.log10(x+1e-30))}; }
if(process.argv[1]?.endsWith('harm.mjs')){
  const tag=process.argv[2]; const P=W+'artifacts/piano-live/'; const names=['C','Db','D','Eb','E','F','Gb','G','Ab','A','Bb','B']; const out={};
  for(let k=21;k<=105;k+=3){ const nm=names[k%12]+(Math.floor(k/12)-1); out[k]={};
    // rec16: all sixteen layers of the reference (pass 6; artifacts/piano-reference, converted to ref16/)
    for(const L of tag==='rec16'?[...Array(16)].map((_,i)=>i+1):[3,7,11,15]){ const path= tag==='rec'? P+`notes/r12-${nm}-${L}.wav` : tag==='rec16'? P+`ref16/${nm}v${L}.wav` : (process.env.VOICE ? P+`p8/n/${tag}-voice-${k}-${L}.wav` : P+`p4/${tag}-${k}-${L}.wav`); if(!fs.existsSync(path)) continue; out[k][L]=measure(path,k); } }
  fs.writeFileSync(`harm-${tag}.json`, JSON.stringify(out)); console.log('ok', tag);
}
