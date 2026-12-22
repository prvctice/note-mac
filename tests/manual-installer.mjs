// Mac-only installer contract. No real release key or running NOTE. The only
// executable in the mock bundle is a CLI fixture that refuses to open a window.
import assert from 'node:assert/strict';
import {createHash, generateKeyPairSync, sign} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import {runInNewContext} from 'node:vm';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {universalInstaller, universalZip} from '../scripts/universal-mac.mjs';

if (process.platform !== 'darwin') {
  console.log('SKIP macOS manual installer');
  process.exit(0);
}
const repo = fileURLToPath(new URL('../',import.meta.url));
const source = fs.readFileSync(path.join(repo,'scripts/install.sh'),'utf8');
const pinned = fs.readFileSync(path.join(repo,'scripts/update-public.pem'),'utf8').trim();
assert(source.includes(pinned),'the installer and native updater must use the same release key');
const {privateKey,publicKey} = generateKeyPairSync('rsa',{modulusLength:2048});
const testKey = publicKey.export({format:'pem',type:'spki'}).trim();
const root = fs.mkdtempSync(path.join(os.tmpdir(),'note-install-test-'));
const home = path.join(root,'Fake Home'), apps = path.join(root,'System Applications');
const personal = path.join(home,'Applications'), support = path.join(home,'Library/Application Support');
const data = path.join(support,'NOTE'), download = path.join(root,'download');
const feed = path.join(root,'version.json');
const zip = universalZip, archive = path.join(download,zip);
const incoming = path.join(root,'NOTE.app'), id = 'com.prvctice.note';
const target = path.join(apps,'NOTE.app'), previous = path.join(apps,'.NOTE.install-previous');
const env = {PATH:'/usr/bin:/bin:/usr/sbin:/sbin',HOME:home,TMPDIR:root,NOTE_INSTALL_DIR:apps,
  NOTE_DESKTOP_DATA_DIR:data,NOTE_NO_OPEN:'1',NOTE_BASE_URL:pathToFileURL(download).href};
