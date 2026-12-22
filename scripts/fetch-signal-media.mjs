import fs from 'node:fs/promises';
import path from 'node:path';
import crypto from 'node:crypto';
import {fileURLToPath} from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const manifest=JSON.parse(await fs.readFile(path.join(root,'scenes/signal/media-manifest.json'),'utf8'));
const checkOnly=process.argv.includes('--check');
// npm run fetch:media downloads the scenes' footage: Signal's (Shimmer plays the same clips) and Blue Hour's, about 820 MB. --only=<a,b>
// takes just the clips whose path contains one of the words, e.g. --only=c47-1 to try one small clip.
const only=process.argv.find(a=>a.startsWith('--only='))?.slice(7).split(',').filter(Boolean);
if(only)manifest.files=manifest.files.filter(f=>only.some(w=>f.path.includes(w)));
if(only&&!manifest.files.length)throw Error('No clip matches --only='+only.join(','));
const digest=data=>crypto.createHash('sha256').update(data).digest('hex');
let cursor=0,verified=0;
async function worker(){
 while(cursor<manifest.files.length){
  const entry=manifest.files[cursor++];
  if(!/^scenes\/(?:signal\/assets\/(?:collection\/)?[a-z0-9-]+|blue-hour\/assets\/0[1-8])\.mp4$/.test(entry.path))throw Error('Invalid media path');
  const file=path.join(root,entry.path);
  let existing;
  try{existing=await fs.readFile(file);}catch(error){if(error.code!=='ENOENT')throw error;}
  if(existing){
   if(existing.length!==entry.bytes||digest(existing)!==entry.sha256)throw Error('Media differs; preserving local file: '+entry.path);
  }else{
   if(checkOnly)throw Error('Missing media: '+entry.path+'; run node scripts/fetch-signal-media.mjs');
   // Releases built before the system-pass layout publish the footage under experiments/signal/; try that if the
   // media host has no copy at the current path yet.
   let response=await fetch(new URL(entry.path,manifest.baseUrl));
   if(response.status===403||response.status===404)response=await fetch(new URL(entry.path.replace(/^scenes\//,'experiments/'),manifest.baseUrl));
   if(!response.ok)throw Error('Download failed '+response.status+': '+entry.path);
   const bytes=Buffer.from(await response.arrayBuffer());
   if(bytes.length!==entry.bytes||digest(bytes)!==entry.sha256)throw Error('Media checksum mismatch: '+entry.path);
   await fs.mkdir(path.dirname(file),{recursive:true});
   const temporary=file+'.partial-'+process.pid;
   try{await fs.writeFile(temporary,bytes,{flag:'wx'});await fs.rename(temporary,file);}
   finally{await fs.rm(temporary,{force:true});}
  }
  verified++;if(verified%10===0)console.log('Verified '+verified+'/'+manifest.files.length+' media files');
 }
}
await Promise.all([worker(),worker()]);
console.log('PASS '+verified+' clips match the release media manifest');
