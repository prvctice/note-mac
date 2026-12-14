// Evaluate only the original renderer's pure layout functions. No browser app,
// audio or rewritten copy of the algorithm participates in this oracle.
import {readFileSync, writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {stripTypeScriptTypes} from 'node:module';
import {FACE_S, FACE_B, FACE_L, CAP_PITCH, METRO, mark, metronome, measure} from '../src/ui/display-glyphs.ts';
const source = readFileSync(new URL('../src/ui/note-display.ts', import.meta.url), 'utf8');
const start = source.indexOf('  const longest =');
const end = source.indexOf('  let lastZones =', start);
if (start < 0 || end < 0) throw new Error('Original Display layout boundaries changed.');
const functions = stripTypeScriptTypes(source.slice(start, end));
const original = new Function('FACE_S','FACE_B','FACE_L','CAP_PITCH','METRO','markGlyph','W','H','dpr','reserve','state','measure', `
const el={dataset:{}},wideTime=()=>state.time>=600;
const markFine=2, CAPS=['rec','play','loop'], gridMode='none', icons=[];
let fields={},order=[],caps=[],parts=[],dividers=[],metro=null,rowsTop=0,rowPitch=0,naturalW=0;
const field=(f,x,y,cols,p,role,part)=>({font:f===FACE_S?'small':f===FACE_B?'big':f===FACE_L?'micro':'mark',x,y,cols,p,role,part,cur:{set(){}},ucur:{set(){}}});
const write=()=>{}, announce=()=>{};
${functions}
layout(); return {natural:naturalW,pitch:rowPitch,top:rowsTop,fields,caps,parts,dividers,zones:zones()};
`);
export function reference() {
  const scenes=['Pool','Aquarium','Galaxy','Signal','Night Passage','Nature','Dance Floor','Living Garden','Prism','Constellation','Ink'];
  const sounds=['Grand piano','Rhodes','Organ','Felt','Waves','Glass','Wurlitzer','Vibraphone','Ice'];
  const cases=[];
  for (const [width,height,dpr,time] of [[806,52,1,0],[806,52,2,0],[806,52,3,0],[700,52,2,0],[500,52,2,0],[360,44,3,0],[304,44,1,0],[288,44,2,0],[806,52,2,625.19]]) {
    cases.push({width,height,dpr,time,layout:original(FACE_S,FACE_B,FACE_L,CAP_PITCH,METRO,()=>mark(34),Math.round(width*dpr),Math.round(height*dpr),dpr,{scene:scenes,sound:sounds},{scene:'Paper',sound:'Glass',time},measure)});
  }
  return JSON.parse(JSON.stringify({source:'src/ui/note-display.ts',sourceSha256:createHash('sha256').update(source).digest('hex'),scenes,sounds,cases,
    metronomes:[-25,-12.37,0,12.37,25].map(deg=>({angle:deg*Math.PI/180,...metronome(deg*Math.PI/180)}))}));
}
if (process.argv.includes('--write')) {
  writeFileSync(new URL('../rust/native-window/assets/display-reference.json',import.meta.url),JSON.stringify(reference())+'\n');
}
