// Native Rust owns selection, per-track targets and sound history. This adapter
// projects the acknowledged selection into the unchanged controls/settings UI.
import type { InstrumentSelection, InstrumentsHost } from '../audio/instruments.js';
import { snapshot, subscribe, desktopSend, desktopEnsure, fail, projectPreferences, preferencesReady } from './client.js';
import { desktopLibrary, nameHostInstruments } from './library.js';
import { desktopCapabilities } from './capabilities.js';
export function createDesktopInstruments(host: InstrumentsHost): InstrumentSelection {
    let selected = '', preferencesKey = '', request = 0;
    let previousSound = '';
    const view = () => snapshot.audio;
    const current = () => view()?.instrument || host.settings().instrument;
    const trackInstrument = (track: number) => view()?.loop?.instruments[track] || current();
    // Library instruments (desktop): chosen by id like built-ins, named by the library.
    const library = desktopCapabilities.instrumentLibrary ? desktopLibrary() : null;
    const builtin = (id: string) => host.Instruments.list.some(record => record.id === id);
    const nameOf = (id: string) => library && !builtin(id) ? library.name(id) : host.Instruments.resolve(id).name;
    // The stock suite and library instruments resolve to their own names everywhere the page names an instrument (the
    // readout, the Sound panel), not to the website catalog's fallback. Before the library first lists, an id is its
    // own name, as nameOf words it.
    nameHostInstruments(host.Instruments);
    // The settings as the page opened with them: a preference that differs from these when the engine's first arrive
    // was changed by the player while the session loaded. The first projection keeps it and sends it (an edit
    // before the first projection is never dropped).
    const opened = JSON.parse(JSON.stringify(host.settings())) as Record<string, unknown>;
    const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
    const nested = (key: string) => key === 'mixer' || key === 'instrumentSounds';
    function project(): void {
        const audio = view();
        if (!audio?.initialized) return;
        const values = audio.preferences, key = JSON.stringify(values);
        if (selected === audio.instrument && preferencesKey === key) return;
        const settings = host.settings();
        const {mixer, ...sound} = values;
        const soundKey = JSON.stringify(sound);
        // A local mixer move already committed these values and refreshed
        // its strip. Its acknowledgement must not save again or redraw the
        // instrument panel. A different mix (including a song open) still
        // follows the ordinary projection below.
        if (preferencesReady() && selected === audio.instrument && previousSound === soundKey
            && mixer && typeof mixer === 'object' && settings.mixer && typeof settings.mixer === 'object') {
            const local = settings.mixer as Record<string, unknown>;
            if (Object.entries(mixer).every(([channel, strip]) => {
                const current = local[channel];
                return current && typeof current === 'object' && strip && typeof strip === 'object'
                    && Object.entries(strip).every(([k, v]) => (current as Record<string, unknown>)[k] === v);
            })) {
                preferencesKey = key;
                return;
            }
        }
        selected = audio.instrument; preferencesKey = key; previousSound = soundKey;
        const strips = JSON.stringify(settings.mixer);
        // The player's changes since the page opened (first projection only), at the depth the projection writes.
        const edits: [string, string | null, unknown][] = [];
        if (!preferencesReady()) for (const name of Object.keys(values)) {
            if (name === 'instrument' || name === 'schemaVersion') continue;
            const now = settings[name], was = opened[name];
            if (nested(name) && now && typeof now === 'object') {
                for (const [item, value] of Object.entries(now as Record<string, unknown>))
                    if (!same(value, (was as Record<string, unknown> | undefined)?.[item])) edits.push([name, item, structuredClone(value)]);
            } else if (now !== undefined && !same(now, was)) edits.push([name, null, structuredClone(now)]);
        }
        projectPreferences(() => {
            for (const [key, value] of Object.entries(values)) {
                if (nested(key) && value && typeof value === 'object') {
                    const target = (settings[key] ||= {}) as Record<string, unknown>;
                    for (const [name, item] of Object.entries(value)) {
                        target[name] = item && typeof item === 'object' ? {...(target[name] as object), ...item} : item;
                    }
                } else settings[key] = value;
            }
            // The acknowledged selection: the preferences name a built-in, while a library instrument's id is only the
            // selection's (the Sound panel marks and describes it from here).
            settings.instrument = selected;
            host.sound(nameOf(selected));
        }, () => {
            for (const [name, item, value] of edits) {
                if (item === null) settings[name] = value;
                else ((settings[name] ||= {}) as Record<string, unknown>)[item] = value;
            }
        });
        // Writes are open now: the save sends what the player changed (and nothing the engine just published).
        host.save();host.refreshControls();
        if (JSON.stringify(settings.mixer) !== strips) host.publishMixer?.();
    }
    async function choose(track: number | null, id: string): Promise<boolean> {
        const own = !builtin(id);
        if (own && !library?.playable(id))
            return false;
        if (track !== null && (!Number.isInteger(track) || track < 0 || track >= snapshot.configuration.tracks))
            return false;
        const token = ++request;
        host.ensureAudio();
        host.status('Loading ' + nameOf(id) + '…');
        try {
            await desktopSend(track === null ? { type: 'instrument', id } : { type: 'trackInstrument', track, id });
            const start = performance.now();
            for (;;) {
                if (token !== request)
                    return false;
                if (snapshot.error)
                    throw Error(snapshot.error);
                const audio = view(), applied = track === null ? audio?.instrument === id : audio?.loop?.instruments[track] === id;
                if (applied && !audio?.piano.preparing && !audio?.piano.queued) {
                    if (!own && host.Instruments.resolve(id).samples && audio?.piano.error)
                        throw Error(audio.piano.error);
                    break;
                }
                if (performance.now() - start > 12000)
                    throw Error('The instrument did not become ready. Select it again to retry.');
                await new Promise<void>(resolve => setTimeout(resolve, 20));
            }
            project();
            host.status('');
            return true;
        }
        catch (error) {
            if (token === request)
                host.status(String(error));
            fail(error);
            return false;
        }
    }
    subscribe(project);
    return {
        backend: 'rust', select: id => choose(null, id), setTrackInstrument: (track, id) => choose(track, id),
        trackInstrument, armedInstrument: () => view()?.loop?.instruments[view()?.loop?.state.armed || 0] || null,
        keepTrackInstruments: () => { }, // The native selection controller performs this operation once.
        instrumentFor(owner) { const parsed = host.Transport.parse(owner); return parsed.kind === 'loop' && parsed.track !== null ? trackInstrument(parsed.track) : current(); },
        instrumentsInUse: () => [...new Set([current(), ...(view()?.loop?.instruments || []).filter((id): id is string => !!id)])],
        usesPianoSamples: () => builtin(current()) && host.Instruments.resolve(current()).samples,
        followArmedTrack: project,
    };
}
