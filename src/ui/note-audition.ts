/* NoteAudition: the timeline editor's note preview, as GarageBand plays a note you press or drag. One owner, one note
   at a time, through the note's own track's instrument (the sink: the website's loop voice for that track, the desktop
   engine's AuditionOn/AuditionOff, rust/native-audio control/audition_host.rs).

   States: idle, held (the pointer is down on a note), or ending (let go before MIN_MS: it sounds out to MIN_MS, so a
   click is heard, then stops). Its transitions:
     press(track, midi, velocity)  any state -> held: the note before stops, this one starts (nothing while closed)
     pitch(midi)                   held -> held: a new pitch stops the old and starts the new; the same pitch does nothing
     release()                     held -> ending (or idle once MIN_MS has passed): pointer up
     stop()                        any -> idle at once: pointer cancel, lost capture, Escape, the window losing focus, the
                                   band closing, a track change, the view's end
     observe()                     closed (a pass begins: allowed() false) -> stop()
   allowed() is the timeline's own rule (no pass under way: the engine's edit gate is open), asked at every press and
   pitch change and on every publish, so a preview never reaches a take; the desktop engine refuses one in a pass too.
   The sink is told off before on, and the state changes before the sink is called: a sink that throws never strands a
   note here. Import-only. */
export interface AuditionSink {
  on(track: number, midi: number, velocity: number): void;
  off(track: number, midi: number): void;
}
export interface AuditionNote {readonly track: number; readonly midi: number; readonly velocity: number}
export interface NoteAudition {
  /** The note sounding (held or ending), else null. */
  readonly sounding: AuditionNote | null;
  /** Whether the pointer still holds it. */
  readonly held: boolean;
  press(track: number, midi: number, velocity: number): boolean;
  pitch(midi: number): boolean;
  release(): void;
  stop(): void;
  observe(): void;
  dispose(): void;
}
export interface AuditionOptions {
  /** Whether a preview may sound now (no recording pass under way). */
  allowed(): boolean;
  /** The shortest a pressed note sounds, ms (default MIN_MS). */
  minMs?: number;
  now?(): number;
  later?(fn: () => void, ms: number): unknown;
  cancelLater?(handle: unknown): void;
}
/** A click is heard: a note let go sooner sounds out to here. */
export const MIN_MS = 160;

export function createNoteAudition(sink: AuditionSink, options: AuditionOptions): NoteAudition {
  const minMs = options.minMs ?? MIN_MS;
  const now = options.now ?? (() => performance.now());
  const later = options.later ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const cancelLater = options.cancelLater ?? ((handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>));
  type State = {kind: 'idle'} | {kind: 'held' | 'ending'; note: AuditionNote; since: number; timer: unknown};
  let state: State = {kind: 'idle'}, disposed = false;
  const valid = (track: number, midi: number, velocity: number) => Number.isInteger(track) && track >= 0 && Number.isInteger(midi) &&
    midi >= 0 && midi <= 127 && Number.isFinite(velocity);
  // Idle at once: the state first, then the sink.
  function stop(): void {
    if (state.kind === 'idle') return;
    const {note, timer} = state;
    state = {kind: 'idle'};
    if (timer != null) cancelLater(timer);
    sink.off(note.track, note.midi);
  }
  function start(note: AuditionNote): boolean {
    state = {kind: 'held', note, since: now(), timer: null};
    try { sink.on(note.track, note.midi, note.velocity); } catch (error) { state = {kind: 'idle'}; throw error; }
    return true;
  }
  function press(track: number, midi: number, velocity: number): boolean {
    stop();
    if (disposed || !valid(track, midi, velocity) || !options.allowed()) return false;
    return start({track, midi, velocity: Math.min(1, Math.max(0, velocity))});
  }
  function pitch(midi: number): boolean {
    if (state.kind !== 'held' || !Number.isInteger(midi) || midi === state.note.midi) return false;
    const {track, velocity} = state.note;
    stop();
    if (disposed || midi < 0 || midi > 127 || !options.allowed()) return false;
    return start({track, midi, velocity});
  }
  function release(): void {
    if (state.kind !== 'held') return;
    const left = minMs - (now() - state.since);
    if (left <= 0) { stop(); return; }
    const ending: State = {kind: 'ending', note: state.note, since: state.since, timer: null};
    state = ending;
    ending.timer = later(() => { if (state === ending) { ending.timer = null; stop(); } }, left);
  }
  return {
    get sounding() { return state.kind === 'idle' ? null : state.note; },
    get held() { return state.kind === 'held'; },
    press, pitch, release, stop,
    observe() { if (state.kind !== 'idle' && !options.allowed()) stop(); },
    dispose() { disposed = true; stop(); },
  };
}
