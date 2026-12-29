/* Browser host for the Rust looper. Clocks, timers, callbacks and view identity live
   here; recording, playback, edits, regions, take groups and history live in Rust. */
import type {TimerId} from '../audio/audio-transport.js';
import {trackCount} from '../core/tracks.js';
import {sanitize} from './loop-format.js';
import type {Cycle, LoopData, StoredLoop} from './loop-format.js';
import type {Looper, LooperOptions, DrawnNote, Region, NoteChange, PastedClip} from './note-looper.js';

export interface RustLooperCore {
  memory: WebAssembly.Memory;
  note_looper_version(): number;
  note_looper_new(tracks: number, lookahead: number, lead: number, looping: number, interval: number, click: number, audio?: number, variableTracks?: number): number;
  note_looper_free(handle: number): void;
  note_looper_buffer_new(length: number): number;
  note_looper_buffer_ptr(id: number): number;
  note_looper_buffer_free(id: number): void;
  note_looper_begin(handle: number, command: number, a: number, b: number, c: number, flags: number, payload: number): number;
  note_looper_next(operation: number, reply: number, value: number): number;
  note_looper_kind(operation: number): number;
  note_looper_field(operation: number, index: number): number;
  note_looper_output_ptr(operation: number): number;
  note_looper_output_len(operation: number): number;
  note_looper_operation_free(operation: number): void;
  note_looper_notes_revision(handle: number): number;
  note_looper_has_pass(handle: number): number;
}
const FUNCTIONS = ['note_looper_version', 'note_looper_new', 'note_looper_free', 'note_looper_buffer_new',
  'note_looper_buffer_ptr', 'note_looper_buffer_free', 'note_looper_begin', 'note_looper_next', 'note_looper_kind',
  'note_looper_field', 'note_looper_output_ptr', 'note_looper_output_len', 'note_looper_operation_free',
  'note_looper_notes_revision', 'note_looper_has_pass'] as const;
export function readRustLooperCore(exports: WebAssembly.Exports): RustLooperCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust looper is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust looper is missing its memory.');
  const core = exports as unknown as RustLooperCore;
  if (core.note_looper_version() !== 2) throw new Error('Rust looper has an unsupported ABI version; rebuild the website.');
  return core;
}
export type RustLooper = Looper & {readonly backend: 'rust'; dispose(): void;
  /** A looper made with `audio` (a test desktop host): a track's kind, and a pass's targets (refused without audio). */
  setKind(track: number, kind: 'midi' | 'audio'): boolean;
  recordTargets(midi: number | null, audio: number | null): boolean;
  /** The drum machine (a test desktop host): an edit (DrumEdit JSON; a shared gesture id is one undo step) answers
      the slot it wrote, −1 or null; Fill held or let go; the machine itself (null before the first edit). */
  drum(edit: unknown, gesture?: number | null): number | null;
  drumFill(on: boolean): void;
  readonly drums: unknown};
