// Offline browser/native verification of the shared modal instruments. No speakers or website activation.
// From the repository root, after the standalone binary has been built:
//   node tests/dsp/glass-compare.mjs
// Options may instead be supplied with NOTE_DSP_* environment variables below.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {existsSync,mkdtempSync,mkdirSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const root=resolve(process.env.NOTE_REPO_ROOT||process.cwd());
const {launch}=await import(pathToFileURL(join(root,'tests/lib/browser.mjs')));
const {dspExecutable}=await import(pathToFileURL(join(root,'scripts/rust-target.mjs')));
const binary=process.env.NOTE_DSP_BINARY||dspExecutable;
assert.ok(existsSync(binary),'Build and verify native DSP with node scripts/test-dsp.mjs');
const keep=process.env.NOTE_DSP_MODAL_ARTIFACTS||process.env.NOTE_DSP_ARTIFACTS,dir=keep?resolve(keep):mkdtempSync(join(tmpdir(),'note-modal-dsp-'));
const wasmURL=process.env.NOTE_MODAL_WASM_URL;
const wasmPath=process.env.NOTE_DSP_WASM;
mkdirSync(dir,{recursive:true});
const cases=[];
function add(name,extra={}) {cases.push({name,seconds:1.4,voices:[{id:1,midi:60,velocity:.7,start:.01}],actions:[{frame:0,kind:'release',id:1,at:.7}],...extra});}
add('held-release');
add('fractional-onset',{voices:[{id:1,midi:60,velocity:.7,start:.010013}]});
for(const midi of [24,48,72,108,120])add('pitch-'+midi,{voices:[{id:1,midi,velocity:.7,start:.01}]});
for(const velocity of [0,.25,1,2])add('velocity-'+velocity,{voices:[{id:1,midi:60,velocity,start:.01}]});
for(const brightness of [.01,.5,8])add('brightness-'+brightness,{voices:[{id:1,midi:72,velocity:.85,start:.01,brightness}]});
add('release-during-attack',{voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:128,kind:'release',id:1}]});
add('release-before-onset',{voices:[{id:1,midi:60,velocity:.7,start:.1}],actions:[{frame:0,kind:'release',id:1,at:.02}]});
add('stop-during-attack',{voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:128,kind:'stop',id:1}]});
add('repeated-stop',{actions:[{frame:8192,kind:'release',id:1},{frame:10240,kind:'stop',id:1},{frame:10368,kind:'stop',id:1}]});
add('late-release',{actions:[{frame:12288,kind:'release',id:1,at:.1}]});
add('bend-before-fractional-onset',{voices:[{id:1,midi:60,velocity:.7,start:.100013}],actions:[{frame:0,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('bend-up-down',{actions:[{frame:8192,kind:'bend',id:1,value:1.5},{frame:12288,kind:'bend',id:1,value:-1},{frame:20480,kind:'bend',id:1,value:0},{frame:32768,kind:'release',id:1}]});
add('volume-smoothing',{actions:[{frame:4096,kind:'volume',id:1,value:.25},{frame:8192,kind:'volume',id:1,value:1.1},{frame:12288,kind:'volume',id:1,value:0},{frame:16384,kind:'volume',id:1,value:.7},{frame:32768,kind:'release',id:1}]});
add('natural-nine-second-stop',{seconds:9.2,voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[]});
add('chord',{seconds:1.8,voices:[48,52,55,60,64,67,72,76].map((midi,i)=>({id:i+1,midi,velocity:.45+i*.06,start:.01+i*.003,brightness:.8,volume:.6})),
  actions:[48,52,55,60,64,67,72,76].map((_,i)=>({frame:0,kind:'release',id:i+1,at:.8+i*.02}))});
for(const attack of [0,.12,.4,1.2])add('attack-'+attack,{instruments:['waves'],voices:[{id:1,midi:60,velocity:.7,start:.01,attack}]});
for(const release of [0,.4,1.4])add('release-'+release,{instruments:['waves'],seconds:2.6,voices:[{id:1,midi:60,velocity:.7,start:.01,release}]});


// Ice's tape is suite-owned: new construction, overlap and idle gaps must not
// restart it per note or advance it while no oscillator pulls its parameter.
for(let i=0;i<8;i++)add('rhodes-onset-grid-'+i,{instruments:['rhodes'],seconds:.4,voices:[{id:1,midi:[48,52,55,60,64,67,72,76][i],velocity:.45+i*.06,start:.01+i*.003,brightness:.8,volume:.6}],actions:[]});
add('rhodes-empty-first-quantum',{instruments:['rhodes'],voices:[{id:1,midi:60,velocity:.7,start:(127+.0000000001)/48000}],actions:[]});
add('rhodes-empty-later-quantum',{instruments:['rhodes'],voices:[{id:1,midi:60,velocity:.7,start:(895+.0000000001)/48000}],actions:[]});
add('rhodes-stop-after-sources-ended',{instruments:['rhodes'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:0,kind:'release',id:1,at:.05},{frame:32768,kind:'stop',id:1}]});
add('rhodes-stop-at-zero',{instruments:['rhodes'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:0,kind:'stop',id:1}]});
add('rhodes-bend-after-release',{instruments:['rhodes'],actions:[{frame:8192,kind:'release',id:1},{frame:10240,kind:'bend',id:1,value:1.5},{frame:16384,kind:'bend',id:1,value:-1},{frame:20480,kind:'bend',id:1,value:0}]});
add('rhodes-volume-after-stop',{instruments:['rhodes'],actions:[{frame:8192,kind:'volume',id:1,value:.4},{frame:12288,kind:'stop',id:1},{frame:12416,kind:'volume',id:1,value:.7},{frame:16384,kind:'bend',id:1,value:2}]});
for(const release of [0,1.2,3])add('rhodes-release-'+release,{instruments:['rhodes'],voices:[{id:1,midi:48,velocity:.8,start:.01,release}]});
add('rhodes-clean-gap-restart',{instruments:['rhodes'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[{frame:4096,kind:'clean',id:1},{frame:16384,kind:'on',id:2,midi:64,velocity:.8},{frame:32768,kind:'release',id:2}]});
add('rhodes-overlap-clean',{instruments:['rhodes'],actions:[{frame:4096,kind:'on',id:2,midi:67,velocity:.5},{frame:8192,kind:'clean',id:1},{frame:32768,kind:'release',id:2}]});
add('rhodes-late-construction',{instruments:['rhodes'],voices:[],actions:[{frame:4096,kind:'on',id:1,midi:60,velocity:.7},{frame:8192,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('rhodes-late-future-onset',{instruments:['rhodes'],voices:[],actions:[{frame:4096,kind:'on',id:1,midi:60,velocity:.7,delay:.100013},{frame:4096,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('tape-clean-gap-restart',{instruments:['ice'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[
 {frame:4096,kind:'clean',id:1},{frame:16384,kind:'on',id:2,midi:64,velocity:.8},{frame:32768,kind:'release',id:2}]});
add('tape-overlap-clean',{instruments:['ice'],actions:[{frame:4096,kind:'on',id:2,midi:67,velocity:.5},
 {frame:8192,kind:'clean',id:1},{frame:32768,kind:'release',id:2}]});
add('tape-late-construction',{instruments:['ice'],voices:[],actions:[{frame:4096,kind:'on',id:1,midi:60,velocity:.7},
 {frame:8192,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('tape-late-future-onset',{instruments:['ice'],voices:[],actions:[{frame:4096,kind:'on',id:1,midi:60,velocity:.7,delay:.100013},
 {frame:4096,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
add('tape-stopped-source-gap',{instruments:['ice'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[
 {frame:0,kind:'release',id:1,at:.05},{frame:32768,kind:'on',id:2,midi:64,velocity:.8},{frame:49152,kind:'release',id:2}]});
add('strike-early-retarget',{instruments:['ice'],voices:[{id:1,midi:60,velocity:.7,start:0}],actions:[
 {frame:256,kind:'bend',id:1,value:1.5},{frame:512,kind:'bend',id:1,value:-1},{frame:1024,kind:'bend',id:1,value:.2},
 {frame:1536,kind:'bend',id:1,value:0},{frame:32768,kind:'release',id:1}]});

for(const registration of ['original','jazz','gospel','mellow']){
  const voice={id:1,midi:60,velocity:.7,start:.010013,registration};
  add('organ-'+registration+'-fractional',{instruments:['organ'],voices:[voice]});
  add('organ-'+registration+'-click-retarget',{instruments:['organ'],voices:[{...voice,start:0}],actions:[
    {frame:128,kind:'bend',id:1,value:1.5},{frame:256,kind:'bend',id:1,value:-1},
    {frame:384,kind:'bend',id:1,value:0},{frame:512,kind:'volume',id:1,value:.4},
    {frame:32768,kind:'release',id:1}]});
  add('organ-'+registration+'-foldback',{instruments:['organ'],voices:[{...voice,midi:120,brightness:.5}]});
  add('organ-'+registration+'-future-bend',{instruments:['organ'],voices:[{...voice,start:.100013}],actions:[
    {frame:0,kind:'bend',id:1,value:1.5},{frame:32768,kind:'release',id:1}]});
  add('organ-'+registration+'-source-stop-extension',{instruments:['organ'],voices:[{...voice,start:0}],actions:[
    {frame:4096,kind:'stop',id:1},{frame:8192,kind:'stop',id:1},{frame:12288,kind:'bend',id:1,value:1.5}]});
}
add('organ-future-key-before-earlier-key',{instruments:['organ'],voices:[
  {id:1,midi:60,velocity:.7,start:.2,registration:'gospel'},
  {id:2,midi:67,velocity:.7,start:.1,registration:'jazz'}],actions:[
  {frame:32768,kind:'release',id:1},{frame:32768,kind:'release',id:2}]});
add('organ-released-key-retriggers-percussion',{instruments:['organ'],voices:[{id:1,midi:60,velocity:.7,start:.1,registration:'gospel'}],actions:[
  {frame:0,kind:'release',id:1,at:.2},{frame:0,kind:'on',id:2,midi:64,velocity:.7,start:.2,registration:'gospel'},
  {frame:32768,kind:'release',id:2}]});
for(const registration of ['original','jazz','gospel','mellow'])add('organ-graph-'+registration,{instruments:['organ'],organGraph:true,voices:[
  {id:1,midi:60,velocity:.7,start:.010013,registration}]});
for(const speed of [0,1,2])for(const chorus of [0,1,2])add('organ-graph-motion-'+speed+'-'+chorus,{instruments:['organ'],organGraph:true,speed,chorus,voices:[
  {id:1,midi:48,velocity:.7,start:.010013,registration:'gospel'}]});
add('organ-graph-shared-chord',{instruments:['organ'],organGraph:true,chorus:2,voices:[48,52,55,60].map((midi,i)=>({id:i+1,midi,velocity:.7,start:.01,registration:'jazz'})),actions:[
  {frame:32768,kind:'release',id:1},{frame:32768,kind:'release',id:2},{frame:32768,kind:'release',id:3},{frame:32768,kind:'release',id:4}]});
add('organ-graph-independent-destinations',{instruments:['organ'],organGraph:true,chorus:1,voices:[
  {id:1,midi:60,velocity:.7,start:.01,registration:'gospel',destination:0},
  {id:2,midi:67,velocity:.7,start:.01,registration:'jazz',destination:1}],actions:[
  {frame:8192,kind:'rotary',value:1},{frame:16384,kind:'chorus',value:2},
  {frame:32768,kind:'release',id:1},{frame:32768,kind:'release',id:2}]});
add('organ-graph-late-destination-and-idle-restart',{instruments:['organ'],organGraph:true,voices:[
  {id:1,midi:60,velocity:.7,start:0,registration:'gospel'}],actions:[
  {frame:4096,kind:'clean',id:1},{frame:8192,kind:'rotary',value:1},
  {frame:12288,kind:'on',id:2,midi:64,velocity:.7,registration:'jazz',destination:1},
  {frame:16384,kind:'on',id:3,midi:60,velocity:.7,registration:'gospel',destination:0},
  {frame:20480,kind:'chorus',value:2},{frame:32768,kind:'release',id:2},{frame:32768,kind:'release',id:3}]});
add('organ-graph-control-reversals',{instruments:['organ'],organGraph:true,voices:[],actions:[
  {frame:4096,kind:'rotary',value:2},{frame:4096,kind:'rotary',value:1},
  {frame:4096,kind:'chorus',value:1},{frame:4096,kind:'chorus',value:2},
  {frame:8192,kind:'on',id:1,midi:60,velocity:.7,registration:'mellow'},
  {frame:12288,kind:'rotary',value:0},{frame:16384,kind:'chorus',value:0},{frame:32768,kind:'release',id:1}]});
for(const kind of ['release','stop','clean'])add('organ-graph-'+kind+'-idle-chorus-restart',{instruments:['organ'],organGraph:true,voices:[
  {id:1,midi:60,velocity:.7,start:0,registration:'gospel'}],actions:[
  {frame:4096,kind,id:1},{frame:12288,kind:'chorus',value:2},{frame:16384,kind:'on',id:2,midi:64,velocity:.7,registration:'gospel'},
  {frame:32768,kind:'release',id:2}]});
for(const chorus of [0,2])add('organ-graph-wide-clean-idle-change-'+chorus,{instruments:['organ'],organGraph:true,chorus:2,voices:[
  {id:1,midi:60,velocity:.7,start:0,registration:'gospel'}],actions:[
  {frame:4096,kind:'clean',id:1},{frame:12288,kind:'chorus',value:chorus},{frame:16384,kind:'on',id:2,midi:64,velocity:.7,registration:'gospel'},
  {frame:32768,kind:'release',id:2}]});
for(const restart of [4608,8192])add('organ-graph-wide-short-idle-'+restart,{instruments:['organ'],organGraph:true,chorus:2,voices:[
  {id:1,midi:60,velocity:.7,start:0,registration:'gospel'}],actions:[
  {frame:4096,kind:'clean',id:1},{frame:restart,kind:'on',id:2,midi:64,velocity:.7,registration:'gospel'},
  {frame:32768,kind:'release',id:2}]});

function trace(reference) {
  const lines=[`note-glass-dsp-v1 ${reference.rate} ${reference.frames}`];
  for(const e of reference.events) {
    const p=[e.frame,e.kind==='on'?'on:'+e.instrument:e.kind,e.id];
    if(e.kind==='on'){p.push(e.midi,e.velocity,e.start,e.release,e.brightness,e.volume);if(e.instrument==='organ')p.push(e.attack??.016,['original','jazz','gospel','mellow'].indexOf(e.registration??'original'),e.percussion?1:0,e.destination??4294967295);else if(e.attack!==undefined)p.push(e.attack);}
    else if(e.kind==='release')p.push(e.at??'now');
    else if(e.kind==='bend'||e.kind==='volume'||e.kind==='rotary'||e.kind==='chorus')p.push(e.value);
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
const instruments=(process.env.NOTE_DSP_INSTRUMENTS||'wurlitzer,vibraphone,waves,ice,rhodes,organ').split(',');
const report={scope:'dry '+instruments.join(', ')+' before the existing instrument bus, compressor, reverb, master trim and guard',thresholds:{maxAbsoluteError:1e-5,minSnrDb:80},cases:[],sources:{reference:'tests/reference/audio-suite.mjs',native:'rust/dsp'}};
report.accepted=false;report.selection={instruments,rates,caseFilter:filter};
if(instruments.includes('organ')){
  report.organScope='Dry cases bypass only the cabinet output connection. Full-graph cases retain each original destination with a zero-valued input, matching Rust ownership through silent periods; original voice/cabinet DSP is unchanged. This does not claim equivalence to the browser’s asynchronous dormant-graph cleanup. Percussion decisions are observed from original source construction counts.';
  const hash=b=>createHash('sha256').update(b).digest('hex');
  const current=readFileSync(join(root,'src/audio/audio-suite.js'),'utf8'),frozen=readFileSync(join(root,'tests/reference/audio-suite.mjs'),'utf8');
  report.exactOriginalFragments={};
  for(const [name,start,end]of [['organ','    function organ(','    function struck('],['envelope','    function voiceEnvelope(','    function piano('],['helpers','    const gain =','    function load(']]){
    const slice=s=>s.slice(s.indexOf(start),s.indexOf(end));assert(slice(current).length>100);assert.equal(slice(current),slice(frozen));
    report.exactOriginalFragments[name]=hash(Buffer.from(slice(current)));
  }
  report.nativeBinarySha256=hash(readFileSync(binary));
  if(wasmPath)report.wasmSha256=hash(readFileSync(wasmPath));
  report.sourceHashes=Object.fromEntries(['rust/dsp/src/lib.rs','rust/dsp/src/instrument.rs','rust/dsp/src/organ.rs','rust/dsp/src/organ_cabinet.rs','rust/dsp/src/wasm.rs','rust/dsp/src/waveform.rs','rust/dsp/src/biquad.rs','rust/dsp/src/bin/note-glass-render.rs','tests/dsp-modal-browser.html','tests/dsp/modal-compare.mjs','tests/reference/audio-suite.mjs','src/audio/audio-suite.js'].map(p=>[p,hash(readFileSync(join(root,p)))]));
}
const {page,close}=await launch({root});
let failures=0;
async function readPCM(frames){
  const bytes=Buffer.alloc(frames*8);
  for(let offset=0;offset<bytes.length;offset+=65536){
    const length=Math.min(65536,bytes.length-offset);
    const block=Buffer.from(await page.eval(`window.readModalReferencePCM(${offset},${length})`),'base64');
    assert.equal(block.length,length);block.copy(bytes,offset);
  }
  await page.eval('window.releaseModalReferencePCM()');
  const pcm=new Float32Array(bytes.length/4);
  for(let i=0;i<pcm.length;i++)pcm[i]=bytes.readFloatLE(i*4);
  return {bytes,pcm};
}
try {
  await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));
  await page.waitFor('typeof window.renderModalReference === "function"',{what:'frozen Glass reference'});
  if(wasmPath&&!wasmURL){
    const prepared=await page.eval(`window.prepareModalRust(${JSON.stringify(readFileSync(wasmPath).toString('base64'))})`);
    assert.deepEqual(prepared,{imports:0,abi:1});
  }
  for(const instrument of instruments)for(const rate of rates)for(const fixture of cases.filter(c=>c.name.includes(filter)&&(!c.instruments||c.instruments.includes(instrument)))) {
    // Preserve the exact frame commands at lower rates and leave room for their
    // final audio tail instead of scheduling a suspension after the output ends.
    const seconds=Math.max(fixture.seconds,...(fixture.actions||[]).map(e=>e.frame/rate+.2));
    const reference=await page.eval(`window.renderModalReference(${JSON.stringify({...fixture,seconds,rate,instrument,...(instrument==='organ'?{organDry:!fixture.organGraph,organPreparedDestinations:!!fixture.organGraph}:{})})})`);
    report.userAgent=reference.userAgent;report.cleanupTimersDeferred=reference.cleanupTimersDeferred;
    const name=instrument+'-'+fixture.name+'-'+rate,path=join(dir,name+'.wav'),input=trace(reference);
    writeFileSync(join(dir,name+'.trace.txt'),input);
    const result=spawnSync(binary,['-',path],{input,encoding:'utf8'});assert.equal(result.status,0,name+' native render: '+result.stderr);
    const nativeWav=readFileSync(path),actual=wav(nativeWav);assert.equal(actual.rate,rate);
    // Bound individual CDP responses without changing the reference samples.
    // Long natural-ending captures exceed the connection's reliable message size.
    const {bytes,pcm:expected}=await readPCM(reference.frames);
    let wasm=null;
    if(wasmURL||wasmPath){
      const result=await page.eval(`window.renderModalRust(${JSON.stringify({rate,frames:reference.frames,events:reference.events,...(wasmURL?{wasmURL:page.url(wasmURL)}:{})})})`);
      assert.equal(result.frames,reference.frames);assert.equal(result.imports,0);assert.equal(result.memoryStable,true);
      const rendered=await readPCM(result.frames);
      wasm={source:wasmURL||wasmPath,states:result.states,memoryBytes:result.memoryBytes,memoryStable:result.memoryStable,reference:compare(rendered.pcm,expected,rate),native:compare(rendered.pcm,actual.pcm,rate)};
      const output=Buffer.from(nativeWav);rendered.bytes.copy(output,actual.dataOffset);writeFileSync(join(dir,name+'.wasm.wav'),output);
      if(!wasm.reference.pass||!wasm.native.pass)failures++;
      if(instrument==='rhodes'){
        const controlled=await page.eval(`window.renderModalRust(${JSON.stringify({rate,frames:reference.frames,events:reference.events,rhodesControl:true,...(wasmURL?{wasmURL:page.url(wasmURL)}:{})})})`);
        assert.equal(controlled.rhodesControl,true);assert.equal(controlled.memoryStable,true);const pcm=await readPCM(controlled.frames);
        wasm.control={reference:compare(pcm.pcm,expected,rate),native:compare(pcm.pcm,actual.pcm,rate),memoryStable:controlled.memoryStable};
        const output=Buffer.from(nativeWav);pcm.bytes.copy(output,actual.dataOffset);writeFileSync(join(dir,name+'.wasm-control.wav'),output);
        if(!wasm.control.reference.pass||!wasm.control.native.pass)failures++;
      }
    }
    const metrics=compare(actual.pcm,expected,rate);report.cases.push({name,instrument,rate,organGraph:!!fixture.organGraph,preparedDestinationLifetime:instrument==='organ'&&!!fixture.organGraph,requestedSeconds:fixture.seconds,seconds,frames:reference.frames,events:reference.events,states:reference.states,...metrics,wasm});
    writeFileSync(join(dir,name+'.reference.f32'),bytes);
    const referenceWav=Buffer.from(nativeWav);bytes.copy(referenceWav,actual.dataOffset);
    writeFileSync(join(dir,name+'.reference.wav'),referenceWav);
    writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
    console.log(`${metrics.pass&&(!wasm||(wasm.reference.pass&&wasm.native.pass&&(!wasm.control||(wasm.control.reference.pass&&wasm.control.native.pass))))?'PASS':'FAIL'} ${name}: max=${metrics.maxError.toExponential(3)}, SNR=${metrics.snrDb.toFixed(1)} dB${wasm?', WASM max='+wasm.reference.maxError.toExponential(3):''}, worst at ${metrics.maxTime.toFixed(6)}s`);
    if(!metrics.pass)failures++;
  }
  assert.ok(report.cases.length,'at least one comparison case selected');
  report.accepted=failures===0;
  writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
  console.log(`${report.cases.length} actual OfflineAudioContext comparisons; ${failures} outside equivalence gates.${keep?' Artifacts: '+dir:''}`);
  if(failures && process.env.NOTE_DSP_MEASURE_ONLY!=='1')process.exitCode=1;
} finally {await close();if(!keep)rmSync(dir,{recursive:true,force:true});}
