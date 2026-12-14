// Compare complete unfiltered oscillator PCM; no website activation or speakers.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdirSync,readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';
const root=process.cwd(),binary=process.env.NOTE_WAVE_BINARY||path.join(dspTarget,'release/examples/wave-render');
const keep=process.env.NOTE_WAVE_ARTIFACTS,dir=keep?path.resolve(keep):mkdtempSync(path.join(tmpdir(),'note-wave-dsp-'));
mkdirSync(dir,{recursive:true});
const report={scope:'prepared unfiltered band-limited oscillators; native primitive only',thresholds:{maxError:1e-5,minSnrDb:80},cases:[]};
const {page,close}=await launch({root});let failures=0;
try {
  await page.goto(page.url('tests/dsp-modal-browser.html?mute=1'));
  await page.waitFor('typeof window.renderWaveformReference === "function"',{what:'frozen browser oscillator'});
  for(const rate of (process.env.NOTE_DSP_RATES||'24000,44100,48000,96000').split(',').map(Number))
  for(const shape of ['sine','square','sawtooth','triangle'])
  for(const spec of [{frequency:0,detune:0,start:0},{frequency:.5,detune:0,start:0},{frequency:2,detune:0,start:0},{frequency:3,detune:0,start:0},{frequency:-440,detune:0,start:0},{frequency:55,detune:0,start:0},{frequency:261.6255653005986,detune:-5,start:.01},{frequency:261.6255653005986,detune:5,start:.010013},{frequency:440,detune:0,start:0},{frequency:4186,detune:0,start:0},{frequency:12543,detune:0,start:.01}]) {
    const config={...spec,rate,shape,frames:Math.ceil(rate*.4)},name=[shape,rate,spec.frequency,spec.detune,spec.start].join('-');
    if(process.env.NOTE_DSP_CASE&&!name.includes(process.env.NOTE_DSP_CASE))continue;
    const reference=await page.eval('window.renderWaveformReference('+JSON.stringify(config)+')');
    report.userAgent=reference.userAgent;
    const referenceBytes=Buffer.alloc(config.frames*4);
    for(let at=0;at<referenceBytes.length;at+=65536){
      const count=Math.min(65536,referenceBytes.length-at);
      const chunk=Buffer.from(await page.eval('window.readModalReferencePCM('+at+','+count+')'),'base64');
      assert.equal(chunk.length,count);chunk.copy(referenceBytes,at);
    }
    await page.eval('window.releaseModalReferencePCM()');
    const prefix=path.join(dir,name),run=spawnSync(binary,[shape,String(rate),String(spec.frequency),String(spec.detune),String(spec.start),String(config.frames),prefix+'.native.f32',prefix+'.metadata.json'],{encoding:'utf8'});
    assert.equal(run.status,0,run.stderr||run.error?.message);writeFileSync(prefix+'.browser.f32',referenceBytes);
    const actual=readFileSync(prefix+'.native.f32');assert.equal(actual.length,referenceBytes.length);
    let maxError=0,error=0,signal=0,maxFrame=0;
    for(let at=0;at<actual.length;at+=4){
      const a=actual.readFloatLE(at),b=referenceBytes.readFloatLE(at),d=a-b;
      assert.ok(Number.isFinite(a)&&Number.isFinite(b));error+=d*d;signal+=b*b;
      if(Math.abs(d)>maxError){maxError=Math.abs(d);maxFrame=at/4;}
    }
    const snrDb=error?10*Math.log10(signal/error):Infinity,rmsError=Math.sqrt(error/config.frames),referenceRms=Math.sqrt(signal/config.frames);
    const pass=maxError<=report.thresholds.maxError&&(referenceRms<1e-12?rmsError<1e-12:snrDb>=report.thresholds.minSnrDb);
    report.cases.push({name,config,maxError,maxFrame,snrDb,rmsError,referenceRms,pass,metadata:JSON.parse(readFileSync(prefix+'.metadata.json'))});
    if(!pass)failures++;
    console.log((pass?'PASS ':'FAIL ')+name+': max='+maxError.toExponential(3)+', SNR='+snrDb.toFixed(1)+' dB');
    writeFileSync(path.join(dir,'report.json'),JSON.stringify(report,null,2)+'\n');
  }
  console.log(report.cases.length+' oscillator comparisons, '+failures+' failures');
  assert.ok(report.cases.length);assert.equal(failures,0);
}finally{await close();if(!keep)rmSync(dir,{recursive:true,force:true});}