const numeric = (value: unknown): number => typeof value === 'number' ? value : NaN;
const units = (value: string): number[] => Array.from({length:value.length}, (_, i) => value.charCodeAt(i));
function string(value: number[] | null): string | null {
  if (value === null) return null;
  let out = '';
  for (let i = 0; i < value.length; i += 8192) out += String.fromCharCode(...value.slice(i, i + 8192));
  return out;
}
function fields(value: unknown, keys: readonly string[]): Record<string, number | null> {
  const source = value as Record<string, unknown> | null | undefined;
  return Object.fromEntries(keys.map(key => [key, Number.isFinite(source?.[key]) ? source![key] as number : null]));
}
/** An audio part's take as plain wire data (Rust validates the name). */
function clipAudio(audio: unknown): Record<string, string | number | null> | null {
  if (!audio || typeof audio !== 'object') return null;
  const {id, tempo} = audio as {id?: unknown; tempo?: unknown};
  return {id: typeof id === 'string' ? id : null, ...fields(audio, tempo === undefined ? ['at'] : ['at', 'tempo'])};
}
function paste(clip: PastedClip | null | undefined): unknown {
  if (!clip || clip.kind !== 'note-regions' || !Array.isArray(clip.regions)) return null;
  if(clip.version!==undefined&&clip.version!==1&&clip.version!==2)return null;
  if(clip.version===2)return {kind:'note-regions',version:2,regions:clip.regions.map(r=>({
    ...fields(r,['track','start','end']),
    ...(r?.group!==undefined?fields(r,['group']):{}),...(r?.take!==undefined?fields(r,['take']):{}),
    ...(r?.active!==undefined?{active:typeof r.active==='boolean'?r.active:null}:{}),
    notes:Array.isArray(r?.notes)?r.notes.map(n=>({...fields(n,['beat','duration','midi','velocity']),...(n?.raw!==undefined?fields(n,['raw']):{})})):null,
    ...(r?.audio!==undefined?{audio:clipAudio(r.audio)}:{}),...(r?.loopEnd!==undefined?fields(r,['loopEnd']):{}),
  }))}; // Primitive wire projection only; Rust owns complete-part admission.
  return {regions:clip.regions.map(region => ({track:numeric(region?.track),
    ...(region?.start !== undefined || region?.end !== undefined ? fields(region,['start','end']) : {}),
    notes:Array.isArray(region?.notes) ? region.notes.map(note => fields(note, ['beat', 'duration', 'midi', 'velocity'])) : []}))};
}
interface NotesView { revision: number; cached: boolean; notes: DrawnNote[] }
interface RegionsView { revision: number; cached: boolean; regions: Region[] }
type WireDocument = Omit<LoopData, 'instruments'> & {instruments:(number[] | null)[]};
export function createRustLooperBackend(exports: WebAssembly.Exports): (options: LooperOptions) => RustLooper {
  const core = readRustLooperCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal:true});
  return function create({clock, tempo, noteOn, noteOff, onState, onChange=()=>{}, cancel=()=>{}, meter=()=>4,
    lookahead=0, lead=0, loop=true, interval=10, click=null, countIn=()=>0, setTimer=setInterval, clearTimer=clearInterval, tracks, audio=null, hit=null, moveTracks=null, variableTracks=false}: LooperOptions): RustLooper {
    const count = trackCount(tracks);
    if (count > 0xffffffff) throw new RangeError('Invalid array length');
    const handle = core.note_looper_new(count, lookahead, lead, +(loop !== false), interval, +!!click, +!!audio, +!!variableTracks);
    if (!handle) throw new Error('Rust looper could not allocate its state.');
    const timers = new Map<number, TimerId>(), none: readonly DrawnNote[] = Object.freeze([]);
    const noteCache: (NotesView | undefined)[] = [];
    let timerToken = 0, disposed = false, disposing = false, regionCache: RegionsView | undefined;
    function read<T>(operation: number): T {
      return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer, core.note_looper_output_ptr(operation), core.note_looper_output_len(operation)))) as T;
    }
    function run<T=void>(command: number, a=0, b=0, c=0, flags=0, payload?: unknown): T {
      if (disposed || disposing && command !== 51) throw new Error('Rust looper has been disposed.');
      let buffer = 0, operation = 0;
      try {
        if (payload !== undefined) {
          const json = JSON.stringify(payload, (_key, value: unknown) => Object.is(value, -0) ? {__noteNegativeZero:true} : value).replaceAll('{"__noteNegativeZero":true}', '-0');
          const bytes = encoder.encode(json);
          buffer = core.note_looper_buffer_new(bytes.length);
          if (!buffer) throw new Error('Rust looper could not allocate its input.');
          new Uint8Array(core.memory.buffer, core.note_looper_buffer_ptr(buffer), bytes.length).set(bytes);
        }
        operation = core.note_looper_begin(handle, command, a, b, c, flags, buffer);
      } finally { if (buffer) core.note_looper_buffer_free(buffer); }
      if (!operation) throw new Error('Rust looper could not decode its command.');
      let reply = 0, value = 0;
      const errors: unknown[] = [];
      const field = (index: number): number => core.note_looper_field(operation, index);
      try {
        for (;;) {
          const status = core.note_looper_next(operation, reply, value), kind = core.note_looper_kind(operation);
          if (status === 2) {
            if (kind === 0) return undefined as T;
            if (kind === 1) return !!field(0) as T;
            if (kind === 2) return field(0) as T;
            if (kind === 3) return (field(1) ? field(0) : null) as T;
            if (kind === 6) {
              const doc = read<WireDocument | null>(operation);
              return (doc && {...doc, instruments:doc.instruments.map(string)}) as T;
            }
            if (kind === 12) return string(read<number[] | null>(operation)) as T;
            return read<T>(operation);
          }
          if (status === 3) {
            if (kind === 1) throw errors[field(0) - 1];
            throw new Error(kind === 3 ? 'Rust looper has been disposed.' : 'Rust looper received an invalid host reply.');
          }
          if (status !== 1) throw new Error('Rust looper operation did not yield a host effect.');
          reply = 1; value = 0;
          try {
            switch (kind) {
              case 1: value=clock(); reply=2; break;
              case 2: value=tempo(); reply=2; break;
              case 3: value=Number(meter()); reply=2; break;
              case 4: value=Number(countIn()); reply=2; break;
              case 5: noteOn(field(0), field(1), field(4) ? field(2) : undefined, field(3)); break;
              case 6: noteOff(field(0), field(3) ? field(1) : undefined, field(2)); break;
              case 7: cancel(field(0)); break;
              case 8: click?.(field(0), !!field(1), field(2), !!field(3)); break;
              case 9: {
                const id = setTimer(() => { if (!disposed) run(0); }, field(0));
                reply=3;
                if (id !== null) {
                  if (disposed || disposing) clearTimer(id);
                  else { value=++timerToken; timers.set(value, id); }
                }
                break;
              }
              case 10: { const token=field(0); clearTimer(timers.get(token)!); timers.delete(token); break; }
              case 11: onState(read(operation)); break;
              case 12: onChange(); break;
              // Audio takes (a looper made with `audio`): a take starts (its number names the file take-<n>; 0: none
              // could start), stops, or plays a stretch of its file.
              case 13: if (!audio) throw new Error('Rust looper asked a host without audio to record.'); value=Number(audio.record(field(0), field(1), field(2))); reply=2; break;
              case 14: audio?.stop(field(0)); break;
              case 15: audio?.clip?.(field(0), decoder.decode(new Uint8Array(core.memory.buffer, core.note_looper_output_ptr(operation), core.note_looper_output_len(operation))), field(1), field(2), field(3)); break;
              // A drum hit (the output is its sound, JSON). A host without drums ignores it.
              case 16: hit?.(field(0), field(1), field(2), field(3), field(4), field(5), read(operation)); break;
              // Tracks moved while notes sound (the output is the moves, JSON): 1 when the host re-addressed the held
              // notes, 0 when it cannot (the looper then ends and strikes them again).
              case 17: value=Number(!!moveTracks?.(read<[number, number][]>(operation))); reply=2; break;
              default: throw new Error('Unknown Rust looper host effect.');
            }
          } catch (error) { value=errors.push(error); reply=4; }
          if (disposed) { if (reply === 4) throw errors[value - 1]; return undefined as T; }
        }
      } finally { core.note_looper_operation_free(operation); }
    }
    function result<T>(...args: Parameters<typeof run>): T {
      const value=run<T>(...args);
      if (disposed || disposing) throw new Error('Rust looper has been disposed.');
      return value;
    }
    function query<T>(kind: number, track=0): T { return result<T>(50, kind, numeric(track)); }
    const api: RustLooper = {
      backend:'rust',
      record:()=>run(1), finish:(message='')=>run(2,0,0,0,0,message), play:()=>run(3), stop:(message='')=>run(4,0,0,0,0,message),
      undo:()=>run(5), redo:()=>run(6), clear:()=>run(7), capture:(on,midi,velocity=.7)=>run(8,+!!on,numeric(midi),numeric(velocity)),
      snapshot:()=>result(9),
      load(data: StoredLoop | null | undefined, message='') {
        // A looper with audio reads version 3 too (audio parts and track kinds), as the desktop engine does.
        const clean=sanitize(data,count,!!audio); if (!clean) return false;
        return result<boolean>(10,0,0,0,0,{document:{...clean,instruments:clean.instruments.map(id=>id === null ? null : units(id))},message});
      },
      arm:track=>run(11,numeric(track)), mute:(track,on=true)=>run(12,numeric(track),+!!on), solo:(track,on=true)=>run(13,numeric(track),+!!on), clearTrack:track=>run(14,numeric(track)),
      // A test desktop host (variableTracks): one track more or fewer; refused (false) elsewhere and past either end.
      duplicateTrack:(track,content)=>run<boolean>(58,numeric(track),+content),
      addTrack:()=>run<boolean>(54), removeTrack:track=>track == null ? run<boolean>(55) : run<boolean>(57,numeric(track)),
      // A track's own name (a test desktop host; the website offers no rename): null gives back "Track N".
      renameTrack:(track,name)=>{run<boolean>(56,numeric(track),0,0,0,typeof name === 'string' ? name : null);},
      notes(options) {
        if (disposed || disposing) throw new Error('Rust looper has been disposed.');
        const all=!!(options && options.all), withPass=options !== false && !(options && options.pass === false), index=+all;
        const revision=core.note_looper_notes_revision(handle);
        let cached=noteCache[index];
        if (cached?.revision !== revision) {
          cached=result<NotesView>(15,0,0,0,+all);
          noteCache[index]=cached;
        }
        if (!withPass || !core.note_looper_has_pass(handle)) return cached.notes;
        // Publish the committed cache before reading the pass's clock. Reentrant
        // callbacks can see this exact prefix and replace the current cache, while
        // this call still concatenates the prefix it captured on entry.
        return cached.notes.concat(result<DrawnNote[]>(16));
      },
      pass() { const notes=result<DrawnNote[]>(16); return notes.length ? notes : none; },
      regions() {
        const view=result<RegionsView>(17);
        if (!view.cached) {
          // The live regions close the list: one per recording track (two in a pass that records audio alongside).
          let live=0; while (live < view.regions.length && view.regions[view.regions.length-1-live].live) live++;
          const committed=view.regions.length-live;
          if (regionCache?.revision !== view.revision) regionCache={revision:view.revision,cached:true,regions:view.regions.slice(0,committed)};
          return regionCache.regions.concat(view.regions.slice(committed));
        }
        if (regionCache?.revision === view.revision) return regionCache.regions;
        regionCache=view; return view.regions;
      },
      takes:track=>result(18,numeric(track)), chooseTake:(group,take)=>result(19,numeric(group),numeric(take)),
      setInstrument:(track,id)=>run(20,numeric(track),0,0,0,typeof id === 'string' ? units(id) : null),
      trackInfo:()=>result(21), setLoop:on=>run(22,+!!on), quantize:(track,division)=>run(23,numeric(track),division ? Number(division) : 0),
      setMeter:signature=>{const [over,under]=signature.split('/').map(Number);result(63,over,under);},
      section:(op,to)=>result(62,['move','duplicate','insert','delete'].indexOf(op),to ?? 0,0,to != null ? 1 : 0),
      shapeAudio:(index,change,gesture)=>result(61,numeric(index),0,0,0,{...change,...(gesture!=null?{gesture}:{})}),
      setQuantizeStrength:(track,strength,gesture)=>run(60,numeric(track),numeric(strength),gesture ?? 0,gesture != null ? 1 : 0),
      setLength:beats=>run(24,numeric(beats)), locate:beat=>run(25,numeric(beat)),
      editNote:(id,change)=>result(26,numeric(id),0,0,0,fields(change,['beat','midi','duration','velocity'])),
      editNotes:list=>result(27,0,0,0,0,(list || []).filter(Boolean).map(change=>fields(change,['id','beat','midi','duration','velocity']))),
      deleteNote:id=>result(28,numeric(id)), deleteNotes:ids=>result(29,0,0,0,0,(ids || []).map(numeric)),
      addNote:(track,change={})=>result(30,numeric(track),0,0,0,fields(change,['beat','midi','duration','velocity'])),
      batch<T>(fn:()=>T):T { if (!result<boolean>(31)) return fn(); try { return fn(); } finally { if (!disposed && !disposing) run(32); } },
      setCycle:(start,end)=>result(33,numeric(start),numeric(end),0,(start != null ? 1 : 0)+(end != null ? 2 : 0)),
      regionMove:(index,{dBeat=0,track}={})=>result(34,numeric(index),Number(dBeat)||0,numeric(track),track !== undefined ? 1 : 0),
      regionDelete:index=>result(35,numeric(index)),
      regionDuplicate:(index,{to,track}={})=>result(36,numeric(index),numeric(to),numeric(track),(to !== undefined ? 1 : 0)+(track !== undefined ? 2 : 0)),
      regionClearMovement:index=>result(59,numeric(index)),
      regionSplit:(index,at)=>result(37,numeric(index),numeric(at)), regionLoop:(index,times)=>result(38,numeric(index),Number(times)),
      regionTrim:(index,start,end)=>result(45,numeric(index),numeric(start),numeric(end)), deleteTake:(group,take)=>result(46,numeric(group),numeric(take)),
      setKind:(track,kind)=>result(47,numeric(track),kind === 'audio' ? 1 : 0),
      recordTargets:(midi,audioTrack)=>result(48,numeric(midi),numeric(audioTrack),0,(midi != null ? 1 : 0)+(audioTrack != null ? 2 : 0)),
      drum:(edit,gesture)=>result<number | null>(52,gesture ?? 0,0,0,gesture != null ? 1 : 0,edit),
      drumFill:on=>run(53,+!!on),
      get drums(){return query<unknown>(16);},
      regionsCopy:indexes=>result(39,0,0,0,0,(indexes || []).map(numeric)),
      regionsPaste:(clip,{track,beat}={})=>result(40,numeric(track),numeric(beat),0,(track !== undefined ? 1 : 0)+(beat !== undefined ? 2 : 0),{clip:paste(clip)}),
      get cycle(){return query<Cycle>(0);}, muted:track=>query<boolean>(1,track), soloed:track=>query<boolean>(2,track), quantized:track=>query<number>(3,track), quantizeStrength:track=>query<number>(19,track), instrument:track=>query<string | null>(4,track),
      get canUndo(){return query<boolean>(5);}, get canRedo(){return query<boolean>(6);}, get loop(){return query<boolean>(7);}, get position(){return query<number>(8);},
      get state(){return query<string>(9);}, get tracks(){return query<number>(10);}, get tracksInUse(){return query<number>(18);}, get layerCount(){return query<number>(11);}, get length(){return query<number>(12);}, get armed(){return query<number>(13);}, get countIn(){return query<boolean>(14);}, get beat(){return query<number | null>(15);}, get playable(){return query<boolean>(17);},
      dispose() {
        if (disposed || disposing) return;
        disposing=true;
        let error: unknown, failed=false;
        try { run(51); }
        catch (thrown) { error=thrown; failed=true; }
        finally {
          disposed=true;
          for (const id of timers.values()) {
            try { clearTimer(id); }
            catch (thrown) { if (!failed) {error=thrown; failed=true;} }
          }
          timers.clear(); noteCache.length=0; regionCache=undefined; core.note_looper_free(handle);
        }
        if (failed) throw error;
      },
    };
    return api;
  };
}
