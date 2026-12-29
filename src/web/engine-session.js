// The desktop engine's web session (rust/web-session through rust/browser-audio, feature `desktop`, exports
// `note_suite_*`) driven by messages: the one place a message becomes engine calls. The production AudioWorklet
// processor (engine-processor.js) applies its port's messages through it, and the Node test renders the same messages
// through it, so the two can only differ by what the worklet adds around it (docs/web/WEB-HOST.md).
//
// Messages (plain objects; `track` defaults to 0):
//   {type:'select', track, index}          the track's instrument (index into the stock suite)
//   {type:'on', track, key, velocity, heard}   a key pressed now (sounds 2 ms after the quantum it is
//                                          applied in: the web's live lead, WEB_LIVE_LEAD_SECONDS); `heard`
//                                          (optional, renderer seconds): when the player heard the music as they pressed
//                                          it, which recording takes (captures())
//   {type:'off', track, key, heard}        a key let go now
//   {type:'releaseAll', track, heard}      every live key lets go
//   {type:'pedal', track, down, heard}     the sustain pedal
//   {type:'control', track, n, value}      a player control: 0 pad x, 1 pad y, 2-4 the knobs (0..1)
//   {type:'square', track, x, y}           the Sound square
//   {type:'squareReset', track}            the instrument plays as it was made
//   {type:'volume', value}                 the app's volume (0..1)
//   {type:'sound', track, attack, release, brightness}   the Sound panel's attack and release (s) and Tone (0..1) for the
//                                          instrument the track plays
//   {type:'clickVolume', percent}         monitor volume for all clicks and count-ins (0..100)
//   {type:'click', at, accent, scope, call} a click at renderer time `at` (s) into the renderer's click lane; scope 'loop'
//                                          (the song's) or 'metronome'; `call`: the renderer frame the control decided at
//   {type:'cancelClicks', scope, from}     the clicks of `scope` (null: all) at or after `from` (s; null: all) stop
//   {type:'arm', track}                    the player's keys play this track (the armed track); a `select` on it is
//                                          the player's choice (its sound, the room send), on another the song's routing
//   {type:'noteOn', track, midi, velocity, when}   a song's note at renderer time `when` (s; null: now), scheduled
//                                          as the desktop host schedules the looper's notes (WebSession::song_on)
//   {type:'noteOff', track, midi, when}    a song's key-up at `when` (s; null: now)
//   {type:'cancelNotes', now}              the song's notes not yet started are withdrawn (a stop, a locate)
//   {type:'moveTracks', moves}             tracks moved while notes sound: [[from, to], ...], held notes re-addressed
//   {type:'auditionOn', track, midi, velocity}, {type:'auditionOff', track, midi}   the timeline editor's audition on
//                                          the track's instrument (the song control decides when)
//   {type:'hit', voice, pad, velocity, when, step, sound}   a drum pattern's hit at renderer time `when` (s), `sound`
//                                          {level, pan, tune, decay, tone, drive, choke}: built ahead and queued as the
//                                          desktop host's loop_hit (WebSession::hit)
//   {type:'padHit', voice, pad, velocity, step, sound}   a live pad, sounding now (step: the one it recorded, or null)
//   {type:'drums', kit, level, pan, reverb, lowCut} the song's drums: its kit's id (null: no drums) and the drums' strip (dB,
//                                          pan, room amount 0..1)
//   {type:'muteGates', mask, deferred}    mute/solo bits, one per track then drums; deferred applies at service
//   {type:'strip', strip, key, value}      one Mixer strip control as the song control kept it (key 0 level, 1 pan, 2 low,
//                                          3 mid, 4 high, 5 reverb; dB, pan -1..1, reverb 0..1): the desktop host's
//                                          set_mixer (WebSession::set_strip)
//   {type:'strips', strips}                every strip at once ([{level, pan, low, mid, high}], the master without pan), as
//                                          the desktop host sends them when tracks moved
//   {type:'spectrum', strip}               the strip the Mixer's display analyses (null: none)
//   {type:'batch', call, ops}              one call's ops from the song control (src/web/control.js: clicks, their
//                                          cancels, the song's notes), applied together in one quantum, in order;
//                                          each click with the batch's `call`
// Any message may carry `at`, a context frame: it is applied at the first render quantum starting at or after it
// (without one, at the next quantum). Messages apply in the order they arrive.
//
// No allocation of its own on the audio path beyond the message objects themselves; the engine's own work per
// message is measured in rust/web-session/tests/allocations.rs.
export const CONTROL_NAMES = ['pad_x', 'pad_y', 'k1', 'k2', 'k3', 'glide'];
const SCOPES = {loop: 0, metronome: 1};

