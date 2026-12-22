// Original LiveAudio interface backed exclusively by native Rust/CPAL.
import type { LiveAudio, LiveAudioHost } from '../audio/live-audio.js';
import type { AudioEngine, EngineVoice, StripValues } from '../audio/audio-engine.js';
import type { Transport } from '../audio/audio-transport.js';
import { chain, opened, snapshot, canWritePreferences, onPreferencesProjected, subscribe, fail, desktopEnsure, desktopCanPlay, desktopSend, desktopStatus } from './client.js';
import { createEngineValue } from './engine-value.js';
import { expectInstrument } from './pad.js';
import { handGesture } from '../ui/hand.js';
export function createDesktopAudio(host: LiveAudioHost): LiveAudio {
    // The host's instruments are already named by its listing (platform/index.ts, library.ts nameHostInstruments).
    // The desktop app opens with sound on (the native session starts monitoring; src-tauri main.rs starts_with_sound),
    // so nothing says Sound off while the first state arrives. ?mute=1 and the hard-mute paths stay silent.
    let soundKey = '', organKey = '', mixerKey = '', metering = false;
    // The mixer's shape: a strip per track the engine holds (host.tracks: platform.mixerTracks) and Master.
    const shape = host.Engine.mixerShape(host.tracks ?? host.Engine.mixer.tracks);
    // Saving a strip calls applySoundSettings before setMixer. Both paths share
    // the last sent values so a drag only queues the changed field once.
    const sent = new Map<string, StripValues>();
    const releasing: EngineVoice[] = [];
    type Settings = ReturnType<LiveAudioHost['settings']> & { organRegistration?: string };
    // The preferences as the engine takes them (sound, organ, mixer): one key each, so a change is sent
    // once, and a value the engine published (the projection: onPreferencesProjected) is never sent back to it.
    const soundOf = (s: Settings) => ({ type: 'sound' as const, attack: Math.max(.002, s.attackMs / 1000), release: Math.max(.05, s.releaseMs / 1000), brightness: s.brightness / 8500, volume: s.volume, reverb: s.reverb });
    const organOf = (s: Settings) => ({ type: 'organ' as const, registration: s.organRegistration || 'original', chorus: s.organChorus || 'off', rotary: s.rotary || 'slow' });
    const confirm = () => {
        const s = host.settings() as Settings;
        const strips = shape.normalize(s.mixer);
        for (const channel of shape.strips) sent.set(channel, {...strips[channel as keyof typeof strips]});
        soundKey = JSON.stringify(soundOf(s)); organKey = JSON.stringify(organOf(s)); mixerKey = JSON.stringify(s.mixer);
    };
    onPreferencesProjected(confirm);
    // Before the engine's preferences are in, nothing is sent: the projection keeps any change the player made
    // meanwhile and sends it then (instruments.ts project), so no edit is dropped.
    function sound(): void {
        if (!canWritePreferences()) return;
        const s = host.settings() as Settings;
        const value = soundOf(s);
        const key = JSON.stringify(value);
        if (key !== soundKey) {
            soundKey = key;
            const gesture = handGesture();
            void desktopSend({...value, ...(gesture == null ? {} : {gesture})}).catch(fail);
        }
        const organ = organOf(s), okey = JSON.stringify(organ);
        if (okey !== organKey) {
            organKey = okey;
            void desktopSend(organ).catch(fail);
        }
        // The count-in is the click's (desktop/click.ts), sent only when the player changes it.
        const mix = JSON.stringify(s.mixer);
        if (mix !== mixerKey) {
            mixerKey = mix;
            const values = shape.normalize(s.mixer);
            for (const channel of shape.strips)
                sendMixer(channel, values[channel as keyof typeof values]);
        }
    }
    function sendMixer(channel: string, values: unknown): void {
        const strip = snapshot.configuration.mixerStrips.indexOf(channel);
        if (strip < 0) return;
        const before = sent.get(channel);
        const next = {...before, ...values as StripValues};
        const changes = Object.entries(next).filter(([key, value]) => before?.[key as keyof StripValues] !== value);
        if (!changes.length) return;
        sent.set(channel, next);
        const gesture = handGesture();
        for (const [key, value] of changes) {
            void desktopSend({ type: 'mixer', strip, key, value, ...(gesture == null ? {} : {gesture}) }).catch(error => {
                if (sent.get(channel) === next) sent.delete(channel);
                fail(error);
            });
        }
    }
    // Monitoring (the Sound toggle) is the engine's: a press is a request that shows at once and stands until the
    // engine publishes it, so a snapshot sent before the press landed never flicks the toggle back.
    const monitor = createEngineValue<boolean>({read: s => s.audio ? s.monitor : undefined, send: enabled => { desktopEnsure(); return desktopSend({ type: 'monitor', enabled }); }});
    const isMuted = () => !(monitor.value() ?? !host.hardMute) || host.hardMute || snapshot.hardMuted;
    function ensure(): void { desktopEnsure(); }
    let midiOut = snapshot.midiOutEnabled, linkAudio = snapshot.linkAudioEnabled;
    const midiOnly = () => midiOut && isMuted() && !linkAudio;
    function refreshSoundControl(): void {
        const button = document.getElementById('sound-toggle');
        if (!button)
            return;
        const muted = isMuted();
        const mode = !midiOut ? '' : !muted ? 'NOTE + MIDI' : linkAudio ? 'MIDI + Mix' : 'MIDI Only';
        if (mode) button.dataset.monitorMode = mode;
        else delete button.dataset.monitorMode;
        button.setAttribute('aria-label', mode ? mode + ' · NOTE sound' : 'Sound');
        button.setAttribute('aria-pressed', String(desktopCanPlay() && !muted));
        const action = muted ? 'Turn on NOTE sound' : 'Mute NOTE sound';
        button.title = mode ? action + ' · MIDI stays on' : muted ? 'Sound off · Enable sound' : 'Sound on · Mute sound';
        if (linkAudio) button.title += ' · Link Audio keeps sharing the mix';
        button.setAttribute('aria-description', button.title);
    }
    // The one render of the engine's monitoring: session.muted, the Sound toggle and the controls.
    let shownMuted: boolean | undefined;
    function showMuted(): void {
        const muted = isMuted();
        // (The first render runs while the page is still being built: the controls refresh once it is.)
        if (muted !== shownMuted) { const first = shownMuted === undefined; shownMuted = muted; host.store.setSession({ muted }); if (!first) host.refreshControls(); }
        refreshSoundControl();
    }
    function setMuted(value: boolean): void {
        monitor.request(!(value || host.hardMute || snapshot.hardMuted));
        showMuted();
    }
    const unsupported = (): never => { const text = 'This media workflow is not connected to the native engine yet.'; desktopStatus(text); throw Error(text); };
    const engine: AudioEngine = {
        ensure: () => { const first = !opened; ensure(); return first; }, voice: unsupported,
        setReverb: sound, setVolume: sound, setMuted: value => setMuted(!!value), setRotary: sound,
        setOrganChorus: sound, applySoundSettings: sound,
        selectInstrument(id) {
            ensure();
            soundKey = '';
            // The pad and knobs are the chosen instrument's from now on, not once the engine has published it (pad.ts).
            expectInstrument(String(id));
            void desktopSend({ type: 'instrument', id: String(id) }).then(sound).catch(fail);
            // The catalog record is the same original UI metadata; it builds no audio.
            return catalogResolve(id);
        },
        async prepare() { await chain; return !snapshot.error; }, busFor: () => null,
        setMixer(channel, values) {
            // A strip's own control: the sent key keeps in step, so sound() never sends the whole mixer again.
            if (!canWritePreferences()) return;
            mixerKey = JSON.stringify(host.settings().mixer);
            sendMixer(channel, values);
        },
        meter(channel) { if (!metering) {
            metering = true;
            void desktopSend({ type: 'metering', enabled: true }).catch(fail);
        } const strip = snapshot.configuration.mixerStrips.indexOf(channel); const m = snapshot.audio?.meters?.[strip]; return { peak: m?.peak ?? -Infinity, rms: m?.rms ?? -Infinity }; }, mixer: shape, trackReleasing: () => { }, releasing,
        get hardMuted() { return host.hardMute || snapshot.hardMuted; }, get LEAD() { return host.Transport.timing.LEAD; }, ctx: null, get muted() { return isMuted(); }, suite: null, nodes: null, output: null, taps: null,
    };
    const transport: Transport = { backend: 'rust', noteOn: unsupported, noteOff: unsupported, cancel: () => { }, schedule: unsupported,
        canceller: () => () => { }, grid: () => null, tempo: () => host.tempo?.() ?? host.settings().bpm, timing: host.Transport.timing, size: 0 };
    let silenced = false;
    subscribe(s => {
        // The port can close even when Settings is closed. Follow the engine without polling or changing the monitor.
        if (midiOut !== s.midiOutEnabled || linkAudio !== s.linkAudioEnabled) {
            midiOut = s.midiOutEnabled;
            linkAudio = s.linkAudioEnabled;
            refreshSoundControl();
        }
        // ?mute=1 keeps the page silent even though the native session opened with sound on.
        if (host.hardMute && s.monitor && !silenced) { silenced = true; monitor.request(false); }
    });
    monitor.onChange(showMuted);
    showMuted();
    ensure();
    return { engine, transport, ctx: null, get muted() { return isMuted(); }, get midiOnly() { return midiOnly(); }, preMaster: undefined, recordingInput: undefined, externalBus: undefined,
        ensure, setMuted, refreshSoundControl, status: desktopStatus, outputLevel: () => Math.min(1, (snapshot.audio?.rms || 0) * 5),
        visualLevel: () => 4 * (snapshot.audio?.rms || 0) + .48 * (snapshot.audio?.peak || 0),
        voice: unsupported,
        loopNoteOn: unsupported, loopNoteOff: unsupported,
        // The note editor's audition: the engine plays it on the track's own instrument and refuses it in a pass
        // (rust/native-audio control/audition_host.rs). A busy moment skips a start; an end is a release (client.ts).
        auditionOn: (track, midi, velocity) => { ensure(); void desktopSend({ type: 'auditionOn', track, midi, velocity }).catch(() => { }); },
        auditionOff: () => { void desktopSend({ type: 'auditionOff' }).catch(fail); },
        async preparePlaying() { ensure(); await chain; } };
}
import { NoteInstruments } from '../audio/audio-instruments.js';
const catalogResolve = NoteInstruments.resolve;
