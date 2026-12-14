#!/usr/bin/env node
// Make your own in the packaged app, silently, with its own data folder and library (never the user's ~/Library):
// a recording of plucked single notes is dropped through the call a real drop makes; it is captured, selected and
// plays at pitch; the Sound panel's square changes the rendered sound and the song keeps it. A second process
// reopens the song: the instrument, the track's sound and the square's point come back.
//   node scripts/test-desktop-make.mjs [--app=<NOTE QA.app>] [--out=artifacts/...]
// The pitch and the sound are read from the run's diagnostic capture (native.wav: what the engine rendered; the
// device stays silent).
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import {spawn} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const option=(name,fallback)=>process.argv.find(v=>v.startsWith(name+'='))?.slice(name.length+1)||fallback;
const output=path.resolve(root,option('--out','artifacts/desktop-make-'+Date.now()));
if(!output.startsWith(path.join(root,'artifacts')+path.sep))throw Error('QA output belongs in artifacts.');
fs.mkdirSync(output,{recursive:true});
const app=path.resolve(root,option('--app','artifacts/desktop-make-your-own/qa/NOTE QA.app'));
const executable=path.join(app,'Contents/MacOS/note-desktop');
const read=file=>JSON.parse(fs.readFileSync(file));
const assert=(condition,message)=>{if(!condition)throw Error(message);};
const hz=midi=>440*2**((midi-69)/12);

/** A mono float WAV of decaying harmonic plucks, one every 2.2 s (the stand-in recording of single notes). */
function plucks(rate,keys){
  const seconds=0.3+keys.length*2.2+0.5,frames=Math.round(rate*seconds),data=new Float32Array(frames);
  keys.forEach((key,n)=>{
    const from=Math.round((0.3+n*2.2)*rate),f=hz(key);
    for(let i=from;i<Math.min(frames,from+Math.round(1.8*rate));i++){
      const t=(i-from)/rate,env=Math.min(1,t/0.003)*Math.exp(-t/0.45);
      let x=0;for(const [k,a] of [[1,1],[2,.45],[3,.25],[4,.1]])x+=a*Math.exp(-t*k*.4)*Math.sin(2*Math.PI*f*k*t);
      data[i]+=0.25*env*x;
    }
  });
  const body=Buffer.from(data.buffer),h=Buffer.alloc(44);h.write('RIFF',0);h.writeUInt32LE(36+body.length,4);h.write('WAVEfmt ',8);h.writeUInt32LE(16,16);
  h.writeUInt16LE(3,20);h.writeUInt16LE(1,22);h.writeUInt32LE(rate,24);h.writeUInt32LE(rate*4,28);h.writeUInt16LE(4,32);h.writeUInt16LE(32,34);
  h.write('data',36);h.writeUInt32LE(body.length,40);return Buffer.concat([h,body]);
}
/** The diagnostic capture, downmixed to mono (56-byte float header: tests/desktop runners check its structure). */
function capture(file){
  const b=fs.readFileSync(file),frames=b.readUInt32LE(52)/8,rate=b.readUInt32LE(24),mono=new Float32Array(frames);
  for(let i=0;i<frames;i++)mono[i]=(b.readFloatLE(56+i*8)+b.readFloatLE(60+i*8))/2;
  return {mono,rate};
}
const rms=(x,a,b)=>{let s=0;a=Math.max(0,Math.round(a));b=Math.min(x.length,Math.round(b));for(let i=a;i<b;i++)s+=x[i]*x[i];return Math.sqrt(s/Math.max(1,b-a));};
const db=v=>20*Math.log10(Math.max(v,1e-12));
/** The note's onset near `frame` (the workflow's clock reading): the first 5 ms hop at a third of the window's peak. */
function onset(x,rate,frame){
  const hop=Math.round(rate*.005),from=Math.max(0,frame-Math.round(rate*.2)),to=Math.min(x.length,frame+Math.round(rate*.5));
  let peak=0;const env=[];for(let i=from;i+hop<=to;i+=hop){const v=rms(x,i,i+hop);env.push([i,v]);peak=Math.max(peak,v);}
  const hit=env.find(([,v])=>v>peak/3);assert(hit&&peak>1e-4,'no note near frame '+frame);return hit[0];
}
/** The fundamental (Hz) of x[a..a+n) by normalized autocorrelation, 70-1200 Hz, refined parabolically. */
function pitch(x,rate,a,n){
  const s=x.subarray(a,a+n),corr=lag=>{let c=0,e1=0,e2=0;for(let i=0;i+lag<s.length;i++){c+=s[i]*s[i+lag];e1+=s[i]*s[i];e2+=s[i+lag]*s[i+lag];}return c/Math.sqrt(e1*e2||1);};
  const lo=Math.floor(rate/1200),hi=Math.ceil(rate/70),values=[];for(let l=lo;l<=hi;l++)values.push(corr(l));
  const best=Math.max(...values);
  // The first lag whose correlation is near the best (not an octave below).
  let i=values.findIndex((v,k)=>v>=best*.92&&k>0&&k<values.length-1&&v>=values[k-1]&&v>=values[k+1]);
  const [y0,y1,y2]=[values[i-1],values[i],values[i+1]],shift=(y0-y2)/(2*(y0-2*y1+y2)||1);
  return rate/(lo+i+shift);
}
/** What the square changes: the tail after the key is let go against the note's body, and the brightness (the
    first difference's share). */