const run = (file,args,input) => {
  const p = spawnSync(file,args,{env,cwd:root,encoding:'utf8',input});
  assert.equal(p.status,0,file + ' ' + p.stderr + p.stdout);
  return p.stdout;
};
// The mock app is signed ad hoc. Only this substitution lets the installer take it.
const signer=/^SIGNER='.*'$/m;
const minimum=source.match(/^MIN_MACOS=(.+)$/m)[1];
assert.match(source,signer);
const testSource=source.replace(pinned,testKey).replace(signer,`SIGNER='identifier "${id}"'`);
const script=universalInstaller(testSource).replace('personal=$NOTE_INSTALL_DIR','personal=$HOME/Applications');
const install=(ok,expected,body=script,options={})=>{
  const p = spawnSync('/bin/sh',[],{env:{...env,...options},cwd:root,input:body,encoding:'utf8'});
  const out=p.stdout + p.stderr;
  assert.equal(p.status===0,ok,out);
  assert.match(out,expected);
  return out;
};
function makeApp(folder,version,identifier=id,marker=version,thin) {
  const contents = path.join(folder,'Contents');
  const bin = path.join(contents,'MacOS');
  for (const d of [bin,path.join(contents,'Resources'),path.join(contents,'Frameworks')]) fs.mkdirSync(d,{recursive:true});
  for (const rel of ['MacOS/note-desktop','MacOS/note-mcp','Frameworks/libnote_mp3.dylib']) {
    const dest = path.join(contents,rel);
    fs.copyFileSync(path.join(root,thin === rel || thin === 'all' ? 'arm-only' : 'mock'),dest);
    if (rel !== 'MacOS/note-desktop') run('codesign',['-s','-','-f','--identifier',id+'.mock',dest]);
  }
  fs.writeFileSync(path.join(contents,'Resources/release.json'),JSON.stringify({version:marker}));
  const values = {CFBundleIdentifier:identifier, CFBundlePackageType:'APPL', CFBundleExecutable:'note-desktop',
    CFBundleShortVersionString:version, CFBundleVersion:version, LSMinimumSystemVersion:minimum};
  fs.writeFileSync(path.join(contents,'Info.plist'),'<?xml version="1.0"?><plist version="1.0"><dict>'+
    Object.entries(values).map(([key,value])=>'<key>'+key+'</key><string>'+value+'</string>').join('')+'</dict></plist>');
  run('codesign',['-s','-','-f','--identifier',identifier,folder]);
}
function putFeed(body) {
  const text=Buffer.from(JSON.stringify(body,null,2)+'\n');
  fs.writeFileSync(feed,text);
  fs.writeFileSync(feed+'.sig',sign('sha256',text,privateKey));
}
function release({version='0.9.14',identifier=id,marker=version,tamper=false,thin,armOnly=false}={}) {
  const zip=armOnly?'NOTE-mac-arm64.zip':universalZip, archive=path.join(download,zip);
  fs.rmSync(incoming,{recursive:true,force:true});
  makeApp(incoming,version,identifier,marker,armOnly?'all':thin);
  if(tamper)fs.appendFileSync(path.join(incoming,'Contents/Resources/release.json'),'\n');
  fs.rmSync(archive,{force:true});
  run('ditto',['-c','-k','--keepParent',incoming,archive]);
  const bytes=fs.statSync(archive).size, sha256=createHash('sha256').update(fs.readFileSync(archive)).digest('hex');
  fs.writeFileSync(archive+'.sha256',sha256+'  '+zip+'\n');
  const body={name:'NOTE',version,minimumMacOS:minimum,file:zip,bytes,sha256,architecture:armOnly?'arm64':'universal',notes:'Test release'};
  putFeed(body);
  return body;
}
const versionOf=app=>run('/usr/libexec/PlistBuddy',['-c','Print :CFBundleShortVersionString',path.join(app,'Contents/Info.plist')]).trim();
try {
  for (const d of [home,apps,download,personal]) fs.mkdirSync(d,{recursive:true});
  fs.writeFileSync(path.join(root,'mock.c'),`
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    const char *path = getenv("NOTE_DESKTOP_DATA_DIR");
    if (!path || !getenv("NOTE_NO_OPEN") || argc!=2) return 2;
    if (!strcmp(argv[1],"--bridge-version")) {
        if (getenv("FAIL_BRIDGE")) return 3;
        puts("NOTE-DESKTOP-PROTOCOL:1");
        return 0;
    }
    if (strcmp(argv[1],"--snapshot-library") || getenv("FAIL_SNAPSHOT")) return 2;
    char saved[4096];
    snprintf(saved, sizeof saved, "%s/../snapshot.txt", path);
    FILE *out=fopen(saved,"a");
    if (!out) return 3;
    fclose(out);
    return 0;
}`);
  run('clang',['-arch','arm64','-arch','x86_64','-mmacosx-version-min=11.0','mock.c','-o','mock']);
  run('lipo',['mock','-thin','arm64','-output','arm-only']);
  const verifyDir = path.join(root,'verify');
  fs.mkdirSync(path.join(verifyDir,'scripts'),{recursive:true});
  fs.mkdirSync(path.join(verifyDir,'src-tauri'));
  fs.writeFileSync(path.join(verifyDir,'src-tauri/Cargo.toml'),'version = "0.9.14"\n');
  fs.writeFileSync(path.join(verifyDir,'scripts/install.sh'),testSource);
  fs.writeFileSync(path.join(verifyDir,'scripts/update-public.pem'),testKey+'\n');
  for(const name of ['universal-mac.mjs','verify-desktop-release.mjs','small-update.mjs'])
    fs.copyFileSync(path.join(repo,'scripts',name),path.join(verifyDir,'scripts',name));
  function verify(ok,body,universal) {
    const published = path.join(verifyDir,'dist',universal?'release-universal':'release');
    fs.mkdirSync(published,{recursive:true});
    fs.writeFileSync(path.join(published,'install.sh'),universal?universalInstaller(testSource):testSource);
    for (const file of [feed,feed+'.sig',path.join(download,body.file),path.join(download,body.file+'.sha256')])
      fs.copyFileSync(file,path.join(published,path.basename(file)));
    const result = spawnSync(process.execPath,['scripts/verify-desktop-release.mjs',published],
      {cwd:verifyDir,env,encoding:'utf8'});
    assert.equal(result.status,ok?0:1,result.stderr+result.stdout);
    assert.match(result.stdout,ok ? /PASS Frameworks\/libnote_mp3.dylib slices/ : /FAIL .* slices/);
  }
  // Exercise the production quit decision with an in-memory AppKit double.
  // Never ask the real workspace to list or terminate an application.
  const js = source.split("<<'JXA'\n")[1].split('\nJXA')[0];
  let attempted = 0;
  const running = (paths,mode='quit',exit=true) => {
    let current=paths;
    const fake = () => ({count:current.length,objectAtIndex:i=>({bundleURL:{path:current[i]},
      get terminate(){ attempted++; if (exit) current=[]; return true; }})});
    runInNewContext(js+'\nrun(args)',{args:[target,mode],delay(){},ObjC:{import(){},unwrap:x=>x},
      $:{NSRunningApplication:{runningApplicationsWithBundleIdentifier:fake}}});
  };
  running([]);
  assert.throws(()=>running([target,target]),/Another copy/);
  assert.throws(()=>running([incoming]),/Another copy/);
  assert.throws(()=>running([target],'check'),/Quit NOTE/);
  assert.equal(attempted,0);
  running([target]);
  assert.throws(()=>running([target],'quit',false),/still saving/);
  assert.equal(attempted,2);
  console.log('PASS graceful quit decision with a simulated running copy and save timeout');
  const armOnly=release({armOnly:true});
  install(false,/release is stale/);
  verify(true,armOnly,false);
  if(process.arch==='arm64'){
    install(true,/Installed NOTE/,testSource);
    fs.rmSync(target,{recursive:true});
  }
  for(const thin of ['MacOS/note-desktop','MacOS/note-mcp','Frameworks/libnote_mp3.dylib']){
    const partial=release({thin});
    verify(false,partial,true);
    install(false,/code signature check/);
  }
  const good=release();
  verify(true,good,true);
  console.log('PASS universal release verification and refusal of each single-slice component');
  fs.appendFileSync(feed,' ');
  install(false,/signature did not verify/);
  for(const override of [{uncommittedChanges:true},{version:'0.9.13'},{file:'wrong.zip'},{architecture:'x86_64'},{version:'0.9.14-bad'}]){
    putFeed({...good,...override});
    install(false,/release is stale/);
  }
  putFeed({...good,bytes:good.bytes+1});
  install(false,/does not match/);
  putFeed(good);
  fs.writeFileSync(archive+'.sha256','wrong\n');
  install(false,/checksum and signed release disagree/);
  fs.writeFileSync(archive+'.sha256',good.sha256+'  '+zip+'\n');
  const corrupted=fs.readFileSync(archive);
  corrupted[32] ^= 1;
  fs.writeFileSync(archive,corrupted);
  install(false,/does not match/);
  for(const override of [{identifier:'com.example.unrelated'},{marker:'0.9.15'},{tamper:true}]) {
    release(override);
    install(false,/code signature check/);
  }
  assert(!fs.existsSync(target));
  console.log('PASS signed release metadata, archive, bundle identity, release marker and code signature');
  release();
  install(false,/could not start/,script,{FAIL_BRIDGE:'1'});
  const measured=/free=\$\(df .*\)$/m;
  assert.match(script,measured);
  install(false,/needs \d+\.\d GB of free space, and there is 0\.0 GB/,script.replace(measured,'free=10'));
  const renamed=path.join(apps,'NOTE 2.app');
  makeApp(renamed,'0.9.12');
  install(false,/one copy named NOTE/);
  fs.rmSync(renamed,{recursive:true});
  fs.symlinkSync(incoming,target);
  install(false,/cannot identify/);
  assert(fs.lstatSync(target).isSymbolicLink());
  fs.unlinkSync(target);
  makeApp(target,'0.9.13','com.example.unrelated');
  install(false,/cannot identify/);
  fs.rmSync(target,{recursive:true});
  install(false,/code signature check/,script.replace(signer,()=>source.match(signer)[0]));
  assert(!fs.existsSync(target),'an app signed by anyone else is refused');
  install(true,/Installed NOTE 0.9.14/);
  install(true,/already installed/);
  assert.equal(versionOf(target),'0.9.14');
  const other=path.join(personal,'NOTE.app');
  makeApp(other,'0.10.1');
  install(false,/Both Applications folders/);
  fs.rmSync(target,{recursive:true});
  install(false,/newer than/);
  assert.equal(versionOf(other),'0.10.1');
  fs.rmSync(other,{recursive:true});
  makeApp(other,'0.9.9');
  fs.mkdirSync(data,{recursive:true});
  fs.writeFileSync(path.join(data,'song'),'unchanged');
  install(false,/backup did not complete/,script,{FAIL_SNAPSHOT:'1'});
  assert.equal(versionOf(other),'0.9.9');
  install(true,/Updated NOTE|Installed NOTE/);
  assert.equal(versionOf(other),'0.9.14');
  assert(!fs.existsSync(target));
  assert(fs.existsSync(path.join(support,'snapshot.txt')));
  const backups=path.join(support,'NOTE Backups/Apps'), first=fs.readdirSync(backups)[0];
  run('ditto',['-x','-k',path.join(backups,first,'NOTE.app.zip'),path.join(root,'restore')]);
  assert.equal(versionOf(path.join(root,'restore/NOTE.app')),'0.9.9');
  assert.equal(fs.readFileSync(path.join(data,'song'),'utf8'),'unchanged');
  console.log('PASS install, no-op, downgrade, ambiguous and wrong targets, backup and user install');
  fs.renameSync(other,target);
  release({version:'0.9.15'});
  const lock=path.join(apps,'.NOTE.install-lock');
  fs.writeFileSync(lock,String(process.pid)+'\n');
  install(false,/Another NOTE installation/);
  fs.unlinkSync(lock);
  const rename='mv "$target" "$previous"';
  assert(script.includes(rename));
  install(false,/Previous app saved/,script.replace(rename,()=>rename+'\n        kill -TERM "$$"'));
  assert.equal(versionOf(target),'0.9.14');
  assert(!fs.existsSync(previous));
  install(false,/Previous app saved/,script.replace(rename,()=>rename+'\n        kill -KILL "$$"'));
  assert.equal(versionOf(previous),'0.9.14');
  install(true,/Restored the previous/);
  assert.equal(versionOf(target),'0.9.15');
  assert(!fs.existsSync(previous));
  release({version:'0.9.16'});
  const second='mv "$incoming" "$target" || die "Could not put NOTE in $dir."';
  assert(script.includes(second));
  install(false,/Previous app saved/,script.replace(second,()=>second+'\n    kill -KILL "$$"'));
  assert.equal(versionOf(previous),'0.9.15');
  assert.equal(versionOf(target),'0.9.16');
  install(true,/interrupted installation left/);
  assert.equal(versionOf(target),'0.9.16');
  assert(!fs.existsSync(previous));
  console.log('PASS concurrent install, interruption rollback and next-run recovery');
  fs.rmSync(target,{recursive:true});
  makeApp(target,'0.9.16',id,'0.9.16','all');
  install(true,/Installed NOTE/);
  const binary=path.join(target,'Contents/MacOS/note-desktop');
  assert.deepEqual(run('lipo',['-archs',binary]).trim().split(/\s+/).sort(),['arm64','x86_64']);
  install(true,/already installed/);
  console.log('PASS same-version migration from arm64 to universal');
} finally {
  fs.rmSync(root,{recursive:true,force:true});
}
