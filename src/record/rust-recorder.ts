/* Browser recording resources and explicit asynchronous completions. Rust owns
   the lifecycle/admission/cadence/metadata policy; no PCM or Blob crosses JSON.
   Frame copies use scalar exports and retain the actual renderer/canvas objects. */
import type {Recorder,RecorderHost,RecorderBackend,RecordMode,RecordingState,MediaRecorderLike,CaptureCanvas,PCMChunk,PCMResult} from './recorder.js';
import {FILM_MIMES,SOUND_MIMES} from './recorder.js';
import {defaultTimers} from '../core/host.js';
interface Wire{kind:string;value?:unknown}
interface Scope{id:number;refs:unknown[]}
type Fields=Record<string,unknown>;
interface Captured{receiver:unknown;method:Function}
const wire=(kind:string,value?:unknown):Wire=>({kind,value});
export interface RustRecorderCore{
 memory:WebAssembly.Memory;
 note_recorder_version():number;note_recorder_new():number;note_recorder_free(owner:number):void;
 note_recorder_request(owner:number):number;note_recorder_request_free(id:number):void;
 note_recorder_input(id:number,length:number):number;note_recorder_step(id:number):number;
 note_recorder_output(id:number):number;note_recorder_output_len(id:number):number;note_recorder_live(kind:number):number;
 note_recorder_value(owner:number,field:number):number;note_recorder_required(mode:number,rate:number):number;note_recorder_constant(field:number):number;
 note_recorder_even(value:number):number;note_recorder_fps(film:number,fallback:number):number;
 note_recorder_frame_gate(owner:number,context:number,same:number):number;note_recorder_frame_accept(owner:number,stamp:number):number;
 note_recorder_frame_fit(owner:number,w:number,h:number,sw:number,sh:number,dw:number,dh:number):void;note_recorder_frame_value(owner:number,field:number):number;
}
const FUNCTIONS=['note_recorder_version','note_recorder_new','note_recorder_free','note_recorder_request','note_recorder_request_free','note_recorder_input','note_recorder_step','note_recorder_output','note_recorder_output_len','note_recorder_live','note_recorder_value','note_recorder_required','note_recorder_constant','note_recorder_even','note_recorder_fps','note_recorder_frame_gate','note_recorder_frame_accept','note_recorder_frame_fit','note_recorder_frame_value'] as const;
export function readRustRecorderCore(exports:WebAssembly.Exports):RustRecorderCore{
 for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust recorder is missing '+name);
 if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust recorder is missing memory.');
 const core=exports as unknown as RustRecorderCore;if(core.note_recorder_version()!==1)throw new Error('Rust recorder has an unsupported ABI; rebuild the website.');return core;
}
async function observeAbandoned(value:unknown):Promise<void>{try{await value;}catch{}}
export function createRustRecorderBackend(exports:WebAssembly.Exports):RecorderBackend{
 const core=readRustRecorderCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
 return {recordMaxBytes:core.note_recorder_constant(0),shelfMaxBytes:core.note_recorder_constant(1),requiredBytes:(mode,rate)=>core.note_recorder_required(mode==='video'?1:2,rate),create(host){
  const owner=core.note_recorder_new();if(!owner)throw new Error('Rust recorder could not allocate its state.');
  let disposed=false;
  const scopes=new Set<Scope>(),listeners:{document:RecorderHost['document'];type:string;fn:()=>void;capture?:boolean}[]=[];
  const streams=new Set<MediaStream>(),destinations=new Set<MediaStreamAudioDestinationNode>(),nodes=new Set<AudioWorkletNode>(),destinationStreams=new Map<MediaStreamAudioDestinationNode,MediaStream>(),stoppedStreams=new WeakSet<MediaStream>();
  let timers=defaultTimers,now:()=>number=()=>performance.now(),audio:RecorderHost['audio'],w:RecorderHost['window'];
  let recorder:MediaRecorderLike|null=null,chunks:Blob[]=[],audioDest:MediaStreamAudioDestinationNode|null=null,stream:MediaStream|null=null;
  let source:unknown=null,surface:CaptureCanvas|null=null,context:CanvasRenderingContext2D|null=null,videoTrack:{requestFrame():void}|null=null;
  let frameValue:unknown=null,frameToken=1,recorderReady:Promise<unknown>|undefined;
  let pcmNode:AudioWorkletNode|null=null,pcmL:Float32Array[]=[],pcmR:Float32Array[]=[],pcmRate=48000;
  let finishPCM:((incomplete?:boolean)=>void)|null=null,flushAbort:(()=>void)|null=null,flushTimer:ReturnType<typeof defaultTimers.setTimeout>|undefined;
  const check=():void=>{if(disposed)throw new Error('The Rust recorder has been disposed.');};
  const keep=(s:Scope,value:unknown):number=>{check();return s.refs.push(value)-1;};
  const ref=<T=unknown>(s:Scope,id:unknown):T=>{check();if(!Number.isInteger(id)||Number(id)<0||Number(id)>=s.refs.length)throw new Error('Rust recorder referenced an unowned resource.');return s.refs[Number(id)] as T;};
  function capture(receiver:unknown,key:string):Captured{check();const method=(receiver as Fields)[key] as Function;check();return{receiver,method};}
  function invoke(call:Captured,args:unknown[],awaited=false):unknown{check();const result=Reflect.apply(call.method,call.receiver,args);if(disposed&&awaited)void observeAbandoned(result);check();return result;}
  function acquire(receiver:unknown,key:string,args:()=>unknown[]=()=>[]):unknown{const method=capture(receiver,key);const values=args();check();return Reflect.apply(method.method,method.receiver,values);}
  function call(receiver:unknown,key:string,args:()=>unknown[]=()=>[],awaited=false):unknown{const method=capture(receiver,key);const values=args();check();return invoke(method,values,awaited);}
  function activeCanvas():unknown{check();const capture=host.scenes.capture();check();const result=capture?capture.canvas:host.lightCanvas;check();return result;}
  function pickMime(candidates:readonly string[]):string{for(const type of candidates){check();const media=w.MediaRecorder;check();if(media){const again=w.MediaRecorder;check();if(call(again,'isTypeSupported',()=>[type]))return type;}}return '';}
  function filmSupported():boolean{check();const canvas=w.HTMLCanvasElement;check();if(!canvas)return false;const again=w.HTMLCanvasElement;check();const prototype=again!.prototype;check();const capture=prototype.captureStream;check();return !!capture&&!!pickMime(FILM_MIMES);}
  function lateCleanup(tasks:((attempt:(fn:()=>void)=>void)=>void)[]):never{
   let first:unknown,failed=false;const attempt=(fn:()=>void):void=>{try{fn();}catch(error){if(!failed){failed=true;first=error;}}};
   for(const task of tasks)attempt(()=>task(attempt));if(failed)throw first;check();throw new Error('The Rust recorder has been disposed.');
  }
  function ownStream(value:MediaStream):MediaStream{streams.add(value);if(disposed)return lateCleanup([attempt=>{let tracks:MediaStreamTrack[]=[];attempt(()=>{tracks=value.getTracks();});for(const track of tracks)attempt(()=>track.stop());streams.delete(value);}]);return value;}
  function ownDestination(value:MediaStreamAudioDestinationNode):MediaStreamAudioDestinationNode{destinations.add(value);if(disposed)return lateCleanup([attempt=>{let tracks:MediaStreamTrack[]=[];attempt(()=>{tracks=value.stream.getTracks();});for(const track of tracks)attempt(()=>track.stop());attempt(()=>audio.preMaster?.disconnect(value));attempt(()=>audio.recordingInput?.disconnect(value));destinations.delete(value);}]);return value;}
  function ownNode(value:AudioWorkletNode):AudioWorkletNode{nodes.add(value);if(disposed){try{value.port.onmessage=null;}catch{}try{audio.preMaster?.disconnect(value);}catch{}try{audio.recordingInput?.disconnect(value);}catch{}try{value.disconnect();}catch{}try{value.port.close();}catch{}nodes.delete(value);check();}return value;}
  function prepareAudio(ctx:AudioContext):void{
   audioDest=ownDestination(acquire(ctx,'createMediaStreamDestination') as MediaStreamAudioDestinationNode);
   call(audio.preMaster,'connect',()=>[audioDest]);call(audio.recordingInput,'connect',()=>[audioDest]);
   const value=audioDest.stream;stream=ownStream(value);destinationStreams.set(audioDest,value);
  }
  function prepareFilm():void{
   const canvas=source=activeCanvas(),shown=canvas as {width:number;height:number};
   surface=call(host.document,'createElement',()=>['canvas']) as CaptureCanvas;
   const width=shown.width;check();surface.width=core.note_recorder_even(width);check();
   const height=shown.height;check();surface.height=core.note_recorder_even(height);check();
   context=call(surface,'getContext',()=>['2d',{alpha:false}]) as CanvasRenderingContext2D|null;
   const captureStream=surface.captureStream;check();if(!captureStream||!context)throw new Error('Canvas recording unavailable');
   const sceneCapture=host.scenes.capture();check();const film=!!sceneCapture&&sceneCapture.cadence==='film';check();
   let canvasStream=ownStream(acquire(surface,'captureStream',()=>[core.note_recorder_fps(Number(film),0)]) as MediaStream);
   if(film){const video=(call(canvasStream,'getVideoTracks') as MediaStreamTrack[])[0] as MediaStreamTrack&{requestFrame?():void};check();
    if(video&&typeof video.requestFrame==='function'){check();videoTrack=video as {requestFrame():void};}
    else{check();(call(canvasStream,'getTracks') as MediaStreamTrack[]).forEach(t=>{call(t,'stop');});streams.delete(canvasStream);canvasStream=ownStream(acquire(surface,'captureStream',()=>[core.note_recorder_fps(1,1)]) as MediaStream);}}
   (call(canvasStream,'getVideoTracks') as MediaStreamTrack[]).forEach(t=>{call(stream,'addTrack',()=>[t]);});streams.delete(canvasStream);
  }
  function createPcm():void{
   const ctx=audio.ctx!;check();pcmL=[];pcmR=[];pcmRate=ctx.sampleRate;check();
   const Constructor=w.AudioWorkletNode;check();pcmNode=ownNode(new Constructor!(ctx,'note-pcm-recorder',{numberOfInputs:1,numberOfOutputs:1,outputChannelCount:[2]}));
   const node=pcmNode;run('pcmReady');
   node.port.onmessage=(event:MessageEvent<PCMChunk>)=>{if(disposed)return;const data=event.data;
    if(data.started!=null)run('pcmStarted',data.started);
    if(data.l){pcmL.push(data.l);pcmR.push(data.r!);run('track',data.l.byteLength+data.r!.byteLength);}
    if(data.done&&finishPCM){finishPCM();finishPCM=null;}};check();
   call(audio.preMaster,'connect',()=>[node]);call(audio.recordingInput,'connect',()=>[node]);call(node,'connect',()=>[ctx.destination]);
   const guess=ctx.currentTime;check();run('pcmGuess',guess);call(node.port,'postMessage',()=>['start']);
  }
  function stopPCM(deadline:number):Promise<PCMResult>{
   if(!pcmNode)return Promise.resolve({l:pcmL,r:pcmR,rate:pcmRate});
   return new Promise((resolve,reject)=>{const node=pcmNode!;let done=false,settled=false;
    flushAbort=()=>{if(settled)return;done=true;settled=true;reject(new Error('The Rust recorder has been disposed.'));};
    // Register before assigning finishPCM, matching the actual host contract.
    const timer=acquire(timers,'setTimeout',()=>[()=>{if(!disposed)finishPCM!(true);},deadline]) as ReturnType<typeof timers.setTimeout>;
    if(disposed){try{timers.clearTimeout(timer);}catch{}return;}flushTimer=timer;
    finishPCM=incomplete=>{if(done||disposed)return;done=true;call(timers,'clearTimeout',()=>[timer]);flushTimer=undefined;
     let released=false;try{call(audio.preMaster,'disconnect',()=>[node]);call(audio.recordingInput,'disconnect',()=>[node]);call(node,'disconnect');call(node.port,'close');released=true;}catch{check();}
     if(released)nodes.delete(node);pcmNode=null;finishPCM=null;flushAbort=null;run('pcmReleased');
     const result={l:pcmL,r:pcmR,rate:pcmRate};pcmL=[];pcmR=[];if(incomplete)run('pcmIncomplete');settled=true;resolve(result);
    };
    call(node.port,'postMessage',()=>['stop']);
   });
  }
  function effect(e:Wire,s:Scope):Wire{
   check();const v=e.value as Fields;
   switch(e.kind){
    case 'encoderAvailable':{const value=!!w.MediaRecorder;check();return wire('bool',value);}
    case 'captureSession':return wire('resource',keep(s,capture(host.store,'setSession')));
    case 'captureEmit':return wire('resource',keep(s,capture(host,'emit')));
    case 'publishRecording':{const snapshot=v.snapshot as Fields;invoke(ref<Captured>(s,v.method),[{recording:{state:snapshot.state,mode:snapshot.mode}}]);break;}
    case 'emitRecording':{const snapshot=v.snapshot as Fields;invoke(ref<Captured>(s,v.method),['note-recording',{state:snapshot.state,active:snapshot.active,starting:snapshot.starting,stopping:snapshot.stopping}]);break;}
    case 'syncWarning':call(host.shelf,'syncWarning');break;
    case 'status':{const element=call(host.document,'getElementById',()=>['record-status']) as {textContent:string};element.textContent=e.value as string;check();call(host.store,'setSession',()=>[{recordStatus:e.value}]);call(audio,'status',()=>[e.value]);break;}
    case 'ensureAudio':call(audio,'ensure');break;
    case 'hidden':{const value=!!host.document.hidden;check();return wire('bool',value);}
    case 'interrupted':return wire('bool',!!call(host,'interrupted'));
    case 'audioContext':{const value=audio.ctx;check();return wire('resource',keep(s,value));}
    case 'contextRate':{const value=ref<BaseAudioContext>(s,e.value).sampleRate;check();return wire('number',value);}
    case 'shelfBytes':return wire('number',call(host.shelf,'bytes'));
    case 'prepareAudio':prepareAudio(ref<AudioContext>(s,e.value));break;
    case 'prepareFilm':prepareFilm();break;
    case 'pickMime':return wire('text',pickMime(e.value==='video'?FILM_MIMES:SOUND_MIMES));
    case 'world':return wire('text',call(host,'world'));
    case 'clearChunks':chunks=[];break;
    case 'createEncoder':{const Constructor=w.MediaRecorder;check();const media=new Constructor!(stream!,Object.assign({audioBitsPerSecond:256000},v.mime?{mimeType:v.mime as string,videoBitsPerSecond:12000000}:{}));recorder=media;
     if(disposed){try{media.onstop=null;media.ondataavailable=null;media.onerror=null;}catch{}try{if(media.state!=='inactive')media.stop();}catch{}recorder=null;check();}return wire('resource',keep(s,media));}
    case 'createPcm':createPcm();break;
    case 'now':{const result=now();check();return wire('number',result);}
    case 'journalBegin':call(host.log,'begin');break;
    case 'installEncoderHandlers':{const media=ref<MediaRecorderLike>(s,e.value);
     media.ondataavailable=event=>{if(disposed)return;if(event.data&&event.data.size){chunks.push(event.data);run('track',event.data.size);}};check();
     media.onerror=()=>{if(!disposed)run('encoderError');};check();
     media.onstop=()=>{if(!disposed)return runAsync('encoderStopped',undefined,media);};check();break;}
    case 'startEncoder':call(ref(s,v.encoder),'start',()=>[v.slice]);break;
    case 'encoderActive':{const active=recorder!.state!=='inactive';check();return wire('bool',active);}
    case 'stopEncoder':call(recorder,'stop');break;
    case 'sourceChanged':{const old=source;return wire('bool',old!==activeCanvas());}
    case 'stopTracks':if(stream){(call(stream,'getTracks') as MediaStreamTrack[]).forEach(t=>{call(t,'stop');});stoppedStreams.add(stream);streams.delete(stream);}stream=null;break;
    case 'clearSurface':source=null;surface=null;context=null;frameValue=null;videoTrack=null;break;
    case 'disconnectDestination':if(audioDest){try{call(audio.preMaster,'disconnect',()=>[audioDest]);call(audio.recordingInput,'disconnect',()=>[audioDest]);const owned=destinationStreams.get(audioDest);if(owned&&stoppedStreams.has(owned)){destinations.delete(audioDest);destinationStreams.delete(audioDest);}}catch{check();}}audioDest=null;break;
    case 'clearEncoder':recorder=null;chunks=[];break;
    case 'encoderMime':{const mime=ref<MediaRecorderLike>(s,e.value).mimeType||'';check();return wire('text',mime);}
    case 'mediaBlob':return wire('resource',keep(s,new Blob(chunks,{type:v.mime as string})));
    case 'closeHeld':call(host.log,'closeHeld',()=>[call(host,'held')]);break;
    case 'endJournal':{const result=call(host.log,'end') as {events:unknown;session:unknown;bpm:number|null};const {events,session,bpm}=result;check();return wire('journal',{events:keep(s,events),session:keep(s,session),bpm});}
    case 'captureFinish':return wire('resource',keep(s,capture(host.log,'finish')));
    case 'finishEvents':return wire('resource',keep(s,invoke(ref<Captured>(s,v.method),[ref(s,v.journal),{rate:v.rate,start:v.start},ref(s,v.session),ref(s,v.delay)])));
    case 'takeId':return wire('text',call(host,'takeId'));
    case 'dateNow':return wire('number',Date.now());
    case 'stamp':return wire('resource',keep(s,call(host,'stamp')));
    case 'makeTake':{const m=v.metadata as Fields;const take={id:m.id,createdAt:m.createdAt,scene:m.scene,mode:m.mode,media:ref(s,v.media),containerLabel:m.containerLabel,containerExt:m.containerExt,pcm:ref(s,v.pcm),wavBlob:null,midiEvents:ref(s,v.events),bpm:v.bpm,session:ref(s,v.session),duration:m.duration,stamp:ref(s,v.stamp),downloaded:false};return wire('resource',keep(s,take));}
    case 'insertTake':call(host.shelf.takes,'unshift',()=>[ref(s,e.value)]);break;
    case 'renderShelf':call(host.shelf,'render');break;
    case 'persistTake':call(host.shelf,'persist',()=>[ref(s,e.value)],true);break;
    case 'showTakes':call(host,'showTakes');break;
    case 'abortJournal':call(host.log,'abort');break;
    default:throw new Error('Rust recorder returned an unknown effect: '+e.kind);
   }check();return wire('unit');
  }
  const awaits=new Set(['resumeAudio','awaitReady','asyncBoundary','flushPcm','busDelay']);
  function awaitSource(e:Wire):unknown{check();switch(e.kind){case 'resumeAudio':return call(audio.ctx,'resume',()=>[],true);case 'awaitReady':return recorderReady;case 'asyncBoundary':return undefined;case 'flushPcm':return stopPCM((e.value as Fields).deadline as number);case 'busDelay':return call(host.log,'busDelay',()=>[e.value],true);default:throw new Error('Invalid Rust recorder await.');}}
  function awaitReply(e:Wire,value:unknown,s:Scope):Wire{check();if(e.kind==='flushPcm'){const pcm=value as PCMResult;return wire('pcm',{data:keep(s,pcm),rate:pcm.rate});}if(e.kind==='busDelay')return wire('resource',keep(s,value));return wire('unit');}
  function step(s:Scope,input:unknown):Wire{check();const bytes=encoder.encode(JSON.stringify(input));const pointer=core.note_recorder_input(s.id,bytes.length);if(!pointer&&bytes.length)throw new Error('Rust recorder input allocation failed.');new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);if(core.note_recorder_step(s.id)!==1)throw new Error('Rust recorder lost its operation.');const p=core.note_recorder_output(s.id),n=core.note_recorder_output_len(s.id);return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,p,n))) as Wire;}
  function begin(kind:string,value:unknown,resource?:unknown):{scope:Scope;next:Wire}{check();const id=core.note_recorder_request(owner);if(!id)throw new Error('Rust recorder could not allocate its operation.');const scope={id,refs:[]};scopes.add(scope);try{const data=resource===undefined?value:keep(scope,resource);return{scope,next:step(scope,{command:wire(kind,data)})};}catch(error){end(scope);throw error;}}
  function end(s:Scope):void{scopes.delete(s);core.note_recorder_request_free(s.id);s.refs.length=0;}
  function finish(next:Wire,s:Scope):unknown{check();if(next.kind==='complete'){const outcome=next.value as Wire;return outcome.kind==='number'?outcome.value:undefined;}const failure=next.value as Wire;if(next.kind==='failed'&&failure.kind==='host')throw ref(s,failure.value);throw new Error(next.kind==='failed'&&failure.kind==='disposed'?'The Rust recorder has been disposed.':'Rust recorder received an invalid completion.');}
  function run(kind:string,value?:unknown):unknown{const {scope:s,next:initial}=begin(kind,value);let next=initial;try{while(next.kind==='effect'){const e=next.value as Wire;if(awaits.has(e.kind))throw new Error('An asynchronous recorder effect reached a synchronous command.');let reply:Wire;try{reply=effect(e,s);}catch(error){if(disposed)throw error;reply=wire('thrown',keep(s,error));}next=step(s,{reply});}return finish(next,s);}finally{end(s);}}
  async function runAsync(kind:string,value?:unknown,resource?:unknown):Promise<void>{const {scope:s,next:initial}=begin(kind,value,resource);let next=initial;try{while(next.kind==='effect'){const e=next.value as Wire;let reply:Wire;try{reply=awaits.has(e.kind)?awaitReply(e,await awaitSource(e),s):effect(e,s);}catch(error){if(disposed)throw error;reply=wire('thrown',keep(s,error));}next=step(s,{reply});}finish(next,s);}catch(error){if(!disposed||kind!=='encoderStopped')throw error;}finally{end(s);}}
  function captureFrame(from:unknown):void{
   check();if(!core.note_recorder_frame_gate(owner,Number(!!context),Number(from===source)))return;
   const capture=host.scenes.capture();check();const frame=capture&&capture.canvas===from?capture.frame():null;check();
   const token=frame==null?0:frame===frameValue?frameToken:3-frameToken;
   if(!core.note_recorder_frame_accept(owner,token))return;frameValue=frame;if(token)frameToken=token;
   const canvas=from as HTMLCanvasElement,width=surface!.width;check();const height=surface!.height;check();
   const sw=canvas.width;check();const sh=canvas.height;check();const dw=canvas.width;check();const dh=canvas.height;check();
   core.note_recorder_frame_fit(owner,width,height,sw,sh,dw,dh);
   const x=core.note_recorder_frame_value(owner,2),y=core.note_recorder_frame_value(owner,3),drawWidth=core.note_recorder_frame_value(owner,4),drawHeight=core.note_recorder_frame_value(owner,5);
   context!.fillStyle='#000';check();call(context,'fillRect',()=>[0,0,width,height]);call(context,'drawImage',()=>[canvas,x,y,drawWidth,drawHeight]);if(videoTrack)call(videoTrack,'requestFrame');
  }
  function dispose():void{
   if(disposed)return;disposed=true;core.note_recorder_free(owner);for(const s of scopes)s.refs.length=0;scopes.clear();
   let first:unknown,failed=false;const attempt=(fn:()=>void):void=>{try{fn();}catch(error){if(!failed){failed=true;first=error;}}};
   const media=recorder;recorder=null;if(media){attempt(()=>{media.onstop=null;});attempt(()=>{media.ondataavailable=null;});attempt(()=>{media.onerror=null;});attempt(()=>{if(media.state!=='inactive')media.stop();});}
   if(flushTimer!==undefined){const timer=flushTimer;flushTimer=undefined;attempt(()=>timers.clearTimeout(timer));}const abort=flushAbort;flushAbort=null;finishPCM=null;if(abort)attempt(abort);
   for(const entry of listeners)attempt(()=>entry.document.removeEventListener?.(entry.type,entry.fn,entry.capture));listeners.length=0;
   const tracks=new Set<MediaStreamTrack>();for(const owned of streams)attempt(()=>owned.getTracks().forEach(track=>tracks.add(track)));for(const track of tracks)attempt(()=>track.stop());streams.clear();
   for(const destination of destinations){let pending:MediaStreamTrack[]=[];attempt(()=>{pending=destination.stream.getTracks();});for(const track of pending)if(!tracks.has(track)){tracks.add(track);attempt(()=>track.stop());}attempt(()=>audio.preMaster?.disconnect(destination));attempt(()=>audio.recordingInput?.disconnect(destination));}destinations.clear();destinationStreams.clear();
   for(const node of nodes){attempt(()=>{node.port.onmessage=null;});attempt(()=>audio.preMaster?.disconnect(node));attempt(()=>audio.recordingInput?.disconnect(node));attempt(()=>node.disconnect());attempt(()=>node.port.close());}nodes.clear();
   stream=null;audioDest=null;source=null;surface=null;context=null;videoTrack=null;pcmNode=null;chunks=[];pcmL=[];pcmR=[];frameValue=null;recorderReady=undefined;
   if(failed)throw first;
  }
  try{
   timers=host.timers||defaultTimers;now=host.now||(()=>performance.now());audio=host.audio;w=host.window;
   // A lost context the app recovers by itself (Galaxy's surface, a scene canvas the host reloads, a canvas it released:
   // window.NoteRecovery.recovers, src/core/startup.ts) does not stop the take; any other one does.
   const recovers=(event:Event|undefined):boolean=>{try{const recovery=(w as {NoteRecovery?:{recovers?(target:EventTarget|null):boolean}}|undefined)?.NoteRecovery;return !!event&&!!recovery?.recovers?.(event.target??null);}catch{return false;}};
   for(const [type,kind,capture]of[['visibilitychange','background',undefined],['webglcontextlost','graphicsLost',true]] as const){const document=host.document,fn=(event?:Event):void=>{if(!disposed&&!(kind==='graphicsLost'&&recovers(event)))run(kind);};listeners.push({document,type,fn,capture});call(document,'addEventListener',()=>[type,fn,...(capture===undefined?[]:[capture])]);}
   const api:Recorder={backend:'rust',dispose,start:mode=>runAsync('start',mode),stop:notice=>{run('stop',notice||'');},filmSupported,activeCanvas,captureFrame,checkScene:()=>{check();if(core.note_recorder_value(owner,5)&&core.note_recorder_value(owner,2)===1){const previous=source;if(previous!==activeCanvas())run('sourceChanged');}},status:text=>{run('status',text);},budget:()=>run('budget') as number,track:bytes=>{run('track',bytes);},
    get state(){if(disposed)return'idle';return(['idle','starting','recording','stopping'] as RecordingState[])[core.note_recorder_value(owner,0)];},get active(){return !disposed&&!!core.note_recorder_value(owner,1);},
    // captureFrame's gate (note_recorder_frame_gate) passes only with a surface context: without one it copies nothing.
    get filming(){return !disposed&&!!context;},
    contextCreated(ctx){check();recorderReady=ctx.audioWorklet?call(ctx.audioWorklet,'addModule',()=>[host.worklet],true) as Promise<unknown>:Promise.reject(new Error('AudioWorklet unavailable'));check();call(recorderReady,'catch',()=>[()=>{if(!disposed)call(audio,'status',()=>['Lossless recording could not load. Reload to retry.']);}],true);},};return api;
  }catch(error){try{dispose();}catch{}throw error;}
 }};
}
