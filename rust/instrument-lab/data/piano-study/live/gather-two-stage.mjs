// gather.mjs <out.json> <ref|eng:def> <layers,..>: two-stage per partial, every recorded key
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
const B=(process.env.CARGO_TARGET_DIR || (process.env.TMPDIR || '/tmp') + '/note-lab-target') + '/release/examples/piano_live';
const [out, what, layersArg, keysArg] = process.argv.slice(2);
const samples = process.env.NOTE_PIANO_ASSETS;
if (what === 'ref' && !samples) throw Error('Set NOTE_PIANO_ASSETS to an external reference bank');
const t = JSON.parse(fs.readFileSync('../../rust/instrument/tables/note-grand.json'));
const names=['C','Db','D','Eb','E','F','Gb','G','Ab','A','Bb','B'];
const rows=[];
const keys = keysArg ? keysArg.split(',').map(Number) : [...Array(29).keys()].map(i=>21+3*i).filter(m=>m<=105);
for (const m of keys) {
  const k=t.keys.find(k=>k.midi==m); const p=k.partials; const f1=p[0][0];
  const n4=p[3]?4:p.length; const bb=Math.max(0,((p[n4-1][0]/(n4*f1))**2-1)/(n4*n4));
  const name=names[m%12]+(Math.floor(m/12)-1);
  for (const L of layersArg.split(',').map(Number)) {
    let file;
    if (what==='ref') {
      const src=`${samples}/${name}v${L}.flac`; if(!fs.existsSync(src)) continue;
      file=`notes/r12-${name}-${L}.wav`;
      if(!fs.existsSync(file)) execFileSync('ffmpeg',['-v','error','-y','-i',src,'-c:a','pcm_f32le',file]);
    } else {
      const [tag,def]=what.slice(4).split(':');
      file=`notes/${tag}-e6-${m}-${L}.wav`;
      if(!fs.existsSync(file)) execFileSync(B,['note',file,String(m),String(L),'6.4',def],{env:{...process.env,DUR:'6.5'}});
    }
    const o=execFileSync(B,['twostage',String(f1),String(bb),'5.5',file]).toString().trim().split(/\s+/).slice(1);
    o.forEach((c,i)=>{const [sp,sa,kn,l0]=c.split('/').map(Number); rows.push({key:m,role:k.role,layer:L,n:i+1,f:p[i]?p[i][0]:NaN,sp,sa,knee:kn,l0});});
  }
  process.stderr.write(m+' ');
}
fs.writeFileSync(out, JSON.stringify(rows));
