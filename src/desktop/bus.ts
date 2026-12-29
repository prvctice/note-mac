// Read-only scene mirrors of the real native bus. Inputs send intents only.
import type { NoteBus, NoteBusOptions, NoteDestination, HeldNote, PulseNote, NoteOn, RawNoteOn, NoteSource, Voice, DragEvent } from '../core/note-bus.js';
import { createDrumPulses, DRUM_OWNER } from '../core/drum-pulses.js';
import { provideFilmPresentation } from '../core/film.js';
import { snapshot, hostCapabilities, subscribeEvents as subscribe, fail, desktopEnsure, desktopSend, desktopStatus, desktopCanPlay, noteReceipts } from './client.js';
type DesktopEvent = typeof snapshot.events[number];
export function createDesktopBus(options: NoteBusOptions): NoteBus {
    const held = new Map<number, HeldNote>(), pulses = new Map<number, PulseNote>(), voices = new Map<string, Voice>();
    const destinations: NoteDestination[] = [], normalized = new WeakSet<object>(), pending = new Map<number, {
        note: NoteOn;
        start: number;
        voice: Voice;
    }[]>();
    const proxies = new WeakMap<Voice, {
        id?: number;
        at?: number;
        drag?: DragEvent;
        released: boolean;
    }>();
    // Pitches this window sent down and has not let go: what it must release when its key-ups may no longer reach it.
    const own = new Set<number>();
    const lightSources = new Map<number, NoteSource>();
    const nativeInputs = new Map<number, NoteOn>();
    const sourceFor = (owner: string): NoteSource => owner === 'player' ? 'facade' : owner === 'demo' ? 'demo' : 'loop';
    // A legato instrument can use a single native voice for several keys.
    // The presentation still owes each pitch and owner its own release.
    const voiceKey = (e: {voice: number; midi: number; owner: string}): string => `${e.voice}/${e.midi}/${e.owner}`;
    let resyncVoices: Map<string, Voice> | undefined;
    // Drum hits light the scenes as pulses, throttled, never as notes (core/drum-pulses.ts).
    const drumPulses = createDrumPulses({ now: () => performance.now(),
        pulseOn: (pulse, event) => { pulses.set(event.id, pulse); notify('pulseOn', [pulse, event]); },
        pulseCut: id => { pulses.delete(id); notify('pulseCut', [id], true); },
        pulseOff: id => { pulses.delete(id); notify('pulseOff', [id], true); } });
    const drumLights = new Set<number>();
    function notify(hook: Exclude<keyof NoteDestination, 'name'>, args: unknown[], reverse = false): void {
        const list = [...destinations];
        for (const destination of reverse ? list.reverse() : list) {
            const callback = destination[hook];
            if (typeof callback !== 'function')
                continue;
            try {
                Reflect.apply(callback, destination, args);
            }
            catch (error) {
                fail(`Scene listener ${destination.name}.${hook}: ${String(error)}`);
            }
        }
    }
    function clearPresentation(at?: number): void {
        for (const [midi, note] of held) {
            for (const [owner, voice] of note.voices)
                notify('voiceOff', [{ midi, owner, voice, velocity: 0, at }]);
            note.voices.clear();
            notify('lightOff', [note, midi, at], true);
        }
        held.clear();
        voices.clear();
        lightSources.clear();
        nativeInputs.clear();
    }
    function clearPending(): void {
        for (const queue of pending.values())
            for (const item of queue) {
                const state = proxies.get(item.voice);
                if (state) state.released = true;
            }
        pending.clear();
    }
    /** One pending request leaves its pitch's queue (by identity, wherever it stands) and never binds a voice. */
    function withdraw(midi: number, request: { voice: Voice }): void {
        const queue = pending.get(midi), at = queue ? queue.indexOf(request as typeof queue[number]) : -1;
        if (queue && at >= 0) queue.splice(at, 1);
        if (!queue?.length) pending.delete(midi);
        const state = proxies.get(request.voice);
        if (state) state.released = true;
    }
    function normalize(raw: RawNoteOn): NoteOn { const n = options.normalizer.normalize(raw); normalized.add(n); return n; }
    function makeVoice(midi: number, owner: string): Voice {
        const state: {
            id?: number;
            at?: number;
            drag?: DragEvent;
            released: boolean;
        } = { released: false };
        // An input lease, not a speculative voice. Canvas keeps this opaque identity
        // synchronously; it becomes the mirror of a voice only on Rust's receipt.
        const voice: Voice = { get startAt() { return state.at; },
            release: () => {
                if (owner === 'player' && bus.voiceAt(midi) === voice)
                    bus.off({ source: 'facade', midi });
            },
            setPitchBend: semitones => {
                if (owner === 'player' && bus.voiceAt(midi) === voice)
                    void desktopSend({ type: 'bend', semitones }).catch(fail);
            } };
        proxies.set(voice, state);
        return voice;
    }
    function currentVoice(midi: number, owner = 'player'): Voice | undefined {
        const requested = owner === 'player' ? pending.get(midi)?.at(-1)?.voice : undefined;
        const voice = requested || held.get(midi)?.voices.get(owner);
        return voice && !proxies.get(voice)?.released ? voice : undefined;
    }
    function drag(e: DragEvent, notifyListeners = true): void {
        if (notifyListeners)
            notify('drag', [e]);
        const voice = e.voice || currentVoice(e.midi), state = voice && proxies.get(voice);
        if (!voice || !state || state.released || currentVoice(e.midi) !== voice)
            return;
        if (state.id === undefined) {
            state.drag = e;
            return;
        }
        void desktopSend({ type: 'drag', midi: e.midi, x: e.x, y: e.y, bend: e.bend, voice: state.id }).catch(fail);
    }
    const bus: NoteBus = { backend: 'rust', normalizer: options.normalizer, held, pulses, normalize,
        on(raw) {
            const n = normalized.has(raw) ? raw as NoteOn : normalize(raw as RawNoteOn);
            notify('request', [n]);
            if (!options.ready() || !desktopCanPlay())
                return n;
            if (n.source === 'demo' || n.source === 'loop') {
                desktopStatus('Playback must be started by the native transport.');
                return n;
            }
            const queue = pending.get(n.midi) || [];
            const request = { note: n, start: performance.now(), voice: makeVoice(n.midi, 'player') };
            queue.push(request);
            pending.set(n.midi, queue);
            desktopEnsure();
            own.add(n.midi);
            // A request the native side never received gets no voiceOn or
            // voiceRefused: drop it here, or the next voiceOn for this pitch
            // would bind it instead of its own request.
            void desktopSend({ type: 'on', midi: n.midi, velocity: n.velocity, x: n.x ?? null, y: n.y ?? null })
                .catch(error => { withdraw(n.midi, request); fail(error); });
            return n;
        },
        off(n) {
            if (n.source !== 'demo' && n.source !== 'loop') {
                const voice = currentVoice(n.midi);
                if (voice) {
                    const state = proxies.get(voice);
                    if (state)
                        state.released = true;
                }
                own.delete(n.midi);
                void desktopSend({ type: 'off', midi: n.midi }).catch(fail);
            }
        },
        releaseAll(keepPlayback) {
            for (const queue of pending.values())
                for (const item of queue) {
                    const state = proxies.get(item.voice);
                    if (state)
                        state.released = true;
                }
            for (const note of held.values())
                for (const [owner, voice] of note.voices)
                    if (owner === 'player' || !keepPlayback) {
                        const state = proxies.get(voice);
                        if (state)
                            state.released = true;
                    }
            pending.clear();
            own.clear();
            void desktopSend({ type: 'release' }).catch(fail);
            if (!keepPlayback)
                void desktopSend({ type: 'loop', action: 'stop' }).catch(fail);
        },
        voiceAt: currentVoice, heldVoices: () => snapshot.audio?.held || 0,
        drag,
        bend(e) { notify('bend', [e]); void desktopSend({ type: 'bend', semitones: e.semitones }).catch(fail); },
        keyUp(e) { notify('keyUp', [e]); }, pedal(e) { notify('pedal', [e]); },
        control(e) { notify('control', [e]); },
        pulse: () => { desktopStatus('Audio-file reactive input is pending native integration.'); }, clearPulses: () => { },
        subscribe(d) {
            destinations.push(d);
            return () => {
                const at = destinations.indexOf(d);
                if (at >= 0)
                    destinations.splice(at, 1);
            };
        },
    };
    // In the app, focus may move to another NOTE window while the MIDI keyboard and pedal still play (focus.rs releases
    // everything when NOTE is left). Only the computer and pointer notes started here would hang.
    if (!hostCapabilities) bus.releaseOwn = () => { for (const midi of [...own]) bus.off({ source: 'facade', midi }); };
    /** One event of the engine's visual lane, as the scenes hear it (the live lane's, or a film's: presentation). */
    function accept(e: DesktopEvent): void {
        if(e.type==='midi') {
            const event=e.event;
            if(event.type==='press') {
                const input:NoteOn={source:'midi',midi:event.midi,velocity:event.velocity};
                nativeInputs.set(event.midi,input);notify('request',[input]);
            } else if(event.type==='release')notify('release',[{source:'midi',midi:event.midi,owner:'player',player:true,at:e.audioTime}]);
            else if(event.type==='keyUp')notify('keyUp',[{source:'midi',midi:event.midi,at:e.audioTime}]);
            else if(event.type==='pedal')notify('pedal',[{source:'midi',value:event.value,at:e.audioTime}]);
            else if(event.type==='bend')notify('bend',[{source:'midi',semitones:event.semitones,midis:[event.midi],at:e.audioTime}]);
            else if(event.type==='control')notify('control',[{source:'midi',type:event.program?'program':'cc',number:event.number,value:event.value,channel:event.channel,at:e.audioTime}]);
        }
        else if (e.type === 'lightOn' && e.owner === DRUM_OWNER) {
            drumLights.add(e.light);
            drumPulses.on({ light: e.light, midi: e.midi, velocity: e.velocity });
        }
        else if (e.type === 'lightOff' && drumLights.has(e.light)) {
            drumLights.delete(e.light);
            drumPulses.off(e.light);
        }
        else if (e.type === 'reset') {
            drumPulses.clear(); drumLights.clear();
            resyncVoices = new Map(voices);
            clearPresentation(e.audioTime);
            clearPending();
        }
        else if (e.type === 'voiceRefused' && e.owner === 'player') {
            // Match the same ordered source/strike selection as VoiceOn.
            // Refused input has no voice identity and must never bind later.
            const midi = nativeInputs.delete(e.midi);
            const request = !midi ? pending.get(e.midi)?.shift() : undefined;
            const state = request && proxies.get(request.voice);
            if (state) state.released = true;
            if (!pending.get(e.midi)?.length) pending.delete(e.midi);
        }
        else if (e.type === 'voiceOn') {
            const nativeInput=e.owner==='player'?nativeInputs.get(e.midi):undefined;
            if(nativeInput)nativeInputs.delete(e.midi);
            const request = e.owner === 'player' && !nativeInput ? pending.get(e.midi)?.shift() : undefined, input = nativeInput || request?.note;
            lightSources.set(e.midi, input?.source || sourceFor(e.owner));
            if (request) {
                noteReceipts.push(performance.now() - request.start);
                if (noteReceipts.length > 600)
                    noteReceipts.shift();
            }
            if (!pending.get(e.midi)?.length)
                pending.delete(e.midi);
            const key = voiceKey(e);
            const voice = request?.voice || resyncVoices?.get(key) || makeVoice(e.midi, e.owner), state = proxies.get(voice)!;
            state.id = e.voice;
            state.at = e.audioTime;
            resyncVoices?.delete(key);
            voices.set(key, voice);
            const n = held.get(e.midi) || { voices: new Map<string, Voice>(), x: 0, y: 0, vel: e.velocity };
            n.voices.set(e.owner, voice);
            held.set(e.midi, n);
            if (state.drag) {
                const movement = state.drag;
                state.drag = undefined;
                if (currentVoice(e.midi) === voice)
                    drag(movement, false);
            }
            if (input)
                notify('press', [{ ...input, owner: e.owner, player: true }]);
            notify('voiceOn', [{ midi: e.midi, owner: e.owner, voice, velocity: e.velocity, at: e.audioTime }]);
        }
        else if (e.type === 'voiceOff') {
            const key = voiceKey(e);
            const voice = voices.get(key);
            if (!voice)
                return;
            notify('voiceOff', [{ midi: e.midi, owner: e.owner, voice, velocity: 0, at: e.audioTime }]);
            const n = held.get(e.midi);
            if (n?.voices.get(e.owner) === voice)
                n.voices.delete(e.owner);
            voices.delete(key);
        }
        else if (e.type === 'lightOn') {
            const n = held.get(e.midi) || { voices: new Map<string, Voice>(), x: 0, y: 0, vel: e.velocity };
            const p = options.normalizer.position(e.midi);
            n.x = e.positioned ? e.x : p.x;
            n.y = e.positioned ? e.y : p.y;
            n.vel = e.velocity;
            held.set(e.midi, n);
            notify('lightOn', [n, { midi: e.midi, velocity: e.velocity, x: n.x, y: n.y, positioned: e.positioned, owner: e.owner, source: lightSources.get(e.midi) || sourceFor(e.owner), at: e.audioTime }]);
        }
        else if (e.type === 'lightOff') {
            const n = held.get(e.midi);
            if (!n)
                return;
            notify('lightOff', [n, e.midi, e.audioTime], true);
            if (!n.voices.size) {
                held.delete(e.midi);
                lightSources.delete(e.midi);
            }
        }
        else if (e.type === 'move') {
            const n = held.get(e.midi);
            if (n) {
                n.x = e.x;
                n.y = e.y;
            }
            notify('move', [e.midi, e.x, e.y, e.audioTime]);
        }
    }
    // While a film is made the live lane does not reach the scenes; the film's own events do (src/core/film.ts).
    let filming = false;
    const reset = (): void => accept({type: 'reset', dropped: 0, sequence: 0, audioFrame: 0, audioTime: 0, controlSeconds: 0} as DesktopEvent);
    // The bus's presentation for a film: the live lane held, the film's events fed.
    provideFilmPresentation({
        begin() { filming = true; drumPulses.clear(); drumLights.clear(); reset(); },
        feed(events) { for (const e of events) accept(e as unknown as DesktopEvent); },
        end() { drumPulses.clear(); drumLights.clear(); reset(); resyncVoices = undefined; filming = false; },
    });
    subscribe(s => {
        if (!filming) for (const e of s.events) accept(e);
        // A failed device may end through forced native teardown without normal bus
        // edges. Its terminal receipt ends the remaining presentation mirrors too.
        if (s.done || s.error) {
            drumPulses.clear(); drumLights.clear();
            clearPresentation();
            clearPending();
            resyncVoices = undefined;
        }
    });
    return bus;
}
