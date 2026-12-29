// Client read models compose the three generated Rust wire lanes. Domain state
// remains native-owned; these aliases do not define another wire protocol.
import type {TakeGroup} from '../record/note-looper.js';
import type {AudioClock, AudioPressure, Health, Configuration, MusicState, NativeState, OutputState, ClickState, LoopData, TransportState, Event, EventReceipts, MeterReading, SpectrumReading, LoudnessReading, SharedMeterReading, StorageState, AudioState, SoundState, LibraryState, InstrumentCapture, SongsState, DrumState, DrumKit, DrumSamplesState, RackState} from '../platform/protocol.generated.js';
export {DESKTOP_BRIDGE_VERSION, ENGINE_TRACK_COUNT} from '../platform/protocol.generated.js';
export type {Message as DesktopCommand, Event as Edge} from '../platform/protocol.generated.js';
/** The audio's pressure as a host publishes it with health; every field optional (a host publishes what it has).
    strain: the web worklet's audio strain (src/web/relief.js): 'strained' while the picture gives way, 'relieving' once
    voices are shed too, else 'clear'. overruns: output callbacks that missed their
    deadline, and lateNotes: notes rendered after their due frame, both cumulative counts since the engine started: the
    desktop engine publishes them (Health.audioPressure, the generated AudioPressure, with inputOverruns and
    callbackShare beside them). */
export type HostAudioPressure = Partial<AudioPressure> & {strain?: 'clear' | 'strained' | 'relieving'};
export type LoopView = Omit<LoopData, 'takes'> & TransportState & {takes: TakeGroup[][]};
/** inputs: audio-track input levels (one per track) while the input is open; inputHolds their peak holds (dB, null for
    silence); drumsMeter the drums' strip (post-fader) while metering; spectrum the live spectrum of the strip the Mixer's
    display asked for (Message spectrum), while metering. */
export type AudioView = MusicState & AudioClock & {peak: number; rms: number; meters: MeterReading[] | null; inputs: MeterReading[] | null; inputHolds: (number | null)[] | null; drumsMeter?: MeterReading | null; spectrum?: SpectrumReading | null; outputReductionDb?: number | null; rackReductionsDb?: number[][] | null; shared?: SharedMeterReading[] | null; loudness?: LoudnessReading | null; click: ClickState; loop: LoopView | null};
export type DesktopSnapshot = Omit<Health, 'audioPressure'> & {version: typeof import('../platform/protocol.generated.js').DESKTOP_BRIDGE_VERSION;
    configuration: Configuration; storage: StorageState; midi:NativeState; output:OutputState|null; audio: AudioView | null; events: Event[]; receipts: EventReceipts;
    /** 'stale' from a missed state delta until the full state it asks for arrives (ts-ui #13): the loop, transport
        and revision shown meanwhile may be a poll old, so an edit waits for 'ok' before it reads the revision. */
    sync: 'ok' | 'stale';
    /** The web host's audio unlock (src/web/host.js audioUnlockStep), published with health; absent on the desktop. */
    audioUnlock?: 'locked' | 'unlocking' | 'running' | 'interrupted';
    /** The audio's pressure, published with health (src/core/picture-pressure.ts reads it for the picture governor). */
    audioPressure?: HostAudioPressure | null;
    /** Audio tracks (inputs, takes, latency); null until the native engine publishes them (or when it has none). */
    audioTracks: AudioState | null;
    /** Sound fields (each track's attitude and environment, the song's environment); null until published. */
    soundFields: SoundState | null;
    /** The instrument library (desktop); null until the native engine publishes it. */
    library: LibraryState | null;
    /** A recording dropped on the window becoming an instrument (desktop); absent until published. */
    instrumentCapture?: InstrumentCapture;
    /** What the Library's songs are doing (an open under way, an export running); absent until published. */
    songs?: SongsState;
    /** The song's drum machine and its loop revision (null before the engine's looper is up); absent until published.
        Its playhead is the transport's `state.drums`; its hits arrive as `hit` events. */
    drums?: DrumState | null;
    /** The drum kits the engine plays, in the panel's order (stock, then the user's); absent until published. */
    drumKits?: DrumKit[];
    /** The drum sampler: each pad's sound source, imports under way, a notice (null before the engine is up); absent
        until published. */
    drumSamples?: DrumSamplesState | null;
    /** The Mixer strips' racks, the Add menu and the saved chains (docs/mixer-rack/PROTOCOL.md; null before the engine
        is up); absent until published. */
    racks?: RackState | null};
