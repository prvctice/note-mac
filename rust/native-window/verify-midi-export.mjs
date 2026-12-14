// Read-only acceptance of a native record/edit -> reopen -> Save dialog export.
// Decode each SMF track independently: a score importer may deliberately
// merge simultaneous same-pitch notes from different channels into one voice.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const [recordPath, reopenPath, midiPath, ...extra] = process.argv.slice(2);
assert(recordPath && reopenPath && midiPath && !extra.length,
  'Usage: node verify-midi-export.mjs <record-report.json> <reopen-report.json> <export.mid>');
const record = JSON.parse(readFileSync(recordPath)), reopen = JSON.parse(readFileSync(reopenPath));
for (const report of [record, reopen]) {
  assert.equal(report.success, true);
  assert.equal(report.window.controlThreadJoined, true);
  assert.equal(report.device.hardMuted, true);
  assert.equal(report.device.nonzeroOutputSamples, 0);
  for (const name of ['persistence', 'settingsPersistence']) {
    assert.equal(report[name].savedLatest, true);
    assert.equal(report[name].threadJoined, true);
    assert.equal(report[name].readError, null);
    assert.equal(report[name].writeError, null);
  }
  for (const key of ['queued', 'callbacks', 'timers', 'heldVoices', 'logicalVoices', 'lights', 'leases', 'renderVoices', 'forcedLeaseTeardown']) {
    assert.equal(report.cleanup[key], 0, key);
  }
  assert.equal(report.cleanup.rendererAlive, false);
}
assert.equal(reopen.persistence.restored, true);
assert.equal(reopen.persistence.written, 0);
assert.deepEqual(reopen.looper.notes, record.looper.notes);
assert.equal(reopen.looper.tempo, record.looper.tempo);
const bytes = readFileSync(midiPath);
assert.equal(bytes.toString('ascii', 0, 4), 'MThd');
assert.equal(bytes.readUInt32BE(4), 6);
assert.equal(bytes.readUInt16BE(8), 1);
assert.equal(bytes.readUInt16BE(10), 3);
const ppq = bytes.readUInt16BE(12);
assert.equal(ppq, 960);
let pos = 14;
const tracks = [];
function vlq(end) {
  let value = 0;
  for (let i=0; i<4; i++) {
    assert(pos < end);
    const b = bytes[pos++]; value = value*128 + (b&127);
    if (!(b&128)) return value;
  }
  assert.fail('Invalid MIDI variable-length quantity');
}
for (let track=0; track<3; track++) {
  assert.equal(bytes.toString('ascii', pos, pos+4), 'MTrk'); pos += 4;
  const end = pos+4+bytes.readUInt32BE(pos); pos += 4;
  assert(end <= bytes.length);
  const events=[]; let tick=0;
  while(pos<end) {
    tick += vlq(end);
    const status=bytes[pos++];
    if(status===255) {
      const type=bytes[pos++], length=vlq(end);
      assert(pos+length<=end);
      events.push({tick,type,data:[...bytes.subarray(pos,pos+length)]}); pos+=length;
    } else {
      assert([8,9,12].includes(status>>4), 'Unexpected exported MIDI status');
      const a=bytes[pos++], b=(status>>4)===12 ? null : bytes[pos++];
      assert(a<128 && (b===null || b<128));
      events.push({tick,status,a,b});
    }
  }
  assert.equal(pos,end);
  assert.equal(events.at(-1).type,47);
  assert.equal(events.at(-1).tick,Math.round(reopen.looper.state.beats*ppq));
  tracks.push(events);
}
assert.equal(pos,bytes.length);
const tempo=tracks[0].find(e=>e.type===81).data;
assert.equal(tempo[0]*65536+tempo[1]*256+tempo[2],Math.round(60000000/reopen.looper.tempo));
for (const track of [0,1]) {
  const events=tracks[track+1];
  assert.equal(Buffer.from(events.find(e=>e.type===3).data).toString(), `Track ${track+1} · Glass`);
  assert.equal(Buffer.from(events.find(e=>e.type===4).data).toString(), 'Glass');
  assert.deepEqual(events.filter(e=>e.status!==undefined && (e.status>>4)===12), [{tick:0,status:192+track,a:8,b:null}]);
  const notes=reopen.looper.notes.filter(n=>n.track===track && n.active!==false && !n.draft && !n.open);
  const expected=notes.flatMap(n=>[
    {tick:Math.round(n.beat*ppq),status:144+track,a:n.midi,b:Math.max(1,Math.round(n.velocity*127))},
    {tick:Math.round(Math.min(n.beat+n.duration,reopen.looper.state.beats)*ppq),status:128+track,a:n.midi,b:0},
  ]).sort((a,b)=>a.tick-b.tick || a.status-b.status);
  assert.deepEqual(events.filter(e=>e.status!==undefined && [8,9].includes(e.status>>4)),expected);
}
console.log('PASS native MIDI export: two independently editable tracks, overlapping same-pitch notes, edited timing/duration/velocity, tempo, instrument names/programs, reopen identity and clean shutdown.');
