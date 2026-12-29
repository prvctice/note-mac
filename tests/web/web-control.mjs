// The web host's song control (src/web/control.js over the interface core, rust/src/web_control.rs) driven as
// src/web/host.js drives it, with the engine's session (src/web/engine-session.js over the web engine) rendering in
// 128-frame quanta as the AudioWorklet does: page messages and pumps on the renderer's clock, each call's ops applied to
// the session as one batch message at the next quantum. Pure Node: no browser, no audio device, nothing plays aloud.
//   node tests/web/web-control.mjs <note_core.wasm> <note_browser_audio.wasm (feature desktop)>
// Checks: the lanes at the start; tempo and count-in (and their refusals); the metronome (the click key) sends its clicks
// ahead as batches, each sounding in the engine at its frame, none late; it stops in mid-bar; tap tempo; tracks added,
// armed (the player's instrument follows), renamed, muted, removed, undone and redone; nothing refused; a song played
// advances the transport lane with the renderer's frames, not wall time; a take recorded from keys stamped with the
// moment the player heard them (the engine's note bus reports the presses and releases, the control records them),
// finished, stopped and played back: its notes scheduled into the engine and sounding; timeline edits (placed, moved,
// a stale one and an invalid one refused) and the editor's audition; the drum machine (a groove painted and played on the
// stock kits, a live pad, a kit change, Fill, a stop: docs/web/WEB-DRUMS.md); the Mixer (strips, the master, the drums'
// strip, the meters and the display's spectrum: docs/web/WEB-MIXER.md); Export MIDI (the fixture song's file equals the
// desktop's bytes: docs/web/WEB-EXPORT.md).
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT as TRACKS} from '../../src/platform/protocol.generated.js';
import {readFileSync} from 'node:fs';
import {createSongControl} from '../../src/web/control.js';
import {EngineSession} from '../../src/web/engine-session.js';

const [corePath, enginePath] = process.argv.slice(2);
if (!corePath || !enginePath) throw Error('usage: web-control.mjs <note_core.wasm> <note_browser_audio.wasm>');
const RATE = 48000, QUANTUM = 128, PUMP_QUANTA = 4; // a pump about every 10.7 ms, as host.js's 10 ms interval
const core = (await WebAssembly.instantiate(readFileSync(corePath))).instance.exports;
const engine = await WebAssembly.compile(readFileSync(enginePath));

const session = new EngineSession(new WebAssembly.Instance(engine, {}), RATE, 0, 0x5eed);
const control = createSongControl(core, {now: 0, selection: session.instruments[0].id});
const left = new Float32Array(QUANTUM), right = new Float32Array(QUANTUM);
let frame = 0, quanta = 0;
const queue = [], batches = [], refused = [];
const now = () => frame / RATE;
// host.js's settle: the ops as one batch (the call's frame), applied at the next quantum (`voice` and `songSound` are the page's own).
function settle(out) {
  const ops = out.ops.filter(op => op.type !== 'voice' && op.type !== 'songSound');
  if (ops.length) { const m = {type: 'batch', call: Math.floor(now() * RATE), ops}; queue.push(m); batches.push({frame, ops}); }
  return out;
}
function message(m) {
  const out = settle(control.message(m, now()));
  if (out.error) refused.push(m.type + ': ' + out.error);
  assert(out.handled, m.type + ' is the control\'s');
  return out;
}
const lanes = () => control.lanes(now());
// Render `seconds`, pumping as the page does; the output kept for looking at the clicks.
const pcm = [], hitsSeen = [];
function run(seconds) {
  const end = frame + Math.round(seconds * RATE);
  while (frame < end) {
    while (queue.length) assert(session.apply(queue.shift()), 'the engine took the batch');
    // The player's presses and releases the engine's note bus made: to the control (host.js's 'captures').
    for (const c of session.captures() || []) settle(control.capture(c, now()));
    assert.equal(session.render(left, right, QUANTUM), 0);
    // The drum hits that sounded (the processor's 'hits').
    for (const h of session.hits() || []) hitsSeen.push({...h, frame});
    pcm.push(Float32Array.from(left));
    frame += QUANTUM; quanta++;
    if (quanta % PUMP_QUANTA === 0) settle(control.pump(now()));
  }
}
const sample = f => { const q = pcm[Math.floor(f / QUANTUM)]; return q ? q[f % QUANTUM] : 0; };
const report = [];

// The engine binds its instruments in its first quanta.
run(0.2);
let l = lanes();
assert.equal(l.transport.tempo, 100);
assert.equal(l.transport.state.phase, 'empty');
assert.equal(l.transport.state.tracksInUse, 1);
assert.deepEqual(l.click, {enabled: false, state: 'off', beat: null, countIn: 0, volume: 25});
assert.equal(l.loop.revision, 1);
report.push('lanes at the start: tempo 100, empty, one track, click off');

// Tempo and count-in.
message({type: 'tempo', bpm: 120});
assert.equal(lanes().transport.tempo, 120);
assert.match(control.message({type: 'tempo', bpm: 300}, now()).error, /Invalid/);
message({type: 'countIn', bars: 1});
assert.equal(lanes().click.countIn, 1);
report.push('tempo 120 taken, 300 refused; count-in 1');