export class EngineSession {
  /** `instance`: the instantiated module (no imports); `firstFrame`: the context frame the session joins. */
  constructor(instance, rate, firstFrame = 0, seed = 0x5eed) {
    this.x = instance.exports;
    // The live looper schedules muted parts too. An older engine would
    // play them aloud, so report a version mismatch before installing it.
    if (typeof this.x.note_suite_mute_gates !== 'function') throw Error('NOTE audio engine is out of date. Reload NOTE.');
    this.block = this.x.note_suite_fields(0);
    this.stateFields = this.x.note_suite_fields(1);
    this.meterStart = this.x.note_suite_fields(2);
    this.rate = rate;
    this.h = this.x.note_suite_new(rate, firstFrame, seed >>> 0, Math.floor(seed / 2 ** 32) >>> 0);
    if (!this.h) throw Error('note_suite_new refused');
    const n = this.x.note_suite_install(this.h);
    if (n < 0) throw Error('note_suite_install failed');
    /** The stock instruments: id and which controls each declares (bit n: CONTROL_NAMES[n]). */
    this.instruments = [];
    for (let i = 0; i < n; i++) this.instruments.push({id: this.id(i), controls: this.x.note_suite_controls(this.h, i)});
    /** The stock drum kits (rust/instrument/kits), id and name, in the panel's order. The session installs the default
        one now, as the desktop app's device session does (the first pad sounds). */
    this.kits = [];
    for (let i = 0, k = this.x.note_suite_kits ? this.x.note_suite_kits(this.h) : 0; i < k; i++) this.kits.push({id: this.text(0, i), name: this.text(1, i)});
    this.refused = 0;
    this.lastError = '';
  }
  id(i) {
    const p = this.x.note_suite_id_ptr(this.h, i), n = this.x.note_suite_id_len(this.h, i);
    // Ids are ASCII; an AudioWorklet scope has no TextDecoder.
    return String.fromCharCode(...new Uint8Array(this.x.memory.buffer, p, n));
  }
  /** A kit's id (kind 0) or name (kind 1); ASCII-safe (the kits' names are plain words). */
  text(kind, i) {
    const p = this.x.note_suite_kit_text_ptr(this.h, kind, i), n = this.x.note_suite_kit_text_len(this.h, kind, i);
    return String.fromCharCode(...new Uint8Array(this.x.memory.buffer, p, n));
  }
  /** Instrument `index`'s bus once bound, -1 while waiting, -2 refused. */
  bound(index) { return this.x.note_suite_bound(this.h, index); }
  frame() { return this.x.note_suite_frame(this.h); }
  /** Apply one message now: true when the engine took it. */
  apply(m) {
    const x = this.x, h = this.h, t = m.track ?? 0;
    let refused;
    switch (m.type) {
      case 'select': refused = x.note_suite_select(h, t, m.index) !== 0; break;
      case 'arm': refused = x.note_suite_arm(h, t) !== 0; break;
      case 'noteOn': refused = x.note_suite_song_on(h, t, m.midi, m.velocity, m.when ?? NaN) !== 0; break;
      case 'noteOff': refused = x.note_suite_song_off(h, t, m.midi, m.when ?? NaN) !== 0; break;
      case 'cancelNotes': refused = x.note_suite_song_cancel(h, m.now) !== 0; break;
      // Tracks moved while notes sound: four bits per place, its new place plus one (0: it stays).
      case 'moveTracks': refused = !Array.isArray(m.moves) || x.note_suite_song_move(h, m.moves.reduce((map, [from, to]) => map | ((to + 1) << (4 * from)), 0) >>> 0) !== 0; break;
      case 'hit': { const d = m.sound || {}; refused = x.note_suite_hit(h, m.voice, m.pad, m.velocity, m.when, m.step, d.level, d.pan, d.tune, d.decay, d.tone, d.drive, d.choke) !== 0; break; }
      case 'padHit': { const d = m.sound || {}; refused = x.note_suite_pad_hit(h, m.voice, m.pad, m.velocity, m.step ?? -1, d.level, d.pan, d.tune, d.decay, d.tone, d.drive, d.choke) !== 0; break; }
      // The song's kit by its index among the engine's kits (-1: no drums; -2: one this engine has not got, which plays
      // the default, as on the desktop).
      case 'drums': { const k = m.kit == null ? -1 : this.kits.findIndex(c => c.id === m.kit); refused = x.note_suite_drums(h, m.kit == null ? -1 : k < 0 ? -2 : k, m.level ?? 0, m.pan ?? 0, m.reverb ?? 0, m.lowCut ?? 0) !== 0; break; }
      // The Mixer (docs/web/WEB-MIXER.md): what the song control's mixer kept.
      case 'muteGates':
        refused = !Number.isInteger(m.mask) || m.mask < 0 || m.mask > 0xffffffff ||
          typeof m.deferred !== 'boolean' || x.note_suite_mute_gates(h, m.mask, m.deferred ? 1 : 0) !== 0;
        break;
      case 'strip': refused = x.note_suite_strip(h, m.strip, m.key, m.value) !== 0; break;
      case 'strips': {
        refused = !Array.isArray(m.strips);
        for (let i = 0; !refused && i < m.strips.length; i++) { const s = m.strips[i]; refused = x.note_suite_stage_strip(h, i, s.level, s.pan ?? NaN, s.low, s.mid, s.high, s.reverb ?? NaN, s.reverbAdded ? 1 : 0, s.lowCut ?? 0) !== 0; }
        if (!refused) refused = x.note_suite_strips(h) !== 0;
        break;
      }
      case 'spectrum': refused = x.note_suite_spectrum(h, m.strip ?? -1) !== 0; break;
      case 'recallNote': refused = x.note_suite_recall(h, m.on ? 1 : 0, m.midi, m.velocity) !== 0; break;
      case 'auditionOn': refused = x.note_suite_audition(h, 1, t, m.midi, m.velocity) !== 0; break;
      case 'auditionOff': refused = x.note_suite_audition(h, 0, t, m.midi, 0) !== 0; break;
      // The player's inputs, each handled at the moment the player heard it (`heard`, renderer seconds): what the
      // presses and releases they cause carry to recording (captures()).
      case 'on': x.note_suite_strike(h, m.heard ?? NaN); refused = x.note_suite_play(h, t, m.key, m.velocity) < 0; x.note_suite_strike(h, NaN); break;
      case 'off': x.note_suite_strike(h, m.heard ?? NaN); refused = x.note_suite_release(h, t, m.key) !== 0; x.note_suite_strike(h, NaN); break;
      case 'releaseAll': x.note_suite_strike(h, m.heard ?? NaN); refused = x.note_suite_release_all(h, t) !== 0; x.note_suite_strike(h, NaN); break;
      case 'pedal': x.note_suite_strike(h, m.heard ?? NaN); refused = x.note_suite_pedal(h, t, m.down ? 1 : 0) !== 0; x.note_suite_strike(h, NaN); break;
      case 'control': refused = x.note_suite_control(h, t, m.n, m.value) !== 0; break;
      case 'square': refused = x.note_suite_square(h, t, m.x, m.y) !== 0; break;
      case 'squareReset': refused = x.note_suite_square_reset(h, t) !== 0; break;
      case 'volume': refused = x.note_suite_volume(h, m.value) !== 0; break;
      case 'sound': refused = x.note_suite_sound(h, t, m.attack, m.release, m.brightness) !== 0; break;
      case 'clickVolume': refused = !Number.isInteger(m.percent) || m.percent < 0 || m.percent > 100 || x.note_suite_click_volume(h, m.percent) !== 0; break;
      case 'click': refused = !(m.scope in SCOPES) || x.note_suite_click(h, m.at, m.accent ? 1 : 0, SCOPES[m.scope], m.call ?? -1) !== 0; break;
      case 'cancelClicks': refused = x.note_suite_cancel_clicks(h, m.scope == null ? -1 : SCOPES[m.scope] ?? -1, m.from ?? NaN) !== 0; break;
      case 'batch': {
        // Each click with the batch's call frame (nothing allocated here per op).
        let ok = true;
        for (const op of m.ops) {
          if (op.type === 'click') {
            if (!(op.scope in SCOPES) || x.note_suite_click(h, op.at, op.accent ? 1 : 0, SCOPES[op.scope], m.call ?? -1) !== 0) { this.refused++; this.lastError = 'click'; ok = false; }
          } else if (!this.apply(op)) ok = false;
        }
        return ok;
      }
      default: refused = true;
    }
    if (refused) { this.refused++; this.lastError = m.type; }
    return !refused;
  }
  /** Render `frames` (at most the block) into `left`/`right` and do the block's ordinary work: 0, the pull's code (the
      renderer faulted: nothing was rendered), or 4 (service-health.js SERVICE_FAILED: the block rendered, its service
      failed; the processor retries it). */
  render(left, right, frames = left.length) {
    const code = this.x.note_suite_pull(this.h, frames);
    if (code) return code;
    // The output's view, made again only when the memory has grown (a new buffer): nothing allocated per quantum.
    if (!this.out || this.out.buffer !== this.x.memory.buffer) this.out = new Float32Array(this.x.memory.buffer, this.x.note_suite_output(this.h), this.block * 2);
    const out = this.out;
    for (let i = 0; i < frames; i++) { left[i] = out[2 * i]; right[i] = out[2 * i + 1]; }
    return this.x.note_suite_service(this.h) ? 4 : 0;
  }
  /** The player's presses and releases the engine's note bus made since the last call (for recording), taken:
      [{on, midi, velocity, heard}] (heard null: no stamp). Empty most quanta (nothing allocated then). */
  captures() {
    return this.capturesInto([], []) || null;
  }
  /** [`captures`] into `list`, an array the caller keeps, its objects taken from `pool` (the caller's too; made only
      the first time so many arrive at once) and refilled in place: nothing allocated on the audio thread once warm.
      `list` holding them, or 0 when there were none. */
  capturesInto(list, pool) {
    const n = this.x.note_suite_captures(this.h);
    if (!n) return 0;
    const v = this.memory(), b = this.index(this.x.note_suite_captures_ptr(this.h));
    list.length = n;
    for (let i = 0; i < n; i++) {
      const c = list[i] = pool[i] || (pool[i] = {on: false, midi: 0, velocity: 0, heard: null}), k = b + 4 * i;
      c.on = v[k] === 1; c.midi = v[k + 1]; c.velocity = v[k + 2]; c.heard = Number.isFinite(v[k + 3]) ? v[k + 3] : null;
    }
    this.x.note_suite_captures_clear(this.h);
    return list;
  }
  /** The drum hits that sounded since the last call (pattern and live), taken: [{pad, voice, velocity, step}] (step
      null: a live pad that recorded nothing). Empty most quanta (nothing allocated then). */
  hits() {
    return this.hitsInto([], []) || null;
  }
  /** [`hits`] into `list` from `pool`, as [`capturesInto`]. */
  hitsInto(list, pool) {
    const n = this.x.note_suite_hits(this.h);
    if (!n) return 0;
    const v = this.memory(), b = this.index(this.x.note_suite_hits_ptr(this.h));
    list.length = n;
    for (let i = 0; i < n; i++) {
      const h = list[i] = pool[i] || (pool[i] = {pad: 0, voice: 0, velocity: 0, step: null}), k = b + 4 * i;
      h.pad = v[k]; h.voice = v[k + 1]; h.velocity = v[k + 2]; h.step = Number.isFinite(v[k + 3]) ? v[k + 3] : null;
    }
    this.x.note_suite_hits_clear(this.h);
    return list;
  }
  /** The module's memory as float64s, one view made again only when the memory has grown (the engine's lists are
      8-byte aligned: a float64 at byte p is at index p / 8). Nothing allocated per call. */
  memory() {
    if (!this.f64 || this.f64.buffer !== this.x.memory.buffer) this.f64 = new Float64Array(this.x.memory.buffer);
    return this.f64;
  }
  /** The float64 index of byte `ptr` in [`memory`] (the engine's lists of float64s are aligned to 8 bytes). */
  index(ptr) {
    if (ptr % 8) throw Error('an engine list is not aligned to 8 bytes');
    return ptr / 8;
  }
  /** The renderer's monitor latency (frames). */
  latency() { return this.x.note_suite_monitor_latency(this.h); }
  /** Overload relief (the web's only; relief.js): up to `count` voices stop now, in a fixed order (the song's tails
      first, the player's own last; never a key the player or the pedal holds). How many stopped. */
  shed(count) { return Math.max(0, this.x.note_suite_shed(this.h, count)); }
  /** The place in relief's order of the last voice it stopped: 1 the song's tails on other tracks, 2 on the armed
      track, 3 the song's notes held on other tracks, 4 the player's own tails (0: none yet). */
  reliefLevel() { return this.x.note_suite_relief(this.h, 1); }
  /** One step of making the Sound square's first move ready, when one is due: whether it did work (nothing heard). */
  prepare() { return this.x.note_suite_prepare(this.h) === 1; }
  /** Release tails sounding now. */
  tails() { return this.x.note_suite_tails(this.h); }
  /** The click lane: clicks pending in the renderer, and clicks skipped because they arrived after their moment. */
  clicks() { return {pending: this.x.note_suite_clicks(this.h, 0), late: this.x.note_suite_clicks(this.h, 1)}; }
  /** The state poll: [frame, active voices, fault, refused notes, sounding voices, bound instruments, then per strip
      (each track, then the master) peak and rms in dBFS, the drums' strip's peak and rms, the strip the Mixer's display
      analyses (-1: none) and its third-octave bands in dBFS (-Infinity: silence)] (rust/web-session STATE_*). Copied (a
      fresh array: callers post it). */
  state() {
    return this.stateInto([]);
  }
  /** [`state`] into `list` (an array the caller keeps), refilled in place: nothing allocated once it has its length
      (the numbers are doubles in place). `list` returned. */
  stateInto(list) {
    const v = this.memory(), b = this.index(this.x.note_suite_state(this.h)), n = this.stateFields;
    if (list.length !== n) list.length = n;
    for (let i = 0; i < n; i++) list[i] = v[b + i];
    return list;
  }
  free() { if (this.h) this.x.note_suite_free(this.h); this.h = 0; }
}
