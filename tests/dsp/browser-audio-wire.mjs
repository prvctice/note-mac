#!/usr/bin/env node
// The JavaScript side of the browser renderer's numeric wire (src/audio/
// rust-render-node.js, sized from the generated ENGINE_TRACK_COUNT) against the
// built WASM: widths, strip count, the master's index and the meter layout. A
// track-capacity change that moves only one side of the wire fails here.
// Usage: node tests/dsp/browser-audio-wire.mjs <note_browser_audio.wasm>
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {RUST_RENDER_WIRE as W, rustMeter, rustStripPacket, rustStripsPacket, rustRenderLayoutMatches} from '../../src/audio/rust-render-node.js';

const {instance} = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const e = instance.exports;
assert.equal(e.note_browser_audio_version(), 2);
assert.equal(W.tracks, ENGINE_TRACK_COUNT);
assert.equal(W.strips, ENGINE_TRACK_COUNT + 1);
assert.equal(W.master, ENGINE_TRACK_COUNT);
const layout = {commandFields: e.note_browser_audio_fields(0), stateFields: e.note_browser_audio_fields(2),
  strips: e.note_browser_audio_fields(3), stateMeters: e.note_browser_audio_fields(4)};
assert.ok(rustRenderLayoutMatches(layout), 'WASM layout ' + JSON.stringify(layout) + ' differs from the JavaScript wire');
assert.ok(W.stripsInitial < W.commandFields);

const rate = 8000, origin = 128, preparation = e.note_browser_audio_prepare_new(rate);
assert.ok(preparation);
const length = e.note_browser_audio_prepare_len(preparation);
new Float64Array(e.memory.buffer, e.note_browser_audio_prepare_data(preparation), length).fill(0.5);
const BLOCK = e.note_browser_audio_block();
function host() {
  const p = e.note_browser_audio_prepare_new(rate);
  new Float64Array(e.memory.buffer, e.note_browser_audio_prepare_data(p), e.note_browser_audio_prepare_len(p)).fill(0.5);
  const h = e.note_browser_audio_new(p, origin);
  assert.ok(h);
  return h;
}
e.note_browser_audio_prepare_free(preparation);
const submit = (h, row) => {
  assert.equal(row.length, W.commandFields);
  new Float64Array(e.memory.buffer, e.note_browser_audio_command(h), W.commandFields).set(row);
  return e.note_browser_audio_submit(h);
};
const row = (op, fields) => {const r = new Array(W.commandFields).fill(0); r[0] = op; for (const [k, v] of Object.entries(fields)) r[k] = v; return r;};
const state = h => Array.from(new Float64Array(e.memory.buffer, e.note_browser_audio_state(h), W.stateFields));

// Strip packets: every track and the master are addressable, nothing past it.
{
  const h = host();
  for (let strip = 0; strip <= W.master; strip++) assert.equal(submit(h, rustStripPacket(strip, 'gain', 1)), 0);
  assert.throws(() => rustStripPacket(W.master + 1, 'gain', 1));
  assert.equal(submit(h, row(11, {3: W.master + 1, 4: 0, 5: 1})), 1, 'A strip past the master was accepted');
  assert.equal(submit(h, rustStripsPacket([], true)), 0);
  const bad = rustStripsPacket([], true); bad[W.stripsInitial] = 2;
  assert.equal(submit(h, bad), 1, 'The Strips packet\'s initial flag is not where the JavaScript writes it');
  e.note_browser_audio_free(h);
}
// Meters: a note on each destination lights its own strip's meter and the master's.
function render(destination, masterGain) {
  const h = host();
  const unity = {gain: 1, pan: 0, low: 0, mid: 0, high: 0}, strips = Array.from({length: W.strips}, () => unity);
  strips[W.master] = {...unity, gain: masterGain};
  for (const r of [row(15, {3: 1}), row(16, {3: 1}), rustStripsPacket(strips, true),
    row(0, {1: 1, 2: 1, 3: 0, 4: destination, 5: 60, 6: .8, 7: .028, 8: .4, 9: 1, 10: .5, 11: .004, 13: 1, 14: .016})]) assert.equal(submit(h, r), 0);
  let sounded = false;
  for (let block = 0; block < 20; block++) {
    assert.equal(e.note_browser_audio_pull(h, origin + block * BLOCK, BLOCK), 0);
    sounded ||= new Float32Array(e.memory.buffer, e.note_browser_audio_samples(h, 2), BLOCK * 2).some(x => x !== 0);
    while (e.note_browser_audio_next_event(h));
  }
  const s = state(h);
  e.note_browser_audio_free(h);
  return {s, sounded};
}
for (const destination of [0, 1, W.backing]) {
  const {s, sounded} = render(destination, 1);
  assert.ok(sounded);
  for (let track = 0; track < W.tracks; track++) {
    assert.equal(Number.isFinite(rustMeter(s, track).peak), track === destination, `destination ${destination}: track ${track} meter`);
  }
  assert.ok(Number.isFinite(rustMeter(s, W.master).peak), 'Master meter is not the last strip');
  assert.equal(s[W.state.monitoring], 1);
  assert.equal(s[W.state.metersRequested], 1);
  assert.equal(s[W.state.alive], 1);
}
assert.equal(render(0, 0).sounded, false, 'Master gain did not reach the master strip');
assert.equal(e.note_browser_audio_live(), 0);
console.log(`PASS browser audio wire: ${W.strips} strips (master ${W.master}), ${W.stateFields} state fields, meters from ${W.stateMeters}`);