// The metronome: the click key (a tap) at 120 bpm, four seconds, then off in mid-bar.
const tapAt = frame;
message({type: 'click'});
assert.equal(lanes().click.enabled, true);
run(4);
assert.equal(lanes().click.state, 'sounding');
const clicks = batches.filter(b => b.frame >= tapAt).flatMap(b => b.ops.filter(o => o.type === 'click').map(o => ({...o, sent: b.frame})));
assert(clicks.length >= 8, 'clicks sent: ' + clicks.length);
assert(Math.abs(clicks[0].at - (tapAt / RATE + 0.05)) < 1e-9, 'the first click 50 ms after the tap');
for (let i = 1; i < clicks.length; i++) assert(Math.abs(clicks[i].at - clicks[i - 1].at - 0.5) < 1e-9, 'clicks half a second apart');
assert.deepEqual(clicks.slice(0, 5).map(c => c.accent), [true, false, false, false, true]);
// Each click sounds, at the same distance after its moment every time (the renderer's output stage delays every bus and
// the click lane alike).
const onsets = [];
for (const c of clicks) {
  const lead = c.at - c.sent / RATE;
  assert(lead > 0 && lead <= 0.12 + 1e-9, 'sent ahead of its moment: ' + lead);
  if (c.at < now() - 0.05) {
    const at = Math.ceil(c.at * RATE);
    assert(Math.abs(sample(at - 2)) < 1e-6, 'quiet before the click at ' + at);
    let onset = -1;
    for (let f = at; f < at + 0.05 * RATE; f++) if (Math.abs(sample(f)) > 1e-3) { onset = f - at; break; }
    assert(onset >= 0, 'the click at ' + c.at + ' sounds');
    onsets.push(onset);
  }
}
// (An accented click, higher and louder, crosses the threshold a few frames apart from a plain one.)
assert(onsets.length >= 6 && Math.max(...onsets) - Math.min(...onsets) <= 8, 'every click sounds the same distance after its moment: ' + onsets);
assert.equal(session.clicks().late, 0, 'no click arrived late');
report.push(`metronome: ${clicks.length} clicks in 4 s at 120 bpm, each sent ${(Math.min(...clicks.map(c => c.at - c.sent / RATE)) * 1000).toFixed(1)}–${(Math.max(...clicks.map(c => c.at - c.sent / RATE)) * 1000).toFixed(1)} ms ahead, each sounding ${Math.min(...onsets)}–${Math.max(...onsets)} frames after its moment (the output stage's delay, the same for every bus); none late`);
// Change the level between ticks, even after the next downbeat has reached the worklet.
function peakFrom(start, seconds) {
  let peak = 0;
  for (let f = start; f < start + seconds * RATE; f++) peak = Math.max(peak, Math.abs(sample(f)));
  return peak;
}
const quiet = peakFrom(tapAt, 0.25);
const downbeat = frame;
message({type: 'clickVolume', percent: 100});
run(0.3);
const full = peakFrom(downbeat, 0.25);
assert(Math.abs(quiet / full - 0.25) < 0.001, 'the default is a quarter of full-scale click gain');
message({type: 'clickVolume', percent: 0});
const muted = frame;
run(0.5);
assert.equal(lanes().click.volume, 0);
assert.equal(lanes().click.state, 'sounding', 'mute does not stop the clock');
assert(peakFrom(muted, 0.5) < 1e-6, 'mute silences the next tick');
report.push(`click level: default peak ${quiet.toFixed(5)}, full ${full.toFixed(5)}, mute silent`);
const offAt = frame;
const off = message({type: 'click'});
assert.equal(lanes().click.state, 'off');
assert(off.ops.some(o => o.type === 'cancelClicks' && o.scope === 'metronome'), 'its clicks cancelled');
run(2);
assert(!batches.some(b => b.frame > offAt && b.ops.some(o => o.type === 'click')), 'no click after it was switched off');
const tail = pcm.slice(Math.ceil((offAt + 0.2 * RATE) / QUANTUM));
assert(tail.every(q => q.every(v => Math.abs(v) < 1e-6)), 'silent after it was switched off');
report.push('switched off in mid-bar: cancelled, silent after');

// Tap tempo: four taps half a second apart.
for (let i = 0; i < 4; i++) { message({type: 'click', action: 'tapTempo'}); run(0.5); }
assert.equal(lanes().transport.tempo, 120);
message({type: 'tempo', bpm: 100});
report.push('tap tempo: 120 from four taps');

