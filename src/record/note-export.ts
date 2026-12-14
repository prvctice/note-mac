/* Take exports. Every format is one NoteExport.register() call; the Library row (src/ui/takes-shelf.ts) offers what is
   available for a take, in order, through one download path. docs/data.md has a worked example.
     {id, label(take), order, kind:'download'|'share', available(take, env), ext(take), run(take, ctx),
      noun(take) (status wording, default label), backup(take) (true when the file is a kept copy of the take)}
   download: run resolves a Blob, saved as NoteTake.fileName(take, ext(take)). share: run drives its own flow.
   env: {navigator}. ctx: {content() -> {media, pcm} loaded on demand, release, navigator, control, status, row}.

   An ES module (the takes' shelf imports it), over NoteTake, NoteWav, NoteZip, NoteSession and NoteShare, which it imports. */
import {NoteTake} from './note-take.js';
import {NoteWav} from './note-wav.js';
import {NoteZip} from './note-zip.js';
import {NoteSession} from './note-session.js';
import {NoteShare} from './note-share.js';
import type {Take} from './note-take.js';
import type {Pcm} from './note-wav.js';
import type {ShareNavigator, ShareOptions} from './note-share.js';
import type {SessionInfo} from './note-session.js';

export interface ExportEnv { navigator?: ShareNavigator | null }
/** A take's content, loaded on demand: its media and PCM. */
export interface TakeContent { media: Blob; pcm: Pcm }
/** What run() is handed: the take's content loaded on demand, the release id, and for a share its row's controls. */
export interface ExportContext {
  content(): Promise<TakeContent>;
  release?: string | null;
  navigator?: ShareNavigator | null;
  control?: ShareOptions['control'];
  status?: ShareOptions['status'];
  row?: ShareOptions['row'];
}
export type ExportKind = 'download' | 'share';
/** A format as register() takes it. */
export interface ExporterSpec {
  id: string;
  label(take: Take): string | undefined;
  run(take: Take, ctx: ExportContext): unknown;
  order?: number;
  kind?: ExportKind;
  available?(take: Take, env: ExportEnv): unknown;
  ext?(take: Take): string | undefined;
  noun?(take: Take): string | undefined;
  backup?(take: Take): boolean;
}
/** A registered format, its defaults filled in. */
export interface Exporter extends ExporterSpec {
  order: number; kind: ExportKind;
  available(take: Take, env: ExportEnv): unknown;
  ext(take: Take): string | undefined;
  noun(take: Take): string | undefined;
  backup(take: Take): boolean;
}

const registry: Exporter[]=[];
function register(exporter: ExporterSpec): Exporter{
  for(const k of ['id','label','run'] as const)if(!exporter||!exporter[k])throw new Error('An exporter needs '+k+'.');
  // noun follows below.
  const def={kind:'download',order:100,available:()=>true,ext:()=>'',backup:()=>false,...exporter} as Exporter;
  if(!['download','share'].includes(def.kind))throw new Error('Unknown export kind: '+def.kind);
  def.noun=exporter.noun||def.label;
  const at=registry.findIndex(e=>e.id===def.id);if(at!==-1)registry.splice(at,1);
  registry.push(def);registry.sort((a,b)=>a.order-b.order);
  return def;
}
function unregister(id: string){const at=registry.findIndex(e=>e.id===id);if(at!==-1)registry.splice(at,1);}
// An exporter that cannot tell is not offered, so a broken check never breaks the row.
const available=(take: Take,env: ExportEnv={}): Exporter[]=>registry.filter(e=>{try{return !!e.available(take,env);}catch(_){return false;}});

// The take's MIDI on its PCM clock (NoteSession.midiFile): the same bytes the Session zip carries without pre-roll.
const midiOf=(take: Take): Uint8Array<ArrayBuffer>=>NoteSession.midiFile(take,take.session||{},{rate:NoteTake.rate(take),frames:NoteTake.frames(take),name:NoteTake.fileName(take)});
register({id:'media',order:10,label:take=>take.containerLabel,ext:take=>take.containerExt,backup:()=>true,
  run:async(take,ctx)=>(await ctx.content()).media});
// WAV alone keeps a sound take, not a film.
register({id:'wav',order:20,label:()=>'WAV',ext:()=>'.wav',backup:take=>take.mode==='audio',
  run:async(take,ctx)=>NoteWav.blob((await ctx.content()).pcm)});
register({id:'mid',order:30,label:()=>'MID',noun:()=>'MIDI',ext:()=>'.mid',available:take=>!!(take.midiEvents&&take.midiEvents.length),
  run:async take=>new Blob([midiOf(take)],{type:'audio/midi'})});
// One download a DAW can open: mix WAV (padded so bar 1 is the grid's downbeat), type-1 MIDI, session.json, README.
register({id:'session',order:40,label:()=>'Session',ext:()=>' session.zip',backup:take=>take.mode==='audio',
  async run(take,ctx){
    const Wav=NoteWav,pcm=(await ctx.content()).pcm,session: SessionInfo=take.session||{bpm:take.bpm,meter:4},offset=session.grid?session.grid.preRollFrames||0:0;
    const padded: Pcm=offset?{l:([new Float32Array(offset)] as Float32Array[]).concat(pcm.l),r:([new Float32Array(offset)] as Float32Array[]).concat(pcm.r),rate:pcm.rate}:pcm;
    const pack=NoteSession.pack({take,session,rate:pcm.rate,frames:Wav.frames(padded),offset,wav:Wav.encode(padded),base:NoteTake.fileName(take),release:session.release||ctx.release});
    return new Blob(NoteZip.parts(pack.entries,take.createdAt),{type:'application/zip'});
  }});
// The system share sheet, only where this browser can share the take's film or sound as a file (note-share.js).
const shareName=(take: Take)=>NoteTake.fileName(take,take.containerExt);
register({id:'share',order:50,kind:'share',label:()=>'Share',
  available:(take,env)=>!!(NoteShare.canShareTake(env.navigator,take,shareName(take))),
  run:(take,ctx)=>NoteShare.shareTake(ctx.navigator!,take,{control:ctx.control!,status:ctx.status!,row:ctx.row,name:shareName(take),content:ctx.content})});

const list=()=>registry.slice();
const NoteExport={register,unregister,available,list,midiOf};
export type NoteExportApi = typeof NoteExport;

export {register, unregister, available, list, midiOf, NoteExport};

