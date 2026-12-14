// src/input/midi.ts (its emitted .js) on the real note path (tests/lib/note-path.cjs), with a fake DOM for its controls,
// the real storage layer over a fake localStorage, and stand-in MIDI ports.
//
//   const h = require('./lib/midi-host.cjs')();          // h.midi, h.bus, h.el(id), h.store, h.events (bus events)
//   h.midi.setAccess(h.access([h.port('a', 'Keys A')])); h.midi.refresh(); h.send(0x90, 60, 100);
//
// h.log: what reached the bus from the keyboard, as ['on', pitch, velocity], ['off', pitch], ['cc', 64, value]
// (the pedal), ['keyUp', pitch], ['bend', semitones], ['control', type, number, value, channel].
const notePath = require('./note-path.cjs');
const {storage} = require('./core.cjs');
const {createMidiInput, parseMIDI, bendSemitones} = require('../../src/input/midi.js');

function midiHost(stored) {
  const path = notePath();
  const local = new Map(stored ? [['note.midi-device.v1', JSON.stringify(stored)]] : []);
  const ls = {getItem: k => local.has(k) ? local.get(k) : null, setItem: (k, v) => local.set(k, String(v)), removeItem: k => local.delete(k)};
  const NoteStorage = storage.createStorage({local: () => ls, immediate: true});
  const elements = new Map(), listeners = {};
  const el = id => {
    if (!elements.has(id)) elements.set(id, {id, value: id === 'midi-channel' ? 'all' : '', textContent: '', hidden: false, disabled: false,
      classList: {on: false, add(c) { if (c === 'on') this.on = true; }, remove(c) { if (c === 'on') this.on = false; }},
      options: [], replaceChildren() { this.options = []; }, appendChild(o) { this.options.push(o); },
      addEventListener(type, fn) { listeners[id + ':' + type] = fn; }});
    return elements.get(id);
  };
  const sessions = [], log = [];
  path.bus.subscribe({name: 'log',
    press: n => log.push(['on', n.midi, n.velocity]), release: n => log.push(['off', n.midi]),
    pedal: e => log.push(['cc', 64, e.value]), keyUp: e => log.push(['keyUp', e.midi]), bend: e => log.push(['bend', e.semitones]),
    control: e => log.push(['control', e.type, e.number, e.value, e.channel])});
  const navigator = {};
  const midi = createMidiInput({bus: path.bus, document: {getElementById: el, createElement: () => ({})}, navigator, storage: NoteStorage,
    session: m => sessions.push(m), ensureAudio() {}, timers: {setTimeout: () => 1, clearTimeout() {}}});
  return Object.assign(path, {midi, el, log, local, sessions, listeners, navigator,
    port: (id, name) => ({id, name, state: 'connected', onmidimessage: null}),
    access: ports => ({inputs: ports instanceof Map ? ports : new Map(ports.map(p => [p.id, p])), onstatechange: null}),
    held: () => [...path.bus.held.keys()].sort((a, b) => a - b),
    send: (...bytes) => midi.onMessage({data: Uint8Array.from(bytes)})});
}
module.exports = Object.assign(midiHost, {parseMIDI, bendSemitones});
