/* Shared Rust note selection/gesture owner. Only copied input/output packets
   cross WASM; paint reads this small host projection without native calls. */
import {ENGINE_TRACKS} from '../core/tracks.js';
import type {TimelineClipNote,TimelineNote} from './note-timeline.js';
/** meter: beats a bar (the coarsest grid line). parts: the song's parts as the looper lists them (regions()), so a
    part with no notes (audio) selects, and a selection follows its part by key. */
/** enabled: true, every gesture and command; 'select', only what changes nothing in the song (selection, a marquee,
    ⌘A, ⌘C on notes, Escape: a pass runs and the engine takes no edit); false, no editor (a press only selects). */
export interface NotesContext {length:number;loop:boolean;quantize:readonly number[];strength?:readonly number[];snapStep?:number;enabled:boolean|'select';revision?:number;meter?:number;beat?:number;parts?:readonly RegionSource[]}
export interface NotePreview {readonly id:number;readonly beat:number;readonly midi:number;readonly duration:number;readonly velocity?:number}
export interface NoteChange {readonly id:number;readonly beat?:number;readonly midi?:number;readonly duration?:number;readonly velocity?:number}
export interface NoteBox {readonly id:number;readonly x:number;readonly y:number;readonly width:number;readonly height:number}
export interface MarqueeSnapshot {readonly moved:boolean;readonly from:readonly [number,number];readonly to:readonly [number,number]}
export interface NotesSnapshot {
  readonly dragging:boolean;readonly moved:boolean;readonly anchor:number|null;readonly resize:boolean;readonly pending:boolean;
  /** A finished gesture or a submitted command awaits the host's answer (Rust's one gesture is Committing): presses
      and commands wait until settle(). pending is the note-drag case of it. */
  readonly committing:boolean;
  /** The drag (or its pending commit) changes velocity (⌥ at the press). */
  readonly velocity:boolean;
  readonly revision:number;readonly ids:readonly number[];readonly previews:readonly NotePreview[];readonly edits:readonly NoteChange[];
  readonly marquee:MarqueeSnapshot|null;
}
const COMMANDS=['copy','paste','duplicate','delete','selectAll','left','right','up','down','cycle','split','deselect','louder','softer','velocity']as const;
export type NoteCommandName=typeof COMMANDS[number];
/** pixelsPerBeat: the view's zoom, whose shared grid paste, split and part nudges land on. The selected part is the
    editor's own (from the parts it observed). */
/** value: what a command sets (velocity: 1–127). */
export interface NoteCommandInput {play:number;meter:number;track:number|null;armed:number;big?:boolean;pixelsPerBeat?:number;value?:number}
export type {TimelineAction as NoteAction} from '../platform/protocol.generated.js';
import type {TimelineAction as NoteAction} from '../platform/protocol.generated.js';
export interface NoteCommandPlan {readonly revision:number;readonly status:'unavailable'|'done'|'copied'|'noRoom';readonly action:NoteAction|null}
export interface NoteCommandsSnapshot {readonly clipboard:number;readonly clipboardKind:'none'|'notes'|'regions';readonly available:number;readonly plan:NoteCommandPlan|null}
const GESTURES=['move','loop','trimStart','trimEnd']as const;
/** What a press on a part drags: the part, its loop grip (repeat it live), or an edge (trim it). */
export type RegionGesture=typeof GESTURES[number];
/** times: a loop drag's repeats after the part (fractional: part of the last). trim: a trim's span as it would be.
    grid: the shared zoom grid the gesture lands on. repeat: gesture==='loop'. */
export interface RegionPreview {readonly layer:number;readonly track:number;readonly start:number;readonly end:number;readonly delta:number;readonly toTrack:number;readonly times:number;readonly moved:boolean;readonly repeat:boolean;readonly gesture:RegionGesture;readonly revision:number;readonly length:number;readonly trim:readonly [number,number];readonly grid:number}
export interface RegionNotePreview extends NotePreview {readonly track:number;readonly copy:number}
/** selection: the selected part's layer; key: its looper key (it follows the part). */
export interface RegionsSnapshot {readonly selection:number|null;readonly key:number|null;readonly dragging:boolean;readonly pending:boolean;readonly preview:RegionPreview|null;readonly notes:readonly RegionNotePreview[]}
/** A part as regions() lists it. */
export interface RegionSource {readonly layer:number;readonly track:number;readonly start:number;readonly end:number;readonly moveLimits?:readonly [number,number];readonly reach?:number;readonly bar?:number;readonly repeatLimit?:number;
  readonly key?:number;readonly loopEnd?:number;readonly audio?:unknown;readonly active?:boolean;readonly live?:boolean}
