// The Settings panel's native questions (src-tauri/src/settings.rs: desktop_settings): the audio outputs and the
// current output's readings, Ableton Link for this session, the two folders NOTE keeps (shown in Finder by id),
// whether the MCP server ships beside the app and how to register it, the assistants it is connected to (Settings →
// Assistant: connect, disconnect, last used and the skill it ran; src-tauri/src/assistant.rs), and the app's version (and
// whether it is a release build). Any window may ask
// (Settings pops out like any panel).
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/** The folders Settings can show in Finder: the instrument library's and the songs'; and `export`, the file the last
    song export wrote, selected in its folder (the Export screen's Show in Finder). */
export type SettingsFolder = 'instruments' | 'songs' | 'export';

export type SettingsRequest =
  | {action: 'outputs'}
  | {action: 'linkStatus'}
  | {action: 'setMidiOut' | 'setLinkAudio'; enabled: boolean}
  | {action: 'setLink'; enabled: boolean; syncStartStop: boolean}
  | {action: 'reveal'; folder: SettingsFolder}
  | {action: 'paths'}
  | {action: 'mcp'}
  | {action: 'about'}
  | {action: 'exports'}
  | {action: 'assistant'}
  | {action: 'connect'; assistant: AssistantId}
  | {action: 'disconnect'; assistant: AssistantId};

/** One audio output, as the system lists it. */
export interface SettingsOutputDevice {
  /** Stable identity: what `selectOutput` takes. */
  readonly id: string;
  readonly name: string;
  /** The system's default output now. */
  readonly systemDefault: boolean;
}
/** The output that is open now. */
export interface SettingsOutputReading {
  readonly name: string;
  /** Hz. */
  readonly sampleRate: number;
  /** The callback size in use, in frames (what the device hands NOTE, whatever Settings → Audio → Buffer asked for);
      null before the first callback of a device at its own default. */
  readonly bufferFrames: number | null;
}
export interface SettingsOutputs {
  /** The outputs the system lists now (at most 128). */
  readonly devices: readonly SettingsOutputDevice[];
  /** The chosen device's id; null: NOTE follows the system default. */
  readonly selected: string | null;
  /** The open output's readings; null while no output is open. */
  readonly current: SettingsOutputReading | null;
}
/** The session owns Link. Reading this state does not enable network discovery. */
export interface LinkStatus {
  readonly enabled: boolean;
  readonly syncStartStop: boolean;
  readonly midiOut: {
    readonly enabled: boolean;
    readonly port: string;
    readonly notes: number;
    readonly messages: number;
    readonly held: number;
    readonly error: string | null;
  };
  readonly audioEnabled: boolean;
  readonly audioSending: boolean;
  readonly audioFrames: number;
  readonly audioDropped: number;
  readonly peers: number;
  readonly tempo: number;
  /** Playback is queued for the next bar. */
  readonly waiting: boolean;
}
/** Display paths (the home folder shown as `~`). For reading only: reveal takes a folder id. */
export interface SettingsPaths {
  readonly instruments: string;
  readonly songs: string;
}
export interface SettingsMcp {
  /** `note-mcp` is beside the running app (a standard desktop bundle). */
  readonly installed: boolean;
  /** Its path; null when it is not there. */
  readonly path: string | null;
  /** What to paste into a terminal to register it with Claude Code (for every folder); null when it is not there. */
  readonly command: string | null;
}
/** What this copy of NOTE exports beyond what is built in. */
export interface SettingsExports {
  /** The MP3 add-on is there (Settings → Export offers MP3 only then). */
  readonly mp3: boolean;
}
/** An assistant NOTE connects for you: Codex (its shared TOML config), Claude Code (its own `claude mcp add --scope user`), the Claude app (its settings
    file). Any other assistant takes the snippet. */
export type AssistantId = 'codex' | 'claudeCode' | 'claudeApp';
/** Where an assistant stands, read from its own settings file: no `note` entry; one naming this copy's server; one
    naming another path (an older or moved copy: Update); the Claude app not installed; a settings file NOTE cannot read
    (left alone). */
