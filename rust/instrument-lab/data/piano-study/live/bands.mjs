// bands.mjs: third-octave band energies 0-120 ms after the strike, both channels' power.
import {readWav} from './wav.mjs';
function fft(re,im){const n=re.length;for(let i=1,j=0;i<n;i++){let b=n>>1;for(;j&b;b>>=1)j^=b;j^=b;if(i<j){[re[i],re[j]]=[re[j],re[i]];[im[i],im[j]]=[im[j],im[i]];}}
 for(let len=2;len<=n;len<<=1){const a=-2*Math.PI/len,wr=Math.cos(a),wi=Math.sin(a);for(let i=0;i<n;i+=len){let cr=1,ci=0;for(let k=0;k<len/2;k++){const ur=re[i+k],ui=im[i+k],vr=re[i+k+len/2]*cr-im[i+k+len/2]*ci,vi=re[i+k+len/2]*ci+im[i+k+len/2]*cr;re[i+k]=ur+vr;im[i+k]=ui+vi;re[i+k+len/2]=ur-vr;im[i+k+len/2]=ui-vi;const t=cr*wr-ci*wi;ci=cr*wi+ci*wr;cr=t;}}}}
export const CENTRES=[...Array(28)].map((_,i)=>31.25*Math.pow(2,i/3)); // 31 Hz .. 16 kHz
export function strike(w){ const [L,R]=[w.ch[0],w.ch[1]??w.ch[0]]; let pk=0; for(const v of L) pk=Math.max(pk,Math.abs(v));
  const first=L.findIndex(v=>Math.abs(v)>pk*0.01); const a0=Math.max(0,first-960); const fr=[];
  for(let i=0;i<400;i++){let s=0;for(let j=a0+i*48;j<a0+i*48+48;j++) s+=(L[j]??0)**2+(R[j]??0)**2; fr.push(s);}
  const top=Math.max(...fr); return a0+fr.findIndex(e=>e>top*0.01)*48; }
export function bands(path, t0=0, len=0.12){ const w=readWav(path); const on=strike(w)+Math.round(t0*w.rate); const n=Math.round(len*w.rate);
  const N=1<<Math.ceil(Math.log2(n)); const out=new Float64Array(CENTRES.length);
  for(const c of w.ch.slice(0,2)){ const re=new Float64Array(N), im=new Float64Array(N);
    for(let i=0;i<n;i++){ const wv=0.5-0.5*Math.cos(2*Math.PI*(i+0.5)/n); re[i]=(c[on+i]??0)*wv; }
    fft(re,im); for(let k=1;k<N/2;k++){ const f=k*w.rate/N; const b=Math.round(3*Math.log2(f/31.25)); if(b>=0&&b<CENTRES.length) out[b]+=re[k]*re[k]+im[k]*im[k]; } }
  return [...out].map(x=>10*Math.log10(x/ (w.ch.length>1?2:1) +1e-30)); }
if (process.argv[1]?.split('/').pop() === 'bands.mjs') { for(const p of process.argv.slice(2)) console.log(bands(p).map(x=>x.toFixed(1)).join(' ')); }