function character(x,rate,start){
  const body=rms(x,start+rate*.05,start+rate*.6),tail=rms(x,start+rate*1.05,start+rate*1.9);
  let d=0,e=0;for(let i=Math.round(start+rate*.05);i<start+rate*.6;i++){const v=x[i]-x[i-1];d+=v*v;e+=x[i]*x[i];}
  return {body:db(body),tail:db(tail)-db(body),bright:10*Math.log10(d/Math.max(e,1e-20))};
}

async function run(phase,dir,data,recording){
  const log=fs.openSync(path.join(dir,'app.log'),'w');
  const child=spawn(executable,[],{cwd:'/private/tmp',env:{...process.env,NOTE_DESKTOP_SILENT:'1',NOTE_DESKTOP_QA_AUTORUN:'1',
    NOTE_DESKTOP_QA_MAKE:phase,NOTE_DESKTOP_QA_RECORDING:recording,NOTE_DESKTOP_QA_CLOSE:'make',NOTE_DESKTOP_QA_DIR:dir,NOTE_DESKTOP_DATA_DIR:data,NOTE_LIBRARY_DIR:data},
    stdio:['ignore',log,log]});
  const code=await new Promise(resolve=>{const t=setTimeout(()=>{child.kill('SIGKILL');resolve('timeout');},240000);child.on('exit',c=>{clearTimeout(t);resolve(c);});});
  fs.closeSync(log);
  assert(code===0,`${phase}: native process exit ${code}`);
}
const summary={success:false,suite:'make',output,executable,binaryHash:crypto.createHash('sha256').update(fs.readFileSync(executable)).digest('hex'),cases:[]};
try {
  const recording=path.join(output,'porch_pluck.wav');
  fs.writeFileSync(recording,plucks(48000,[48,55,60,64,67]));
  for(const phase of ['record','reopen']) {
    const dir=path.join(output,phase),data=path.join(dir,'session-data');
    fs.mkdirSync(data,{recursive:true});
    if(phase==='record'){
      fs.writeFileSync(path.join(data,'settings.json'),JSON.stringify({schemaVersion:5,instrument:'piano',bpm:120,countIn:0}));
      // A song to keep the sound in (a track's sound is part of a song; an empty session has none to save).
      fs.writeFileSync(path.join(data,'current-loop.json'),JSON.stringify({version:2,length:8,bpm:120,savedAt:1,muted:[false,false],soloed:[false,false],quantize:[0,0],instruments:['piano','piano'],
        layers:[{track:0,span:[0,4],notes:[{id:1,midi:60,velocity:.7,beat:0,duration:.5}]}]}));
    }
    else {
      // The same data folder, library included, in a new process.
      fs.cpSync(path.join(output,'record','session-data'),data,{recursive:true});
      fs.writeFileSync(path.join(dir,'expected.json'),JSON.stringify(read(path.join(output,'record','results.json')).expected));
    }
    await run(phase,dir,data,recording);
    const result=read(path.join(dir,'results.json')),native=read(path.join(dir,'native.json'));
    assert(result.success,`${phase}: ${result.error}`);assert(native.success,`${phase}: ${native.error}`);
    assert(native.window.controlThreadJoined&&native.persistence.threadJoined&&native.persistence.savedLatest,'Workers must save and join');
    for(const key of ['heldVoices','leases','lights','renderVoices','releasingVoices'])assert(native.cleanup[key]===0,`${phase}: remaining ${key}`);
    assert(native.clock.callbackFault===0&&native.device.nonzeroOutputSamples===0,`${phase}: audio fault or non-silent output`);
    const {mono,rate}=capture(path.join(dir,'native.wav'));
    const measured=result.notes.map(n=>{
      const at=onset(mono,rate,Math.round(n.frame*rate/n.rate));
      const f=n.label==='pitch'?pitch(mono,rate,at+Math.round(rate*.12),Math.round(rate*.25)):null;
      return {...n,onset:at,...(f?{hz:+f.toFixed(2),cents:+(1200*Math.log2(f/hz(n.midi))).toFixed(1)}:{}),...character(mono,rate,at)};
    });
    fs.writeFileSync(path.join(dir,'measured.json'),JSON.stringify(measured,null,2)+'\n');
    if(phase==='record'){
      // At pitch: on its zones' roots and between them, within 15 cents.
      for(const m of measured.filter(m=>m.label==='pitch'))assert(Math.abs(m.cents)<15,`MIDI ${m.midi} plays ${m.hz} Hz (${m.cents} cents off)`);
      // The square changes the rendered sound: Worn · Far against the plain note and against Clean · Close.
      const by=label=>measured.find(m=>m.label===label),plain=by('plain'),far=by('worn-far'),close=by('clean-close');
      const moved=(a,b)=>Math.abs(a.tail-b.tail)>1.5||Math.abs(a.bright-b.bright)>1;
      assert(moved(far,plain),'Worn · Far must change the sound: '+JSON.stringify({plain,far}));
      assert(moved(far,close),'Clean · Close must differ from Worn · Far: '+JSON.stringify({far,close}));
      assert(far.tail>close.tail+1.5,'Far rings longer than Close: '+JSON.stringify({far,close}));
      const saved=read(path.join(data,'current-loop.json'));
      assert(saved.instruments[0]==='porch-pluck','The song keeps the captured instrument');
      assert(saved.sound?.tracks?.[0]?.attitude?.character==='porch-pluck-attitude','The song keeps the square\'s attitude');
      const instruments=path.join(data,'instruments');
      assert(!fs.readdirSync(instruments).some(n=>n.startsWith('.note-make')),'Nothing is left staged');
      assert(fs.existsSync(path.join(instruments,'porch-pluck','definition.json')),'The capture is in the run\'s own library');
    } else {
      assert(JSON.stringify(result.actual.sound)===JSON.stringify(result.expected.sound),'The reopened song has the same sound');
    }
    summary.cases.push({phase,success:true,stages:result.stages,measured});
    fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');console.log(phase+' passed');
  }
  summary.success=true;
} finally {fs.writeFileSync(path.join(output,'summary.json'),JSON.stringify(summary,null,2)+'\n');}
console.log(output);
