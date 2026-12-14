#!/usr/bin/env node
// Wire declarations and product dimensions have one Rust source of truth.
import {spawnSync} from 'node:child_process';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const cargo=path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin','cargo');
const result=spawnSync(cargo,['run','--manifest-path','rust/desktop-protocol/Cargo.toml','--release','--features','typescript','--example','export-typescript','--locked','--',...(process.argv.includes('--check')?['--check']:[])],
 {cwd:root,env:{...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0'},stdio:'inherit'});
if(result.error)throw result.error;process.exitCode=result.status||0;
