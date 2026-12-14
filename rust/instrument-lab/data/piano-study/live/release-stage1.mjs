// First (felt) stage per partial: times to -3, -10, -20 dB re key-up, and the slope -3..-20 dB.
// node stage1.mjs <keyup|ref> <midi> <npart> <file>
import {readWav} from './wav.mjs';
const [,, ku, ms, nps, f] = process.argv; const midi=+ms;
const f0=440*2**((midi-69)/12); const B=0.00008*2**((midi-21)/12*0.5);
const N= f0<70?4096:f0<150?2048:1024, hop=0.005;
function fft(re,im){const n=re.length;for(let i=1,j=0;i<n;i++){let b=n>>1;for(;j&b;b>>=1)j^=b;j^=b;if(i<j){[re[i],re[j]]=[re[j],re[i]];[im[i],im[j]]=[im[j],im[i]];}}
 for(let l=2;l<=n;l<<=1){const a=-2*Math.PI/l;const wr=Math.cos(a),wi=Math.sin(a);for(let i=0;i<n;i+=l){let cr=1,ci=0;for(let j=0;j<l/2;j++){const ur=re[i+j],ui=im[i+j];const vr=re[i+j+l/2]*cr-im[i+j+l/2]*ci,vi=re[i+j+l/2]*ci+im[i+j+l/2]*cr;re[i+j]=ur+vr;im[i+j]=ui+vi;re[i+j+l/2]=ur-vr;im[i+j+l/2]=ui-vi;const t=cr*wr-ci*wi;ci=cr*wi+ci*wr;cr=t;}}}}
const win=Float64Array.from({length:N},(_,i)=>0.5-0.5*Math.cos(2*Math.PI*(i+.5)/N));
const w=readWav(f), r=w.rate;
function spec(c){const p=new Float64Array(N/2);for(const x of w.ch){const re=new Float64Array(N),im=new Float64Array(N);const a=Math.round(c*r)-N/2;for(let i=0;i<N;i++)re[i]=(x[a+i]||0)*win[i];fft(re,im);for(let k=0;k<N/2;k++)p[k]+=re[k]*re[k]+im[k]*im[k];}return p;}
let k0=+ku; if(ku==='ref'){let best=-1,bi=0;const x=w.ch[0];for(let i=0;i<0.2*r;i+=240){let s=0;for(let j=0;j<480;j++)s+=x[i+j]**2;if(s>best){best=s;bi=i;}}k0=bi/r;}
const ts=[];for(let t=-0.02;t<=1.5;t+=hop)ts.push(t);
const S=ts.map(t=>spec(k0+t));
const rows=[];
for(let n=1;n<=+nps;n++){const fn=n*f0*Math.sqrt(1+B*n*n); if(fn>6000)break; const kc=fn*N/r;let kk=Math.round(kc),m=0;
  for(let k=Math.floor(kc*0.98)-1;k<=Math.ceil(kc*1.02)+1;k++)if(S[4][k]>m){m=S[4][k];kk=k;}
  const lv=s=>{let a=0;for(let k=kk-1;k<=kk+1;k++)a+=s[k];return 10*Math.log10(a+1e-30);};
  const y=S.map(lv); const ref=Math.max(...y.slice(0,8));
  const cross=d=>{for(let i=4;i<y.length;i++){ if(y[i]<ref-d){ // require it to stay below for 20 ms
        let ok=true; for(let j=i;j<Math.min(y.length,i+4);j++) if(y[j]>=ref-d+1) ok=false; if(ok) return ts[i]; } } return NaN;};
  const t3=cross(3), t10=cross(10), t20=cross(20);
  rows.push({n, fn:Math.round(fn), t3:+t3.toFixed(3), t10:+t10.toFixed(3), t20:+t20.toFixed(3), slope: +(17/(t20-t3)).toFixed(0)});
}
console.log(JSON.stringify({file:f.split('/').pop(), midi, rows}));