// Tracks.
let t = 1;
const loop = (action, track = null, value = null) => message({type: 'loop', action, track, value, ticket: t++});
// A muted count-in still advances. Raising its level while recording is armed restores the next click.
message({type: 'click', action: 'set', enabled: true});
const startCount = frame;
loop('record');
run(0.9);
assert.equal(lanes().transport.state.phase, 'countIn');
assert(batches.some(b => b.frame >= startCount && b.ops.some(op => op.type === 'click' && op.scope === 'loop')));
assert(peakFrom(startCount, 0.9) < 1e-6, 'mute applies to the count-in');
message({type: 'clickVolume', percent: 25});
const resume = frame;
run(0.6);
assert(peakFrom(resume, 0.6) > 1e-3, 'the count-in responds to live volume changes');
loop('stop');
message({type: 'click', action: 'set', enabled: false});
report.push('muted count-in keeps time and responds to volume changes');
loop('addTrack');
l = lanes();
assert.equal(l.transport.state.tracksInUse, 2);
assert.equal(l.loop.instruments[1], 'note-overtone');
message({type: 'trackInstrument', track: 1, id: 'note-organ'});
let out = loop('arm', 1);
assert.equal(out.armed, 1);
assert.equal(out.selection, 'note-organ', 'the player\'s instrument follows the armed track');
message({type: 'renameTrack', track: 1, name: 'Chords'});
const gates = out => out.ops.filter(op => op.type === 'muteGates');
const gate = (mask, deferred = false) => ({type: 'muteGates', mask, deferred});
assert.deepEqual(gates(loop('mute', 1, 1)), [gate(2)]);
assert.deepEqual(gates(loop('mute', 1, 1)), [], 'an unchanged mix needs no new command');
l = lanes();
assert.equal(l.transport.state.tracks[1].name, 'Chords');
assert.equal(l.transport.state.tracks[1].muted, true);
assert.equal(l.transport.answered, t - 1);
assert.deepEqual(gates(loop('removeTrack', 1)), [gate(0, true)]);
assert.equal(lanes().transport.state.tracksInUse, 1);
// The track comes back as it was, muted, though nothing is recorded yet.
assert.deepEqual(gates(loop('undo')), [gate(2)]);
assert.equal(lanes().transport.state.tracksInUse, 2);
assert.equal(lanes().transport.state.tracks[1].muted, true);
assert.deepEqual(gates(loop('redo')), [gate(0)]);
assert.equal(lanes().transport.state.tracksInUse, 1);
out = loop('arm', 0);
assert.equal(out.armed, 0);
report.push('tracks: added (on Studio Piano), its instrument chosen, armed (the player follows), renamed, muted, removed, undone, redone');

// What a hand sets is in the same undo history as on the desktop, a drag one step, and the engine hears it put back.
{
  const strips = out => out.ops.filter(op => op.type === 'strip').map(op => [op.strip, op.value]);
  for (const strip of [0, TRACKS]) { // a track's fader, the Master's
    for (const value of [-3, -6, -9]) assert.deepEqual(strips(message({type: 'mixer', strip, key: 'level', value, gesture: 70 + strip})), [[strip, value]]);
    assert.deepEqual(strips(loop('undo')), [[strip, 0]], 'the whole drag undone at once');
    assert.deepEqual(strips(loop('redo')), [[strip, -9]]);
    loop('undo');
  }
  const was = lanes().transport.tempo;
  message({type: 'tempo', bpm: 91}); run(0.6); message({type: 'tempo', bpm: 77});
  loop('undo'); assert.equal(lanes().transport.tempo, 91, 'one step per typed tempo');
  loop('undo'); assert.equal(lanes().transport.tempo, was);
  const voice = release => ({attack: .01, release, brightness: .7, reverb: .2});
  message({type: 'voice', id: 'note-organ', before: voice(.5), after: voice(1.5)});
  const back = loop('undo').ops.find(op => op.type === 'voice');
  assert(back.id === 'note-organ' && back.release === .5, 'the page is told the Release to put back');
  run(0.02);
  report.push('undo: a fader drag and the Master one step each, typed tempos one each, an instrument\'s own Release handed back to the page');
}

// A song (the page cannot make one yet: loaded directly) played: the transport advances with the renderer's frames.
const song = {version: 2, length: 8, layers: [{track: 0, span: [0, 8], notes: [{id: 1, beat: 0, midi: 60, duration: 1, velocity: 0.7}]}]};
assert.equal(control.load(song, now()).result, true);
loop('play');
assert.equal(lanes().transport.state.phase, 'playing');
const p0 = lanes().transport.position, f0 = frame, w0 = performance.now();
run(2);
const p1 = lanes().transport.position, beats = (frame - f0) / RATE * 100 / 60;
const wall = (performance.now() - w0) / 1000;
assert(Math.abs((p1 - p0) - beats) < 0.1, `the playhead moved ${(p1 - p0).toFixed(3)} beats for ${beats.toFixed(3)} beats of frames`);
loop('stop');
loop('locate', null, 2);
assert.equal(lanes().transport.position, 2);
report.push(`a song played: the playhead moved ${(p1 - p0).toFixed(3)} beats in 2 s of frames (${beats.toFixed(3)} expected), rendered in ${wall.toFixed(2)} s of wall time; stop, locate`);