const RANGE_KINDS=['new','body','start','end','length']as const;
export type RangeKind=typeof RANGE_KINDS[number];
export interface RangeInput {meter:number;cycle:{start:number;end:number}|null;enabled:boolean}
export interface RangePreview {readonly kind:RangeKind;readonly moved:boolean;readonly start:number;readonly end:number;readonly length:number;readonly revision:number}
export interface RangesSnapshot {readonly dragging:boolean;readonly pending:boolean;readonly preview:RangePreview|null}
export interface TimelineNotes {
  readonly backend:'rust';readonly state:NotesSnapshot;readonly commands:NoteCommandsSnapshot;readonly regions:RegionsSnapshot;readonly ranges:RangesSnapshot;
  pressRange(kind:RangeKind,x:number,beat:number,pixelsPerBeat:number,input:RangeInput):boolean;
  observeRange(input:RangeInput):void;
  rangeMotion(x:number,beat:number):void;
  finishRange():NoteCommandPlan|null;
  planLocate(beat:number,pixelsPerBeat:number,input:RangeInput):NoteCommandPlan|null;
  selectRegion(layer:number):boolean;
  /** Press on the part at layer (sync() gave the editor its parts). limits: a trim's earliest start and latest end. */
  pressRegion(layer:number,x:number,y:number,pixelsPerBeat:number,gesture:RegionGesture,limits?:readonly [number,number]|null):boolean;
  regionMotion(x:number,y:number,track:number|null,free:boolean):void;
  finishRegion(copy?:boolean):NoteCommandPlan|null;
  canCommand(name:NoteCommandName,input?:NoteCommandInput):boolean;
  /** Whether the command applies to the selection whatever is under way (a commit included): a key pressed while an
      edit commits waits its turn only then. */
  commandApplies(name:NoteCommandName,input?:NoteCommandInput):boolean;
  planCommand(name:NoteCommandName,input:NoteCommandInput):NoteCommandPlan|null;
  acceptRegionClip(clip:unknown,revision:number):boolean;
  clearClipboard():void;
  sync(notes:readonly TimelineNote[],context:NotesContext,force?:boolean):void;
  select(ids:Iterable<number>):void;
  /** velocity: a velocity drag (⌥ at the press) of the note and its selection. */
  press(id:number,x:number,y:number,scale:number,row:number,resize:boolean,extend:boolean,velocity?:boolean):boolean;
  motion(x:number,y:number,free:boolean):void;
  beginMarquee(x:number,y:number,extend:boolean):boolean;
  marqueeMotion(x:number,y:number,boxes:readonly NoteBox[]):void;
  finishMarquee():boolean;
  finish():{revision:number;edits:readonly NoteChange[]}|null;
  /** The host sends a key or menu command planned against revision: the editor commits until settle(). False while
      anything else is under way or awaits its answer (a finished gesture is already committing). */
  submit(revision:number):boolean;
  settle():void;cancel():boolean;clear():void;preview(id:number):NotePreview|undefined;regionNote(id:number):RegionNotePreview|undefined;dispose():void;
}
export interface TimelineNotesBackend {readonly backend:'rust';create():TimelineNotes}
const FUNCTIONS=['version','new','free','live','input','command','output','output_len','commands_version','action_output','action_output_len','regions_version','region_output','region_output_len','clip_input','clip_output','clip_output_len','ranges_version','range_output','range_output_len']as const;
type Core={memory:WebAssembly.Memory}&Record<`note_timeline_notes_${typeof FUNCTIONS[number]}`,(...args:number[])=>number>;
// The last track the engine can name (its capacity, rust/src/timeline_notes/abi.rs TRACKS − 1): a song's later tracks
// are as valid as its first two.
const LAST_TRACK=ENGINE_TRACKS-1;
const LIMIT=65536,PARTS=4096,PART_ROW=12,REGION_HEADER=19,MAX_PACKET=LIMIT*9+PARTS*PART_ROW+32;
/** An edit as Rust packs it: id, beat, midi, duration, velocity, then flags for the fields present (1 2 4 8). */
function editRow(p:Float64Array,at:number):NoteChange {
  const flags=p[at+5];
  if(!Number.isSafeInteger(flags)||flags<0||flags>15)throw Error('Rust note commands returned invalid edit flags.');
  return Object.freeze({id:p[at],...(flags&1?{beat:p[at+1]}:{}),...(flags&2?{midi:p[at+2]}:{}),...(flags&4?{duration:p[at+3]}:{}),...(flags&8?{velocity:p[at+4]}:{})});
}
export function readRustTimelineNotesCore(exports:WebAssembly.Exports):Core {
  if(!(exports.memory instanceof WebAssembly.Memory))throw Error('Rust note gestures are missing memory.');
  for(const suffix of FUNCTIONS)if(typeof exports[`note_timeline_notes_${suffix}`]!=='function')throw Error('Rust note gestures are missing '+suffix);
  const core=exports as unknown as Core;
  if(core.note_timeline_notes_version()!==5)throw Error('Rust note gestures have an unsupported ABI.');
  if(core.note_timeline_notes_commands_version()!==6)throw Error('Rust note commands have an unsupported ABI.');
  if(core.note_timeline_notes_ranges_version()!==1)throw Error('Rust ruler gestures have an unsupported ABI.');
  if(core.note_timeline_notes_regions_version()!==6)throw Error('Rust region gestures have an unsupported ABI.');
  return core;
}
export function createRustTimelineNotesBackend(exports:WebAssembly.Exports):TimelineNotesBackend {
  const core=readRustTimelineNotesCore(exports);
  return {backend:'rust',create(){
    const id=core.note_timeline_notes_new();if(!id)throw Error('Rust note gestures could not allocate their state.');
    let disposed=false,last:readonly TimelineNote[]|null=null,state:NotesSnapshot,commands:NoteCommandsSnapshot,regions:RegionsSnapshot,ranges:RangesSnapshot;
    // Only consecutive observations can be redundant. Any command, even a query, can
    // change the editor's published packets. Never retain the large replacement note rows.
    let lastObservation:number[]|undefined;
    let previews=new Map<number,NotePreview>(),regionPreviews=new Map<number,RegionNotePreview>();
    const check=()=>{if(disposed)throw Error('Rust note gestures are disposed.');};
    const view=(ptr:number,length:number)=>{
      const memory=core.memory.buffer;
      if(!Number.isSafeInteger(ptr)||ptr<=0||ptr%8||!Number.isSafeInteger(length)||length<0||ptr+length*8>memory.byteLength)throw Error('Rust note gestures returned an invalid buffer.');
      return new Float64Array(memory,ptr,length);
    };
    const bytes=(ptr:number,length:number)=>{
      const memory=core.memory.buffer;
      if(!Number.isSafeInteger(ptr)||ptr<=0||!Number.isSafeInteger(length)||length<0||length>32*1024*1024||ptr+length>memory.byteLength)throw Error('Rust part clipboard returned an invalid buffer.');
      return new Uint8Array(memory,ptr,length);
    };
    function readClip():unknown {
      const length=core.note_timeline_notes_clip_output_len(id);check();
      const ptr=core.note_timeline_notes_clip_output(id);check();
      return JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes(ptr,length).slice()));
    }
    function refresh(){
      const length=core.note_timeline_notes_output_len(id);check();
      if(!Number.isSafeInteger(length)||length<15||length>LIMIT*10+15)throw Error('Rust note gestures returned an invalid output size.');
      const ptr=core.note_timeline_notes_output(id);check();
      const packet=view(ptr,length).slice(); // no borrowed memory crosses parsing/callbacks
      const counts=Array.from(packet.slice(5,8));
      if(counts.some(n=>!Number.isSafeInteger(n)||n<0||n>LIMIT)||length!==15+counts[0]+counts[1]*5+counts[2]*6)throw Error('Rust note gestures returned invalid counts.');
      let at=15;const ids=Object.freeze(Array.from(packet.slice(at,at+counts[0])));at+=counts[0];
      const next:NotePreview[]=[],nextPreviews=new Map<number,NotePreview>();
      for(let i=0;i<counts[1];i++,at+=5){const n=Object.freeze({id:packet[at],beat:packet[at+1],midi:packet[at+2],duration:packet[at+3],velocity:packet[at+4]});next.push(n);nextPreviews.set(n.id,n);}
      const edits:NoteChange[]=[];
      for(let i=0;i<counts[2];i++,at+=6)edits.push(editRow(packet,at));
      const marquee:MarqueeSnapshot|null=packet[9]?Object.freeze({moved:!!packet[10],from:Object.freeze([packet[11],packet[12]]as const),to:Object.freeze([packet[13],packet[14]]as const)}):null;
      const nextCommands=readCommands(),nextRegions=readRegions(),nextRanges=readRanges();
      previews=nextPreviews;commands=nextCommands;regions=nextRegions;ranges=nextRanges;regionPreviews=new Map(nextRegions.notes.filter(n=>n.copy===0).map(n=>[n.id,n]));
      state=Object.freeze({dragging:!!packet[0],moved:!!packet[1],anchor:Number.isNaN(packet[2])?null:packet[2],resize:packet[3]===1,velocity:packet[3]===2,pending:packet[4]===1||packet[4]===3,committing:packet[4]>=2,ids,previews:Object.freeze(next),edits:Object.freeze(edits),revision:packet[8],marquee});
    }
    function readCommands():NoteCommandsSnapshot {
      const length=core.note_timeline_notes_action_output_len(id);check();
      if(!Number.isSafeInteger(length)||length<12||length>LIMIT*5+12)throw Error('Rust note commands returned an invalid size.');
      const ptr=core.note_timeline_notes_action_output(id);check();
      const p=view(ptr,length).slice(),kind=p[2],status=p[3],count=p[7];
      const integer=(v:number,max:number)=>Number.isSafeInteger(v)&&v>=0&&v<=max;
      if(!integer(p[0],LIMIT)||!integer(p[1],2**(2*COMMANDS.length)-1)||!integer(kind,18)||!integer(status,3)||!integer(p[4],Number.MAX_SAFE_INTEGER)||!integer(count,LIMIT)||!integer(p[11],2)||length!==12+count*([0,6,1,4][kind]??0))throw Error('Rust note commands returned invalid counts.');
      if(Array.from(p).some((v,i)=>i===10?!(Number.isNaN(v)||Number.isFinite(v)):!Number.isFinite(v)))throw Error('Rust note commands returned invalid values.');
      let action:NoteAction|null=null;
      if(kind===1){const edits:NoteChange[]=[];for(let at=12;at<length;at+=6)edits.push(editRow(p,at));action=Object.freeze({kind:'edit',edits:Object.freeze(edits)});}
      if(kind===2)action=Object.freeze({kind:'delete',ids:Object.freeze(Array.from(p.slice(12)))});
      if(kind===3){
        if(!integer(p[5],LAST_TRACK))throw Error('Rust note commands returned an invalid track.');
        const notes:TimelineClipNote[]=[];for(let at=12;at<length;at+=4)notes.push(Object.freeze({beat:p[at],midi:p[at+1],duration:p[at+2],velocity:p[at+3]}));
        action=Object.freeze({kind:'place',track:p[5],at:p[6],notes:Object.freeze(notes),initializeLength:Number.isNaN(p[10])?null:p[10]});
      }
      if(kind===4)action=Object.freeze({kind:'cycle',start:p[8],end:p[9]});
      if(kind===5){if(!integer(p[8],LIMIT)||!(p[5]===-1||integer(p[5],LAST_TRACK)))throw Error('Rust region move returned invalid targets.');action=Object.freeze({kind:'regionMove',layer:p[8],delta:p[6],track:p[5]===-1?null:p[5]});}
      // A live loop's repeats after the part: fractional plays part of the last; 0 ends the loop.
      if(kind===6){if(!integer(p[8],LIMIT)||!(p[6]>=0&&p[6]<=256))throw Error('Rust region repeat returned invalid targets.');action=Object.freeze({kind:'regionLoop',layer:p[8],times:p[6]});}
      if([7,9,10,11].includes(kind)){
        if(!integer(p[8],LIMIT))throw Error('Rust region command returned an invalid layer.');
        action=kind===11?Object.freeze({kind:'regionSplit',layer:p[8],at:p[6]}):Object.freeze({kind:({7:'regionCopy',9:'regionDuplicate',10:'regionDelete'}as const)[kind as 7|9|10],layer:p[8]});
      }
      if(kind===8||kind===12){
        if(!integer(p[5],LAST_TRACK))throw Error('Rust region command returned an invalid track.');
        action=kind===8?Object.freeze({kind:'regionPaste',track:p[5],at:p[6],clip:readClip()}):Object.freeze({kind:'clearTrack',track:p[5]});
      }
      if(kind===13)action=Object.freeze({kind:'length',length:p[6]});
      if(kind===14)action=Object.freeze({kind:'locate',at:p[6]});
      if(kind===15)action=Object.freeze({kind:'chooseTake',group:p[8],take:p[9]});
      if(kind===16){if(!integer(p[8],LIMIT)||!(p[6]>=0&&p[9]>p[6]))throw Error('Rust region trim returned an invalid span.');action=Object.freeze({kind:'regionTrim',layer:p[8],start:p[6],end:p[9]});}
      if(kind===18){
        if(!integer(p[8],LIMIT)||!integer(p[5],LAST_TRACK)||p[6]<0)throw Error('Rust part copy returned an invalid destination.');
        action=Object.freeze({kind:'regionDuplicateAt',layer:p[8],track:p[5],at:p[6]});
      }
      const plan=Object.freeze({revision:p[4],status:(['unavailable','done','copied','noRoom']as const)[status],action});
      return Object.freeze({clipboard:p[0],clipboardKind:(['none','notes','regions']as const)[p[11]],available:p[1],plan});
    }
    function readRanges():RangesSnapshot {
      const length=core.note_timeline_notes_range_output_len(id);check();if(length!==8)throw Error('Rust ruler gestures returned an invalid size.');
      const ptr=core.note_timeline_notes_range_output(id);check();const p=view(ptr,length).slice();
      if(!Array.from(p).every(Number.isFinite)||![0,1,3].every(i=>p[i]===0||p[i]===1)||!Number.isInteger(p[2])||p[2]<0||p[2]>4||!Number.isSafeInteger(p[7])||p[7]<0)throw Error('Rust ruler gestures returned invalid values.');
      return Object.freeze({dragging:!!p[0],pending:!!p[1],preview:p[0]||p[1]?Object.freeze({kind:RANGE_KINDS[p[2]],moved:!!p[3],start:p[4],end:p[5],length:p[6],revision:p[7]}):null});
    }
    function readRegions():RegionsSnapshot {
      const length=core.note_timeline_notes_region_output_len(id);check();
      if(length<REGION_HEADER||length>REGION_HEADER+LIMIT*6)throw Error('Rust region gestures returned an invalid size.');
      const ptr=core.note_timeline_notes_region_output(id);check();const p=view(ptr,length).slice();
      const integer=(v:number,max:number)=>Number.isSafeInteger(v)&&v>=0&&v<=max;
      if(!Array.from(p).every(Number.isFinite)||!(p[0]===-1||integer(p[0],LIMIT))||![1,2,10].every(i=>p[i]===0||p[i]===1)||!integer(p[3],LIMIT)||!integer(p[4],LAST_TRACK)||!integer(p[8],LAST_TRACK)||!(p[9]>=0&&p[9]<=256)||!integer(p[11],3)||!integer(p[12],Number.MAX_SAFE_INTEGER)||!(p[18]===-1||integer(p[18],Number.MAX_SAFE_INTEGER)))throw Error('Rust region gestures returned invalid values.');
      if(!integer(p[14],LIMIT)||length!==REGION_HEADER+p[14]*6)throw Error('Rust region gestures returned invalid note counts.');
      const gesture=GESTURES[p[11]],copies=Math.ceil(p[9]);
      const notes:RegionNotePreview[]=[];for(let at=REGION_HEADER;at<length;at+=6){if(!integer(p[at+4],LAST_TRACK)||!integer(p[at+5],256)||(gesture!=='loop'&&p[at+5]!==0)||(gesture==='loop'&&p[at+5]>copies))throw Error('Rust region gestures returned an invalid note target.');notes.push(Object.freeze({id:p[at],beat:p[at+1],midi:p[at+2],duration:p[at+3],track:p[at+4],copy:p[at+5]}));}
      const preview=p[1]||p[2]?Object.freeze({layer:p[3],track:p[4],start:p[5],end:p[6],delta:p[7],toTrack:p[8],times:p[9],moved:!!p[10],repeat:gesture==='loop',gesture,revision:p[12],length:p[13],trim:Object.freeze([p[15],p[16]]as const),grid:p[17]}):null;
      return Object.freeze({selection:p[0]===-1?null:p[0],key:p[18]===-1?null:p[18],dragging:!!p[1],pending:!!p[2],preview,notes:Object.freeze(notes)});
    }
    function run(op:number,values:readonly number[]=[]){
      lastObservation=undefined;
      check();if(values.length>MAX_PACKET)throw Error('Rust note gesture input is too large.');
      const packet=Float64Array.from(values);check();
      const ptr=core.note_timeline_notes_input(id,packet.length);check();
      view(ptr,packet.length).set(packet);
      const status=core.note_timeline_notes_command(id,op);check();if(status!==1)throw Error('Rust note gesture command failed: '+status);
      refresh();
    }
    function dispose(){if(disposed)return;disposed=true;last=null;lastObservation=undefined;core.note_timeline_notes_free(id);}
    const commandInput=(name:number,input:NoteCommandInput)=>{const p=[name,input.play,input.meter,input.track??-1,input.armed,Number(!!input.big),input.pixelsPerBeat??NaN];if(input.value!=null)p.push(input.value);return p;};
    // A part as the editor reads it: layer, key, track, start, end, loop end, flags (1 audio, 2 an inactive take,
    // 4 being recorded), move limits, reach, bar, repeat limit (NaN: none).
    const partRow=(r:RegionSource)=>[r.layer,r.key??0,r.track,r.start,r.end,r.loopEnd??NaN,Number(r.audio!=null)|Number(r.active===false)*2|Number(!!r.live)*4,
      ...(r.moveLimits??[NaN,NaN]),r.reach??NaN,r.bar??4,r.repeatLimit??NaN];
    const rangeInput=(input:RangeInput)=>[input.meter,Number(input.cycle!==null),input.cycle?.start??0,input.cycle?.end??0,Number(input.enabled)];
    try {refresh();return {
      backend:'rust',get state(){return state;},get commands(){return commands;},get regions(){return regions;},get ranges(){return ranges;},
      pressRange(kind,x,beat,pixelsPerBeat,input){run(22,[RANGE_KINDS.indexOf(kind),x,beat,pixelsPerBeat,...rangeInput(input)]);return ranges.dragging;},
      observeRange(input){run(21,rangeInput(input));},rangeMotion(x,beat){run(23,[x,beat]);},
      finishRange(){run(24);return commands.plan?.action?commands.plan:null;},
      planLocate(beat,pixelsPerBeat,input){run(25,[beat,pixelsPerBeat,...rangeInput(input)]);return commands.plan?.action?commands.plan:null;},
      selectRegion(layer){run(14,[layer]);return regions.selection!==null;},
      pressRegion(layer,x,y,pixelsPerBeat,gesture,limits){run(15,[layer,x,y,pixelsPerBeat,GESTURES.indexOf(gesture),...(limits??[NaN,NaN])]);return regions.dragging;},
      regionMotion(x,y,track,free){run(16,[x,y,track??-1,Number(free)]);},
      finishRegion(copy=false){run(copy?18:17);return commands.plan?.action?commands.plan:null;},
      canCommand(name,input){check();if(input)run(19,commandInput(0,input));return !!(commands.available&(1<<COMMANDS.indexOf(name)));},
      commandApplies(name,input){check();if(input)run(19,commandInput(0,input));return !!(commands.available&(1<<(COMMANDS.length+COMMANDS.indexOf(name))));},
      planCommand(name,input){run(12,commandInput(COMMANDS.indexOf(name),input));return commands.plan;},
      acceptRegionClip(clip,revision){
        check();
        // Project primitive wire fields before preserving signed zero. Arbitrary
        // objects cannot impersonate numbers through the serialization marker.
        const number=(v:unknown)=>typeof v==='number'?v:null;
        const c=clip as any;
        const payload=c&&{kind:typeof c.kind==='string'?c.kind:null,version:number(c.version),regions:Array.isArray(c.regions)?c.regions.map((r:any)=>r&&({track:number(r.track),start:number(r.start),end:number(r.end),...(r.group!==undefined?{group:number(r.group)}:{}),...(r.take!==undefined?{take:number(r.take)}:{}),...(r.active!==undefined?{active:typeof r.active==='boolean'?r.active:null}:{}),notes:Array.isArray(r.notes)?r.notes.map((n:any)=>n&&({beat:number(n.beat),midi:number(n.midi),duration:number(n.duration),velocity:number(n.velocity),...(n.raw!==undefined?{raw:number(n.raw)}:{})})):null,...(r.audio!==undefined?{audio:r.audio&&typeof r.audio==='object'?{id:typeof r.audio.id==='string'?r.audio.id:null,at:number(r.audio.at),...(r.audio.tempo!==undefined?{tempo:number(r.audio.tempo)}:{})}:null}:{}),...(r.loopEnd!==undefined?{loopEnd:number(r.loopEnd)}:{})})):null};
        const json=JSON.stringify(payload,(_k,v:unknown)=>Object.is(v,-0)?{__noteNegativeZero:true}:v)?.replaceAll('{"__noteNegativeZero":true}','-0')??'null';
        const packet=new TextEncoder().encode(json);check();
        if(packet.length>32*1024*1024)throw Error('Rust part clipboard input is too large.');
        const ptr=core.note_timeline_notes_clip_input(id,packet.length);check();bytes(ptr,packet.length).set(packet);
        run(20,[revision]);return commands.plan?.status==='copied';
      },
      clearClipboard(){run(13);},
      sync(notes,context,force=false){
        check();const replace=force||notes!==last;const size=replace?notes.length:0;
        if(!Number.isSafeInteger(size)||size<0||size>LIMIT)throw Error('Rust note gesture input has too many notes.');
        const parts=(context.parts??[]).filter(r=>r&&Number.isFinite(r.start)&&Number.isFinite(r.end)).slice(0,PARTS);
        const p:number[]=[context.length,Number(context.loop),...Array.from({length:ENGINE_TRACKS},(_,track)=>context.quantize[track]||0),...Array.from({length:ENGINE_TRACKS},(_,track)=>context.strength?.[track]??1),context.snapStep??0,context.enabled==='select'?2:Number(context.enabled),Number(replace),size,context.revision??NaN,Math.min(16,Math.max(1,Math.round((context.meter??4)*2)/2||4)),context.beat??1,parts.length];
        if(replace)for(let i=0;i<size;i++){
          const n=notes[i],id=n.id,raw=n.raw;
          const flags=Number(!!n.open)|Number(!!n.draft)*2|Number(n.active===false)*4|Number(id!=null)*8|Number(raw!=null)*16;
          p.push(id??0,n.beat,n.midi,n.duration,n.velocity,n.track,n.layer??0,raw??0,flags);
        }
        for(const r of parts)p.push(...partRow(r));
        // Parts can change without replacing the committed notes (including their trim
        // bounds and active take). Compare every encoded field, including NaN sentinels.
        check();
        const previous=lastObservation;
        if(!replace&&previous&&previous.length===p.length&&p.every((v,i)=>Object.is(v,previous[i])))return;
        run(1,p);last=notes;
        if(!replace)lastObservation=p;
      },
      select(ids){check();const next=Array.from(ids);run(2,[next.length,...next]);},
      press(id,x,y,scale,row,resize,extend,velocity=false){run(3,[id,x,y,scale,row,Number(resize),Number(extend),Number(velocity)]);return state.dragging;},
      motion(x,y,free){run(4,[x,y,Number(free)]);},
      beginMarquee(x,y,extend){run(9,[x,y,Number(extend)]);return state.marquee!==null;},
      marqueeMotion(x,y,boxes){
        check();const count=boxes.length;if(!Number.isSafeInteger(count)||count<0||count>LIMIT)throw Error('Rust marquee has too many note boxes.');
        const packet:number[]=[x,y,count];for(let i=0;i<count;i++){const b=boxes[i];packet.push(b.id,b.x,b.y,b.width,b.height);}run(10,packet);
      },
      finishMarquee(){const moved=!!state.marquee?.moved;run(11);return moved;},
      finish(){run(5);return state.edits.length?{revision:state.revision,edits:state.edits}:null;},
      submit(revision){const before=state.committing;run(26,[revision]);return !before&&state.committing;},
      settle(){run(8);},cancel(){const active=state.dragging||state.marquee!==null||regions.dragging||ranges.dragging;run(6);return active;},clear(){run(7);},
      preview:id=>previews.get(id),regionNote:id=>regionPreviews.get(id),dispose,
    };}catch(error){try{dispose();}catch{}throw error;}
  }};
}
let installed:TimelineNotesBackend|null=null;
export function installRustTimelineNotes(backend:TimelineNotesBackend):void{installed=backend;}
export function createTimelineNotes():TimelineNotes{if(!installed)throw Error('Timeline notes require a Rust backend.');return installed.create();}
export function timelineNotesBackend():'rust'{if(!installed)throw Error('Timeline notes require a Rust backend.');return installed.backend;}
