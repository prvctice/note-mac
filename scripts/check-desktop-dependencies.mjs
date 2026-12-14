#!/usr/bin/env node
// The production WebView app uses the music host, never the retired renderer.
import {spawnSync} from 'node:child_process';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const cargo=path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin','cargo');
const result=spawnSync(cargo,['tree','--manifest-path','src-tauri/Cargo.toml','--locked','--offline','--edges','normal,build','--prefix','none'],{cwd:root,encoding:'utf8'});
if(result.status!==0)throw Error(result.stderr||result.error?.message||'Cannot inspect desktop dependencies');
const packages=new Set(result.stdout.split('\n').map(line=>line.split(' ')[0]));
const forbidden=['eframe','egui','egui-wgpu','egui-winit','wgpu','wgpu-core','wgpu-hal','naga'];
const present=forbidden.filter(name=>packages.has(name));
if(present.length)throw Error('Legacy native renderer dependencies selected: '+present.join(', ')+'. The Tauri music-host dependency must keep default-features=false.');
if(path.resolve(process.argv[1]||'')===fileURLToPath(import.meta.url))console.log('Desktop dependencies: music services selected; legacy native renderer excluded.');