// Recording (the page's ● or ⌘R): a take from keys stamped with when the player heard them. The page's clock
// (performance.now()) is simulated: the context's time `t` reaches the speaker at 5000 ms + t + 20 ms.
loop('clear');
message({type: 'countIn', bars: 0});
message({type: 'click', action: 'set', enabled: false});
const latency = session.latency();
const perf = () => 5000 + now() * 1000;
const heardAgo = ago => control.heard(RATE, {contextTime: now(), performanceTime: perf() + 20}, perf() - ago, latency);
const key = (type, midi, ago) => queue.push({type, track: 0, key: midi, velocity: 0.8, heard: heardAgo(ago)});
assert(Math.abs(heardAgo(0) - (now() - 0.02 - latency / RATE)) < 1e-9, 'heard: the music 20 ms (the output) and the monitor latency behind');
message({type: 'loop', action: 'record', ticket: t++, heard: heardAgo(3)});
run(0.3);
// Without a count-in the first take waits for its first note.
assert.equal(lanes().transport.state.phase, 'waiting');
key('on', 60, 0);
run(0.4);
assert.equal(lanes().transport.state.phase, 'recording');
key('off', 60, 0);
run(0.2);
// Two keys reaching the engine in the same quantum, one played 40 ms before the other.
key('on', 64, 0); key('on', 67, 40);
run(0.3);
key('off', 64, 10); key('off', 67, 10);
run(0.3);
loop('stop'); // ● again (the page's looper.stop()): the take is kept, the transport stops with it
run(0.1);
l = lanes();
assert.equal(l.transport.state.phase, 'paused');
const recorded = l.loop.document.layers.flatMap(layer => layer.notes);
assert.deepEqual(recorded.map(n => n.midi).sort(), [60, 64, 67]);
const beat = m => recorded.find(n => n.midi === m).beat;
// Recorded where the player heard them: 40 ms earlier is 40 ms of beats earlier (100 bpm).
assert(Math.abs((beat(64) - beat(67)) - 0.04 * 100 / 60) < 1e-6, `stamped: 64 at ${beat(64)}, 67 at ${beat(67)}`);
const playFrom = batches.length, pcmFrom = pcm.length;
loop('play');
run(2.5);
const playedOps = batches.slice(playFrom).flatMap(b => b.ops);
const ons = playedOps.filter(o => o.type === 'noteOn');
assert(ons.some(o => o.midi === 60 && o.track === 0) && ons.some(o => o.midi === 64) && ons.some(o => o.midi === 67), 'the take\'s notes scheduled: ' + JSON.stringify(ons.slice(0, 6)));
assert(playedOps.some(o => o.type === 'noteOff'), 'their key-ups scheduled');
const loud = pcm.slice(pcmFrom).reduce((m, q) => Math.max(m, ...q.map(Math.abs)), 0);
assert(loud > 0.01, 'the take sounds when played back: ' + loud);
const stopAt = batches.length;
loop('stop');
run(0.5);
assert(!batches.slice(stopAt + 1).some(b => b.ops.some(o => o.type === 'noteOn')), 'nothing more scheduled after the stop');
assert.equal(lanes().transport.state.phase, 'paused');
report.push(`recording: a take of ${recorded.length} notes from keys the engine's bus reported, stamped (a key played 40 ms before another records ${((beat(64) - beat(67)) * 60 / 100 * 1000).toFixed(1)} ms of beats earlier), kept by ● (stop); played back: ${ons.length} note-ons scheduled into the engine, peak ${(20 * Math.log10(loud)).toFixed(1)} dBFS; nothing scheduled after the stop`);

// Editing (the timeline): a note placed and one moved, through the page's `edit` message and the shared wire
// validation; a stale revision refused; the editor's audition sounds through the engine.
const revision = () => lanes().loop.revision;
let r = message({type: 'edit', revision: revision(), action: {kind: 'place', track: 0, at: 0, notes: [{beat: 0.5, midi: 72, duration: 0.5, velocity: 0.9}]}}).result;
assert.equal(r.accepted, true, JSON.stringify(r));
const placedId = r.selection?.[0];
assert(Number.isFinite(placedId), 'the placed note is selected: ' + JSON.stringify(r));
r = message({type: 'edit', revision: revision(), action: {kind: 'edit', edits: [{id: placedId, midi: 74}]}}).result;
assert.equal(r.accepted, true);
assert(lanes().loop.document.layers.some(layer => layer.notes.some(n => n.midi === 74)), 'moved to 74');
r = message({type: 'edit', revision: revision() - 1, action: {kind: 'delete', ids: [placedId]}}).result;
assert.deepEqual([r.accepted, r.refusal], [false, 'revision']);
assert.match(control.message({type: 'edit', revision: revision(), action: {kind: 'cycle', start: 4, end: 1}}, now()).error, /invalid values/);
const auditionFrom = pcm.length;
const auditionOn = message({type: 'auditionOn', track: 0, midi: 62, velocity: 0.8});
assert(auditionOn.ops.some(o => o.type === 'auditionOn' && o.midi === 62), 'the audition goes to the engine');
run(0.3);
const auditionOff = message({type: 'auditionOff'});
assert(auditionOff.ops.some(o => o.type === 'auditionOff'), 'and ends');
run(0.2);
const audition = pcm.slice(auditionFrom).reduce((m, q) => Math.max(m, ...q.map(Math.abs)), 0);
assert(audition > 0.01, 'the audition sounds: ' + audition);
report.push(`editing: a note placed (selected, id ${placedId}), moved to 74, a stale delete refused (revision), a reversed cycle refused by the wire validation; the audition sounds (peak ${(20 * Math.log10(audition)).toFixed(1)} dBFS) and ends`);

