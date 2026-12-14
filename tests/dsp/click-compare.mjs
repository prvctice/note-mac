// Isolated native/WASM/Web Audio click PCM proof. This fixture builds nothing.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {existsSync,mkdtempSync,mkdirSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const root=resolve(process.env.NOTE_REPO_ROOT||process.cwd());
const {launch}=await import(pathToFileURL(join(root,'tests/lib/browser.mjs')));
const binary=process.env.NOTE_CLICK_BINARY;
const wasmPath=process.env.NOTE_CLICK_WASM;
assert(binary&&existsSync(binary),'Set NOTE_CLICK_BINARY to the root-built note-click-render executable');
assert(wasmPath&&existsSync(wasmPath),'Set NOTE_CLICK_WASM to the root-built note_dsp.wasm');
const wasmBytes=readFileSync(wasmPath),module=await WebAssembly.compile(wasmBytes);
assert.deepEqual(WebAssembly.Module.imports(module),[],'click proof WASM has no host imports');
const keep=process.env.NOTE_CLICK_ARTIFACTS,dir=keep?resolve(keep):mkdtempSync(join(tmpdir(),'note-click-dsp-'));
mkdirSync(dir,{recursive:true});
const cases=[];
function add(name,events,seconds=.25){cases.push({name,events,seconds});}
for(const accent of [false,true]){
  add(accent?'accent':'normal',[{frame:0,kind:'start',id:1,at:.01,accent}]);
  add((accent?'accent':'normal')+'-fractional',[{frame:0,kind:'start',id:1,at:.010013,accent}]);
  add((accent?'accent':'normal')+'-zero',[{frame:0,kind:'start',id:1,at:0,accent}]);
}
add('cancel-before-onset',[{frame:0,kind:'start',id:1,at:.1,accent:true},{frame:128,kind:'cancel',id:1}]);
add('cancel-during-attack',[{frame:0,kind:'start',id:1,at:.002,accent:true},{frame:128,kind:'cancel',id:1}]);
add('cancel-during-decay',[{frame:0,kind:'start',id:1,at:0,accent:false},{frame:512,kind:'cancel',id:1}]);
add('repeated-cancel',[{frame:0,kind:'start',id:1,at:.1,accent:true},{frame:128,kind:'cancel',id:1},{frame:128,kind:'cancel',id:1},{frame:256,kind:'cancel',id:1}]);
add('cancel-after-ended',[{frame:0,kind:'start',id:1,at:0,accent:false},{frame:4096,kind:'cancel',id:1}]);
add('overlap',[{frame:0,kind:'start',id:1,at:.01,accent:true},{frame:0,kind:'start',id:2,at:.012,accent:false},{frame:0,kind:'start',id:3,at:.035,accent:true}]);
add('cancel-all',[{frame:0,kind:'start',id:1,at:.01,accent:true},{frame:0,kind:'start',id:2,at:.15,accent:false},{frame:1024,kind:'cancel-all'}]);
add('future-at-later-call',[{frame:512,kind:'start',id:1,at:.05,accent:true}]);
add('late-before-decay-end',[{frame:512,kind:'start',id:1,at:0,accent:true}]);
add('late-during-floor',[{frame:2304,kind:'start',id:1,at:0,accent:false}]);
add('late-fully-elapsed',[{frame:4096,kind:'start',id:1,at:0,accent:true}]);
add('reuse-after-end',[{frame:0,kind:'start',id:1,at:0,accent:false},{frame:4096,kind:'start',id:1,at:.12,accent:true}]);

