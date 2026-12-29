// Original click controls; timing and click DSP stay in the native owner.
//
// One owner per setting (docs/architecture.md, "State and phases"). The native engine owns the tempo (the song's: the
// transport's one tempo field), the count-in and whether the click is on, and publishes each once. The page keeps no
// copy of its own: settings.bpm, settings.countIn, settings.metronomeVolume and settings.metronomeOn are the saved cache of what the engine
// published (written here, and only here, and saved when the engine changes them), and every surface renders from one
// function per value:
//   - tempo: the Display's readout (and session.readout), the Tempo panel's figure (#bpm-num) and its spinbutton value
//     (#bpm-display aria-valuenow);
//   - count-in: the band's Count-in cap (through countIn.onChange, a request included) and the count-in estimate;
//   - the click: session.metronomeOn, which the Display, the panel's word and both buttons read.
// A change the player makes is a request to the engine (engine-value.ts): it shows at once and stands until the
// engine answers.
import {songMeter} from '../ui/time-signature.js';
import { DEFAULT_METRONOME_VOLUME } from '../audio/click.js';
import type { Click, ClickHost } from '../audio/click.js';
import { snapshot, subscribe, fail, desktopEnsure, desktopSend, canWritePreferences } from './client.js';
import { createEngineValue } from './engine-value.js';
import { handGesture } from '../ui/hand.js';
export function createDesktopClick(host: ClickHost): Click {
    const view = () => snapshot.audio?.click;
    const metronome = { backend: 'rust' as const, start: () => { }, stop: () => { }, quiet: () => { }, at: () => { }, get running() { return view()?.state === 'sounding'; }, free: false, next: 0, get beat() { return view()?.beat || 0; }, pending: 0 };
    const send = (message: Parameters<typeof desktopSend>[0]) => { desktopEnsure(); return desktopSend(message); };
    // The engine takes the player's settings once their saved values are in (the preferences projection): a change
    // made earlier waits for it, and is never dropped.
    const ready = canWritePreferences;
    // Until then the engine's values are its defaults, not the player's: the page shows (and the engine is first given:
    // the initialize message) the saved settings, and nothing is cached over them.
    const known = (s: typeof snapshot) => !!s.audio?.initialized;
    // ===== Tempo: the transport's tempo (the song's), the one tempo on the wire.
    // A request may be sent once the press that made it is over: it goes with the press it was made in (one undo step).
    let pressed: number | undefined;
    const tempo = createEngineValue<number>({read: s => known(s) ? s.audio?.loop?.tempo : undefined,
        send: bpm => send({type: 'tempo', bpm, ...(pressed == null ? {} : {gesture: pressed})}), ready});
    // The one tempo painter: every tempo surface, from one value, whatever changed it (the engine, the panel's drag,
    // tap tempo, typing it, a song's load), as the web path's ShowTempo paints them.
    const paintTempo = (bpm: number) => {
        host.showBpm(bpm);
        const shown = String(Math.round(bpm));
        const figure = host.document.getElementById('bpm-num') as {textContent: string | null} | null;
        if (figure && figure.textContent !== shown) figure.textContent = shown;
        const display = host.document.getElementById('bpm-display') as {getAttribute(n: string): string | null; setAttribute(n: string, v: string): void} | null;
        if (display && display.getAttribute('aria-valuenow') !== shown) display.setAttribute('aria-valuenow', shown);
    };
    // The saved cache follows the engine (never a request the engine has not taken), and is saved when it moves.
    const cache = (apply: (settings: ReturnType<ClickHost['settings']>) => boolean) => { if (apply(host.settings())) host.save(); };
    tempo.onChange(paintTempo);
    // Before the engine's values are in, the saved settings are what the page shows (and what the engine is given).
    const shownTempo = () => tempo.value() ?? host.settings().bpm;
    const showTempo = () => { paintTempo(shownTempo()); };
    const requestTempo = (bpm: number) => { pressed = handGesture(); tempo.request(host.Transport.clampTempo(bpm)); };
    // ===== Count-in: the click's (the engine adds an audio take's floor itself).
    const countIn = createEngineValue<number>({read: s => known(s) ? s.audio?.click.countIn : undefined, send: bars => send({type: 'countIn', bars}), ready});
    const volume = createEngineValue<number>({read: s => known(s) ? s.audio?.click.volume : undefined, send: percent => send({type: 'clickVolume', percent}), ready});
    // ===== The click: on or off (the engine's; a tap toggles it there).
    const paintClick = (enabled: boolean) => {
        host.store.setSession({ metronomeOn: enabled });
        for (const id of ['metro-toggle', 'rail-metronome']) {
            const button = host.document.getElementById(id) as HTMLElement | null;
            button?.classList.toggle('on', enabled);
            button?.setAttribute('aria-pressed', String(enabled));
        }
    };
    let clickShown: boolean | undefined;
    subscribe(s => {
        if (!known(s)) return;
        const loop = s.audio?.loop, c = s.audio?.click;
        // The engine's tempo and click are saved with the settings (the engine publishes; the cache follows).
        if (loop && !tempo.pending) cache(settings => { if (settings.bpm === loop.tempo) return false; settings.bpm = loop.tempo; return true; });
        if (!c) return;
        // The count-in the same way: the engine's value, never a request it has not answered.
        if (!countIn.pending) cache(settings => { if (Number(settings.countIn) === c.countIn) return false; settings.countIn = c.countIn; return true; });
        if (!volume.pending && c.volume !== undefined) cache(settings => {
            if (settings.metronomeVolume === c.volume) return false;
            settings.metronomeVolume = c.volume;
            return true;
        });
        if (c.enabled !== clickShown) {
            clickShown = c.enabled;
            cache(settings => { if (!!settings.metronomeOn === c.enabled) return false; settings.metronomeOn = c.enabled; return true; });
            paintClick(c.enabled);
        }
    });
    const control = (action: string, enabled?: boolean) => { void send({ type: 'click', action, enabled: enabled ?? null }).catch(fail); };
    return { backend: 'rust', metronome, loopClick: () => { }, beat: () => view()?.beat ?? null, state: () => view()?.state || 'off',
        start: () => control('start'), stop: () => control('stop'), sync: () => control('sync'), started: () => { }, showTempo,
        set: on => control('set', on),
        tap() { void send({ type: 'click' }).catch(fail); },
        tapTempo: () => control('tapTempo'), setTempo: requestTempo, requestTempo,
        tempo: shownTempo,
        volume: {value: () => volume.value() ?? host.settings().metronomeVolume ?? DEFAULT_METRONOME_VOLUME, set: percent => volume.request(percent), onChange: fn => volume.onChange(() => fn())},
        countIn: {value: () => countIn.value() ?? (Number(host.settings().countIn) || 0), set: bars => countIn.request(bars), onChange: fn => countIn.onChange(() => fn())},
        loopTiming: () => ({ click: () => { }, countIn: () => countIn.value() ?? (Number(host.settings().countIn) || 0), cancel: () => { }, lookahead: host.Transport.timing.LOOKAHEAD, lead: host.Transport.timing.LEAD, interval: host.Transport.timing.TICK_MS, meter: songMeter.beats }) };
}
