import fs from 'fs';
export function readWav(path){
  const b=fs.readFileSync(path); let o=12; let fmt, data;
  while(o<b.length){const id=b.toString('ascii',o,o+4); const sz=b.readUInt32LE(o+4);
    if(id==='fmt ') fmt={tag:b.readUInt16LE(o+8),ch:b.readUInt16LE(o+10),rate:b.readUInt32LE(o+12),bits:b.readUInt16LE(o+22)};
    if(id==='data'){data=[o+8,sz];break;} o+=8+sz+(sz&1);}
  const [s,sz]=data; const bps=fmt.bits/8; const n=Math.floor(sz/bps/fmt.ch);
  const ch=[...Array(fmt.ch)].map(()=>new Float64Array(n));
  for(let i=0;i<n;i++)for(let c=0;c<fmt.ch;c++){const p=s+(i*fmt.ch+c)*bps;
    let v; if(fmt.tag===3||fmt.bits===32&&fmt.tag===65534) v=fmt.bits===32?b.readFloatLE(p):b.readDoubleLE(p); else if(fmt.bits===16) v=b.readInt16LE(p)/32768; else if(fmt.bits===24) v=(b.readIntLE(p,3))/8388608; else v=b.readFloatLE(p);
    ch[c][i]=v;}
  return {rate:fmt.rate, ch};
}
// one-pole-ish band split via simple biquad
export function biquad(x, type, f, rate, q=0.707){
  const w=2*Math.PI*f/rate, cs=Math.cos(w), al=Math.sin(w)/(2*q);
  let b0,b1,b2,a0,a1,a2;
  if(type==='hp'){b0=(1+cs)/2;b1=-(1+cs);b2=(1+cs)/2;}else{b0=(1-cs)/2;b1=1-cs;b2=(1-cs)/2;}
  a0=1+al;a1=-2*cs;a2=1-al;
  const y=new Float64Array(x.length); let x1=0,x2=0,y1=0,y2=0;
  for(let i=0;i<x.length;i++){const v=(b0*x[i]+b1*x1+b2*x2-a1*y1-a2*y2)/a0; x2=x1;x1=x[i];y2=y1;y1=v;y[i]=v;}
  return y;
}
