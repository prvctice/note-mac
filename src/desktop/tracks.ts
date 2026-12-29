// Original Tracks view over native snapshots; no frontend looper is created.
import type { LooperHost, LooperHostOptions, Looper, LooperState } from '../record/looper-host.js';
import { snapshot, subscribe, fail, desktopEnsure, desktopSend, desktopSave, desktopEdit, desktopStatus, desktopCaptureLoop, desktopLoadLoop, desktopFresh, desktopStateNow, playhead } from './client.js';
import type {TimelineAction,EditReceipt} from '../platform/protocol.generated.js';
import {desktopSongs} from './songs.js';
import {phaseOf, editGate, INTENT_MS, PASS_REFUSAL, type TransportIntent} from '../record/transport-phase.js';
import {desktopCapabilities} from './capabilities.js';
const FRESH_MS=15000, STILL_UPDATING='The timeline is still updating. Check it before trying again.';
// A refused edit, in the engine's reason (EditReceipt.refusal): made against another revision, a pass under way, or the
// engine's own limit. A receipt without a reason is read as a stale revision (the engine's first refusal).
const REFUSED={revision:'This part changed while you were editing. Try that edit again.',pass:PASS_REFUSAL,
    engine:'That edit does not fit in the song.'} as const;
export function createDesktopLooperHost(o: LooperHostOptions): LooperHost {
    const initial: LooperState = { state: 'empty', layers: 0, beats: 0, beat: 0, cycle: { start: 0, end: 0 }, waiting: false, countIn: false, message: '', armed: 0, loop: true, playable: false, tracks: Array.from({length: o.tracks || snapshot.configuration.tracks}, (_, i) => i).map(() => ({ notes: 0, layers: 0, muted: false, soloed: false })) };
    const subscribers = new Set<(s: LooperState) => void>();
    const failures = new Set<(text: string) => void>();
    let restorePending = true, restored!: (value: boolean) => void;
    const restoration = new Promise<boolean>(resolve => { restored = resolve; });
    const view = () => snapshot.audio?.loop;
    let noteSource: NonNullable<ReturnType<typeof view>>['notes']|undefined;
    let activeNotes: NonNullable<ReturnType<typeof view>>['notes']=[];
    const committedNotes=(all:boolean)=>{
        const source=view()?.notes;
        if(source!==noteSource){noteSource=source;activeNotes=(source||[]).filter(n=>n.active!==false);}
        return all?(source||activeNotes):activeNotes;
    };
    let combinedSource:ReturnType<typeof committedNotes>|undefined,combinedPass:ReturnType<typeof committedNotes>|undefined;
    let combinedAll=false,combinedNotes:ReturnType<typeof committedNotes>=[];
    const notes:Looper['notes']=options=>{
        const all=!!(options&&options.all),base=committedNotes(all),pass=view()?.pass||[];
        if(options===false || options?.pass===false || !pass.length)return base;
        if(base!==combinedSource || pass!==combinedPass || all!==combinedAll){
            combinedSource=base;combinedPass=pass;combinedAll=all;combinedNotes=base.concat(pass);
        }
        return combinedNotes;
    };
    // The song-level undo (songs.ts): a deleted song is undone by the same Undo as an edit, the most recent first; the
    // band says how while ⌘Z takes it, and only until the looper's state moves on (a count-in, a take, play or stop
    // are said in their own words, never replaced by the song's undo).
    const songs = desktopSongs(), mac = /Mac|iP/.test(navigator.platform);
    let hint: {label: string; at: string; spent: boolean} | null = null;
    const stateKey = (s: LooperState) => [phaseOf(s), s.layers, s.armed].join(' ');
    const state = () => {
        const s = view()?.state || initial;
        const undo = songs?.undoesFirst ? songs.undoLabel : null;
        if (!undo) { hint = null; return s; }
        if (hint?.label !== undo) hint = {label: undo, at: stateKey(s), spent: false};
        if (hint.at !== stateKey(s)) hint.spent = true;
        return !s.message && !hint.spent ? {...s, message: undo + ' · ' + (mac ? '⌘Z' : 'Ctrl+Z') + ' to undo'} : s;
    };
    // ===== Requested: a transport press the engine has not answered yet. Each loop command carries a
    // ticket; the engine answers it on the transport state (`answered`) once it ran or refused it, whichever. Until then
    // the request stands in for the engine's state where a press is decided (the record target, the loop, the caps), so
    // a second press does exactly one thing and matches what the screen shows. A request the engine never answers
    // (the shell refused it) ends at once, any other after INTENT_MS.
    const intents: TransportIntent[] = [];
    let tickets = 0, intentTimer = 0;
    const answered = () => view()?.answered ?? 0;
    function settle(): boolean {
        const done = answered(), now = performance.now(), before = intents.length;
        for (let i = intents.length - 1; i >= 0; i--) if (intents[i].ticket <= done || now - intents[i].at > INTENT_MS) intents.splice(i, 1);
        clearTimeout(intentTimer);
        if (intents.length) intentTimer = window.setTimeout(publish, Math.max(0, intents[0].at + INTENT_MS - now) + 10);
        return intents.length !== before;
    }
    const pending = (): readonly TransportIntent[] => { settle(); return intents; };
    const latest = (...actions: string[]) => { const list = pending(); for (let i = list.length - 1; i >= 0; i--) if (actions.includes(list[i].action)) return list[i]; return undefined; };
    // A track's mute or solo as requested, until the engine answers (a quick second press flips the requested value).
    const asked = (action: string, track: number) => { const list = pending(); for (let i = list.length - 1; i >= 0; i--) if (list[i].action === action && list[i].track === track) return list[i]; return undefined; };
    const command = (action: string, track?: number, value?: number, gesture?: number) => {
        desktopEnsure();
        // Tickets only grow, across a page reload too: a new page starts above what the engine last answered, so it
        // issues none before it has read that (its first loop state). A press before then goes without a ticket and
        // stands for nothing (no request shows); one that is never answered would read as answered at once.
        if (!view()) { void desktopSend({ type: 'loop', action, track: track ?? null, value: value ?? null, ticket: null, gesture: gesture ?? null }).catch(fail); return; }
        const ticket = tickets = Math.max(tickets, answered()) + 1;
        const intent: TransportIntent = {action, track: track ?? null, value: value ?? null, ticket, at: performance.now()};
        intents.push(intent);
        void desktopSend({ type: 'loop', action, track: track ?? null, value: value ?? null, ticket, gesture: gesture ?? null }).catch(error => {
            const at = intents.indexOf(intent); if (at >= 0) intents.splice(at, 1);
            publish(); fail(error);
        });
        publish();
    };
    // Only load has no native twin (the desktop opens arrangements through loadAsync); nothing in the UI calls it.
    const unavailable = (): false => { desktopStatus('This track edit is not connected to the native engine yet.'); return false; };
    // Every timeline edit takes one lane: the timeline's own commits and the edits a host calls directly (editNotes,
    // chooseTake, regionMove…) each wait for the one before to show, so two never race for one revision and the loser
    // never reads "This part changed" for an edit nobody else made (ts-ui #7). A direct edit reads the revision when its
    // turn comes, from state that is not stale (ts-ui #13: after a missed delta it waits for the full state); the
    // timeline's carries the one its plan was made against, which the engine compares (a plan made on stale state is
    // refused there, as it should be).
    // The lane keeps the order the edits were made in, against every other press too: a step with nothing ahead of it
    // runs at once, in its gesture's own turn, so a press right after it (an Undo, a Play) reaches the engine after it.
    // Undo and Redo take the lane as well, so an Undo pressed while edits wait their turn undoes the latest of them.
    let lane:Promise<unknown>=Promise.resolve(), ahead=0;
    function inTurn<T>(step:()=>Promise<T>):Promise<T> {
        const turn=ahead?lane.then(step):step();
        ahead++;
        lane=turn.catch(()=>{}).finally(()=>{ahead--;});
        return turn;
    }
    function commitTimeline(action:TimelineAction,revision:number|null):Promise<EditReceipt> {
        return inTurn(()=>revision==null&&snapshot.sync!=='ok'?fresh().then(()=>send(action,view()?.revision||0))
            :send(action,revision??(view()?.revision||0)));
    }
    const history=(action:'undo'|'redo')=>void inTurn(async()=>command(action));
    // Stale state ends with the next full state. If none comes (the session stopped answering), the direct edit is
    // let go with a message after 15 s, as an answer that never shows is in send, instead of holding the lane shut.
    function fresh():Promise<void> {
        if(snapshot.sync==='ok')return Promise.resolve();
        let timer=0;
        const late=new Promise<never>((_,no)=>{timer=window.setTimeout(()=>no(Error(STILL_UPDATING)),FRESH_MS);});
        return Promise.race([desktopFresh(),late]).finally(()=>clearTimeout(timer));
    }
    async function send(action:TimelineAction,revision:number):Promise<EditReceipt> {
        const result=await desktopEdit(action,revision);
        if(!result.accepted)throw Error(REFUSED[result.refusal??'revision']);
        const start=performance.now();
        while((view()?.revision??-1)<result.revision) {
            if(snapshot.error)throw Error(snapshot.error);
            if(performance.now()-start>FRESH_MS)throw Error(STILL_UPDATING);
            // Read now; the pause is for an engine that had not published yet.
            await desktopStateNow();
            if((view()?.revision??-1)<result.revision)await new Promise<void>(resolve=>setTimeout(resolve,16));
        }
        return result;
    }
    function submit(action:TimelineAction):boolean {
        void commitTimeline(action,null).catch(error=>{
            const text=error instanceof Error?error.message:String(error);
            for(const fn of [...failures]) {try{fn(text);}catch(e){fail(e);}}
        });return true;
    }
    // The edits a host may call directly, as the native edit they are (one undo step each). The timeline itself sends
    // its plans through commitTimeline, which also carries the receipt (selection, region); these answer before the
    // engine does, so they return what was sent, not what it made.
    type Change={id:number;beat?:number;midi?:number;duration?:number;velocity?:number};
    const edits=(list:readonly Change[]|null|undefined)=>(list||[]).filter(Boolean).map(({id,beat,midi,duration,velocity})=>({id,
        ...(beat!=null?{beat}:{}),...(midi!=null?{midi}:{}),...(duration!=null?{duration}:{}),...(velocity!=null?{velocity}:{})}));
    const editNotes=(list:readonly Change[]|null|undefined)=>{const sent=edits(list);if(sent.length)submit({kind:'edit',edits:sent});return sent.length;};
    const deleteNotes=(ids:readonly number[]|null|undefined)=>{const sent=[...(ids||[])];if(sent.length)submit({kind:'delete',ids:sent});return sent.length;};
    const looper: Looper = {
        backend: 'rust', record: () => command('record'), finish: () => command('finish'), play: () => command('play'), stop: () => command('stop'), undo: () => { if (songs?.undoesFirst) void songs.undo().catch(fail); else history('undo'); }, redo: () => history('redo'),
        clear: () => { if (songs) songs.clearAll(() => { desktopEnsure(); return desktopSend({type: 'loop', action: 'clear', track: null, value: null}); }); else command('clear'); },
        capture: () => { }, // Captured once by the real native bus, never again by its UI mirror.
        snapshot: () => structuredClone(view()?.document ?? null), load: unavailable, arm: t => command('arm', t), targets: (midi, audio) => command('targets', midi, audio),
        // The record target and the loop as requested, until the engine answers (● right after selecting a track
        // records that track; a second ↻ flips the requested value, not the stale one).
        get withAudio() { const asked = latest('arm', 'targets'); return asked ? asked.action === 'targets' ? asked.value : null : state().withAudio ?? null; }, mute: (t, on) => command('mute', t, Number(on ?? !looper.muted(t))), solo: (t, on) => command('solo', t, Number(on ?? !looper.soloed(t))), clearTrack: t => command('clearTrack', t),
        async loadAsync(data, options) {
            const captured = await desktopCaptureLoop();
            const receipt = await desktopLoadLoop(data, options?.tempo ?? captured.tempo,
                {revision:captured.revision, settingsRevision:captured.settingsRevision}, options?.signal);
            const start = performance.now();
            while ((view()?.revision ?? -1) < receipt.revision) {
                if (snapshot.error) throw Error(snapshot.error);
                if (performance.now() - start > 15000) throw Error('The arrangement opened, but its view is still updating. Check it before trying again.');
                await desktopStateNow();
                if ((view()?.revision ?? -1) < receipt.revision) await new Promise<void>(resolve => setTimeout(resolve,16));
            }
            return true;
        },
        notes, pass: () => view()?.pass || [], regions: () => view()?.regions || [], takes: t => view()?.takes[t] || [], chooseTake: (group,take)=>submit({kind:'chooseTake',group,take}),
        setInstrument: (track, id) => { desktopEnsure(); void desktopSend({ type: 'trackInstrument', track, id: String(id) }).catch(fail); }, trackInfo: () => state().tracks, setLoop: on => command('loop', undefined, Number(!!on)), quantize: (t, d) => command('quantize', t, Number(d)), setQuantizeStrength: (t, v, g) => command('quantizeStrength', t, v, g), setLength: v => command('length', undefined, v), locate: v => command('locate', undefined, v),
        editNote: (id,change)=>editNotes([{id,...(change||{})}])>0, editNotes, deleteNote: id=>deleteNotes([id])>0, deleteNotes,
        addNote: (track,note={})=>{
            if(note.beat==null||note.midi==null)return null;
            submit({kind:'place',track,at:note.beat,notes:[{beat:0,midi:note.midi,duration:note.duration??1,velocity:note.velocity??.8}],initializeLength:null});
            return null;
        },
        batch: fn => fn(), setCycle: (start,end)=>start!=null&&end!=null?submit({kind:'cycle',start,end}):submit({kind:'cycle',start:0,end:looper.length}),
        regionMove: (layer,{dBeat=0,track}={})=>submit({kind:'regionMove',layer,delta:dBeat,track:track??null}), regionDelete: layer=>submit({kind:'regionDelete',layer}),
        regionDuplicate: layer=>{submit({kind:'regionDuplicate',layer});return null;}, regionSplit: (layer,at)=>submit({kind:'regionSplit',layer,at}),
        regionLoop: (layer,times)=>submit({kind:'regionLoop',layer,times:Number(times)}), regionTrim: (layer,start,end)=>submit({kind:'regionTrim',layer,start,end}),
        deleteTake: (group,take)=>submit({kind:'deleteTake',group,take}),
        get meter() { return state().meter; }, setMeter: signature => { const [over, under] = signature.split('/').map(Number); command('meter', undefined, over * 100 + under); },
        section: (op, to) => submit({kind:'section',op,...(to!=null?{to}:{})}),
        shapeAudio: (layer, change, gesture) => submit({kind:'audioShape',layer,...change,...(gesture!=null?{gesture}:{})}),
        clearMovement: layer => command('clearMovement', undefined, layer),
        // Region copies come back on the edit's receipt (the timeline's copy); there is no synchronous clipboard here.
        regionsCopy: () => null, regionsPaste: (clip,{track,beat}={})=>{if(clip==null||track==null||beat==null)return null;submit({kind:'regionPaste',clip,track,at:beat});return null;},
        get cycle() { return state().cycle; }, muted: t => { const a = asked('mute', t); return a ? !!a.value : !!state().tracks[t]?.muted; }, soloed: t => { const a = asked('solo', t); return a ? !!a.value : !!state().tracks[t]?.soloed; }, quantized: t => view()?.quantize[t] || 0, quantizeStrength: t => view()?.quantizeStrength[t] ?? 1, instrument: t => view()?.instruments[t] || null,
        get canUndo() { return !!songs?.undoesFirst || view()?.canUndo || false; }, get canRedo() { return view()?.canRedo || false; }, get loop() { const asked = latest('loop'); return asked ? !!asked.value : state().loop; }, get position() { return view()?.position || 0; },
        get playhead() { return view() ? playhead.read(performance.now()) : 0; }, get moving() { return playhead.moving; }, get state() { return state().state; }, get tracks() { return snapshot.configuration.tracks; },
        get layerCount() { return state().layers; }, get playable() { return !!state().playable; }, get length() { return state().beats; }, get armed() { const asked = latest('arm', 'targets'); return asked?.track ?? state().armed; }, get countIn() { return state().countIn; }, get beat() { return state().beat; },
        get revision(){return view()?.revision||0;},commitTimeline, pending,
        // The song's own number of tracks (1 up to snapshot.configuration.tracks): the engine's answer, and one more or
        // one fewer (the last). The engine refuses past either end and while recording.
        get tracksInUse() { return state().tracksInUse ?? Math.min(snapshot.configuration.tracks, o.tracks || 2); },
        duplicateTrack: desktopCapabilities.desktopApp ? (t, content) => command(content ? 'duplicateTrack' : 'duplicateTrackEmpty', t) : undefined,
        addTrack: () => command('addTrack'), removeTrack: t => command('removeTrack', t),
        renameTrack: (track, name) => { desktopEnsure(); void desktopSend({type: 'renameTrack', track, name: name ?? null}).catch(fail); },
        get editGate() { return editGate(view()?.state); },
    };
    // A host that cannot edit the timeline yet (the web host: trackEditing) leaves the editor without its edits: the band
    // shows the song and its selection, and no gesture or key plans an edit there (note-timeline.ts `editable`).
    if (!desktopCapabilities.trackEditing) for (const name of ['editNotes', 'batch'] as const) delete (looper as Partial<Looper>)[name];
    let last = '';
    const publish = () => {
        const storage = snapshot.storage;
        if (restorePending && !storage.loading && snapshot.audio?.initialized) {
            restorePending = false;restored(!!view()?.document);
        }
        settle();
        // The tracks' instruments are part of what the band shows (each header's word): a change to one that is not
        // the armed track's moves nothing else in the looper's state, and must still reach the headers.
        // The playhead's own movement is drawn per frame; setting off, stopping or being placed at rest wakes the picture.
        const s = state(), key = JSON.stringify(s) + intents.map(i => i.ticket).join(',') + '|' + (view()?.instruments || []).join(',')
            + '|' + (playhead.moving ? '' : view()?.position ?? '');
        if (key === last)
            return;
        last = key;
        o.followArmedTrack();
        for (const fn of [...subscribers])
            try {fn(s);} catch (error) {fail(error);}
    };
    subscribe(publish);
    songs?.onChange(() => { if (snapshot.audio) publish(); }); // the song-level undo's words in the band's status
    return {
        looper, subscribe(fn) { subscribers.add(fn); fn(state()); return () => { subscribers.delete(fn); }; },
        onFailure(fn) { failures.add(fn); return () => {failures.delete(fn);}; },
        flush: () => desktopSave(), restored: restoration,
    };
}