// Drums (docs/web/WEB-DRUMS.md): the engine names its kits; a groove painted on the panel's messages (answered with the
// desktop's receipt), played with the song, its hits sent ahead and sounding; a live pad; the kit changed; Fill; a stop.
assert.deepEqual(session.kits.map(k => k.id), ['note-kit-basement', 'note-kit-boom', 'note-kit-tight', 'note-kit-dust']);
message({type: 'drumKits', ids: session.kits.map(k => k.id)});
const paint = (voice, steps, velocity = null) => message({type: 'drum', edit: {kind: 'paint', pattern: 0, voice, steps, on: true, velocity}, gesture: null});
const receipt = paint(0, [0, 4, 8, 12], 0.9).result;
assert.equal(receipt.revision, lanes().loop.revision, 'the receipt names the revision that shows it: ' + JSON.stringify(receipt));
assert('drum' in receipt);
paint(4, [2, 6, 10, 14]);
assert.equal(lanes().drums.machine.kit, 'note-kit-basement');
assert(batches.some(b => b.ops.some(o => o.type === 'drums' && o.kit === 'note-kit-basement')), 'the engine is told the song\'s kit');
const drumsFrom = pcm.length, hitsFrom = hitsSeen.length, batchesFrom = batches.length;
loop('play');
run(2.5);
const hitOps = batches.slice(batchesFrom).flatMap(b => b.ops.filter(o => o.type === 'hit').map(o => ({...o, sent: b.frame})));
assert(hitOps.length >= 8, 'the pattern\'s hits sent: ' + hitOps.length);
assert(hitOps.every(o => o.when >= o.sent / RATE), 'each sent ahead of its moment');
const played = hitsSeen.slice(hitsFrom);
assert(played.some(h => h.pad === 36 && h.step === 0) && played.some(h => h.pad === 42 && h.step === 2), 'kick and hat seen: ' + JSON.stringify(played.slice(0, 4)));
const drumsPeak = pcm.slice(drumsFrom).reduce((m, q) => Math.max(m, ...q.map(Math.abs)), 0);
assert(drumsPeak > 0.05, 'the drums sound: ' + drumsPeak);
const padFrom = hitsSeen.length;
const padOut = message({type: 'drumHit', pad: 38, velocity: 0.9, quantize: 'sixteenth', strength: 1, erase: false});
assert(padOut.ops.some(o => o.type === 'padHit' && o.pad === 38 && o.voice === 2), 'a live pad goes to the engine');
run(0.1);
assert(hitsSeen.slice(padFrom).some(h => h.pad === 38 && h.step === null), 'the live pad is seen');
message({type: 'drum', edit: {kind: 'setKit', kit: 'note-kit-tight'}, gesture: null});
assert(batches.at(-1).ops.some(o => o.type === 'drums' && o.kit === 'note-kit-tight'), 'the kit change goes to the engine');
assert.match(control.message({type: 'drum', edit: {kind: 'setKit', kit: 'nope'}}, now()).error, /no drum kit called nope/);
const tightFrom = pcm.length, tightHits = hitsSeen.length;
message({type: 'drumFill', on: true});
run(2);
message({type: 'drumFill', on: false});
assert(hitsSeen.length - tightHits >= 6, 'the tight kit plays on');
const tightPeak = pcm.slice(tightFrom).reduce((m, q) => Math.max(m, ...q.map(Math.abs)), 0);
assert(tightPeak > 0.05, 'the tight kit sounds: ' + tightPeak);
loop('stop');
run(0.3);
const afterStop = hitsSeen.length;
run(1);
assert.equal(hitsSeen.length, afterStop, 'no hit after the stop');
report.push(`drums: 4 stock kits; a groove painted (receipt revision ${receipt.revision}), played: ${hitOps.length} hits sent ahead, ${played.length} seen, peak ${(20 * Math.log10(drumsPeak)).toFixed(1)} dBFS; a live pad sounds and is seen; the kit changed to Tight (peak ${(20 * Math.log10(tightPeak)).toFixed(1)} dBFS), Fill held; nothing after the stop`);

