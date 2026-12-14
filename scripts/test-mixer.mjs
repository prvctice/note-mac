#!/usr/bin/env node
// Isolated full mixer verification. Never launches the app or speaker output.
import {spawnSync} from 'node:child_process';
import {mkdtempSync,mkdirSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {dspTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url)),keep=!!process.env.NOTE_MIXER_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_MIXER_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-mixer-'));mkdirSync(out,{recursive:true});let success=false;
const env={...process.env,CARGO_TARGET_DIR:dspTarget,CARGO_INCREMENTAL:'0',RUSTFLAGS:[process.env.RUSTFLAGS,'-C embed-bitcode=yes'].filter(Boolean).join(' '),PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
const cargo=process.platform==='win32'?'cargo.exe':'cargo',manifest=['--manifest-path','rust/dsp/Cargo.toml'];
function run(command,args){const r=spawnSync(command,args,{cwd:root,env,stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||command+' failed');}
try{
 run(cargo,['fmt',...manifest,'--check']);run(cargo,['test',...manifest,'--locked','--lib','mixer']);
 run(cargo,['test',...manifest,'--locked','--test','mixer_allocations','--test','no_alloc']);run(cargo,['test',...manifest,'--release','--locked','--test','mixer_allocations','--test','no_alloc']);
 run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings']);
 run(cargo,['build',...manifest,'--features','reference','--release','--locked','--example','mixer-render']);run(cargo,['rustc',...manifest,'--features','reference','--release','--locked','--target','wasm32-unknown-unknown','--lib','--crate-type','cdylib']);
 run(process.execPath,['tests/dsp/mixer-compare.mjs',path.join(out,'comparison')]);success=true;
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep&&success)rmSync(out,{recursive:true,force:true});else if(!keep)console.error('Failed mixer evidence retained at '+out);}
