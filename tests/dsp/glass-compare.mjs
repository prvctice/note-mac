// Standalone DSP verification; run with node scripts/test-dsp.mjs.
// From the repository root, after the standalone binary has been built:
//   node tests/dsp/glass-compare.mjs
// Options may instead be supplied with NOTE_DSP_* environment variables below.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {existsSync,mkdtempSync,mkdirSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const root=resolve(process.env.NOTE_REPO_ROOT||process.cwd());
const {launch}=await import(pathToFileURL(join(root,'tests/lib/browser.mjs')));
const {dspExecutable}=await import(pathToFileURL(join(root,'scripts/rust-target.mjs')));
const binary=process.env.NOTE_DSP_BINARY||dspExecutable;
assert.ok(existsSync(binary),'Build and verify native DSP with node scripts/test-dsp.mjs');
const keep=process.env.NOTE_DSP_ARTIFACTS,dir=keep?resolve(keep):mkdtempSync(join(tmpdir(),'note-glass-dsp-'));
mkdirSync(dir,{recursive:true});
const cases=[];
function add(name,extra={}) {cases.push({name,seconds:1.4,voices:[{id:1,midi:60,velocity:.7,start:.01}],actions:[{frame:0,kind:'release',id:1,at:.7}],...extra});}
add('center-held-release');
add('fractional-onset',{voices:[{id:1,midi:60,velocity:.7,start:.010013}]});
for(const midi of [24,36,48,72,88,108,120])add('pitch-pan-'+midi,{voices:[{id:1,midi,velocity:.7,start:.01}]});
for(const velocity of [0,.01,.25,1,2])add('velocity-'+velocity,{voices:[{id:1,midi:60,velocity,start:.01}]});
for(const brightness of [.01,.15,.5,1.5,8])add('brightness-'+brightness,{voices:[{id:1,midi:72,velocity:.85,start:.01,brightness}]});
add('held-decay',{seconds:5.3,voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[]});
add('release-during-attack',{voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:128,kind:'release',id:1}]});
add('release-before-onset',{voices:[{id:1,midi:60,velocity:.7,start:.1}],actions:[{frame:0,kind:'release',id:1,at:.02}]});
add('scheduled-release',{actions:[{frame:4096,kind:'release',id:1,at:.7}]});
add('late-release',{actions:[{frame:12288,kind:'release',id:1,at:.1}]});
add('late-release-past-end',{actions:[{frame:32768,kind:'release',id:1,at:.1}]});
add('stop-during-attack',{voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:128,kind:'stop',id:1}]});
add('stop-before-onset',{voices:[{id:1,midi:60,velocity:.7,start:.1}],actions:[{frame:0,kind:'stop',id:1}]});
add('stop-during-release',{actions:[{frame:8192,kind:'release',id:1},{frame:10240,kind:'stop',id:1}]});
add('repeated-stop',{actions:[{frame:8192,kind:'release',id:1},{frame:10240,kind:'stop',id:1},{frame:10368,kind:'stop',id:1}]});
add('release-minimum',{voices:[{id:1,midi:60,velocity:.7,start:.01,release:.05}]});
add('release-long',{seconds:2.7,voices:[{id:1,midi:60,velocity:.7,start:.01,release:2.2}]});
add('bend-up-down',{actions:[{frame:8192,kind:'bend',id:1,value:1.5},{frame:12288,kind:'bend',id:1,value:-1},{frame:20480,kind:'bend',id:1,value:0},{frame:32768,kind:'release',id:1}]});
add('bend-clamps',{actions:[{frame:8192,kind:'bend',id:1,value:8},{frame:12288,kind:'bend',id:1,value:-8},{frame:32768,kind:'release',id:1}]});
add('bend-before-onset',{voices:[{id:1,midi:60,velocity:.7,start:.1}],actions:[{frame:0,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('bend-before-fractional-onset',{voices:[{id:1,midi:60,velocity:.7,start:.100013}],actions:[{frame:0,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('bend-after-release-ignored',{actions:[{frame:0,kind:'release',id:1,at:.7},{frame:8192,kind:'bend',id:1,value:2}]});
add('volume-smoothing',{actions:[{frame:4096,kind:'volume',id:1,value:.25},{frame:8192,kind:'volume',id:1,value:1.1},{frame:12288,kind:'volume',id:1,value:0},{frame:16384,kind:'volume',id:1,value:.7},{frame:32768,kind:'release',id:1}]});
add('volume-during-release',{voices:[{id:1,midi:60,velocity:.7,start:.01,volume:.4}],actions:[{frame:8192,kind:'release',id:1},{frame:10240,kind:'volume',id:1,value:.9}]});
add('clean',{actions:[{frame:8192,kind:'clean',id:1}]});
add('chord',{seconds:1.8,voices:[48,52,55,60,64,67,72,76].map((midi,i)=>({id:i+1,midi,velocity:.45+i*.06,start:.01+i*.003,brightness:.8,volume:.6})),
  actions:[48,52,55,60,64,67,72,76].map((_,i)=>({frame:0,kind:'release',id:i+1,at:.8+i*.02}))});

function trace(reference) {
  const lines=[`note-glass-dsp-v1 ${reference.rate} ${reference.frames}`];
  for(const e of reference.events) {
    const p=[e.frame,e.kind,e.id];
    if(e.kind==='on')p.push(e.midi,e.velocity,e.start,e.release,e.brightness,e.volume);
    else if(e.kind==='release')p.push(e.at??'now');
    else if(e.kind==='bend'||e.kind==='volume')p.push(e.value);
    lines.push(p.join(' '));
  }
  return lines.join('\n')+'\n';
}
function wav(bytes) {
  assert.equal(bytes.toString('ascii',0,4),'RIFF');assert.equal(bytes.toString('ascii',8,12),'WAVE');
  let rate,channels,bits,format,data,dataOffset;
  for(let at=12;at+8<=bytes.length;) {
    const id=bytes.toString('ascii',at,at+4),length=bytes.readUInt32LE(at+4),start=at+8;
    if(id==='fmt '){format=bytes.readUInt16LE(start);channels=bytes.readUInt16LE(start+2);rate=bytes.readUInt32LE(start+4);bits=bytes.readUInt16LE(start+14);}
    if(id==='data'){data=bytes.subarray(start,start+length);dataOffset=start;}
    at=start+length+(length&1);
  }
  assert.deepEqual([format,channels,bits],[3,2,32]);assert.ok(data);
  const pcm=new Float32Array(data.length/4);for(let i=0;i<pcm.length;i++)pcm[i]=data.readFloatLE(i*4);
  return {rate,pcm,dataOffset};
}
function compare(actual,expected,rate) {
  assert.equal(actual.length,expected.length);let error=0,signal=0,max=0,maxIndex=0,peak=0;const power=[0,0],wantPower=[0,0],windows=[];
  for(let start=0;start<actual.length;start+=2048) {
    let aPower=0,bPower=0,blockError=0;
    for(let i=start;i<Math.min(actual.length,start+2048);i++) {
      assert.ok(Number.isFinite(actual[i])&&Number.isFinite(expected[i]),'finite PCM samples');
      const d=actual[i]-expected[i];if(Math.abs(d)>max){max=Math.abs(d);maxIndex=i;}
      error+=d*d;signal+=expected[i]*expected[i];power[i%2]+=actual[i]*actual[i];wantPower[i%2]+=expected[i]*expected[i];peak=Math.max(peak,Math.abs(expected[i]));
      aPower+=actual[i]*actual[i];bPower+=expected[i]*expected[i];blockError+=d*d;
    }
    const samples=Math.min(2048,actual.length-start);
    windows.push({time:start/2/rate,rms:Math.sqrt(aPower/samples),referenceRms:Math.sqrt(bPower/samples),errorRms:Math.sqrt(blockError/samples)});
  }
  const rmsError=Math.sqrt(error/actual.length),rms=Math.sqrt(signal/actual.length),snr=error?10*Math.log10(signal/error):Infinity;
  return {maxError:max,maxFrame:Math.floor(maxIndex/2),maxTime:Math.floor(maxIndex/2)/rate,maxChannel:maxIndex%2,rmsError,referenceRms:rms,snrDb:snr,referencePeak:peak,
    panPowerRatio:power[1]?power[0]/power[1]:null,referencePanPowerRatio:wantPower[1]?wantPower[0]/wantPower[1]:null,
    windows,pass:max<=1e-5&&(rms<1e-12?rmsError<1e-12:snr>=80)};
}
const rates=(process.env.NOTE_DSP_RATES||'44100,48000').split(',').map(Number),filter=process.env.NOTE_DSP_CASE||'';
const report={scope:'dry Glass voice before instrument bus, compressor, reverb, master trim and guard',thresholds:{maxAbsoluteError:1e-5,minSnrDb:80},cases:[],sources:{reference:'tests/reference/audio-suite.mjs',native:'rust/dsp'}};
const {page,close}=await launch({root});
let failures=0;
try {
  await page.goto(page.url('tests/dsp-glass-browser.html?mute=1'));
  await page.waitFor('typeof window.renderGlassReference === "function"',{what:'frozen Glass reference'});
  for(const rate of rates)for(const fixture of cases.filter(c=>c.name.includes(filter))) {
    const reference=await page.eval(`window.renderGlassReference(${JSON.stringify({...fixture,rate})})`);
    report.userAgent=reference.userAgent;report.cleanupTimersDeferred=reference.cleanupTimersDeferred;
    const name=fixture.name+'-'+rate,path=join(dir,name+'.wav'),input=trace(reference);
    writeFileSync(join(dir,name+'.trace.txt'),input);
    const result=spawnSync(binary,['-',path],{input,encoding:'utf8'});assert.equal(result.status,0,name+' native render: '+result.stderr);
    const nativeWav=readFileSync(path),actual=wav(nativeWav);assert.equal(actual.rate,rate);
    const bytes=Buffer.from(reference.pcm,'base64'),expected=new Float32Array(bytes.length/4);
    for(let i=0;i<expected.length;i++)expected[i]=bytes.readFloatLE(i*4);
    const metrics=compare(actual.pcm,expected,rate);report.cases.push({name,rate,frames:reference.frames,events:reference.events,states:reference.states,...metrics});
    writeFileSync(join(dir,name+'.reference.f32'),bytes);
    const referenceWav=Buffer.from(nativeWav);bytes.copy(referenceWav,actual.dataOffset);
    writeFileSync(join(dir,name+'.reference.wav'),referenceWav);
    console.log(`${metrics.pass?'PASS':'FAIL'} ${name}: max=${metrics.maxError.toExponential(3)}, SNR=${metrics.snrDb.toFixed(1)} dB, worst at ${metrics.maxTime.toFixed(6)}s`);
    if(!metrics.pass)failures++;
  }
  assert.ok(report.cases.length,'at least one comparison case selected');
  writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
  console.log(`${report.cases.length} actual OfflineAudioContext comparisons; ${failures} outside equivalence gates.${keep?' Artifacts: '+dir:''}`);
  if(failures && process.env.NOTE_DSP_MEASURE_ONLY!=='1')process.exitCode=1;
} finally {close();if(!keep)rmSync(dir,{recursive:true,force:true});}
