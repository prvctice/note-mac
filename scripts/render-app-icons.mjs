// Renders the home-screen icons from assets/note-logo.svg: the white mark centred on the casing colour, nothing else.
// node scripts/render-app-icons.mjs  (uses a private copy of the installed Google Chrome, headless; writes assets/icons/*.png)
import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import {spawn} from 'node:child_process';import {fileURLToPath} from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
import {testChrome} from '../tests/lib/test-chrome.mjs';
import {chromeFlags} from '../tests/lib/chrome-profile.mjs';
const chrome=testChrome(); // a private copy, not the installed Chrome app (tests/lib/test-chrome.mjs)
const casing=/--note-casing:\s*(#[0-9a-f]{6})/i.exec(fs.readFileSync(path.join(root,'styles/instrument-tokens.css'),'utf8'))[1];
const mark=fs.readFileSync(path.join(root,'assets/note-logo.svg'),'utf8').replace(/^<svg[^>]*>|<\/svg>\s*$/g,'');
// share: the mark's outer size as a fraction of the icon. Maskable keeps it inside the 80% safe circle.
const icons=[['icon-192.png',192,.6],['icon-512.png',512,.6],['icon-maskable-512.png',512,.46],['apple-touch-icon.png',180,.58]];
const out=path.join(root,'assets/icons'),tmp=fs.mkdtempSync(path.join(os.tmpdir(),'note-icons-'));
fs.mkdirSync(out,{recursive:true});
for(const [name,size,share] of icons){
 const html=`<!doctype html><html><head><style>html,body{margin:0;background:${casing};overflow:hidden}svg{display:block}</style></head><body>
<svg width="${size}" height="${size}" viewBox="0 0 64 64" xmlns="http://www.w3.org/2000/svg" fill="none"><g id="m">${mark}</g></svg>
<script>const g=document.getElementById('m'),b=g.getBBox(),pad=2,w=b.width+pad*2,h=b.height+pad*2,k=64*${share}/Math.max(w,h);
g.setAttribute('transform','translate(32 32) scale('+k+') translate('+(-(b.x+b.width/2))+' '+(-(b.y+b.height/2))+')');</script></body></html>`;
 const file=path.join(tmp,name+'.html');fs.writeFileSync(file,html);
 const target=path.join(out,name);fs.rmSync(target,{force:true});
 // Headless Chrome writes the screenshot but can linger afterwards; stop it once the file is complete.
 const proc=spawn(chrome,[...chromeFlags(['--headless=new','--mute-audio','--hide-scrollbars','--force-device-scale-factor=1','--user-data-dir='+path.join(tmp,'profile'),'--window-size='+size+','+size,'--screenshot='+target]),'file://'+file],{stdio:'ignore',detached:true});
 let last=-1;for(let i=0;i<150;i++){await new Promise(r=>setTimeout(r,200));const n=fs.existsSync(target)?fs.statSync(target).size:0;if(n>0&&n===last)break;last=n;}
 try{process.kill(-proc.pid,'SIGKILL');}catch{}await new Promise(r=>setTimeout(r,300));
 if(!fs.existsSync(target))throw Error('Chrome did not render '+name);
 console.log(name,size+'px',fs.statSync(target).size+' bytes');
}
fs.rmSync(tmp,{recursive:true,force:true});
