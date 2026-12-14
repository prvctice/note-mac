// Desktop adapters keep the original controls and status surfaces. Workflows awaiting
// a native service are explicit; they must not fall back to a second audio graph.
import { desktop, desktopStatus, hostCapabilities } from './client.js';
const query = new URLSearchParams(globalThis.location?.search || '');
const appCapabilities = {
    liveNotes: true, pianoAndFelt: true, originalScenes: true,
    basicTracks: true, trackAutosave: true, trackEditing: true,
    midiFileImport: true, microphone: false, midiHardware: true,
    // Native audio tracks (record an input on a track). microphone stays false: the web's own microphone features
    // (sound recording, the sampler, the browser input) remain blocked.
    audioTracks: true,
    // Sound fields: each track's Attitude and Environment and the song's Environment. The engine always has them
    // (chains, the song's environment, persistence, the MCP server); attitudes and environments are how instruments
    // are authored, not player controls. Their page (src/ui/sound-fields.ts) is shown only with the hidden pro flag
    // (desktopPro); the website has none.
    soundFields: true,
    // Library instruments (captured or written by tools into the library folder) in the instrument choice.
    instrumentLibrary: true,
    // Songs kept on disk (src/desktop/songs.ts): Library lists them in place of Setups (no native recall) and
    // Recordings (no media recording here).
    songs: true,
    // Song files (a song saved to and opened from a .notesong of its own: src/desktop/song-files.ts, the format in
    // rust/note-file): File → Open song file… ⌘O and Save song as file… ⇧⌘S, the Song Menu's Save song as file…, the
    // Home plate's Open a song file… key (src/ui/home/home-keys.ts), and files from Finder.
    songFiles: true,
    // The window's title strip drawn by the page (src/ui/home/title-strip.ts: a 32 px drag region, room for the traffic
    // lights, the Home key at its right) in place of the native title bar. The app's main window has its title bar made
    // transparent and its title hidden (src-tauri/tauri.conf.json) and opens the page with ?strip=1; so do the headless
    // tests (tests/lib/fake-desktop.mjs desktopPath). Without it there is no Home key and Home opens from ⇧⌘H.
    titleStrip: query.get('strip') === '1',
    // The desktop's film is a video export (File → Export video…: src/desktop/film.ts, docs/files/VIDEO.md), made offline
    // from the song, not the website's live Film + sound take (its record menu stays blocked below).
    filmRecording: true,
    sampler: false, songAudio: false, library: false, soundRecording: false,
    // What a host may not have (docs/web/WEB-HOST.md): the app has them all; the web host (play-only) none. Each hides
    // its entry points through `hiddenFor` below and the composition (src/app.ts), never through a check of the host.
    // Export MIDI… (⌥⇧⌘E): the open song as a MIDI file. The web host has it (docs/web/WEB-EXPORT.md: a download) while
    // its exportAudio (audio, stems and video) is the app's.
    exportMidi: true,
    recording: true, tracks: true, files: true, exportAudio: true, audioSettings: true, assistant: true, drumKits: true,
    userLibrary: true, popOut: true, home: true,
    // The Mixer (its rail key and panel): the tracks', the drums' and the master's strips and racks.
    mixer: true,
    // Chords (src/ui/chords.ts): the plate at the keys' left end (shown with the keys), Play's Chords page and its key mode.
    // The engine's chord performer (rust/src/chords.rs) plays every note source through them. The web host has not
    // got the performer yet: there they are left out.
    chords: true,
    // The Mixer's effects racks (each strip's chain of units, saved chains). Without them (the website) each rack shows
    // empty and its Add and saved-chain picker open "NOTE on the web" (src/ui/panels/mixer-rack.ts).
    effects: true,
    // The host is the desktop app itself. The web host (play-only) is a taste of it: there the NOTE mark opens "NOTE on
    // the web" (src/ui/web-about.ts: what the app adds, what to expect, a key to get the app) instead of About, and a
    // first visit says that sound starts on the first key or click.
    desktopApp: true,
};
type Capabilities = {[K in keyof typeof appCapabilities]: boolean};
/** What this page's host can do: the app's, with the web host's own in place (src/web/host-hook.js). The host hook's
    `library: false` is its user library (the folder of the person's own instruments): `userLibrary` here. */
export const desktopCapabilities: Readonly<Capabilities> = (() => {
    const caps: Capabilities = {...appCapabilities};
    for (const [key, value] of Object.entries(hostCapabilities ?? {})) {
        const name = key === 'library' ? 'userLibrary' : key;
        if (name in caps && typeof value === 'boolean') (caps as Record<string, boolean>)[name] = value;
    }
    return caps;
})();
/** Each capability's entry points in the page, hidden when the host has not got it (some are made by the page's own
    code after this runs: a style rule covers those too). */
const hiddenFor: [keyof Capabilities, string][] = [
    ['tracks', '#tracks-toggle, #rail-metronome, #display-play, #display-loop'],
    ['recording', '#record-menu, #display-record'],
    ['files', '#library-toggle'],
    ['drumKits', '#drums-toggle'],
    ['mixer', '#mixer-toggle'],
];
/** The hidden pro flag: the app launched with NOTE_PRO=1 (src-tauri/src/main.rs adds pro=1 to the page's address).
    Off by default, with no entry point in the interface. It only shows the sound-fields page. */
export const desktopPro = !!desktop && query.get('pro') === '1';
export function applyDesktopCapabilities(): void {
    if (!desktop)
        return;
    Object.freeze(desktopCapabilities);
    // What this host lacks, for the layout's own rules (the rail closes up around a missing key: instrument-frame.css).
    const lacks = (Object.keys(desktopCapabilities) as (keyof Capabilities)[]).filter(cap => !desktopCapabilities[cap]);
    document.documentElement.dataset.hostLacks = lacks.join(' ');
    const hide = hiddenFor.filter(([cap]) => !desktopCapabilities[cap]).map(([, selector]) => selector);
    if (hide.length) {
        const style = document.createElement('style');
        style.dataset.capabilities = '';
        style.textContent = `${hide.join(', ')} { display: none !important; }`;
        document.head.append(style);
    }
    // The web's own sound and film takes (the record menu's Film + sound and Sound only) do not run here: the desktop
    // records into the tracks (●). The website's own pages (Recordings, Audio & MIDI) are not registered here at all
    // (src/app.ts, panel-registry.ts webOnly), so there is nothing else to hide.
    // About's link to the help page (help.html): a host has the Help panel instead, whose Credits link opens the page.
    document.getElementById('about-help')?.setAttribute('hidden', '');
    const blocked = new Set(['rec-video', 'rec-audio']);
    const held = (id: string) => blocked.has(id);
    function disable(): void {
        for (const id of blocked) {
            const el = document.getElementById(id) as HTMLButtonElement | HTMLInputElement | null;
            if (!el || !held(id))
                continue;
            if (!el.disabled)
                el.disabled = true;
            el.title = 'Not available in this preview';
        }
    }
    disable();
    document.addEventListener('click', event => {
        const control = (event.target as Element)?.closest<HTMLElement>('button,input,select');
        if (!control || !held(control.id))
            return;
        event.preventDefault();
        event.stopImmediatePropagation();
        desktopStatus('This feature is not available in this preview.');
    }, true);
    new MutationObserver(disable).observe(document.body, { subtree: true, attributes: true, attributeFilter: ['disabled'] });
    const status = document.getElementById('record-status');
    if (status)
        status.textContent = 'Sound and film recording are not available in this preview.';
}
