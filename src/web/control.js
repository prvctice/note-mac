// The song's control side on the web (docs/web/WEB-TIMELINE.md): the shared looper and click controller, running in the
// page through the interface core's WebAssembly (rust/src/web_control.rs, exports `note_web_control_*`), as the desktop
// host's control thread runs them. No DOM and no audio here: the host (src/web/host.js) passes the renderer's time with
// every call, hands each call's `ops` (clicks, cancelled clicks, the song's notes and their cancel) to the engine as one
// batch, and reads the page's lanes (`loop`, `transport`, `click`, `drums`, the Mixer's strips) in the desktop's wire
// shapes. Node runs it too
// (tests/web/web-control.mjs).
const FUNCTIONS = ['note_web_control_version', 'note_web_control_new', 'note_web_control_input', 'note_web_control_call',
  'note_web_control_output_ptr', 'note_web_control_output_len', 'note_web_control_free', 'note_web_control_heard'];
const VERSION = 5;

/** A control over the interface core's `exports`, at renderer time `now` (seconds), the player's instrument `selection`. */
export function createSongControl(exports, {now = 0, selection}) {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw Error('The song control is missing ' + name + '.');
  if (exports.note_web_control_version() !== VERSION) throw Error('The song control has another version; rebuild the core.');
  const x = exports, encoder = new TextEncoder(), decoder = new TextDecoder();
  const put = (handle, text) => {
    const bytes = encoder.encode(text), at = x.note_web_control_input(handle, bytes.length);
    if (!at && bytes.length) throw Error('The song control has no room for its input.');
    new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
    return bytes.length;
  };
  const handle = x.note_web_control_new(now, put(0, String(selection)));
  if (!handle) throw Error('The song control could not start.');
  let freed = false;
  function call(kind, at, input) {
    if (freed) throw Error('The song control has been freed.');
    const length = input === undefined ? 0 : put(handle, JSON.stringify(input));
    const status = x.note_web_control_call(handle, kind, at, length);
    if (status) throw Error('The song control refused the call (' + status + ').');
    // Read after the call: the memory may have grown (a new buffer).
    return JSON.parse(decoder.decode(new Uint8Array(x.memory.buffer, x.note_web_control_output_ptr(handle), x.note_web_control_output_len(handle))));
  }
  return {
    /** A page message (`loop`, `renameTrack`, `tempo`, `countIn`, `clickVolume`, `click`, `instrument`, `trackInstrument`, the timeline's
        `edit`, the drums', the Mixer's `mixer`, `spectrum`, `metering`, an instrument's own `voice`) at renderer time `at`: {handled, result, error,
        ops, selection, armed, instruments, tempo, next} (next: when the next timer is due, renderer seconds, or null:
        nothing needs a pump until the next call). */
    message: (message, at) => call(1, at, message),
    /** The timers due at renderer time `at` (the looper's tick, the metronome's): the same answer. */
    pump: at => call(2, at),
    /** The page's lanes now: {loop, transport, click, drums, mixer} (mixer: the strips, as the preferences carry them),
        each built whole (tests and tools: the host reads `lanesSince`). */
    lanes: at => call(3, at),
    /** The lanes' parts that changed since the revisions held (`since`: {song, loop, draft, transport, click, drums,
        mixer}, 0 for none): {revisions, ...the parts whose revision moved} (rust/src/web_control.rs `lanes_since`;
        src/web/state-lane.js composes the lanes from them). */
    lanesSince: (since, at) => call(7, at, since),
    /** Legacy v1/v2 document loader used by benchmarks and fixtures. */
    load: (document, at) => call(4, at, {document}),
    /** Open a portable NOTE song, returning the usual playback ops or an error. */
    openSong: (document, at) => call(8, at, document),
    /** The current arrangement, tempo and mix as a portable song document in `result`. */
    saveSong: at => call(9, at, {savedAt: Date.now()}),
    /** Keep the host's edits to the song environment, track characters and instrument knobs: one undo step (a drag's
        moves share its `gesture`). */
    setSongSound: (sound, at, gesture) => call(10, at, {sound, gesture}),
    /** Export MIDI… (docs/web/WEB-EXPORT.md): the song as a Standard MIDI File by the desktop's rules, named from `name`;
        `instruments` and `kits` name the stock instruments and kits by id. The same answer, its result {file, bytes}
        (bytes: the file's bytes as numbers); error: the desktop's words (recording, nothing to play). */
    exportMidi: ({name, instruments, kits}, at) => call(6, at, {name, instruments, kits}),
    /** A key the engine's note bus pressed (`on`) or let go, heard at `heard` (renderer seconds, or null): recorded
        during a pass, as the desktop host records the bus's presses and releases. The same answer as a message. */
    capture: ({on, midi, velocity, heard}, at) => call(5, at, {on, midi, velocity, heard}),
    /** When a player who made an input at `eventMs` (performance.now()) was hearing the music, on the renderer's clock
        (seconds), from the context's output timestamp ({contextTime, performanceTime}), the sample rate and the
        renderer's monitor latency (frames): the shared rule (rust/src/web_control.rs heard_from_output). null: unknown. */
    heard: (rate, {contextTime, performanceTime}, eventMs, latency) => {
      const v = x.note_web_control_heard(rate, contextTime, performanceTime, eventMs, latency);
      return Number.isFinite(v) ? v : null;
    },
    free() { if (!freed) { freed = true; x.note_web_control_free(handle); } },
  };
}
