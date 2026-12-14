// The suite engine's WebAssembly (rust/browser-audio, feature `desktop`: the
// desktop renderer and the stock instruments; docs/web/ENGINE-BROWSER.md) from
// JavaScript. Shared by the Node test (suite-engine.mjs) and the test
// AudioWorklet processor (suite-engine-processor.js), so both drive the
// instance with the same calls. Test code, not the page protocol.

/// Probe phrase and dense pattern scripts: events in frames from the start.
export function phraseScript(rate) {
  // render_hashes' phrase (rust/instrument-lab/examples/render_hashes.rs).
  const notes = [[48, .7, 0, .9], [55, .55, 0, .9], [64, .6, .05, .8], [72, .9, .5, .4], [38, .8, .6, .3], [42, .5, .75, .2]];
  return {frames: Math.round(1.6 * rate), events: notesToEvents(notes, rate)};
}
/// A pedalled phrase: three chords held through the pedal, which lifts once.
export function pedalScript(rate) {
  const notes = [[36, .7, 0, .3], [60, .5, 0, .3], [64, .5, 0, .3], [67, .5, .4, .2], [72, .6, .8, .2]];
  const events = notesToEvents(notes, rate);
  events.push({kind: 'pedal', at: Math.round(.05 * rate), down: true}, {kind: 'pedal', at: Math.round(1.4 * rate), down: false});
  return {frames: Math.round(2.4 * rate), events: sort(events)};
}
/// render_hashes' phrase with the player's hands on the controls: the pad
/// moves across and up during the first chord, each knob turns while notes
/// sound (held notes follow their live fields, the plan's chain glides),
/// then the knobs move back for the last notes. `square`: the Sound square
/// is dragged too (the track takes the instrument's own attitude and
/// environment, then moves them).
export function movedScript(rate, square = false) {
  const base = phraseScript(rate), f = s => Math.round(s * rate), events = [...base.events];
  const moves = [[.02, 0, .2], [.1, 1, .85], [.2, 0, .7], [.3, 2, .9], [.45, 3, .15], [.55, 4, 1], [.7, 2, .3], [.8, 1, .4], [.9, 3, .6], [1.0, 4, .25], [1.1, 0, .5]];
  for (const [at, control, value] of moves) events.push({kind: 'control', at: f(at), control, value});
  if (square) for (const [at, x, y] of [[.05, .3, .6], [.25, .8, .2], [.6, .55, .9], [.95, .1, .35]]) events.push({kind: 'square', at: f(at), x, y});
  events.push({kind: 'volume', at: f(1.2), value: .6});
  return {frames: base.frames, events: sort(events)};
}
/// 20 s of a dense pattern: a three-note chord every eighth of a second
/// (held 0.3 s) over a bass note every half second (held 0.45 s).
export function denseScript(rate, seconds = 20) {
  const notes = [];
  const chords = [[60, 64, 67], [62, 65, 69], [64, 67, 71], [65, 69, 72], [67, 71, 74], [57, 60, 64]];
  for (let i = 0; i * .125 < seconds - 1; i++) {
    const chord = chords[Math.floor(i / 4) % chords.length];
    chord.forEach((key, k) => notes.push([key + (i % 2 ? 12 : 0), .35 + .1 * k + .05 * (i % 3), i * .125, .3]));
    if (i % 4 === 0) notes.push([chord[0] - 24, .75, i * .125, .45]);
  }
  return {frames: Math.round(seconds * rate), events: notesToEvents(notes, rate)};
}
function notesToEvents(notes, rate) {
  const events = [];
  notes.forEach(([key, velocity, start, duration], note) => {
    events.push({kind: 'on', at: Math.round(start * rate), note, key, velocity});
    events.push({kind: 'off', at: Math.round((start + duration) * rate), note});
  });
  return sort(events);
}
const sort = events => events.sort((a, b) => a.at - b.at);

export class SuiteEngine {
  /// `instance`: the instantiated module (no imports).
  constructor(instance, rate, seed = 0x5eed) {
    this.x = instance.exports;
    this.block = this.x.note_suite_fields(0);
    this.rate = rate;
    this.h = this.x.note_suite_new(rate, 0, seed >>> 0, 0);
    if (!this.h) throw Error('note_suite_new refused');
  }
  install() {
    const n = this.x.note_suite_install(this.h);
    if (n < 0) throw Error('note_suite_install failed');
    return n;
  }
  id(i) {
    const p = this.x.note_suite_id_ptr(this.h, i), n = this.x.note_suite_id_len(this.h, i);
    // Ids are ASCII; an AudioWorklet scope has no TextDecoder.
    return String.fromCharCode(...new Uint8Array(this.x.memory.buffer, p, n));
  }
  /// Select `instrument` on track 0 and step until it binds: the origin frame.
  bind(instrument) {
    if (this.x.note_suite_select(this.h, 0, instrument)) throw Error('select refused');
    this.instrument = instrument;
    for (let i = 0; this.x.note_suite_bound(this.h, instrument) === -1; i++) {
      if (i > 64) throw Error('the plan never answered');
      const code = this.x.note_suite_step(this.h, this.block);
      if (code) throw Error('step failed while binding: ' + code);
    }
    if (this.x.note_suite_bound(this.h, instrument) < 0) throw Error('instrument refused');
    return this.x.note_suite_frame(this.h);
  }
  /// `events` from `origin`; control moves the bound instrument does not declare are left out (the Phase 77 has
  /// no pad or knobs; the desktop offers none).
  script(events, origin) {
    const declared = this.x.note_suite_controls(this.h, this.instrument ?? 0);
    for (const e of events) {
      if (e.kind === 'control' && !(declared & (1 << e.control))) continue;
      const kind = {on: 0, off: 1, pedal: 2, control: 3, square: 4, volume: 5}[e.kind];
      // (note, key, value) per kind: a control's number rides in `note`, the square's x in `key`.
      const [note, key, value] = e.kind === 'on' ? [e.note, e.key, e.velocity] : e.kind === 'off' ? [e.note, 0, 0]
        : e.kind === 'pedal' ? [0, 0, e.down ? 1 : 0] : e.kind === 'control' ? [e.control, 0, e.value]
        : e.kind === 'square' ? [0, e.x, e.y] : [0, 0, e.value];
      if (this.x.note_suite_script_add(this.h, kind, e.at + origin, note, key, value)) throw Error('script event refused');
    }
    this.x.note_suite_script_commit(this.h, 0);
  }
  /// One block: the output's interleaved frames (a view, valid until the next call).
  step(frames = this.block) {
    const code = this.x.note_suite_step(this.h, frames);
    if (code) throw Error('step failed: ' + code);
    return new Float32Array(this.x.memory.buffer, this.x.note_suite_output(this.h), frames * 2);
  }
  state() {
    const n = this.x.note_suite_fields(1);
    return Array.from(new Float64Array(this.x.memory.buffer, this.x.note_suite_state(this.h), n));
  }
  free() { this.x.note_suite_free(this.h); this.h = 0; }
}

/// FNV-1a over the samples' bits, as the Rust side hashes.
export function fnv(samples) {
  const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
  let hash = 0xcbf29ce484222325n;
  for (const b of bytes) { hash ^= BigInt(b); hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn; }
  return hash.toString(16).padStart(16, '0');
}
