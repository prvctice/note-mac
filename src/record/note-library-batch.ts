/* Several takes at once (Library selection mode). Pure: no DOM, no storage; the takes' shelf (src/record/takes.ts) supplies the
   takes, loads their content and downloads the result. docs/data.md has the API.
     primary(take, env)              the take's main download exporter (film MP4/WebM, sound M4A), as its Download word
     save(takes, {content, release, navigator, progress, date}) -> {blob, name, kept}
       one take: its primary file, named as the row's download. Several: one store-only zip of their primary files
       ("NOTE recordings <date>.zip", names deduplicated), each Blob stored as itself, never copied into the zip.
       progress(index, total) as each of several takes starts; kept lists the takes whose file counts as a kept copy.
     unique(names), zipName(date), deleteText(takes) (the one confirmation for a batch delete).

   An ES module (the takes' shelf imports it), over NoteExport, NoteTake and NoteZip, which it imports. */
import {NoteExport} from './note-export.js';
import {NoteTake} from './note-take.js';
import {NoteZip} from './note-zip.js';
import type {Take} from './note-take.js';
import type {Pcm} from './note-wav.js';
import type {ExportEnv, Exporter, TakeContent} from './note-export.js';
import type {ShareNavigator} from './note-share.js';

export interface SaveOptions {
  content?(take: Take): Promise<TakeContent>;
  release?: string | null;
  navigator?: ShareNavigator | null;
  progress?(index: number, total: number): void;
  date?: number | Date | null;
}
export interface Saved<T extends Take = Take> { blob: Blob; name: string; kept: T[] }
interface BatchFile<T extends Take> { take: T; exporter: Exporter; blob: Blob; name: string; crc?: number }

const primary=(take: Take,env?: ExportEnv): Exporter | null=>NoteExport.available(take,env||{}).find(e=>e.kind==='download')||null;
// Case-insensitive, as on the file systems a zip lands on: "Take.mp4", "Take (2).mp4", "Take (3).mp4".
function unique(names: string[]): string[]{
  const seen=new Set();
  return names.map(name=>{
    const dot=name.lastIndexOf('.'),stem=dot>0?name.slice(0,dot):name,ext=dot>0?name.slice(dot):'';let out=name;
    for(let n=2;seen.has(out.toLowerCase());n++)out=stem+' ('+n+')'+ext;
    seen.add(out.toLowerCase());return out;
  });
}
const pad=(n: number)=>String(n).padStart(2,'0');
function zipName(date?: number | Date | null): string{const d=new Date(date==null?Date.now():date);return 'NOTE recordings '+d.getFullYear()+'-'+pad(d.getMonth()+1)+'-'+pad(d.getDate())+'.zip';}
async function save<T extends Take>(takes: T[],{content,release,navigator,progress,date}: SaveOptions={}): Promise<Saved<T>>{
  if(!takes.length)throw new Error('Choose recordings to save.');
  const Take=NoteTake,Zip=NoteZip,files: BatchFile<T>[]=[];
  for(const take of takes){
    if(progress&&takes.length>1)progress(files.length,takes.length);
    const exporter=primary(take,{navigator});
    if(!exporter)throw new Error(Take.title(take)+' cannot be saved.');
    // Only the Blob is kept: PCM loaded alongside it is released before the next take loads.
    const blob=await exporter.run(take,{content:()=>content!(take),release,navigator}) as Blob;
    files.push({take,exporter,blob,name:Take.fileName(take,exporter.ext(take))});
    if(takes.length>1)files.at(-1)!.crc=await Zip.crcBlob(blob);
  }
  const kept=files.filter(f=>f.exporter.backup(f.take)).map(f=>f.take);
  if(files.length===1)return {blob:files[0].blob,name:files[0].name,kept};
  const names=unique(files.map(f=>f.name));
  const entries=files.map((f,i)=>({name:names[i],data:f.blob,crc:f.crc,size:f.blob.size}));
  return {blob:new Blob(Zip.parts(entries,date),{type:'application/zip'}),name:zipName(date),kept};
}
function deleteText(takes: Take[]): string{
  const n=takes.length,unsaved=takes.filter(t=>!t.downloaded).length;
  const ask=n===1?'Delete this recording? This can\'t be undone.':'Delete '+n+' recordings? This can\'t be undone.';
  if(!unsaved)return ask;
  return ask+' '+(n===1?'It hasn\'t been saved.':unsaved===n?'None of them have been saved.':unsaved===1?'1 hasn\'t been saved.':unsaved+' haven\'t been saved.');
}
const NoteBatch={primary,save,unique,zipName,deleteText};
export type NoteBatchApi = typeof NoteBatch;

export {primary, save, unique, zipName, deleteText, NoteBatch};