// The Mixer (docs/web/WEB-MIXER.md): the strips are the control's (the desktop host's rules), sent to the engine as ops;
// the engine meters every strip, the drums' strip and the display's spectrum into its state, as host.js reads them.
const STATE_DRUMS = session.meterStart + 2 * (TRACKS + 1), STATE_SPECTRUM = STATE_DRUMS + 2;
assert.equal(session.stateFields, STATE_SPECTRUM + 1 + 29 + 1, 'the state carries the drums, the spectrum and the drum kit failure (B8)');
const peakOf = from => pcm.slice(from).reduce((m, q) => Math.max(m, ...q.map(Math.abs)), 0);
loop('play');
run(1);
const mixerOn = message({type: 'metering', enabled: true});
assert.deepEqual(mixerOn.ops, [], 'the meters always run');
let st = session.state();
assert(Number.isFinite(st[STATE_DRUMS]), 'the drums\' strip is metered: ' + st[STATE_DRUMS]);
assert.equal(st[STATE_SPECTRUM], -1, 'no spectrum until the display asks');
const asked = message({type: 'spectrum', strip: TRACKS});
assert.deepEqual(asked.ops, [{type: 'spectrum', strip: TRACKS}]);
run(0.3);
st = session.state();
const bands = st.slice(STATE_SPECTRUM + 1);
assert.equal(st[STATE_SPECTRUM], TRACKS, 'the master analysed');
assert(bands.some(Number.isFinite), 'its bands heard: ' + bands.map(b => b.toFixed(0)).join(','));
const fullPeak = peakOf(pcm.length - Math.round(0.3 * RATE / QUANTUM));
// The master's fader down to off: one op, the lane says so, the engine goes quiet (the renderer's glide).
const down = message({type: 'mixer', strip: TRACKS, key: 'level', value: -80});
assert.deepEqual(down.ops, [{type: 'strip', strip: TRACKS, key: 0, value: -60}], 'clamped as on the desktop');
assert.equal(lanes().mixer.master.level, -60);
run(0.1);
const silentFrom = pcm.length;
run(0.3);
assert.equal(peakOf(silentFrom), 0, 'the master off silences the output');
assert.match(control.message({type: 'mixer', strip: TRACKS, key: 'pan', value: 0.3}, now()).error, /Invalid native mixer control/);
message({type: 'mixer', strip: TRACKS, key: 'level', value: 0});
// The drums' strip (the drum machine's own, a drum edit as the Mixer's Drums strip sends it): its fader off.
const drumsBefore = session.state()[STATE_DRUMS];
const drumStrip = message({type: 'drum', edit: {kind: 'setStrip', change: {level: -60}}, gesture: 1});
assert(drumStrip.ops.some(o => o.type === 'drums' && o.level === -60), 'the drums\' strip goes to the engine');
run(0.5);
const drumsAfter = session.state()[STATE_DRUMS];
assert(!(drumsAfter > -100), 'the drums\' strip off reads silence: ' + drumsBefore.toFixed(1) + ' then ' + drumsAfter);
message({type: 'drum', edit: {kind: 'setStrip', change: {level: 0}}, gesture: 1});
// A track's strip: its pan and EQ; the display's spectrum off.
message({type: 'mixer', strip: 0, key: 'pan', value: -1});
message({type: 'mixer', strip: 0, key: 'low', value: 6});
// With its room, which every track strip says (dry here).
assert.deepEqual(lanes().mixer.track0, {level: 0, pan: -1, low: 6, mid: 0, high: 0, reverb: 0, reverbAdded: false});
message({type: 'spectrum', strip: null});
run(0.3);
assert.equal(session.state()[STATE_SPECTRUM], -1);
loop('stop');
run(0.3);
report.push(`mixer: the master and drums metered (drums ${drumsBefore.toFixed(1)} dBFS peak), the master's spectrum heard, its fader to off (peak ${(20 * Math.log10(fullPeak)).toFixed(1)} dBFS, then silence), its pan refused, the drums' strip off reads silence, a track's pan and EQ in the lane`);

// The drum strip meter is before the gate. Listen to the output of an isolated
// groove after the room decays, and check the sequencer keeps advancing.
{
  loop('clear');
  message({type: 'tempo', bpm: 120});
  loop('loop', null, 1);
  paint(0, [0, 4, 8, 12]);
  // Keep the preceding piano's long release out of the measurement.
  assert.deepEqual(gates(loop('mute', 0, 1)), [gate(1)]);
  const muteDrums = mute => message({type: 'drum', edit: {kind: 'setStrip', change: {mute}}, gesture: 2});
  loop('play');
  run(0.5);
  assert.deepEqual(gates(muteDrums(true)), [gate(1 | (1 << TRACKS), true)]);
  run(2);
  const mutedFrom = pcm.length, hitsFrom = hitsSeen.length;
  run(1);
  assert(hitsSeen.length > hitsFrom, 'the muted groove is still playing');
  assert(peakOf(mutedFrom) < 1e-5, 'the output is silent under mute: ' + peakOf(mutedFrom));
  assert.deepEqual(gates(muteDrums(false)), [gate(1, true)]);
  const resumed = pcm.length;
  run(1);
  assert(peakOf(resumed) > 0.05, 'unmuting the drums opens the strip');
  loop('stop');
  report.push('mute gates: removing a track clears its mute, drums mute and resume in the renderer');
}

// Pattern A1 supplies the visible bar even when the player has never touched the ruler.
{
  loop('clear');
  message({type: 'tempo', bpm: 120});
  loop('loop', null, 1);
  paint(0, [0, 8]);
  const cycle = {start: 0, end: 4};
  assert.deepEqual(lanes().transport.state.cycle, cycle);
  assert.equal(lanes().loop.document.cycle, undefined);
  loop('record');
  assert.deepEqual(lanes().transport.state.cycle, cycle);
  run(0.25); key('on', 52, 0); run(0.15); key('off', 52, 0);
  run(2); key('on', 55, 0); run(0.15); key('off', 55, 0); run(0.25);
  assert(lanes().transport.position > 0 && lanes().transport.position < 2);
  loop('stop');
  assert.deepEqual(lanes().transport.state.cycle, cycle);
  assert.deepEqual(lanes().loop.document.layers.map(l => [l.take, l.active, l.notes.map(n => n.midi)]),
    [[1, false, [52]], [2, true, [55]]]);
  report.push('drum pattern A1: its untouched one-bar repeat stays visible in the transport and wraps two separate instrument takes');
}

