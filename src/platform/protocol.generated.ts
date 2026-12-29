// Generated from Rust. Run node scripts/generate-desktop-protocol.mjs.
export const DESKTOP_BRIDGE_VERSION = 63 as const;
export const ENGINE_TRACK_COUNT = 6 as const;
export const EXPORT_STOPPED = "Stopped. Nothing was saved." as const;
export const EXPORT_RATES = [44100, 48000, 96000] as const;
export const FILM_HEIGHTS = [1080, 720] as const;
export const FILM_RATES = [30, 60] as const;
export const SPECTRUM_CENTRES = [25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0] as const;
export const SONG_FILE_EXTENSION = "notesong" as const;
export const INSTRUMENT_FILE_EXTENSION = "noteinstrument" as const;
export const KIT_FILE_EXTENSION = "notekit" as const;
export const CHAIN_FILE_EXTENSION = "notechain" as const;
export const CHARACTER_FILE_EXTENSION = "notecharacter" as const;
export type NativeConfiguration = { root: number, scale: number, inKey: boolean, channel: number | null, };
export type ChordButton = "maj" | "min" | "sus" | "dim" | "6" | "7" | "M7" | "9" | "down" | "up";
export type ChordPerformance = "chord" | "strum" | "slop" | "arp" | "pattern" | "harp";
export type ChordRate = "1/8" | "1/8T" | "1/16" | "1/16T" | "1/32";
export type BassMode = "off" | "root" | "fifth" | "walking";
export type BassSound = "bass" | "pocketBass";
export type ChordSettings = {
/**
 * The plate is shown (it shows with the keys: the rail's keys key): its
 * keys, the number row and the MIDI keyboard's low octave play it.
 */
shown: boolean,
/**
 * Key mode Chords: every key plays its chord in the key.
 */
keyMode: boolean,
/**
 * The key (Play → Key & tempo): root 0–11 and scale id.
 */
root: number, scale: string, performance: ChordPerformance, rate: ChordRate,
/**
 * 1 or 2 octaves (Strum and Arp add the chord an octave up; Harp
 * sweeps three octaves instead of two).
 */
range: number,
/**
 * Pattern's rhythm, 0–7 ([`PATTERNS`]).
 */
pattern: number,
/**
 * Play style Latch: a tap of a type or extension keeps it on until it
 * is tapped again (or another type is).
 */
latch: boolean,
/**
 * The MIDI keyboard's lowest octave plays the plate.
 */
lowOctave: boolean,
/**
 * The bass under the chords, and the instrument it plays on.
 */
bass: BassMode, bassSound: BassSound, };
export type ChordReadout = {
/**
 * The chord's names, longest first (empty: no chord sounds).
 */
forms: Array<string>,
/**
 * Its notes' names, lowest first.
 */
notes: Array<string>,
/**
 * Its notes.
 */
midis: Array<number>,
/**
 * The plate keys lit (held or latched), by id ("maj" … "9").
 */
plate: Array<string>, voicing: number, };
export type NativeDevice = { id: string, name: string, };
export type NativeInput = { id: string, name: string, handle: number,
/**
 * The channel this keyboard is heard on (`None`: all).
 */
channel: number | null,
/**
 * Plugged in (or back) while MIDI was running: worth saying so. False
 * for what was there when MIDI came on and what the player switched on.
 */
arrived: boolean, };
export type NativeState = { enabled: boolean,
/**
 * Every open input, all of them playing.
 */
inputs: Array<NativeInput>,
/**
 * The input that played last (0: none has).
 */
current: number,
/**
 * The inputs the player turned off.
 */
off: Array<NativeDevice>,
/**
 * Ports that are not keyboards (a DAW or control-surface port, a bus)
 * which the player turned on all the same.
 */
on: Array<NativeDevice>,
/**
 * Inputs that were playing and went away: each comes back by itself.
 */
waiting: Array<NativeDevice>,
/**
 * The paired MiniLab DAW port's id, when it is open for its buttons.
 */
daw: string | null, devices: Array<NativeDevice>, configuration: NativeConfiguration, status: string, held: Array<[number, number]>, pedalled: Array<number>, sustain: boolean, wheel: number,
/**
 * The mod wheel: 0 at rest, 1 at the top.
 */
modulation: number, messages: number, overflows: number, error: string | null, };
export type NativeEvent = { "type": "pad", key: number, pad: number, velocity: number, } | { "type": "dawButton", number: number, pressed: boolean, } | { "type": "press", midi: number, rawVelocity: number, velocity: number, } | { "type": "release", midi: number, } | { "type": "keyUp", midi: number, } | { "type": "pedal", value: number, } | { "type": "pressure", channel: number, key: number | null, value: number, } | { "type": "bend", midi: number, semitones: number, } | { "type": "control", program: boolean, number: number, value: number, channel: number, };
export type Mode = "empty" | "recording" | "playing" | "overdubbing" | "paused";
export type LoopPhase = "empty" | "paused" | "playing" | "countIn" | "waiting" | "recording" | "overdubbing";
export type Cycle = { start: number, end: number, };
export type TrackInfo = { notes: number, layers: number, muted: boolean, soloed: boolean, kind?: TrackKind,
/**
 * The track's own name (desktop); absent: its default ("Track N").
 */
name?: string, };
export type Publication = { state: Mode,
/**
 * What the transport is doing, as one value: read this, never
 * `state` with `waiting` and `count_in` (they are views of it, kept
 * for older readers).
 */
phase: LoopPhase, layers: number, beats: number, beat: number, cycle: Cycle, waiting: boolean, countIn: boolean,
/**
 * While counting in: how many beats the count-in counts (the count-in
 * setting, or an audio take's floor). The engine's one answer; the
 * pages read it rather than working the floor out again.
 */
countBeats?: number, message: string, armed: number,
/**
 * The audio track recording alongside the armed MIDI track (a
 * two-target pass), if any.
 */
withAudio?: number, loop: boolean,
/**
 * Every track the host has (`Config::tracks`), used or not: the ones
 * past `tracks_in_use` are empty.
 */
tracks: Array<TrackInfo>,
/**
 * How many tracks the song uses (1 up to `tracks.len()`): the tracks
 * to show. Published by hosts with `Config::variable_tracks` (the
 * desktop); absent on the website, whose songs use every track (its
 * state is as it was; `Query::TracksInUse` answers there too).
 */
tracksInUse?: number,
/**
 * Each track place's identity (a host whose songs choose their count):
 * when a track is removed from the middle, the later tracks' identities
 * move up with them, so a host keeping settings per place (the mixer's
 * strips, an input's settings) moves them too; an undo moves them back.
 */
trackIds?: number[],
/**
 * Play has something to play: notes, or drums with a beat. The one
 * answer to "can it play" ([`playable`]); Play does nothing without it.
 */
playable: boolean,
/**
 * The song's time signature, when it is not 4/4.
 */
meter?: TimeSignature,
/**
 * The drum machine's playhead (songs with drums): the pattern playing,
 * each voice's step, whether a fill plays and a queued pattern.
 * Published with every state, as often as the beat (each sixteenth
 * while playing).
 */
drums?: DrumView, };
export type TrackKind = "midi" | "audio";
export type SectionOp = "move" | "duplicate" | "insert" | "delete";
export type TimeSignature = "4/4" | "2/4" | "3/4" | "5/4" | "6/4" | "7/4" | "6/8" | "7/8" | "9/8" | "12/8";
export type AudioClip = { id: string, at: number,
/**
 * The tempo the take's beats are counted at, so the part follows the
 * song's tempo. Absent: the take's own, when that is known (what is
 * recorded follows). 0: none, the part keeps its own speed at any
 * tempo. A song that says needs version 9.
 */
tempo?: number,
/**
 * The part's volume in dB ([`GAIN_DB`]; 0: the take as recorded). A
 * song that uses it, or a fade, needs [`EDITING_VERSION`].
 */
gain?: number,
/**
 * The fade in and the fade out, each `[start, end]` in beats from `at`,
 * so they stay with the audio when the part moves and both halves of a
 * split sound as the whole did.
 */
fadeIn?: [number, number], fadeOut?: [number, number], };
export type LoopNote = { id: number, beat: number, duration: number, midi: number, velocity: number, raw?: number, };
export type WheelPoint = { beat: number, bend: number, pad_y?: number, };
export type MoveLane = { to: string, points: Array<[number, number]>, };
export type FieldSound = { character: string, axes: [number, number], parameters?: Record<string, number>, own?: boolean, };
export type TrackControls = { instrument: string, values: Record<string, number>, };
export type TrackSound = { attitude?: FieldSound,
/**
 * The track's own environment; absent: the song's.
 */
environment?: FieldSound,
/**
 * The player controls (the pad and three knobs) of the track's
 * instrument; absent: its resting position.
 */
controls?: TrackControls, };
export type SongSound = { environment?: FieldSound, tracks: Array<TrackSound>, };
export type RackUnit = { type: string, id: string, on?: boolean, options?: Record<string, unknown>, values: Record<string, number>, };
export type Rack = { chain?: string, name?: string, edited?: boolean, units: Array<RackUnit>, };
export type RackStrip = { "kind": "track", "track": number } | { "kind": "drums" } | { "kind": "master" } | { "kind": "shared", "track": number };
export type SharedChannel = {
/**
 * Its own for as long as the song has it; never 0.
 */
id: number, name: string, level?: number, pan?: number, lowCut?: number, mute?: boolean, solo?: boolean,
/**
 * What each strip sends it, 0 to 1, by [`RackStrip::volume_key`]. A
 * strip that sends nothing is not here.
 */
sends?: Record<string, number>, rack?: Rack, };
export type SharedControl = "level" | "pan" | "lowCut";
export type SharedEdit = { "kind": "add" } | { "kind": "remove", id: number, } | { "kind": "rename", id: number, name: string, } | { "kind": "set", id: number, control: SharedControl, value: number, } | { "kind": "mute", id: number, on: boolean, } | { "kind": "solo", id: number, on: boolean, } | { "kind": "send", id: number, strip: RackStrip, value: number, };
export type SongRacks = {
/**
 * Independent from the effects list. Replacing a chain preserves the lane.
 */
volume?: Record<string, [number, number][]>,
/**
 * Automation of every other control, by [`lane_key`] (version 10).
 */
lanes?: Record<string, [number, number][]>, tracks: Array<Rack | null>, drums?: Rack, master?: Rack,
/**
 * The shared effect channels, in the order the Mixer shows them
 * (version 10).
 */
shared?: Array<SharedChannel>, };
export type RackAction = { "kind": "volume", strip: RackStrip, points: Array<[number, number]>, revision: number, } | { "kind": "lane", strip: RackStrip, to: string, points: Array<[number, number]>, revision: number, } | { "kind": "add", strip: RackStrip, type: string, at?: number, } | { "kind": "remove", strip: RackStrip, unit: string, } | { "kind": "move", strip: RackStrip, from: number, to: number, } | { "kind": "setOn", strip: RackStrip, unit: string, on: boolean, } | { "kind": "set", strip: RackStrip, unit: string, param: string, value: number, } | { "kind": "setOption", strip: RackStrip, unit: string, option: string, value: number | string | boolean, } | { "kind": "load", strip: RackStrip, chain: string, } | { "kind": "saveAs", strip: RackStrip, name: string, } | { "kind": "clear", strip: RackStrip, } | { "kind": "readChains" } | { "kind": "shared", edit: SharedEdit, } | { "kind": "letGo" };
export type RackDisplay = { "kind": "hz" } | { "kind": "seconds" } | { "kind": "ms", scale: number, } | { "kind": "db" } | { "kind": "ratio" } | { "kind": "percent", from: number, to: number, } | { "kind": "plain", suffix: string, };
export type RackParam = {
/**
 * What `RackAction::Set` names: `rate`, `bands.0.gain_db`.
 */
key: string,
/**
 * `rack.<unit>.<key>`.
 */
id: string, label: string,
/**
 * The engine's unit (`Hz`, `s`, `dB` ...).
 */
unit: string, min: number, max: number,
/**
 * The menu's value (a double-click goes back to it).
 */
default: number, value: number,
/**
 * The value as the unit shows it ("0.4 Hz").
 */
text: string, display: RackDisplay,
/**
 * Shown on the unit (its place among the knobs); else behind ⋯.
 */
front: number | null,
/**
 * How long a change glides (seconds).
 */
glide: number, };
export type RackOption = { name: string, value: number | string | boolean, choices: (number | string | boolean)[], };
export type RackUnitView = { id: string, type: string,
/**
 * Its name on the Mixer ("Room reverb").
 */
name: string, on: boolean,
/**
 * What it costs (bus chain units; the strip's budget is
 * `RackState::strip_budget`).
 */
cost: number, options: Array<RackOption>,
/**
 * Every parameter: the front ones (`front`) first in their order.
 */
params: Array<RackParam>, };
export type RackStripView = { strip: RackStrip,
/**
 * The saved chain it was loaded from (its id and name), if any.
 */
chain: string | null, name: string | null,
/**
 * Edited since it was loaded.
 */
changed: boolean, cost: number, units: Array<RackUnitView>, };
export type RackMenuItem = { type: string, name: string, cost: number, };
export type RackMenuGroup = { name: string, units: Array<RackMenuItem>, };
export type RackChainInfo = { id: string, name: string, description: string,
/**
 * Shipped with NOTE (else the player's own, in the library).
 */
builtin: boolean, units: number, cost: number, };
export type RackState = {
/**
 * Moves with every change.
 */
revision: number,
/**
 * The tracks, the drums, the master (a page shows the strips in use),
 * then the song's shared channels.
 */
strips: Array<RackStripView>,
/**
 * The song's shared channels: their names, controls and what each strip
 * sends them. Their racks are among `strips`.
 */
shared: Array<SharedChannel>, menu: Array<RackMenuGroup>, chains: Array<RackChainInfo>, maxUnits: number, stripBudget: number, sessionBudget: number,
/**
 * What every rack costs now.
 */
sessionCost: number,
/**
 * A rack a song brought that could not play, in plain words.
 */
notice: string | null, };
export type Layer = { track: number, wheels?: Array<WheelPoint>,
/**
 * Recorded knob movement (format version 9).
 */
moves?: Array<MoveLane>, notes: Array<LoopNote>, group?: number, take?: number, active?: boolean,
/**
 * Authored part boundaries in absolute song beats. Absent in older loops.
 */
span?: [number, number],
/**
 * The span is a trim (MIDI parts): notes that start outside it are kept
 * but silent until the part is trimmed back out. Readers without it
 * sound every note, as before. Absent unless trimmed.
 */
trimmed?: boolean,
/**
 * An audio take (format version 3). Audio layers carry no notes and
 * always have a `span`.
 */
audio?: AudioClip,
/**
 * A live loop (optional): the part repeats from the end of its span
 * until this song beat, and every repeat plays the part as it is now.
 * Readers without it play the part once.
 */
loopEnd?: number, };
export type DrumMode = "pattern" | "song";
export type DrumCondition = { "kind": "always" } | { "kind": "ratio", a: number, b: number, } | { "kind": "notRatio", a: number, b: number, } | { "kind": "fill" } | { "kind": "notFill" } | { "kind": "first" } | { "kind": "notFirst" };
export type DrumLockParam = "tune" | "decay" | "tone" | "drive" | "level" | "pan";
export type DrumLocks = { tune?: number, decay?: number, tone?: number, drive?: number, level?: number, pan?: number, };
export type DrumStep = {
/**
 * Its index in the lane (0–63).
 */
at: number,
/**
 * 0–1, before the accent.
 */
velocity: number,
/**
 * Percent chance it plays on a pass (0–100).
 */
probability?: number,
/**
 * Repeats inside the step (1–8).
 */
ratchet?: number,
/**
 * Micro-timing in 1/240 of a step, ±230.
 */
nudge?: number, condition?: DrumCondition, locks?: DrumLocks,
/**
 * A grace hit just before the step.
 */
flam?: boolean, };
export type DrumVoice = {
/**
 * 0–1.
 */
level: number,
/**
 * −1 (left) … 1 (right).
 */
pan: number,
/**
 * Semitones, −24…24.
 */
tune: number,
/**
 * 0–1.
 */
decay: number,
/**
 * 0–1.
 */
tone: number,
/**
 * 0–1.
 */
drive: number, mute: boolean, solo: boolean,
/**
 * Choke group (1–8): a hit cuts the group's other voices. 0: none.
 */
choke: number,
/**
 * The user sample it plays in place of the kit's sound: an index into
 * the machine's `samples`. Absent: the kit's synthesized voice.
 */
sample?: number, };
export type DrumLane = {
/**
 * Its own length in steps (1–64); absent: the pattern's length.
 */
length?: number,
/**
 * Steps per sixteenth: ½, ¾, 1, 1.5 or 2. Absent: 1.
 */
rate?: number,
/**
 * Its own swing (50–75 %); absent: the pattern's.
 */
swing?: number,
/**
 * The steps that play, sorted by `at`.
 */
steps?: Array<DrumStep>, };
export type DrumPattern = {
/**
 * Its slot: bank × 16 + pattern (0–127).
 */
slot: number,
/**
 * Its own name ("Fill"), sanitized ([`sanitize_name`]); absent: the
 * slot label.
 */
name?: string,
/**
 * Steps (sixteenths), 1–64.
 */
length: number,
/**
 * Swing in % on the MPC scale (50 straight … 75).
 */
swing: number,
/**
 * Accented steps (sixteenths of the pattern), sorted.
 */
accents?: Array<number>,
/**
 * One lane per voice.
 */
lanes: Array<DrumLane>, };
export type DrumStrip = { level: number, pan: number, mute: boolean, solo: boolean,
/**
 * What the drums send into the song's room, 0…1, over the kit's own
 * room (0: none, as every song saved before the control existed).
 */
reverb?: number,
/**
 * The low cut's corner in Hz (0: off).
 */
lowCut?: number, };
export type DrumStripChange = { level?: number, pan?: number, mute?: boolean, solo?: boolean, reverb?: number, lowCut?: number, };
export type DrumPadSample = { hash: string, name: string, };
export type DrumKitVoice = { level: number, pan: number, tune: number, decay: number, tone: number, drive: number, choke: number, sample?: DrumPadSample, };
export type DrumKitSound = { kit: string, voices: Array<DrumKitVoice>, };
export type DrumKitSource = { "kind": "stock", soundHash: string, } | { "kind": "saved", id: string, soundHash: string, };
export type DrumMachine = {
/**
 * The kit's id (the sound host's catalogue).
 */
kit: string, mode: DrumMode,
/**
 * The pattern Pattern mode plays (and the one being edited).
 */
selected: number,
/**
 * Seeds every probability decision.
 */
seed: number,
/**
 * Velocity an accent adds (0–1).
 */
accent: number,
/**
 * Fill on the last bar of every N bars (2–64).
 */
fillEvery?: number,
/**
 * Twelve voices, in pad order.
 */
voices: Array<DrumVoice>,
/**
 * The patterns that differ from a blank one, by slot.
 */
patterns: Array<DrumPattern>,
/**
 * Song mode: the pattern each bar plays (`null`: silence).
 */
chain?: Array<number | null>,
/**
 * The drums' mixer strip (absent: unity, centre, neither muted nor
 * soloed).
 */
strip?: DrumStrip,
/**
 * The user samples the voices play (`Voice::sample` indexes it): only
 * those in use, in voice order. Absent: every voice plays the kit.
 * A song that has any is stored as version 5.
 */
samples?: Array<DrumPadSample>,
/**
 * The kit the pads were last chosen, loaded or saved as, and their
 * sound then: the song owns it and undoes it with
 * its drums. Absent: the stock kit `kit` as it comes.
 * [`DrumMachine::kit_changed`] says whether the pads moved since.
 */
kitSource?: DrumKitSource,
/**
 * The steps in a bar of the song's time signature: what a new pattern
 * is long, and what the stored patterns are laid out in
 * ([`DrumMachine::refit`]). Absent: 16.
 */
barSteps?: number, };
export type DrumView = { mode: DrumMode, selected: number,
/**
 * The pattern playing now (Song mode: none past the chain or on a
 * silent bar).
 */
pattern: number | null,
/**
 * Each voice's current step in its lane (polymeter), or none.
 */
steps: Array<number | null>,
/**
 * A fill plays now (held or automatic).
 */
fill: boolean,
/**
 * The pattern waiting for the bar line, if one is queued.
 */
queued?: number, };
export type DrumHitSound = { level: number, pan: number, tune: number, decay: number, tone: number, drive: number,
/**
 * Choke group (0: none).
 */
choke: number, };
export type DrumQuantize = "off" | "sixteenth" | "thirtySecond" | "triplet";
export type DrumStepChange = { velocity?: number, probability?: number, ratchet?: number, nudge?: number, condition?: DrumCondition, flam?: boolean, };
export type DrumVoiceChange = { level?: number, pan?: number, tune?: number, decay?: number, tone?: number, drive?: number, mute?: boolean, solo?: boolean, choke?: number, };
export type DrumLaneChange = { length?: number, rate?: number, swing?: number, };
export type DrumPatternChange = { length?: number, swing?: number, };
export type DrumEdit = { "kind": "toggle", pattern: number, voice: number, step: number, } | { "kind": "paint", pattern: number, voice: number, steps: Array<number>, on: boolean, velocity?: number, } | { "kind": "setSteps", pattern: number, voice: number, steps: Array<number>, change: DrumStepChange, } | { "kind": "setLock", pattern: number, voice: number, steps: Array<number>, param: DrumLockParam, value?: number, } | { "kind": "setVoice", voice: number, change: DrumVoiceChange, } | { "kind": "setLane", pattern: number, voice: number, change: DrumLaneChange, } | { "kind": "setLaneSteps", pattern: number, voice: number, steps: Array<DrumStep>, length?: number, rate?: number, swing?: number, } | { "kind": "setPattern", pattern: number, change: DrumPatternChange, } | { "kind": "setName", pattern: number, name?: string, } | { "kind": "setAccent", pattern: number, step: number, on: boolean, } | { "kind": "paste", to: number, pattern: DrumPattern, } | { "kind": "duplicate", from: number, to?: number, } | { "kind": "double", pattern: number, } | { "kind": "clearVoice", pattern: number, voice: number, } | { "kind": "clearLocks", pattern: number, voice?: number, steps?: Array<number>, } | { "kind": "clearPattern", pattern: number, } | { "kind": "setMode", mode: DrumMode, } | { "kind": "select", pattern: number, } | { "kind": "setKit", kit: string, } | { "kind": "setSample", voice: number, sample?: DrumPadSample, } | { "kind": "loadKit", sound: DrumKitSound, id?: string, } | { "kind": "keepKit", id: string, } | { "kind": "setAccentAmount", amount: number, } | { "kind": "setFillEvery", bars?: number, } | { "kind": "setSeed", seed: number, } | { "kind": "setStrip", change: DrumStripChange, } | { "kind": "setChain", bar: number, bars: number, pattern?: number, } | { "kind": "insertBars", bar: number, bars: number, } | { "kind": "deleteBars", bar: number, bars: number, } | { "kind": "makeUnique", bar: number, } | { "kind": "recordHit", pad: number, velocity: number, quantize: DrumQuantize, strength: number, erase: boolean, };
export type LoopDocument = { version: 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10, length: number, layers: Array<Layer>, muted: Array<boolean>, soloed: Array<boolean>, quantize: Array<number>,
/**
 * How far each track's quantize moves a note, 0–1 (version 10). Absent
 * while every track moves them all the way.
 */
quantizeStrength?: Array<number>, instruments: Array<string | null>, cycle?: [number, number],
/**
 * The song's time signature; absent: 4/4. Another needs
 * [`EDITING_VERSION`].
 */
meter?: TimeSignature,
/**
 * Per-track kinds (version 3). Absent when every track is MIDI.
 */
kinds?: Array<TrackKind>,
/**
 * The song's sound fields (version 3). Absent when nothing is chosen.
 */
sound?: SongSound,
/**
 * The song's drum machine (version 4). Absent without drums; a song
 * with drums may have no layers.
 */
drums?: DrumMachine,
/**
 * How many tracks the song uses (desktop: 1 up to the host's count).
 * The per-track arrays above are the host's count long in memory, and
 * their entries past this one are empty; the stored song
 * ([`LoopData::stored`]) keeps this many of each. Stored only when it
 * is not [`LEGACY_TRACKS`]: a song that does not say uses two tracks,
 * or as many as its parts reach ([`inferred_tracks`]). More than two
 * make the song version 6. `None` (the website's reader): the song uses
 * every track it was read for, as before songs chose their count.
 */
tracks?: number,
/**
 * Each track's own name (desktop), `null` for a track that keeps its
 * default ("Track N"). Absent unless some track has one, so every song
 * without names saves exactly as before and older builds (which ignore
 * fields they do not know) still open a named song. Not a version
 * change. Read through [`track_name`]: a non-string, an empty name or
 * one of only spaces is the default.
 */
names?: Array<string | null>,
/**
 * The strips' racks (version 7, desktop). Absent while no strip has
 * a unit, so every song without effects saves exactly as before.
 */
racks?: SongRacks,
/**
 * The song's end (`length`) was set by hand: an export ends there
 * ([`crate::looper::Document::music_end`]), not with the music. Absent
 * unless true, so every song whose end was never set saves exactly as
 * before, and an older build (which ignores fields it does not know)
 * still opens it and ends its exports with the music. Not a version
 * change.
 */
endSet?: boolean, };
export type DrawnNote = { id?: number, beat: number, duration: number, midi: number, velocity: number, track: number, layer: number, raw?: number, group?: number, take?: number, active?: boolean, draft?: boolean, open?: boolean, };
export type Region = { track: number, layer: number, start: number, end: number, moveLimits: [number, number],
/**
 * Move reach includes the tails of every take, not just the active notes
 * supplied to the editor. Used before destination quantize.
 */
reach: number, bar: number, repeatLimit: number, group: number | null, take: number | null, takeCount: number, active: boolean, live?: boolean,
/**
 * The audio take this region plays (audio tracks).
 */
audio?: AudioClip,
/**
 * The part's name while the song is open (see `Layer::key`): it keeps
 * naming this part when other parts are deleted, split or undone, so a
 * selection follows it. 0 for the part being recorded.
 */
key: number,
/**
 * A live loop: the part repeats from `end` until this beat.
 */
loopEnd?: number,
/**
 * The part has recorded knob movement (Clear movement takes it off).
 */
movement?: boolean, };
export type Take = { take?: number, layer: number, notes: number, active: boolean, };
export type TakeGroup = { group: number, takes: Array<Take>, };
export type RecallRange = "threeMinutes" | "minute" | "fifteen";
export type RecallAction = { "kind": "open" } | { "kind": "select", token: number, range: RecallRange, } | { "kind": "trim", token: number, from: number, to: number, } | { "kind": "take", token: number, } | { "kind": "listen", token: number, } | { "kind": "stop", token: number, } | { "kind": "keep", token: number, } | { "kind": "midi", token: number, } | { "kind": "close", token: number, } | { "kind": "forget" };
export type RecallView = { token: number, range: RecallRange, instrument: string, count: number, from: number, to: number, duration: number, alternative: boolean, mixed: boolean, waitSeconds?: number, seconds: number, track: number | null, at: number, marks: Array<[number, number, number]>, };
export type Message = { "type": "initialize", settings: unknown, } | { "type": "ensure" } | { "type": "chooseOutput", x: number, y: number, } | { "type": "testOutput" } | { "type": "selectOutput", deviceId: string | null, } | { "type": "outputBuffer", step: number, } | { "type": "midiConnect", off: Array<NativeDevice>, on: Array<NativeDevice>, } | { "type": "midiDisconnect" } | { "type": "midiRefresh" } | { "type": "midiSwitch", id: string, on: boolean, } | { "type": "midiChannel", device: NativeDevice, channel: number | null, } | { "type": "midiModulation", device: NativeDevice, channels: number, } | { "type": "midiDisplay", device: NativeDevice, browsing: boolean, name: string, } | { "type": "midiVelocity", device: NativeDevice, curve: Array<number>, } | { "type": "midiConfigure", configuration: NativeConfiguration, } | { "type": "midiPanic" } | { "type": "midiReset" } | { "type": "edit", revision: number, action: TimelineAction, } | { "type": "recall", action: RecallAction, } | { "type": "captureLoop" } | { "type": "captureMusic" } | { "type": "loadLoop", requestId: string, guard: LoopLoadGuard, tempo: number, document: unknown, } | { "type": "on", midi: number, velocity: number, x?: number | null, y?: number | null,
/**
 * How long ago (ms, the page's clock) the key or pointer event was,
 * as the page sends it: the note records there (version 41).
 */
age?: number | null, } | { "type": "off", midi: number,
/**
 * As `On`'s `age`.
 */
age?: number | null, } | { "type": "release" } | { "type": "chords", settings: ChordSettings, } | { "type": "chordPlate", button: ChordButton, down: boolean, tap?: boolean, } | { "type": "auditionOn", track: number, midi: number,
/**
 * 0–1, the note's own.
 */
velocity: number, } | { "type": "auditionOff" } | { "type": "drag", midi: number, x: number, y: number, bend: number, voice: number, } | { "type": "bend", semitones: number, } | { "type": "monitor", enabled: boolean, } | { "type": "instrument", id: string, } | { "type": "trackInstrument", track: number, id: string, } | { "type": "organ", registration: string, chorus: string, rotary: string, } | { "type": "scene", scene: Record<string, unknown>, chosen: boolean, } | { "type": "sound", attack: number, release: number, brightness: number, volume: number, reverb: number,
/**
 * A drag still on the control: its moves are one undo step.
 */
gesture?: number | null, } | { "type": "tempo", bpm: number,
/**
 * A drag still on the control: its moves are one undo step.
 */
gesture?: number | null, } | { "type": "countIn", bars: number, } | { "type": "clickVolume", percent: number, } | { "type": "click", action?: string | null, enabled?: boolean | null, } | { "type": "metering", enabled: boolean, } | { "type": "spectrum", strip?: number | null, } | { "type": "loop", action: string, track?: number | null, value?: number | null,
/**
 * The page's request number: once the engine has handled (or
 * refused) the command, the transport state's `answered` reaches it.
 */
ticket?: number | null,
/**
 * A drag still on the control (`quantizeStrength`, version 61): its
 * moves are one undo step.
 */
gesture?: number | null, } | { "type": "renameTrack", track: number, name?: string | null, } | { "type": "mixer", strip: number, key: string, value: number,
/**
 * A drag still on the control: its moves are one undo step.
 */
gesture?: number | null, } | { "type": "trackKind", track: number, kind: TrackKind, } | { "type": "audioInput", track: number, source?: AudioSource | null, monitor?: boolean | null,
/**
 * The device pair the track records, by its first channel (0-based:
 * 0 is inputs 1/2, 2 is inputs 3/4); `source` picks from the pair.
 */
firstChannel?: number | null,
/**
 * Input gain in dB, −24 to +24 (refused outside): applied before
 * the take is written and before monitoring.
 */
gainDb?: number | null, } | { "type": "audioClearClip", track?: number | null, } | { "type": "audioArm", enabled: boolean, } | { "type": "audioDevice", deviceId: string | null, } | { "type": "audioRefresh" } | { "type": "audioOffset", ms: number, } | { "type": "audioImportCancel", id: number, } | { "type": "audioFollow", index: number, on: boolean, } | { "type": "audioTempoAnswer", answer: AudioTempoAnswer, } | { "type": "audioPeaks", id: string, } | { "type": "soundFields", action: SoundAction, } | { "type": "library" } | { "type": "drum", edit: DrumEdit, gesture?: number | null, } | { "type": "drumFill", on: boolean, } | { "type": "rack", action: RackAction, gesture?: number | null, } | { "type": "drumSample", action: DrumSampleAction, } | { "type": "drumHit",
/**
 * The General MIDI drum note (36 kick … 56 perc).
 */
pad: number,
/**
 * 0–1.
 */
velocity: number, quantize?: DrumQuantize,
/**
 * How far quantize pulls the hit to the grid, 0–1 (default 1).
 */
strength?: number, erase?: boolean,
/**
 * As `On`'s `age`: the hit records where it was played (version 42).
 */
age?: number | null, };
export type EditNote = { id: number, beat?: number, midi?: number, duration?: number,
/**
 * 0–1.
 */
velocity?: number, };
export type ClipNote = { beat: number, duration: number, midi: number, velocity: number, };
export type TimelineAction = { "kind": "edit", edits: ReadonlyArray<EditNote>, } | { "kind": "delete", ids: ReadonlyArray<number>, } | { "kind": "place", track: number, at: number, notes: ReadonlyArray<ClipNote>, initializeLength: number | null, } | { "kind": "cycle", start: number, end: number, } | { "kind": "length", length: number, } | { "kind": "locate", at: number, } | { "kind": "chooseTake", group: number, take: number, } | { "kind": "deleteTake", group: number, take: number, } | { "kind": "regionMove", layer: number, delta: number, track: number | null, } | { "kind": "regionLoop", layer: number, times: number, } | { "kind": "regionCopy", layer: number, } | { "kind": "regionDuplicate", layer: number, } | { "kind": "regionDuplicateAt", layer: number, track: number, at: number, } | { "kind": "regionDelete", layer: number, } | { "kind": "regionSplit", layer: number, at: number, } | { "kind": "regionPaste", clip: unknown, track: number, at: number, } | { "kind": "clearTrack", track: number, } | { "kind": "audioShape", layer: number, gain?: number, fadeIn?: number, fadeOut?: number, gesture?: number, } | { "kind": "section", op: SectionOp, to?: number, } | { "kind": "regionTrim", layer: number, start: number, end: number, };
export type EditRefusal = "revision" | "pass" | "engine";
export type EditReceipt = { revision: number, accepted: boolean,
/**
 * Why it was not accepted (absent when it was).
 */
refusal?: EditRefusal, selection?: Array<number>, region?: number | null, clipboard?: unknown, };
export type LoopCapture = { revision: number, settingsRevision: number, tempo: number, document: LoopDocument | null, };
export type MusicCapture = { arrangement: LoopCapture, preferences: Record<string, unknown>, muted: boolean, hardMuted: boolean, };
export type LoopLoadGuard = { revision: number, settingsRevision: number, };
export type LoopLoadReceipt = { requestId: string, revision: number, settingsRevision: number, tempo: number, };
export type CommandReply = RecallView | EditReceipt | LoopCapture | MusicCapture | LoopLoadReceipt | OutputState | AudioPeaks | SoundDescription | LibraryState | DrumReceipt | DrumSampleReceipt | RackState;
export type SessionPhase = "starting" | "ready" | "degraded" | "closing" | "closed" | "failed";
export type Health = { phase: SessionPhase, ready: boolean, done: boolean, error: string | null, monitor: boolean, hardMuted: boolean, midiOutEnabled: boolean, linkAudioEnabled: boolean,
/**
 * What went late or was dropped since the session began (null until the session runs): every one a click or
 * a late note at most, never the end of the music. `src/core/picture-pressure.ts` reads the counts.
 */
audioPressure: AudioPressure | null, };
export type AudioPressure = {
/**
 * Output overloads: the output device missed a deadline (a click).
 */
overruns: number,
/**
 * Notes (and clicks) that reached the renderer after their frame: a note plays at once, a click is skipped.
 */
lateNotes: number,
/**
 * Input overloads: the input device missed a deadline.
 */
inputOverruns: number,
/**
 * The longest output callback in the last second, as a share of the buffer's period (1 or more: it took the
 * whole period, a click).
 */
callbackShare: number, };
export type AudioClock = { time: number,
/**
 * The renderer seconds the speakers are playing as this is answered
 * (output and monitoring delay included), for drawing the playhead;
 * `null` without a device clock.
 */
heard: number | null, sampleRate: number, held: number, leases: number, };
export type EventKind = { "type": "midi", event: NativeEvent,
/**
 * The `NativeInput::handle` it came from (version 61).
 */
device: number, } | { "type": "reset", dropped: number, } | { "type": "voiceOn", midi: number, owner: string, voice: number, velocity: number, } | { "type": "voiceRefused", midi: number, owner: string, } | { "type": "voiceOff", midi: number, owner: string, voice: number, } | { "type": "lightOn", light: number, midi: number, owner: string, velocity: number, x: number, y: number, positioned: boolean, } | { "type": "lightOff", light: number, midi: number, } | { "type": "move", midi: number, x: number, y: number, } | { "type": "hit",
/**
 * The General MIDI drum note.
 */
pad: number,
/**
 * 0–1, accent applied.
 */
velocity: number,
/**
 * The voice (0–11, pad order).
 */
voice: number,
/**
 * The step of its lane it came from; `null` for a pad played live.
 */
step: number | null, } | { "type": "chord", chord: ChordReadout, };
export type Event = { sequence: number, audioFrame: number, audioTime: number, controlSeconds: number, } & ({ "type": "midi", event: NativeEvent,
/**
 * The `NativeInput::handle` it came from (version 61).
 */
device: number, } | { "type": "reset", dropped: number, } | { "type": "voiceOn", midi: number, owner: string, voice: number, velocity: number, } | { "type": "voiceRefused", midi: number, owner: string, } | { "type": "voiceOff", midi: number, owner: string, voice: number, } | { "type": "lightOn", light: number, midi: number, owner: string, velocity: number, x: number, y: number, positioned: boolean, } | { "type": "lightOff", light: number, midi: number, } | { "type": "move", midi: number, x: number, y: number, } | { "type": "hit",
/**
 * The General MIDI drum note.
 */
pad: number,
/**
 * 0–1, accent applied.
 */
velocity: number,
/**
 * The voice (0–11, pad order).
 */
voice: number,
/**
 * The step of its lane it came from; `null` for a pad played live.
 */
step: number | null, } | { "type": "chord", chord: ChordReadout, });
export type EventReceipts = { received: number, voiceOn: number, voiceOff: number, lightOn: number, lightOff: number, moves: number, resets: number, dropped: number, lastSequence: number, lastAudioFrame: number | null, lastControlSeconds: number | null, producerClosed: boolean, fault: string | null, };
export type Events = { version: number, closeRequest: number | null, health: Health, clock: AudioClock | null, events: Array<Event>, receipts: EventReceipts, };
export type Configuration = { tracks: number, mixerStrips: Array<string>, masterStrip: number, };
export type OutputState = { name: string, sampleRate: number, channels: number, sampleFormat: string, deviceId: string | null, available: boolean, changing: boolean, error: string | null,
/**
 * What last happened to the output by itself (its device disconnected,
 * or came back), to say once. `error` is set while it is still lost.
 */
notice: string | null,
/**
 * The Buffer step chosen (128, 256, 512 or 1024).
 */
buffer: number,
/**
 * The callback size in use, frames (what the device hands NOTE);
 * null before its first callback when it runs at its own default.
 */
bufferFrames: number | null,
/**
 * The size NOTE asked the device for; null: the device refused it and
 * runs at its own default.
 */
bufferRequested: number | null, };
export type PianoState = { queued: number, preparing: number, cached: number, pending: number, loaded: number, error: string | null, };
export type MusicState = { initialized: boolean, revision: number, instrument: string, preferences: Record<string, unknown>, piano: PianoState,
/**
 * The scene kept with the open song's mix (`null`: none reported yet).
 */
scene: Record<string, unknown> | null,
/**
 * How many songs have opened with a scene of their own: when it moves,
 * the page shows `scene`.
 */
sceneOpened: number, };
export type ClickMode = "off" | "armed" | "sounding";
export type ClickState = { enabled: boolean, state: ClickMode, beat: number | null, countIn: number, volume: number, };
export type LoopData = { revision: number, notes: Array<DrawnNote>, regions: Array<Region>, takes: Array<Array<TakeGroup>>, instruments: Array<string | null>, quantize: Array<number>,
/**
 * How far each track's quantize moves a note, 0–1 (version 61).
 */
quantizeStrength: Array<number>, document: LoopDocument | null, };
export type TransportState = { state: Publication, position: number,
/**
 * The renderer seconds `position` is for, and its beats a second from
 * there (both 0 while it rests).
 */
at: number, rate: number, tempo: number, pass: Array<DrawnNote>, canUndo: boolean, canRedo: boolean,
/**
 * The newest transport request (`Loop.ticket`) the engine has handled
 * or refused: the page's "requested" state ends there.
 */
answered: number, };
export type StorageState = { label: string, error: string | null,
/**
 * Saved preferences that went back to their defaults as they were read,
 * in plain words (the page says it once).
 */
notice: string | null, loading: boolean, pending: boolean, needsDecision: boolean, canRetry: boolean, };
export type StateChange = { "type": "health", "value": Health } | { "type": "configuration", "value": Configuration } | { "type": "music", "value": MusicState } | { "type": "midi", "value": NativeState } | { "type": "output", "value": OutputState | null } | { "type": "click", "value": ClickState } | { "type": "loop", "value": LoopData | null } | { "type": "transport", "value": TransportState | null } | { "type": "storage", "value": StorageState } | { "type": "audioTracks", "value": AudioState | null } | { "type": "soundFields", "value": SoundState | null } | { "type": "library", "value": LibraryState | null } | { "type": "instrumentCapture", "value": InstrumentCapture } | { "type": "songs", "value": SongsState } | { "type": "drums", "value": DrumState | null } | { "type": "drumKits", "value": Array<DrumKit> } | { "type": "drumSamples", "value": DrumSamplesState | null } | { "type": "racks", "value": RackState | null };
export type StateDelta = { version: number, revision: number, baseRevision: number, full: boolean, changes: Array<StateChange>, };
export type MeterReading = { peak: number | null, rms: number | null, };
export type Meters = { version: number, audioTime: number, peak: number, rms: number, strips: Array<MeterReading> | null,
/**
 * Audio-track input levels (peak dB per track) while the input is open.
 */
inputs: Array<MeterReading> | null,
/**
 * The drums' strip (post-fader), while metering.
 */
drums?: MeterReading | null,
/**
 * Audio-track input peak holds (dB per track, `null` for silence)
 * while the input is open: the highest peak of the last 1.5 s.
 */
inputHolds?: Array<number | null> | null,
/**
 * The live spectrum of the strip `Message::Spectrum` asked for (version 30), while metering: its third-octave
 * bands (`SPECTRUM_CENTRES`) as RMS dBFS over the last meter interval, `null` for silence.
 */
spectrum?: SpectrumReading | null,
/**
 * Final music limiter reduction in dB, positive for attenuation. Absent on older hosts.
 */
outputReductionDb?: number | null,
/**
 * Insert reduction (positive dB) by rack and unit. The drum and master racks follow all track slots.
 */
rackReductionsDb?: Array<Array<number>> | null,
/**
 * The song's shared channels, while metering.
 */
shared?: Array<SharedMeterReading> | null,
/**
 * The finished music's loudness since it last started to play (ITU-R BS.1770), while metering.
 */
loudness?: LoudnessReading | null, };
export type SpectrumReading = { strip: number, bands: Array<number | null>, };
export type SharedMeterReading = { id: number, peak: number | null, rms: number | null, reductionsDb: Array<number>, };
export type LoudnessReading = {
/**
 * Gated, LUFS; none for silence.
 */
integrated: number | null,
/**
 * The last 3 s, LUFS.
 */
shortTerm: number | null,
/**
 * dBTP.
 */
truePeak: number | null, };
export type AudioSource = "mono1" | "mono2" | "stereo";
export type AudioPeaks = { id: string, bucketsPerSecond: number, seconds: number, min: ReadonlyArray<number>, max: ReadonlyArray<number>, };
export type AudioTrackState = { kind: TrackKind, source: AudioSource, monitor: boolean,
/**
 * Effect slots the chain builder fills: the track's attitude chain and
 * an environment override (`None`: the song's shared environment).
 */
attitude: string | null, environment: string | null,
/**
 * First device channel (0-based) of the pair the track records.
 */
firstChannel: number,
/**
 * The input reached full scale on this track since its take began (or
 * the latch was cleared): after its gain, or at the device.
 */
clipped: boolean,
/**
 * Of that, the device's own input was at full scale: clipped at the
 * converter, which the gain cannot undo.
 */
inputClipped: boolean,
/**
 * Input gain, dB (−24 to +24; 0 by default).
 */
gainDb: number, };
export type AudioInputDevice = { id: string, name: string, systemDefault: boolean,
/**
 * Input channels, when the listing could read them.
 */
channels: number | null, };
export type AudioInputState = { devices: Array<AudioInputDevice>, selected: string | null, armed: boolean, open: boolean, name: string | null, sampleRate: number | null, channels: number | null,
/**
 * A file stands in for the microphone (QA).
 */
simulated: boolean, error: string | null, xruns: number, droppedFrames: number,
/**
 * The device channels (0-based) in use as the pair while open.
 */
pair: [number, number] | null,
/**
 * Input overs this session (full-scale runs, each counted once).
 */
overs: number, };
export type AudioLatency = { inputMs: number | null, outputMs: number | null, mixerMs: number, offsetMs: number,
/**
 * What recordings are shifted by: measured round trip plus offset.
 */
compensationMs: number | null, };
export type AudioTakeState = "recording" | "loading" | "ready" | "missing";
export type AudioTake = { id: string, state: AudioTakeState, seconds: number, sampleRate: number, channels: number,
/**
 * Changes when the take's peaks change (while recording, on load).
 */
peaksRevision: number,
/**
 * Its audio is in memory and plays.
 */
loaded: boolean,
/**
 * The disk stopped taking audio: the take ends early.
 */
truncated: boolean,
/**
 * Why it ended early.
 */
error: string | null,
/**
 * Brought in from a file.
 */
imported: boolean,
/**
 * The tempo its beats are counted at by every part that does not say
 * otherwise (`AudioClip::tempo`): the song's when it was recorded, or
 * the imported file's own; null when unknown.
 */
tempo: number | null,
/**
 * How slow and how fast it can follow: the song's tempo over the one a
 * part counts at. Past either, the part keeps its own speed.
 */
reach: [number, number], };
export type AudioRecoveredTake = { id: string, seconds: number,
/**
 * When it was recorded (its last write, Unix ms), when known.
 */
recordedMs: number | null,
/**
 * The open song's track it is on (put back where it was recorded, or
 * already named by the song); null: in no song, kept in the audio
 * folder.
 */
track: number | null, };
export type AudioImport = { id: number, track: number,
/**
 * The song beat it starts at.
 */
at: number,
/**
 * The file's name; empty for a part that was recorded.
 */
name: string,
/**
 * 0 to 1.
 */
progress: number, matching: boolean, };
export type AudioTempoOffer = {
/**
 * Each file's own tempo, in the order placed.
 */
files: Array<number>, song: number,
/**
 * Nothing but these files is in the song: it can take their tempo.
 */
canUse: boolean, };
export type AudioTempoAnswer = "match" | "keep" | "use";
export type AudioState = { tracks: Array<AudioTrackState>, input: AudioInputState, latency: AudioLatency, takes: Array<AudioTake>, recording: string | null, notice: string | null, recovered: Array<AudioRecoveredTake>, imports: Array<AudioImport>, tempoOffer: AudioTempoOffer | null,
/**
 * Take audio in memory, and the most it may hold (bytes).
 */
loadedBytes: number, budgetBytes: number, };
export type SoundField = "attitude" | "environment";
export type SoundAction = { "kind": "choose", track: number | null, field: SoundField, character: string | null, } | { "kind": "own", track: number, field: SoundField, } | { "kind": "axes", track: number | null, field: SoundField, x: number, y: number, } | { "kind": "set", track: number | null, id: string, value: number, } | { "kind": "reset", track: number | null, id?: string | null, field?: SoundField | null, } | { "kind": "describe", track: number | null, } | { "kind": "controls", track: number, values: Record<string, number>,
/**
 * The drag it belongs to, when the hand is still on (`letGo`
 * follows).
 */
gesture?: number, } | { "kind": "letGo", track: number, gesture: number, };
export type SoundCharacter = { id: string, field: SoundField, name: string, description: string, words: Array<string>,
/**
 * Where its 2D control starts.
 */
axes: [number, number],
/**
 * Shipped with NOTE (else from the library).
 */
builtin: boolean, };
export type SoundPoles = { attitude: [string, string, string, string], environment: [string, string, string, string], };
export type InstrumentFields = {
/**
 * The instrument they belong to (`null`: a built-in, or no track).
 */
instrument: string | null, attitude: [number, number] | null, environment: [number, number] | null, };
export type SoundState = { revision: number, characters: Array<SoundCharacter>,
/**
 * The song's shared environment (`null`: the room).
 */
song: FieldSound | null, tracks: Array<TrackSound>,
/**
 * Per track, the running chain's layout (0: none); a reply's
 * `layout` names the same chain.
 */
layouts: Array<number>, songLayout: number,
/**
 * What could not be applied when a song opened.
 */
notice: string | null,
/**
 * Per track, the pad and knob values heard in place of `tracks`'
 * (recorded movement playing, or a hand holding it). Absent when none.
 */
moving?: Array<{ [key in string]: number }>,
/**
 * Each field's axis words: x low, x high, y low, y high.
 */
poles: SoundPoles,
/**
 * Per track: the fields its instrument has of its own (a library
 * definition's `attitude` / `environment`) and where they start.
 */
instrumentFields: Array<InstrumentFields>, };
export type SoundFieldView = { field: SoundField, character: string | null, name: string | null, description: string, words: Array<string>, axes: [number, number],
/**
 * The character's own position.
 */
home: [number, number], };
export type SoundParameter = {
/**
 * `field.block.name` (`attitude.deck.wow`).
 */
id: string, field: SoundField, block: string, blockType: string, band: number | null, name: string, unit: string, min: number, max: number,
/**
 * At the character's own position.
 */
default: number,
/**
 * What the chain runs at now.
 */
value: number,
/**
 * Where the field puts it now (a reset's target).
 */
fieldValue: number,
/**
 * Follows the axes.
 */
mapped: boolean,
/**
 * Turned directly: ignores the axes until reset.
 */
overridden: boolean, };
export type SoundDescription = { track: number | null, revision: number, layout: number, fields: Array<SoundFieldView>, parameters: Array<SoundParameter>, };
export type LibraryStatus = "loading" | "ready" | "error";
export type ExportKind = "midi" | "wav" | "aiff" | "flac" | "m4a" | "mp3" | "stems" | "dawproject" | "video";
export type ExportRequest = { kind: ExportKind, song?: string, name: string,
/**
 * A float32 WAV instead of 24-bit (the bounce's own samples).
 */
float?: boolean,
/**
 * The sample rate to render at, one of [`EXPORT_RATES`] (absent: the
 * device's). M4A and MP3 files are 48 kHz at most: a faster rate asked
 * for them renders at 48 kHz.
 */
rate?: number,
/**
 * A video export's picture (absent: 1080p at 30 fps).
 */
film?: FilmOptions,
/**
 * Exact [first, past last) beats for audio and film. Omit for the song with its natural release.
 */
range?: [number, number],
/**
 * The mastering it leaves with, for audio and video (absent: as is;
 * ignored by the other kinds).
 */
finish?: ExportFinish, };
export type FilmOptions = {
/**
 * One of [`FILM_HEIGHTS`] (the width is 16:9 of it).
 */
height: number,
/**
 * One of [`FILM_RATES`].
 */
fps: number, };
export type FilmJob = { token: number, width: number, height: number, fps: number, frames: number, bitRate: number, events: Array<Event>, };
export type ExportReceipt = { kind: ExportKind, path: string,
/**
 * The folder it went to, as Finder names it.
 */
folder: string,
/**
 * How long the file plays (an audio file's song and tail; a MIDI
 * file's song).
 */
seconds: number,
/**
 * Takes the song plays whose files are gone: the audio has silence
 * there, as the session plays them. Absent when none are.
 */
missingTakes?: number,
/**
 * Stems or a DAWproject written in 32-bit float though 24-bit was
 * chosen, because a file went over full scale. Absent otherwise.
 */
floatForHeadroom?: boolean,
/**
 * An audio file's integrated loudness (LUFS) and true peak (dBTP) as
 * rendered, by ITU-R BS.1770. Absent where nothing measured them.
 */
loudness?: number, truePeak?: number, };
export type LibraryIssue = { file: string, path: string | null, message: string, };
export type ControlReadout = { from: number, to: number, unit: string, exponential: boolean, };
export type InstrumentControl = { name: string, label: string,
/**
 * The resting position (0..1).
 */
default: number,
/**
 * A pad axis's words: the low end, then the high end.
 */
poles: [string, string] | null, readout: ControlReadout | null, };
export type LibraryInstrument = { id: string, name: string, description: string, words: Array<string>,
/**
 * The renderer family: sampled, modal, tine, strings.
 */
family: string, status: LibraryStatus, playing: boolean, errors: Array<LibraryIssue>, warnings: Array<LibraryIssue>, generation: number | null, zones: number,
/**
 * Recording memory at the engine rate.
 */
bytes: number, loadSeconds: number | null,
/**
 * Ships with NOTE: one of the stock suite (the Sound panel lists these
 * first; the player's own follow in a column of their own).
 */
bundled: boolean,
/**
 * The player controls (the pad's two axes, the three knobs); empty for
 * a capture, whose square moves its attitude and environment.
 */
controls: Array<InstrumentControl>,
/**
 * Who made it: `recording` (NOTE's maker, from a dropped or chosen
 * recording), `builder` (the instrument builder, note-mcp) or `import`
 * (anything else; a definition without `origin` reads as this).
 */
origin: string, };
export type LibraryCharacter = { id: string,
/**
 * attitude or environment (empty when it did not read).
 */
field: string, name: string, description: string, words: Array<string>, errors: Array<LibraryIssue>, };
export type LibraryNotice = { serial: number, text: string, };
export type LibraryState = {
/**
 * Moves on every change.
 */
revision: number,
/**
 * The library folder.
 */
root: string, instruments: Array<LibraryInstrument>, characters: Array<LibraryCharacter>,
/**
 * Recording memory of every installed instrument, and the budgets.
 */
bytes: number, instrumentBudget: number, libraryBudget: number,
/**
 * The latest "it is gone, so its tracks play the Piano" (a library
 * instrument deleted or removed in Finder while a song named it, an
 * undo that named one, a song restored at launch); the main window
 * says each `serial` once. `null`: none yet.
 */
notice: LibraryNotice | null, };
export type InstrumentCapture = {
/**
 * Moves on every change (0: nothing dropped yet).
 */
revision: number,
/**
 * A capture is running (or waiting for the library to load it).
 */
working: boolean,
/**
 * The line to show: "Capturing Porch guitar…", "Captured · Porch
 * guitar", or a plain reason it could not.
 */
line: string,
/**
 * The new library instrument once it plays (select it).
 */
instrument: string | null,
/**
 * The recording's name as the capture names it ("Porch guitar"); empty
 * before the first capture.
 */
name: string,
/**
 * What a running capture is doing (None once it is over).
 */
step: CaptureStep | null,
/**
 * When the running (or last) capture began, ms since the epoch.
 */
started: number | null,
/**
 * How the last capture ended (None while one runs or before any).
 */
outcome: CaptureOutcome | null,
/**
 * The instrument it made, by its name ("Porch guitar 2").
 */
made: string | null,
/**
 * The instrument window (`panel-instrument`, a dialog) is open: the main
 * window says nothing of the capture meanwhile.
 */
window: boolean, };
export type CaptureStep = "waiting" | "reading" | "analysing" | "fitting" | "writing" | "loading";
export type CaptureOutcome = "made" | "failed";
export type SongStep = "saving" | "prepared" | "swapped" | "loading" | "loaded";
export type SongOpening = { from: string, to: string, step: SongStep, };
export type ExportPhase = "choosing" | "preparing" | "rendering" | "finishing";
export type ExportRenders = { done: number, total: number, };
export type ExportProgress = { kind: ExportKind,
/**
 * The song's name (the file's default name).
 */
name: string,
/**
 * The finish it wears (absent: as is).
 */
finish?: ExportFinish, phase: ExportPhase,
/**
 * How much of the song is rendered, 0 to 1 (`null` until it renders).
 */
fraction: number | null,
/**
 * Stems: the renders written of all it takes (`null` for one file).
 */
renders: ExportRenders | null,
/**
 * When its file was chosen, in ms since the Unix epoch (`null` while
 * the save sheet is open): every window counts the time from it.
 */
started: number | null, };
export type ExportFinish = "asis" | "warm" | "loud";
export type ExportListen = {
/**
 * The export it comes before; its `finish` is the feel chosen.
 */
request: ExportRequest,
/**
 * The excerpts are rendered and can be played.
 */
ready: boolean,
/**
 * How much of them is rendered, 0 to 1.
 */
fraction: number,
/**
 * The chosen excerpt is sounding.
 */
playing: boolean,
/**
 * Why there is nothing to hear, in a sentence.
 */
message: string | null, };
export type ListenRequest = { "action": "open", request: ExportRequest, } | { "action": "choose", finish: ExportFinish, } | { "action": "play" } | { "action": "stop" } | { "action": "close" };
export type ExportOutcome = "finished" | "failed" | "stopped";
export type ExportEnded = {
/**
 * Which ending this is (counts up over the session): a dismissal names it.
 */
id: number, kind: ExportKind,
/**
 * The song's name.
 */
name: string, finish?: ExportFinish, outcome: ExportOutcome,
/**
 * Finished: what was written.
 */
receipt: ExportReceipt | null,
/**
 * Failed: its sentence.
 */
message: string | null,
/**
 * How far it rendered when it ended, 0 to 1 (`null` before it rendered).
 */
fraction: number | null,
/**
 * The seconds from its file chosen to its end.
 */
took: number, };
export type SongsState = {
/**
 * A song is opening (or an open waits to be resolved).
 */
opening: SongOpening | null,
/**
 * A song export runs (one at a time).
 */
exporting: boolean,
/**
 * The export under way once its save sheet opens: where it is and how
 * far (`null` before the sheet, and once it ends).
 */
export: ExportProgress | null,
/**
 * How the last export ended once its file was chosen (finished, failed
 * or stopped), for any window to show until it is dismissed
 * (`desktop_export_dismiss`, or the Export window closed once it is
 * over) or the next export's file is chosen. `null`: none to show.
 */
ended: ExportEnded | null,
/**
 * The Export window (src-tauri/src/panels.rs, a dialog window) is open:
 * it speaks for the export, so the main window says nothing of it.
 */
exportWindow: boolean,
/**
 * Listen… is open in the Export window: the finishes being heard
 * before an export (`desktop_finish_listen`).
 */
listen: ExportListen | null,
/**
 * Song files that came from Finder (a double-click, a drop on the Dock
 * icon or on the window) and wait for the page to open them, one at a
 * time (`desktop_song_file_open` with `SongFileSource::Waiting`).
 */
filesWaiting: number,
/**
 * Instrument files (`.noteinstrument`) that came from Finder the same
 * ways and wait for the page to import them, one at a time
 * (`desktop_instrument_file_import` with `SongFileSource::Waiting`).
 */
instrumentsWaiting: number, };
export type SongFileSource = "choose" | "waiting";
export type SongFileSaved = { path: string,
/**
 * The folder it went to, as Finder names it.
 */
folder: string,
/**
 * Its length in bytes.
 */
bytes: number,
/**
 * The sounds the song uses that were left out because they do not
 * play (a library instrument or character that fails the library's
 * check), by name; empty when nothing was.
 */
leftOut: Array<string>, };
export type SongFileOpened = {
/**
 * The song's id in the Library: the open song now.
 */
song: string,
/**
 * The Library kept this very song already, and opened it: nothing was
 * added.
 */
existing: boolean,
/**
 * The song's title in the file.
 */
title: string,
/**
 * The looper's revision once it held the song (the page's view waits
 * for it); `null`: the song was open already.
 */
revision: number | null,
/**
 * Said when instruments the song plays were deleted from the library
 * (their tracks play the stock Piano), else `null`.
 */
notice: string | null, };
export type MidiImported = {
/**
 * The new song's id: the open song now.
 */
song: string,
/**
 * Its name (the file's, without the extension).
 */
title: string,
/**
 * The tempo it took (the file's first).
 */
bpm: number,
/**
 * The file's tempo changed later on (the song keeps the first).
 */
tempoChanges: boolean,
/**
 * What the song does not have, each in a few words (parts past the
 * tracks, the drums); empty when nothing was left out.
 */
leftOut: Array<string>,
/**
 * The looper's revision once it held the song.
 */
revision: number, };
export type InstrumentFileSaved = { path: string,
/**
 * The folder it went to, as Finder names it.
 */
folder: string, bytes: number, };
export type InstrumentFileImported = {
/**
 * Its id in the library (its own, or `<id>-2` … when that was taken by
 * another instrument).
 */
id: string,
/**
 * Its name.
 */
name: string,
/**
 * The library had this very instrument already: nothing was added.
 */
existing: boolean, };
export type InstrumentDeleted = { id: string, name: string,
/**
 * The open song's tracks (0-based) that played it and play the stock
 * Piano now.
 */
tracks: Array<number>, };
export type InstrumentDeleteQuestion = {
/**
 * The question ("Delete the instrument “My reed”?").
 */
message: string,
/**
 * What follows from it: the tracks that will play the Piano, the Trash.
 */
detail: string,
/**
 * The open song's tracks (0-based) that play it.
 */
tracks: Array<number>, };
export type DrumReceipt = {
/**
 * `null`: nothing changed (or the edit was refused). Otherwise the
 * pattern slot the edit wrote or made, or −1 when it is not about one
 * pattern (a voice, the mode, the kit…).
 */
drum: number | null,
/**
 * The loop revision that shows the edit (`StateChange::Drums`).
 */
revision: number, };
export type DrumState = {
/**
 * The loop revision this machine belongs to (`LoopData.revision`):
 * it moves with every edit, undo and load.
 */
revision: number,
/**
 * `null`: the song has no drum machine yet (the first edit makes one).
 */
machine: DrumMachine | null,
/**
 * The pads' sound moved since the kit was chosen, loaded or saved
 * (`machine.kitSource`; `DrumMachine::kit_changed`, version 41): the
 * kit picker's lamp, and whether "Save kit" has something to save.
 */
kitChanged: boolean, };
export type DrumKit = { id: string, name: string,
/**
 * A kit the user saved (renamable, deletable); stock kits are not.
 */
user: boolean, };
export type DrumSampleAction = { "kind": "setPadSample", voice: number, path: string, } | { "kind": "clearPadSample", voice: number, } | { "kind": "saveKit", name: string, } | { "kind": "updateKit", id: string, } | { "kind": "loadKit", id: string, } | { "kind": "renameKit", id: string, name: string, } | { "kind": "deleteKit", id: string, };
export type DrumSampleReceipt = {
/**
 * The loop revision that shows it.
 */
revision: number,
/**
 * The kit saved or renamed (`null` otherwise).
 */
kit: string | null, };
export type DrumPadSource = { "kind": "synth" } | { "kind": "sample", name: string, missing: boolean, loading: boolean, };
export type DrumSamplesState = {
/**
 * Twelve pads, in voice order.
 */
pads: Array<DrumPadSource>,
/**
 * Voices with an import under way.
 */
importing: Array<number>,
/**
 * The latest import refusal or note, in plain words (`null`: none).
 */
notice: string | null, };
export type LibraryFileKind = "instrument" | "kit" | "chain" | "character";
export type LibraryFileImported = { kind: LibraryFileKind,
/**
 * Its id where it is kept (an instrument's or chain's id, `user-<n>`
 * for a kit).
 */
id: string,
/**
 * Its name.
 */
name: string,
/**
 * It was there already: nothing was added.
 */
existing: boolean, };
