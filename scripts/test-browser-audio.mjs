#!/usr/bin/env node
// Production browser boundary on real AudioWorklet, without website activation.
import {spawnSync} from 'node:child_process';
import {mkdirSync,mkdtempSync,rmSync} from 'node:fs';
import {homedir,tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';
const root=fileURLToPath(new URL('../',import.meta.url)),keep=!!process.env.NOTE_BROWSER_AUDIO_ARTIFACTS;
const out=keep?path.resolve(root,process.env.NOTE_BROWSER_AUDIO_ARTIFACTS):mkdtempSync(path.join(tmpdir(),'note-browser-audio-'));mkdirSync(out,{recursive:true});
const env={...process.env,CARGO_TARGET_DIR:rustTarget,CARGO_INCREMENTAL:'0',PATH:path.join(process.env.CARGO_HOME||path.join(homedir(),'.cargo'),'bin')+path.delimiter+(process.env.PATH||'')};
const cargo=process.platform==='win32'?'cargo.exe':'cargo',manifest=['--manifest-path','rust/browser-audio/Cargo.toml'];
function run(command,args){const r=spawnSync(command,args,{cwd:root,env,stdio:'inherit'});if(r.status!==0)throw Error(r.error?.message||command+' failed');}
let success=false;
try{
 run(cargo,['fmt',...manifest,'--check']);run(cargo,['test',...manifest,'--locked']);
 run(cargo,['test',...manifest,'--release','--locked','--test','pull_allocations']);
 run(cargo,['clippy',...manifest,'--all-targets','--locked','--','-D','warnings']);
 run(cargo,['build',...manifest,'--release','--locked','--example','worklet-replay']);
 run(cargo,['rustc',...manifest,'--release','--lib','--target','wasm32-unknown-unknown','--crate-type','cdylib','--locked']);
 // The desktop engine (feature desktop, docs/web/ENGINE-BROWSER.md): linted and tested natively, built for the
 // browser with simd128 (profile web) and without it (its own target directory), and its native side.
 run(cargo,['clippy',...manifest,'--all-targets','--features','desktop','--locked','--','-D','warnings']);
 run(cargo,['test',...manifest,'--release','--features','desktop','--locked']);
 // Its engine, one web session (docs/web/SOUND-CORE.md), and the sound core it shares with the desktop host.
 for(const crate of['rust/web-session','rust/sound-core']){const m=['--manifest-path',crate+'/Cargo.toml'];
  run(cargo,['fmt',...m,'--check']);run(cargo,['clippy',...m,'--all-targets','--locked','--','-D','warnings']);run(cargo,['test',...m,'--release','--locked']);}
 run(cargo,['check','--manifest-path','rust/sound-core/Cargo.toml','--release','--target','wasm32-unknown-unknown','--locked']);
 const simd=['--config','target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]'];
 const desktopWasm=['rustc',...manifest,'--profile','web','--lib','--target','wasm32-unknown-unknown','--crate-type','cdylib','--features','desktop','--locked'];
 run(cargo,[...desktopWasm,...simd]);
 const plainTarget=path.join(rustTarget,'web-nosimd');
 {const r=spawnSync(cargo,desktopWasm,{cwd:root,env:{...env,CARGO_TARGET_DIR:plainTarget},stdio:'inherit'});if(r.status!==0)throw Error('desktop engine (no simd128) build failed');}
 run(cargo,['build',...manifest,'--profile','web','--features','desktop','--example','suite-render','--locked']);
 const suiteWasm=path.join(rustTarget,'wasm32-unknown-unknown/web/note_browser_audio.wasm');
 run(process.execPath,['tests/dsp/suite-engine.mjs',suiteWasm,path.join(rustTarget,'web/examples/suite-render'),'--compare='+path.join(plainTarget,'wasm32-unknown-unknown/web/note_browser_audio.wasm')]);
 // The engine parity bound (docs/web/ENGINE-PARITY.md): render_hashes' phrases and the stock instruments' wider
 // cases, native against WebAssembly.
 const parity=['--manifest-path','rust/engine-parity/Cargo.toml'];
 run(cargo,['fmt',...parity,'--check']);run(cargo,['clippy',...parity,'--all-targets','--locked','--','-D','warnings']);
 run(cargo,['build',...parity,'--release','--bin','parity-native','--locked']);
 run(cargo,['rustc',...parity,'--release','--lib','--target','wasm32-unknown-unknown','--crate-type','cdylib','--locked']);
 run(process.execPath,['tests/dsp/engine-parity.mjs',path.join(rustTarget,'wasm32-unknown-unknown/release/note_engine_parity.wasm'),'check',path.join(rustTarget,'release/parity-native')]);
 // The JavaScript wire (sized from the generated track count) against the built WASM.
 run(process.execPath,['tests/dsp/browser-audio-wire.mjs',path.join(rustTarget,'wasm32-unknown-unknown/release/note_browser_audio.wasm')]);
 for(const p of['src/audio/rust-render-node.js','src/audio/rust-render-processor.js','tests/dsp/browser-render-worklet.mjs','tests/dsp/browser-audio-wire.mjs','tests/dsp/suite-engine.js','tests/dsp/suite-engine-processor.js','tests/dsp/suite-engine.mjs','tests/dsp/engine-parity.mjs','src/web/engine-session.js','src/web/engine-processor.js','tests/web/engine-script.js','tests/web/engine-worklet.mjs','src/web/host.js','src/web/host-hook.js','src/web/host-data.js','tests/web/web-host.mjs','tests/web/engine-stress.mjs','scripts/serve-play.mjs'])run(process.execPath,['--check',p]);
 run(process.execPath,['tests/dsp/browser-render-worklet.mjs',path.join(out,'worklet'),'--live-count=8','--suite='+suiteWasm]);
 // The production engine processor (src/web/engine-processor.js, docs/web/WEB-HOST.md) against Node, every instrument.
 run(process.execPath,['tests/web/engine-worklet.mjs',suiteWasm,path.join(out,'engine-worklet')]);
 // The desktop interface on the web host (docs/web/WEB-HOST.md): what shows works, the Display's web parts, playing, the
 // pad, the Sound square, no console errors (headless, muted).
 run(process.execPath,['tests/web/web-host.mjs',suiteWasm,path.join(out,'web-host')]);
 // The play build (build-release.mjs --play: the static site, the web engine its default), served from a throwaway
 // loopback server under /play/, the same checks; built with a download address, which its Get the app key must carry.
 const PLAY_DOWNLOAD='https://example.invalid/note.dmg';
 run(process.execPath,['scripts/build-release.mjs','--play','--out='+path.join(out,'play'),'--download='+PLAY_DOWNLOAD]);
 run(process.execPath,['tests/web/web-host.mjs','--play='+path.join(out,'play','site'),path.join(out,'web-host-play'),'--download='+PLAY_DOWNLOAD]);success=true;
}catch(error){console.error(error.message);process.exitCode=1;}
finally{if(!keep&&success)rmSync(out,{recursive:true,force:true});else if(!keep)console.error('Failed browser audio evidence retained at '+out);}
