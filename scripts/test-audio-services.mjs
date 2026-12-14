#!/usr/bin/env node
import {spawnSync} from 'node:child_process';
import {mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url)),keep=!!process.env.NOTE_AUDIO_SERVICES_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_AUDIO_SERVICES_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-audio-services-'));mkdirSync(out,{recursive:true});
const env={...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0',PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
function run(cmd,args,extra={}){const r=spawnSync(cmd,args,{cwd:root,env:{...env,...extra},stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||cmd+' failed');}
const cargo=process.platform==='win32'?'cargo.exe':'cargo';let success=false;
try{
 for(const crate of['audio-control','browser-audio','audio-assets']){
  const manifest=['--manifest-path',`rust/${crate}/Cargo.toml`],extra=crate==='audio-assets'?{RUSTFLAGS:[env.RUSTFLAGS,'-C embed-bitcode=yes'].filter(Boolean).join(' ')}:{};
  run(cargo,['fmt',...manifest,'--check']);run(cargo,['test',...manifest,'--locked'],extra);run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings'],extra);
  run(cargo,['rustc',...manifest,'--release','--lib','--target','wasm32-unknown-unknown','--crate-type','cdylib','--locked'],extra);
  if(crate==='audio-assets')run(cargo,['build',...manifest,'--release','--locked','--example','decode-piano'],extra);
 }
 for(const p of['src/audio/rust-audio-session.js','src/audio/rust-render-node.js','src/audio/rust-render-processor.js','src/audio/rust-sample-worker.js','src/audio/rust-sample-preparer.js','tests/dsp/audio-services-browser.mjs'])run(process.execPath,['--check',p]);
 run(process.execPath,['tests/dsp/audio-services-browser.mjs',path.join(out,'browser')]);success=true;
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep&&success)rmSync(out,{recursive:true,force:true});else if(!keep)console.error('Failed audio-service evidence retained at '+out);}
