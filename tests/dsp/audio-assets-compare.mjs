// Full byte-input FLAC decode/resampling against Web Audio, native and WASM.
// Only bounded transfers cross DevTools; one disposable native PCM file is used.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync,mkdirSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {resolve,join,basename} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch} from '../lib/browser.mjs';
import {dspTarget} from '../../scripts/rust-target.mjs';

const root=resolve(fileURLToPath(new URL('../../',import.meta.url)));
const out=resolve(process.argv[2]||'artifacts/audio-assets-v1');mkdirSync(out,{recursive:false});
const native=join(dspTarget,'release/examples/decode-piano');
const wasm=join(dspTarget,'wasm32-unknown-unknown/release/note_audio_assets.wasm');
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const files = ['mono16-1025', 'stereo24-4097']
 .map(name => 'rust/audio-assets/tests/fixtures/' + name + '.flac')
 .filter(file => !process.env.NOTE_ASSET_FILES || process.env.NOTE_ASSET_FILES.split(',').includes(basename(file)));
const rates=(process.env.NOTE_ASSET_RATES||'44100,48000').split(',').map(Number);
const report={kind:'audio-assets-native-wasm-browser-comparison',accepted:false,
 scope:'Complete FLAC decoding and decode-time sample-rate conversion from identical encoded bytes; preparation only, without resource cache/renderer lease or app activation claims.',
 thresholds:{maxAbsoluteError:1e-5,minSnrDb:80,nativeWasmMaxError:1e-6,nativeRateByteExact:true},
 binaries:{native:sha(readFileSync(native)),wasm:sha(readFileSync(wasm))},cases:[]};
function floats(b){assert.equal(b.length%4,0);return new Float32Array(b.buffer,b.byteOffset,b.length/4);}
function compare(actual,reference){
 assert.equal(actual.length,reference.length);let max=0,at=0,power=0,error=0;
 for(let i=0;i<actual.length;i++){
  assert(Number.isFinite(actual[i])&&Number.isFinite(reference[i]));
  const d=actual[i]-reference[i];if(Math.abs(d)>max){max=Math.abs(d);at=i;}
  error+=d*d;power+=reference[i]*reference[i];
 }
 const snr=error?10*Math.log10(power/error):Infinity;
 return {maxError:max,maxSample:at,snrDb:Number.isFinite(snr)?snr:null,
  pass:max<=1e-5&&(power?snr>=80:error===0)};
}
async function pcm(page,info){
 const bytes=Buffer.alloc(info.frames*info.channels*4);
 for(let at=0;at<bytes.length;at+=131072){
  const count=Math.min(131072,bytes.length-at);
  Buffer.from(await page.eval(`window.readAssetPCM(${at},${count})`),'base64').copy(bytes,at);
 }
 await page.eval('window.releaseAssetPCM()');return bytes;
}
let browser;
const temporary=join(out,'current.f32');
try {
 browser=await launch({root});const page=browser.page;
 await page.goto(page.url('tests/dsp/audio-assets-browser.html?mute=1'));
 await page.waitFor('window.assetReady===true');
 report.browser=await page.eval(`window.prepareAssets(${JSON.stringify(readFileSync(wasm).toString('base64'))})`);
 for(const file of files){
  const input=readFileSync(join(root,file)),inputHash=sha(input);
  for(const rate of rates){
   const result=spawnSync(native,[String(rate),join(root,file),temporary],{encoding:'utf8'});
   assert.equal(result.status,0,result.stderr);const info=JSON.parse(result.stdout);
   const nativeBytes=readFileSync(temporary);
   const ref=await page.eval(`window.renderAssetReference(${JSON.stringify('/'+file)},${rate})`);
   assert.deepEqual(info,ref);
   const reference=await pcm(page,ref);
   const actual=await page.eval(`window.renderAssetRust(${JSON.stringify('/'+file)},${rate})`);
   assert.equal(actual.frames,info.frames);assert.equal(actual.channels,info.channels);
   const wasmBytes=await pcm(page,actual);
   const n=compare(floats(nativeBytes),floats(reference)),w=compare(floats(wasmBytes),floats(reference));
   const nw=compare(floats(nativeBytes),floats(wasmBytes));
   const byteExact=nativeBytes.equals(reference)&&wasmBytes.equals(reference);
   const row={file,inputSha256:inputHash,rate,frames:info.frames,channels:info.channels,
    native:n,wasm:w,nativeWasm:nw,nativeRateByteExact:rate===48000?byteExact:null,
    hashes:{native:sha(nativeBytes),wasm:sha(wasmBytes),reference:sha(reference)},memoryPages:actual.memoryPages,
    pass:n.pass&&w.pass&&nw.maxError<=1e-6&&(rate!==48000||byteExact)};
   report.cases.push(row);writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');
   console.log(`${row.pass?'PASS':'FAIL'} ${basename(file)} @ ${rate}: native=${n.maxError}, WASM=${w.maxError}, SNR=${n.snrDb}`);
   if(!row.pass){
    for(const [name,data]of [['native',nativeBytes],['reference',reference],['wasm',wasmBytes]])writeFileSync(join(out,'failure-'+report.cases.length+'-'+name+'.f32'),data);
    if(!process.env.NOTE_ASSET_KEEP_GOING)throw Error('Audio preparation equivalence failed');
   }
  }
 }
 report.accepted=report.cases.length>0&&report.cases.every(c=>c.pass);
 writeFileSync(join(out,'report.json'),JSON.stringify(report,null,2)+'\n');assert(report.accepted);
 console.log(`PASS ${report.cases.length} complete FLAC/preparation comparisons; all handles released.`);
}finally{await browser?.close();rmSync(temporary,{force:true});}