const adjacentBuffer=new ArrayBuffer(8),adjacentView=new DataView(adjacentBuffer);
function adjacent(value,ulps){adjacentView.setFloat64(0,value);adjacentView.setBigUint64(0,adjacentView.getBigUint64(0)+BigInt(ulps));return adjacentView.getFloat64(0);}
function boundaryCases(rate){
  const fixtures=[];
  for(const accent of [false,true]){
    const add=(name,at,frame=0)=>fixtures.push({name:`${accent?'accent':'normal'}-boundary-${name}`,seconds:.25,boundary:true,events:[{frame,kind:'start',id:1,at,accent}]});
    add('derived-above-integer',.04+.5*(128/rate));
    add('derived-exact-integer',.04+2.5*(128/rate));
    for(const ulps of [-1,0,1])add(`start-2084-ulp${ulps}`,adjacent(2084/rate,ulps));
    for(const part of [.25,.75])add(`start-fraction-${part}`,(2048+part)/rate);
    for(const ulps of [-1,0,1]){
      add(`stop-6912-ulp${ulps}`,adjacent(6912/rate-.06,ulps));
      add(`stop-round-half-ulp${ulps}`,adjacent((6912+1/2048)/rate-.06,ulps));
    }
    add('past-clamped-rounded-clock',0,rate===44100?1664:896);
    // frequency.value creates call-time automation. Fractional phase starts at
    // zero when that event is still in the source's first rendering quantum,
    // but keeps its ordinary fractional offset after crossing a quantum edge.
    for(const call of [0,512])for(const offset of [.25,88.2,127.75,128.25])
      add(`creation-${call}-onset-offset-${offset}`,(call+offset)/rate,call);
  }
  return fixtures;
}
function checkSourceBoundaries(pcm,reference){
  const event=reference.events[0],call=event.frame/reference.rate;
  const first=Math.ceil(Math.max(event.at,call)*reference.rate);
  const end=Math.ceil(Math.round(Math.max(event.at+.06,call)*reference.rate*1024)/1024);
  let firstNonzero=null,lastNonzero=null;
  for(let frame=0;frame<reference.frames;frame++)if(pcm[frame*2]!==0||pcm[frame*2+1]!==0){
    if(firstNonzero===null)firstNonzero=frame;lastNonzero=frame;
    assert(frame>=first&&frame<end,`source PCM outside [${first},${end}) at ${frame}`);
  }
  return {first,end,firstNonzero,lastNonzero};
}

function trace(reference){return [`note-click-dsp-v1 ${reference.rate} ${reference.frames}`,...reference.events.map(e=>e.kind==='start'
  ?`${e.frame} start ${e.id} ${e.at} ${Number(e.accent)}`:e.kind==='cancel'?`${e.frame} cancel ${e.id}`:`${e.frame} cancel-all`)].join('\n')+'\n';}
function samples(bytes){const out=new Float32Array(bytes.length/4);for(let i=0;i<out.length;i++)out[i]=bytes.readFloatLE(i*4);return out;}
function wav(bytes){assert.equal(bytes.toString('ascii',0,4),'RIFF');assert.equal(bytes.readUInt32LE(4)+8,bytes.length);assert.equal(bytes.toString('ascii',8,12),'WAVE');let data;
  for(let at=12;at+8<=bytes.length;){const name=bytes.toString('ascii',at,at+4),n=bytes.readUInt32LE(at+4);assert(at+8+n<=bytes.length);if(name==='fmt ')assert.deepEqual([bytes.readUInt16LE(at+8),bytes.readUInt16LE(at+10),bytes.readUInt16LE(at+22)],[3,2,32]);if(name==='data')data=bytes.subarray(at+8,at+8+n);at+=8+n+(n&1);}assert(data);return samples(data);}
function metrics(actual,want,maxGate=1e-5,snrGate=80){assert.equal(actual.length,want.length);let max=0,error=0,power=0,frame=0;
  for(let i=0;i<actual.length;i++){assert(Number.isFinite(actual[i])&&Number.isFinite(want[i]));const d=actual[i]-want[i];if(Math.abs(d)>max){max=Math.abs(d);frame=Math.floor(i/2);}error+=d*d;power+=want[i]*want[i];}
  const snr=error===0?Infinity:power===0?-Infinity:10*Math.log10(power/error);return {maxError:max,maxFrame:frame,snrDb:Number.isFinite(snr)?snr:null,pass:max<=maxGate&&(power===0?error===0:snr>=snrGate)};}