// The first recording uses the five bars drawn on an empty ruler, including a start away from beat zero.
{
  loop('clear');
  message({type: 'tempo', bpm: 120});
  loop('loop', null, 1);
  const cycle = {start: 4, end: 24};
  const edit = message({type: 'edit', revision: revision(), action: {kind: 'cycle', ...cycle}});
  assert.equal(edit.result.accepted, true);
  loop('record');
  assert.deepEqual(lanes().transport.state.cycle, cycle);
  run(0.25); key('on', 48, 0); run(0.2); key('off', 48, 0);
  run(10);
  assert(lanes().transport.position >= 4 && lanes().transport.position < 6, 'wrapped at the drawn end');
  key('on', 55, 0); run(0.2); key('off', 55, 0); run(0.2);
  loop('stop');
  const doc = lanes().loop.document;
  assert.equal(doc.length, 24);
  assert.deepEqual(doc.cycle, [cycle.start, cycle.end]);
  assert.deepEqual(doc.layers.map(l => [l.take, l.active, l.notes.map(n => n.midi)]), [[1, false, [48]], [2, true, [55]]]);
  assert(doc.layers.every(l => l.notes.every(n => n.beat >= cycle.start && n.beat + n.duration <= cycle.end)));
  report.push('first recording: the empty ruler’s five-bar cycle stays set through Record, wrap and Stop, with a take on each pass');
}

// Keep two alternatives over a backing note. Use the worklet's capture bus, then the track menu's edit and
// inspect the note events delivered to the synthesizer for each choice.
{
  loop('clear');
  message({type: 'tempo', bpm: 120});
  assert.equal(control.load({version: 2, length: 4, layers: [
    {track: 0, notes: [{beat: 0.5, midi: 60, duration: 0.5, velocity: 0.7}]},
  ]}, now()).result, true);
  loop('addTrack');
  message({type: 'trackInstrument', track: 1, id: 'note-bass'});
  const armed = loop('arm', 1);
  queue.push({type: 'arm', track: armed.armed}, {type: 'select', track: 1, index: session.instruments.findIndex(i => i.id === armed.selection)});
  loop('loop', null, 1);
  loop('record');
  const live = (type, midi) => queue.push({type, track: 1, key: midi, velocity: 0.8, heard: heardAgo(0)});
  run(0.25); live('on', 43); run(0.2); live('off', 43);
  run(1.8); live('on', 50); run(0.2); live('off', 50);
  run(0.2); loop('stop');
  const takes = () => lanes().loop.document.layers.filter(layer => layer.track === 1);
  assert.deepEqual(takes().map(l => [l.take, l.active, l.notes.map(n => n.midi)]), [[1, false, [43]], [2, true, [50]]]);
  const verifyPlayback = expected => {
    loop('locate', null, 0);
    const from = batches.length;
    loop('play'); run(1.5); loop('stop');
    const notes = batches.slice(from).flatMap(b => b.ops.filter(o => o.type === 'noteOn'));
    assert.deepEqual(notes.filter(n => n.track === 1).map(n => n.midi), [expected]);
    assert.deepEqual(notes.filter(n => n.track === 0).map(n => n.midi), [60]);
  };
  verifyPlayback(50);
  const selected = message({type: 'edit', revision: revision(), action: {kind: 'chooseTake', group: takes()[0].group, take: 1}});
  assert.equal(selected.result.accepted, true);
  verifyPlayback(43);
  report.push('cycle recording: the two performances remain separate, the engine plays only the selected bass note with the backing note, and choosing Take 1 changes playback');
}

