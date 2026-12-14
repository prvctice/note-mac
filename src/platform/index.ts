// One composition decision. main.ts builds the same original UI for both hosts.
import {createLiveAudio} from '../audio/live-audio.js';
import {createNoteBus} from '../core/note-bus.js';
import {createClick} from '../audio/click.js';
import {createLooperHost} from '../record/looper-host.js';
import {createInstrumentSelection} from '../audio/instruments.js';
import type {LiveAudio} from '../audio/live-audio.js';
import type {AudioEngine} from '../audio/audio-engine.js';
import {createMidiInput} from '../input/midi.js';
import type {MidiHost,MidiInput} from '../input/midi.js';
import type {PitchSettings} from '../core/note-normalizer.js';
import {createDesktopMidi,publishDesktopMidiPitch} from '../desktop/midi.js';
import {createDeviceSetup} from '../input/device-setup.js';
import {createDesktopDevices} from '../desktop/devices.js';
import {createSetups} from '../record/setup.js';
import {createDesktopSetups} from '../desktop/setups.js';
import {desktop, desktopCanPlay, desktopSend, createDesktopAudio, createDesktopBus, createDesktopClick, createDesktopLooperHost, createDesktopInstruments} from '../desktop/bridge.js';
import {fail} from '../desktop/client.js';
import {createDesktopAudioTracks} from '../desktop/audio-tracks.js';
import {ENGINE_TRACKS, TRACK_COUNT} from '../core/tracks.js';
import {desktopCapabilities, desktopPro} from '../desktop/capabilities.js';
import type {AudioTracks} from '../ui/audio-track-ui.js';
import type {SoundFields} from '../ui/sound-fields.js';
import {createDesktopSoundFields} from '../desktop/sound.js';
import {desktopLibrary, nameHostInstruments} from '../desktop/library.js';
import {NoteInstruments} from '../audio/audio-instruments.js';
import type {InstrumentLibrary} from '../desktop/library.js';
import type {SoundPadModel, SoundSquareModel} from '../ui/sound-controls.js';
import {createDesktopSoundSquare} from '../desktop/square.js';
import {createDesktopSoundPad} from '../desktop/pad.js';
import {desktopInstrumentCapture} from '../desktop/make.js';
import type {InstrumentCaptureFeed} from '../desktop/make.js';
import {desktopSongs} from '../desktop/songs.js';
import {connectSongExport} from '../desktop/export.js';
import type {Songs} from '../desktop/songs.js';
interface Platform {
    audio: typeof createLiveAudio; bus: typeof createNoteBus; click: typeof createClick;
    looperHost: typeof createLooperHost; instruments: typeof createInstrumentSelection;
    midi(host:MidiHost&{settings():PitchSettings}):MidiInput;
    devices:typeof createDeviceSetup;
    setups:typeof createSetups;
    recordTracks: boolean;
    /** The tracks the mixer (its strips and their settings) holds: every track a song may use (the desktop engine's four,
        src/core/tracks.ts ENGINE_TRACKS; the website's two, TRACK_COUNT). */
    mixerTracks: number;
    /** Audio tracks (record an input on a track): the desktop app's; the website has none (null). */
    audioTracks(): AudioTracks | null;
    /** Sound fields' page (attitude, environment and their knobs): the desktop app's with the hidden pro flag only
        (desktopPro); otherwise, and on the website, none (null). The engine keeps the fields either way. */
    soundFields(): SoundFields | null;
    /** Library instruments: the desktop app's; the website has none (null). */
    instrumentLibrary(): InstrumentLibrary | null;
    /** The Sound panel's square (Clean ↔ Worn, Close ↔ Far on the armed track's sound): the desktop app's; the website
        has none (null). */
    soundSquare(): SoundSquareModel | null;
    /** The pad and three knobs of the chosen instrument (desktop); the website has none. */
    soundPad(): SoundPadModel | null;
    /** Recordings dropped on the window becoming instruments: the desktop app's; the website has none (null). */
    instrumentCapture(): InstrumentCaptureFeed | null;
    /** Songs kept on disk, listed in Library: the desktop app's; the website has none (null). */
    songs(): Songs | null;
    initialize(settings: unknown): void;
    settingsChanged(engine: AudioEngine, settings: Parameters<AudioEngine['applySoundSettings']>[0]): void;
    shouldEnableSound(audio: LiveAudio): boolean;
    preservePlaybackOnBlur: boolean;
}
const web: Platform = {
    audio: createLiveAudio, bus: createNoteBus, click: createClick, looperHost: createLooperHost, instruments: createInstrumentSelection,
    midi:createMidiInput,
    devices:createDeviceSetup,
    setups:createSetups,
    recordTracks:false,
    mixerTracks: TRACK_COUNT,
    audioTracks: () => null,
    soundFields: () => null,
    instrumentLibrary: () => null,
    soundSquare: () => null,
    soundPad: () => null,
    instrumentCapture: () => null,
    songs: () => null,
    initialize() {}, settingsChanged() {},
    shouldEnableSound: audio => !audio.ctx || audio.ctx.state !== 'running' || audio.muted,
    preservePlaybackOnBlur: false,
};
const native: Platform = {
    audio: createDesktopAudio, bus: createDesktopBus, click: createDesktopClick, looperHost: createDesktopLooperHost, instruments: createDesktopInstruments,
    midi:createDesktopMidi,
    devices:createDesktopDevices,
    setups:createDesktopSetups,
    recordTracks:true,
    mixerTracks: ENGINE_TRACKS,
    audioTracks: () => desktopCapabilities.audioTracks ? createDesktopAudioTracks() : null,
    soundFields: () => desktopCapabilities.soundFields && desktopPro ? createDesktopSoundFields() : null,
    instrumentLibrary: () => desktopCapabilities.instrumentLibrary ? desktopLibrary() : null,
    soundSquare: () => desktopCapabilities.soundFields ? createDesktopSoundSquare() : null,
    soundPad: () => desktopCapabilities.instrumentLibrary ? createDesktopSoundPad() : null,
    instrumentCapture: () => desktopCapabilities.instrumentLibrary ? desktopInstrumentCapture() : null,
    songs: () => { if (!desktopCapabilities.songs) return null; connectSongExport(); return desktopSongs(); },
    initialize: settings => {void desktopSend({type:'initialize',settings}).catch(fail);},
    settingsChanged: (engine, settings) => {engine.applySoundSettings(settings);publishDesktopMidiPitch();},
    shouldEnableSound: audio => !desktopCanPlay() || audio.muted,
    preservePlaybackOnBlur: true,
};
export const platform: Platform = desktop ? native : web;
// A desktop or web host's own instruments (the stock suite, the library) are named by its listing in the page's catalog
// from here on: before main.ts loads the saved settings (their minimums resolve the saved instrument, the stock Piano's
// id once the host has chosen it) and before any adapter or panel is built. Installed later (by the engine's audio, as
// it was), that first resolve found an unknown id and logged the catalog's "playing Rhodes instead". The catalog is
// installed (rust-app.ts) before this module is evaluated.
if (desktop) nameHostInstruments(NoteInstruments);
