// Real Mach-O slices, merger, signing and inspection. C fixtures stand in for
// Cargo so a Mac without both Rust targets can still check this part of release.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import {buildUniversal, targets, universalInstaller, universalZip, verifyMacBinary} from '../scripts/universal-mac.mjs';

if (process.platform !== 'darwin') process.exit(0);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'note-universal-test-'));
const run = (cmd,args) => execFileSync(cmd,args,{encoding:'utf8',timeout:30000});
const source = path.join(dir,'fixture.c'), output = path.join(dir,'merged');
const built = new Set();
function fixture(cmd,args) {
  if (cmd !== 'cargo') return run(cmd,args);
  const target = args[args.indexOf('--target')+1];
  const arch = Object.keys(targets).find(a => targets[a]===target);
  const name = {'src-tauri/Cargo.toml':'note-desktop','rust/note-mcp/Cargo.toml':'note-mcp',
    'rust/note-mp3/Cargo.toml':'libnote_mp3.dylib'}[args.at(-1)];
  assert.ok(name && arch && args.includes('--locked') && args.includes('--release'));
  const dest = path.join(dir,target,'release',name);
  fs.mkdirSync(path.dirname(dest),{recursive:true});
  const flags = name.endsWith('dylib') ? ['-dynamiclib','-Wl,-install_name,@rpath/libnote_mp3.dylib']
    : ['-Wl,-rpath,@executable_path/../Frameworks'];
  run('/usr/bin/clang',['-arch',arch,arch === 'x86_64' && name === 'note-desktop' ? '-mmacosx-version-min=10.13' : '-mmacosx-version-min=11.0',...flags,source,'-o',dest]);
  built.add(dest);
}
try {
  fs.writeFileSync(source,'int main(void){return 0;}\n'+['abi','version','open','encode_float','flush','lametag','close']
    .map(n=>'int note_mp3_'+n+'(void){return 0;}').join('\n'));
  buildUniversal(fixture,dir,output);
  assert.equal(built.size,6);
  assert.equal(fs.readdirSync(output).length,3);
  for (const name of fs.readdirSync(output)) {
    const file = path.join(output,name);
    run('/usr/bin/codesign',['-f','-s','-',file]);
    run('/usr/bin/codesign',['--verify','--strict','--all-architectures',file]);
    verifyMacBinary(run,file,true,'11.0');
    assert.throws(()=>verifyMacBinary(run,file,false,'11.0'), /needs arm64/);
    assert.throws(()=>verifyMacBinary(run,file,true,'10.15'), /needs macOS/);
    if (!name.endsWith('dylib')) run(file,[]);
  }
  const thin = path.join(dir,targets.arm64,'release','note-desktop');
  assert.throws(()=>verifyMacBinary(run,thin,true,'11.0'),/x86_64/);
  verifyMacBinary(run,thin,false,'11.0');
  const sourceInstaller = fs.readFileSync(new URL('../scripts/install.sh',import.meta.url),'utf8');
  const installer = universalInstaller(sourceInstaller);
  assert.ok(installer.includes('ZIP='+universalZip+'\n'));
  run('/bin/sh',['-n','-c',installer]);
  // Exercise only the architecture check, without downloading, replacing or opening an app.
  for (const [arch,arm,universal,allowed] of [['x86_64',0,false,false],['x86_64',0,true,true],
      ['x86_64',1,false,true],['arm64',1,true,true],['arm64',1,false,true],['i386',0,true,false]]) {
    const prefix = 'uname(){ if [ "$1" = -s ]; then echo Darwin; else echo '+arch+'; fi; }; sysctl(){ echo '+arm+'; };\n';
    const check = () => execFileSync('/bin/sh',['-c',prefix+(universal?installer:sourceInstaller).split('macos=$(sw_vers')[0]],{stdio:'pipe'});
    if (allowed) check(); else assert.throws(check);
  }
  console.log('PASS dual-architecture packaging, signing, minimum OS, component checks and installer selection');
} finally { fs.rmSync(dir,{recursive:true,force:true}); }
