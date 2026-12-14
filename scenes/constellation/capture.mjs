#!/usr/bin/env node
// Serves the repo root and captures headless-Chrome screenshots of the
// constellation study page. Verifies the WebGL canvas actually rendered
// (not a blank frame) before declaring success.
//
// Usage:
//   node experiments/constellation/capture.mjs <outfile.png> [--url-suffix "&t=5"] [--port 8931]
//   node experiments/constellation/capture.mjs --multi round-1 idle:0 chord:4.2 release:5.9
//     (writes round-1-idle.png, round-1-chord.png, round-1-release.png)

import {spawn,spawnSync} from 'node:child_process';
import {existsSync,statSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname=path.dirname(fileURLToPath(import.meta.url));
const repoRoot=path.resolve(__dirname,'..','..');
const PORT=Number((process.argv.find(a=>a.startsWith('--port='))||'').split('=')[1])||8931;
const CHROME='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const WIDTH=1200,HEIGHT=856;

function isPortListening(port){
 const r=spawnSync('lsof',['-iTCP:'+port,'-sTCP:LISTEN']);
 return r.status===0;
}

function startServer(){
 if(isPortListening(PORT)){console.log(`[capture] port ${PORT} already listening, reusing`);return null;}
 const proc=spawn('python3',['-m','http.server',String(PORT)],{cwd:repoRoot,stdio:['ignore','pipe','pipe']});
 return proc;
}

function waitForServer(port,timeoutMs=8000){
 const deadline=Date.now()+timeoutMs;
 return new Promise((resolve,reject)=>{
  const attempt=()=>{
   const r=spawnSync('curl',['-s','-o','/dev/null','-w','%{http_code}','http://127.0.0.1:'+port+'/']);
   if(r.stdout&&r.stdout.toString().trim().length){resolve();return;}
   if(Date.now()>deadline){reject(new Error('server did not come up in time'));return;}
   setTimeout(attempt,150);
  };
  attempt();
 });
}

function captureOne(url,outfile,{gpu='metal'}={}){
 const args=[
  '--headless=new',
  gpu==='metal'?'--use-angle=metal':'--use-angle=swiftshader',
  ...(gpu==='swiftshader'?['--enable-unsafe-swiftshader']:[]),
  '--window-size='+WIDTH+','+HEIGHT,
  '--hide-scrollbars',
  '--virtual-time-budget=6000',
  '--screenshot='+outfile,
  '--default-background-color=00000000',
  url,
 ];
 const r=spawnSync(CHROME,args,{stdio:['ignore','pipe','pipe'],timeout:30000});
 return r;
}

function isBlank(pngPath){
 // Cheap blank-check: a valid, non-trivial PNG should be several KB for a
 // 1200x856 photographic-looking frame; near-empty files are suspect.
 if(!existsSync(pngPath))return true;
 const size=statSync(pngPath).size;
 return size<3000;
}

async function main(){
 const args=process.argv.slice(2);
 const server=startServer();
 try{
  await waitForServer(PORT);
  const baseUrl=`http://127.0.0.1:${PORT}/experiments/constellation/study.html`;

  if(args[0]==='--multi'){
   const prefix=args[1];
   const specs=args.slice(2); // name:time
   const outDir=args.find(a=>a.startsWith('--outdir='));
   const dir=outDir?outDir.split('=')[1]:path.join(repoRoot,'.dream-loop','constellation');
   for(const spec of specs){
    const [name,t]=spec.split(':');
    const demo=name==='idle'?0:1; // idle = genuinely silent, no demo notes
    const url=`${baseUrl}?demo=${demo}&t=${t}`;
    const outfile=path.join(dir,`${prefix}-${name}.png`);
    let r=captureOne(url,outfile,{gpu:'metal'});
    if(r.status!==0||isBlank(outfile)){
     console.log(`[capture] metal path failed/blank for ${name}, retrying with swiftshader`);
     r=captureOne(url,outfile,{gpu:'swiftshader'});
    }
    if(isBlank(outfile)){
     console.error(`[capture] FAILED: ${outfile} still blank/missing`);
     console.error(r.stderr?.toString().slice(-2000));
    } else {
     console.log(`[capture] OK ${outfile} (${statSync(outfile).size} bytes)`);
    }
   }
  } else {
   const outfile=args[0]||path.join(repoRoot,'.dream-loop','constellation','capture.png');
   const suffixIdx=args.indexOf('--url-suffix');
   const suffix=suffixIdx>=0?args[suffixIdx+1]:'';
   const url=baseUrl+(suffix?('?'+suffix.replace(/^[?&]/,'')):'');
   let r=captureOne(url,outfile,{gpu:'metal'});
   if(r.status!==0||isBlank(outfile)){
    console.log('[capture] metal path failed/blank, retrying with swiftshader');
    r=captureOne(url,outfile,{gpu:'swiftshader'});
   }
   if(isBlank(outfile)){
    console.error('[capture] FAILED: output still blank/missing');
    console.error(r.stderr?.toString().slice(-2000));
    process.exitCode=1;
   } else {
    console.log(`[capture] OK ${outfile} (${statSync(outfile).size} bytes)`);
   }
  }
 } finally {
  if(server){server.kill();}
 }
}

main().catch(e=>{console.error(e);process.exitCode=1;});