// ===== Export MIDI (docs/web/WEB-EXPORT.md): the fixture's song in a song control of its own, exported here in
// WebAssembly; the bytes must be the desktop's (tests/web/fixtures/midi-export.mid, which
// rust/native-audio/tests/midi_export.rs holds the desktop and the native web export to).
{
  const fixture = JSON.parse(readFileSync(new URL('fixtures/midi-export-song.json', import.meta.url), 'utf8'));
  const desktopBytes = new Uint8Array(readFileSync(new URL('fixtures/midi-export.mid', import.meta.url)));
  const song = createSongControl(core, {now: 0, selection: fixture.selection});
  const empty = song.exportMidi({name: fixture.name, instruments: fixture.instruments, kits: fixture.kits}, 0);
  assert.equal(empty.error, 'Record something before exporting.');
  assert.equal(song.load(fixture.document, 0).result, true, 'the song loads');
  for (const m of fixture.messages) { const out = song.message(m, 0); assert(out.handled && !out.error, m.type + ': ' + out.error); }
  const out = song.exportMidi({name: fixture.name, instruments: fixture.instruments, kits: fixture.kits}, 0);
  assert.equal(out.error, null);
  assert.equal(out.result.file, 'Night drive.mid');
  const bytes = Uint8Array.from(out.result.bytes);
  assert.equal(bytes.length, desktopBytes.length, 'the MIDI file is the desktop\'s length');
  assert.deepEqual(bytes, desktopBytes, 'the MIDI file is the desktop\'s, byte for byte');
  const portable = song.saveSong(0).result;
  assert.equal(portable.version, 8);
  assert.deepEqual(gates(song.message({type: 'loop', action: 'mute', track: 3, value: 0}, 1)), [gate(0)]);
  const opened = song.openSong(portable, 1);
  assert.deepEqual(gates(opened), [gate(1 << 3)], 'opening a file restores its saved mutes');
  // On a recorded song Undo restores the removed part and its strip together.
  const editSong = action => song.message({type: 'loop', action, track: 3}, 1);
  assert.deepEqual(gates(editSong('removeTrack')), [gate(0, true)]);
  assert.deepEqual(gates(editSong('undo')), [gate(1 << 3)]);
  assert.equal(opened.error, null);
  assert.equal(opened.result, true);
  assert.equal(opened.tempo, portable.bpm);
  assert(opened.ops.some(op => op.type === 'strips'));
  assert.deepEqual(song.saveSong(1).result.drums, portable.drums);
  assert.deepEqual(Uint8Array.from(song.exportMidi(fixture, 1).result.bytes), desktopBytes);

  // Four tracks using source recordings, custom sounds and a rack. A web
  // edit must stay portable even for material the worklet cannot audition.
  portable.instruments[1] = 'custom-keys';
  portable.kinds = ['midi', 'midi', 'midi', 'audio'];
  portable.layers = portable.layers.filter(part => part.track !== 3);
  portable.layers.push({track: 3, notes: [], span: [2, 6], audio: {id: 'take_42', at: 1.5}});
  portable.sound = {tracks: [{}, {controls: {instrument: 'custom-keys', values: {k1: .73}}}, {}, {}]};
  portable.racks = {tracks: [null, {units: [{id: 'room', type: 'reverb', values: {mix: .12}}]}, null, null]};
  portable.mix.organ = {rotary: 'fast'};
  portable.mix.mixer.track0.extra = 'preserved';
  portable.mix.mixer.track0.pan = .45;
  portable.title = 'Interchange';
  assert.equal(song.openSong(portable, 2).error, null);
  assert.equal(song.lanes(2).mixer.track0.pan, .45);
  assert.equal(song.message({type: 'mixer', strip: 0, key: 'level', value: -6}, 2).error, null);
  assert.equal(song.message({type: 'renameTrack', track: 3, name: 'Field take'}, 2).error, null);
  const sound = structuredClone(portable.sound);
  sound.tracks[0] = {controls: {instrument: 'note-piano', values: {k1: .12}}};
  assert.equal(song.setSongSound(sound, 2).error, null);
  const saved = song.saveSong(2).result;
  assert.equal(saved.mix.mixer.track0.level, -6);
  assert.equal(saved.mix.mixer.track0.extra, 'preserved');
  assert.deepEqual(saved.mix.organ, portable.mix.organ);
  assert.equal(saved.title, 'Interchange');
  assert.equal(saved.names[3], 'Field take');
  assert.deepEqual(saved.layers.at(-1).audio, {id: 'take_42', at: 1.5});
  assert.equal(saved.instruments[1], 'custom-keys');
  assert.deepEqual(saved.sound, sound);
  assert.deepEqual(saved.racks, portable.racks);
  const invalid = structuredClone(saved);
  invalid.layers.at(-1).audio.id = '../asset';
  assert.match(song.openSong(invalid, 3).error, /invalid/);
  assert.match(song.openSong({...saved, version: 11}, 3).error, /unsupported/);
  assert.match(song.openSong({...saved, layers: [{...saved.layers[0], foreignEdit: 'future'}]}, 3).error, /unsupported field/);
  const retained = song.saveSong(3).result;
  assert.deepEqual({...retained, savedAt: saved.savedAt}, saved);
  const legacy = {version: 2, length: 4, layers: [{track: 0, notes: [{id: 1, beat: 0, duration: 1, midi: 60, velocity: .8}]}]};
  assert.equal(song.openSong(legacy, 3).selection, 'note-piano');
  assert.equal(song.lanes(3).transport.tempo, 100);
  assert.equal(song.lanes(3).mixer.track0.pan, 0);
  assert.equal(song.saveSong(3).result.title, undefined);
  assert.equal(song.message({type: 'loop', action: 'record'}, 4).error, null);
  assert.match(song.openSong(portable, 4).error, /Stop recording/);
  assert.match(song.saveSong(4).error, /Stop recording/);
  report.push('portable song: desktop MIDI preserved after reopening, mix and source assets survive edits, malformed replacements and active recording protected');
  song.free();
  report.push(`export MIDI: the fixture song's file in WebAssembly is the desktop's byte for byte (${bytes.length} bytes, ${out.result.file}); an empty song refused in the desktop's words`);
}

assert.deepEqual(refused, [], 'nothing refused');
assert.equal(session.refused, 0, 'the engine refused nothing');
// Reject malformed controls before numeric conversion can turn them into a valid, unintended routing.
for (const mask of [-1, 0.5, NaN, '1', 2 ** 32, 1 << (TRACKS + 1)]) assert.equal(session.apply(gate(mask)), false);
assert.equal(session.apply(gate(0, 1)), false);
assert.equal(session.apply(gate(1 << (TRACKS - 1))), true, 'the last track is valid');
assert.equal(session.apply(gate(0)), true);
assert.throws(() => new EngineSession({exports: {}}, RATE), /out of date/, 'an older engine cannot play muted tracks aloud');
report.push('mute gates: invalid masks refused and incompatible engines stopped before playback');
control.free(); session.free();
for (const line of report) console.log('PASS ' + line);
