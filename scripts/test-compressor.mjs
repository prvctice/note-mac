#!/usr/bin/env node
// Isolated bus-compressor proof. No website/native application activation.
import {spawnSync} from 'node:child_process';
import {mkdtempSync,mkdirSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {dspTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const keep=!!process.env.NOTE_COMPRESSOR_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_COMPRESSOR_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-compressor-'));
mkdirSync(out,{recursive:true});
const env={...process.env,CARGO_TARGET_DIR:dspTarget,CARGO_INCREMENTAL:'0',
 RUSTFLAGS:[process.env.RUSTFLAGS,'-C embed-bitcode=yes'].filter(Boolean).join(' '),
 PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
const cargo=process.platform==='win32'?'cargo.exe':'cargo',manifest=['--manifest-path','rust/dsp/Cargo.toml'];
function run(command,args){const r=spawnSync(command,args,{cwd:root,env,stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||command+' failed');}
try{
 run(cargo,['fmt',...manifest,'--check']);
 run(cargo,['test',...manifest,'--locked','--lib','compressor']);
 run(cargo,['test',...manifest,'--locked','--test','compressor_allocations']);
 run(cargo,['test',...manifest,'--release','--locked','--test','compressor_allocations']);
 run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings']);
 run(cargo,['build',...manifest,'--features','reference','--release','--locked','--example','compressor-render']);
 run(cargo,['rustc',...manifest,'--features','reference','--release','--locked','--target','wasm32-unknown-unknown','--lib','--crate-type','cdylib']);
 run(process.execPath,['tests/dsp/compressor-compare.mjs',path.join(out,'comparison')]);
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep)rmSync(out,{recursive:true,force:true});}
