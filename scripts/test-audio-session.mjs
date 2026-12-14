#!/usr/bin/env node
// Browser session/timers/retained-queue service through an actual AudioWorklet.
import {spawnSync} from 'node:child_process';
import {mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url)),keep=!!process.env.NOTE_AUDIO_SESSION_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_AUDIO_SESSION_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-audio-session-'));mkdirSync(out,{recursive:true});
const env={...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0',PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
const cargo=process.platform==='win32'?'cargo.exe':'cargo',manifest=['--manifest-path','rust/audio-control/Cargo.toml'];
function run(cmd,args){const r=spawnSync(cmd,args,{cwd:root,env,stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||cmd+' failed');}
let success=false;
try{
 run(cargo,['fmt',...manifest,'--check']);run(cargo,['test',...manifest,'--locked']);run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings']);
 for(const crate of['audio-control','browser-audio'])run(cargo,['rustc','--manifest-path',`rust/${crate}/Cargo.toml`,'--release','--lib','--target','wasm32-unknown-unknown','--crate-type','cdylib','--locked']);
 for(const p of['src/audio/rust-audio-session.js','src/audio/rust-render-node.js','src/audio/rust-render-processor.js','tests/dsp/audio-session-browser.mjs'])run(process.execPath,['--check',p]);
 run(process.execPath,['tests/dsp/audio-session-browser.mjs',path.join(out,'browser')]);success=true;
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep&&success)rmSync(out,{recursive:true,force:true});else if(!keep)console.error('Failed audio-session evidence retained at '+out);}
