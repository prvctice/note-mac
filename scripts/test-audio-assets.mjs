#!/usr/bin/env node
import {spawnSync} from 'node:child_process';
import {mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {dspTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const keep=!!process.env.NOTE_ASSET_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_ASSET_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-audio-assets-'));
mkdirSync(out,{recursive:true});
const env={...process.env,CARGO_TARGET_DIR:dspTarget,CARGO_INCREMENTAL:'0',
 RUSTFLAGS:[process.env.RUSTFLAGS,'-C embed-bitcode=yes'].filter(Boolean).join(' '),
 NOTE_ASSET_RATES:process.env.NOTE_ASSET_RATES||'8000,22050,44100,48000,96000,192000',
 PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
const cargo=process.platform==='win32'?'cargo.exe':'cargo';
const manifest=['--manifest-path','rust/audio-assets/Cargo.toml'];
function run(command,args){const r=spawnSync(command,args,{cwd:root,env,stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||command+' failed');}
try{
 run(cargo,['fmt',...manifest,'--check']);
 run(cargo,['test',...manifest,'--locked']);
 run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings']);
 run(cargo,['build',...manifest,'--release','--locked','--example','decode-piano']);
 run(cargo,['rustc',...manifest,'--release','--locked','--target','wasm32-unknown-unknown','--lib','--crate-type','cdylib']);
 run(process.execPath,['tests/dsp/audio-assets-compare.mjs',path.join(out,'preparation')]);
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep)rmSync(out,{recursive:true,force:true});}