export type AssistantLink = 'none' | 'connected' | 'older' | 'missing' | 'unreadable' | 'occupied';
export interface SettingsAssistant {
  /** The server's path in this copy; null when this copy has none. */
  readonly server: string | null;
  /** The last assistant that started the server (note-mcp records each one): its name as people say it, and when (ms
      since 1970), with the latest skill an assistant ran (its title, and when; null before the first); null when none
      has used NOTE yet. */
  readonly lastUsed: {readonly client: string; readonly at: number; readonly skill?: string | null; readonly skillAt?: number | null} | null;
  readonly codex: {readonly state: AssistantLink};
  readonly claudeCode: {
    readonly state: AssistantLink;
    /** `claude` was found, so Connect runs it; otherwise the page offers the line to paste. */
    readonly found: boolean;
    /** The line that connects it by hand (`claude mcp add --scope user note -- <server>`); null without a server. */
    readonly add: string | null;
    /** The line that disconnects it by hand. */
    readonly remove: string;
  };
  readonly claudeApp: {readonly state: AssistantLink};
  /** The standard MCP snippet for any other assistant; null without a server. */
  readonly snippet: string | null;
}
export interface SettingsAbout {
  readonly name: string;
  readonly version: string;
  /** A release build (NOTE.app's release file names this version: src-tauri/src/settings.rs release_build). Only then
      does NOTE check for updates (src/ui/update-notice.ts); development, QA and test builds say false. */
  readonly release?: boolean;
}

export interface DesktopSettings {
  outputs(): Promise<SettingsOutputs>;
  linkStatus(): Promise<LinkStatus>;
  setMidiOut(enabled: boolean): Promise<LinkStatus>;
  setLinkAudio(enabled: boolean): Promise<LinkStatus>;
  setLink(enabled: boolean, syncStartStop: boolean): Promise<LinkStatus>;
  /** Shows the folder in Finder (made first if it is missing). */
  reveal(folder: SettingsFolder): Promise<void>;
  paths(): Promise<SettingsPaths>;
  mcp(): Promise<SettingsMcp>;
  about(): Promise<SettingsAbout>;
  exports(): Promise<SettingsExports>;
  assistant(): Promise<SettingsAssistant>;
  /** Connects (or points at this copy) an assistant; the new state. Fails with a plain sentence, the file untouched. */
  connect(assistant: AssistantId): Promise<SettingsAssistant>;
  disconnect(assistant: AssistantId): Promise<SettingsAssistant>;
}

export function desktopSettings(invoke: Invoke): DesktopSettings {
  const send = <T>(request: SettingsRequest): Promise<T> => invoke<T>('desktop_settings', {version: DESKTOP_BRIDGE_VERSION, request});
  return {
    outputs: () => send<SettingsOutputs>({action: 'outputs'}),
    linkStatus: () => send<LinkStatus>({action: 'linkStatus'}),
    setMidiOut: enabled => send<LinkStatus>({action: 'setMidiOut', enabled}),
    setLinkAudio: enabled => send<LinkStatus>({action: 'setLinkAudio', enabled}),
    setLink: (enabled, syncStartStop) => send<LinkStatus>({action: 'setLink', enabled, syncStartStop}),
    reveal: (folder: SettingsFolder) => send<null>({action: 'reveal', folder}).then(() => {}),
    paths: () => send<SettingsPaths>({action: 'paths'}),
    mcp: () => send<SettingsMcp>({action: 'mcp'}),
    about: () => send<SettingsAbout>({action: 'about'}),
    exports: () => send<SettingsExports>({action: 'exports'}),
    assistant: () => send<SettingsAssistant>({action: 'assistant'}),
    connect: (assistant: AssistantId) => send<SettingsAssistant>({action: 'connect', assistant}),
    disconnect: (assistant: AssistantId) => send<SettingsAssistant>({action: 'disconnect', assistant}),
  };
}

/** The app's (null on the website: no native settings there). */
export function settingsBridge(): DesktopSettings | null {
  const invoke = (globalThis as {__TAURI__?: {core?: {invoke?: Invoke}}}).__TAURI__?.core?.invoke;
  return invoke ? desktopSettings(invoke) : null;
}