async function wasmRender(config,block=128){const instance=await WebAssembly.instantiate(module),e=instance.exports,h=e.note_click_new(config.rate,0);assert(h);assert.equal(e.note_click_abi_version(),1);
  const pcm=new Float32Array(config.frames*2),completed=new Set(),bytes=e.memory.buffer.byteLength;let cursor=0,ended=0;
  const drain=()=>{while(e.note_click_pop_ended(h)){completed.add(e.note_click_ended(h,0));ended++;}};
  try{while(e.note_click_frame(h)<config.frames){const frame=e.note_click_frame(h);
    while(cursor<config.events.length&&config.events[cursor].frame===frame){const a=config.events[cursor++];
      if(a.kind==='start'){assert.equal(e.note_click_start(h,a.id,a.at,Number(a.accent)),0);completed.delete(a.id);}
      else if(a.kind==='cancel'){if(!completed.has(a.id))assert.equal(e.note_click_cancel(h,a.id),0);}
      else e.note_click_cancel_all(h);
    }
    drain();const until=config.events[cursor]?.frame??config.frames,count=Math.min(block,until-frame);assert(count>0);
    assert.equal(e.note_click_process(h,count),0);const left=new Float32Array(e.memory.buffer,e.note_click_left(h),count),right=new Float32Array(e.memory.buffer,e.note_click_right(h),count);
    for(let i=0;i<count;i++){pcm[2*(frame+i)]=left[i];pcm[2*(frame+i)+1]=right[i];}drain();
  }assert.equal(e.note_click_active(h),0);assert.equal(e.note_click_retained(h),0);assert.equal(e.memory.buffer.byteLength,bytes,'render memory does not grow');return {pcm,ended};}
  finally{e.note_click_free(h);}}
const report={scope:'isolated dry metronome click; website routing remains unchanged',gates:{browserMax:1e-5,browserSnr:80,nativeWasmMax:5e-7,nativeWasmSnr:100},cases:[],routing:[]};
const {page,close}=await launch({root});let failures=0;
try{
  await page.goto(page.url('tests/dsp/click-browser.html?mute=1'));
  await page.waitFor('typeof window.renderClickReference === "function"',{what:'frozen metronome helper'});
  for(const rate of [44100,48000])for(const fixture of [...cases,...boundaryCases(rate)]){
    const reference=await page.eval(`window.renderClickReference(${JSON.stringify({...fixture,rate,frames:Math.ceil(fixture.seconds*rate)})})`);
    report.userAgent=reference.userAgent;const name=fixture.name+'-'+rate,input=trace(reference),output=join(dir,name+'.wav');
    writeFileSync(join(dir,name+'.trace.txt'),input);const run=spawnSync(binary,['-',output],{input,encoding:'utf8'});assert.equal(run.status,0,name+' '+run.stderr);
    const native=wav(readFileSync(output)),cleanup=JSON.parse(run.stdout),expected=samples(Buffer.from(reference.pcm,'base64'));
    const wantedEnded=reference.events.filter(e=>e.kind==='start').length;
    assert.equal(cleanup.active,0);assert.equal(cleanup.retained,0);assert.equal(cleanup.ended,wantedEnded);assert.equal(reference.retained,0);assert.equal(reference.ended,wantedEnded);
    const wasm=await wasmRender(reference),split=await wasmRender(reference,17);assert.equal(wasm.ended,wantedEnded);assert.deepEqual(wasm.pcm,split.pcm,'WASM block partition invariance');
    const boundaries=fixture.boundary?{browser:checkSourceBoundaries(expected,reference),native:checkSourceBoundaries(native,reference),wasm:checkSourceBoundaries(wasm.pcm,reference)}:undefined;
    const browser=metrics(native,expected),nativeWasm=metrics(wasm.pcm,native,5e-7,100),pass=browser.pass&&nativeWasm.pass;
    report.cases.push({name,rate,frames:reference.frames,events:reference.events,cleanup,browser,nativeWasm,boundaries,pass});
    writeFileSync(join(dir,name+'.reference.f32'),Buffer.from(reference.pcm,'base64'));
    console.log(`${pass?'PASS':'FAIL'} ${name}: browser max=${browser.maxError} SNR=${browser.snrDb}; native/WASM max=${nativeWasm.maxError}`);
    if(!pass)failures++;
  }
  const core=readFileSync(join(root,'assets/wasm/note_core.wasm')).toString('base64');
  await page.eval(`window.prepareClickRouting(${JSON.stringify(core)})`);
  for(const rate of [44100,48000]){
    const fixture={rate,frames:Math.ceil(rate*.15),events:[{frame:0,kind:'start',id:1,at:.01,accent:true}]},rendered=await wasmRender(fixture);
    const encoded=Buffer.from(rendered.pcm.buffer).toString('base64');report.routing.push({rate,checks:await page.eval(`window.checkClickRouting(${JSON.stringify({...fixture,encoded})})`)});
  }
  writeFileSync(join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
  assert.equal(failures,0,'click PCM equivalence gates');console.log(`${report.cases.length} click PCM comparisons and ${report.routing.length*4} actual graph routing checks passed.`);
}finally{close();if(!keep)rmSync(dir,{recursive:true,force:true});}
