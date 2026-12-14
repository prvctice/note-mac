// Compare musical placement with the control owner's audio-clock input trace.
// Throttled WebView waits are deliberately not treated as note durations.
import assert from 'node:assert/strict';
export function verifyLinearTiming(result,native) {
 const inputs=native.window.inputEvents.filter(e=>e.kind==='input');
 const at=test=>{const e=inputs.find(e=>test(e.command));assert(e,'Native linear recording input trace');assert(Number.isFinite(e.audioTime));return e.audioTime;};
 const pianoOn=at(c=>c.startsWith('PositionedOn { midi: 60,'));
 const switchAt=at(c=>c==='Loop(Arm(1.0))');
 const feltOn=at(c=>c.startsWith('PositionedOn { midi: 67,'));
 const feltOff=at(c=>c==='Off(67)');
 const piano=result.expected.notes.find(n=>n.track===0),felt=result.expected.notes.find(n=>n.track===1);
 assert(piano&&felt);const beatsPerSecond=result.expected.tempo/60,tolerance=native.clock.tickMs/1000*beatsPerSecond;
 const expected={pianoDuration:(switchAt-pianoOn)*beatsPerSecond,feltBeat:(feltOn-pianoOn)*beatsPerSecond,feltDuration:(feltOff-feltOn)*beatsPerSecond};
 const actual={pianoDuration:piano.duration,feltBeat:felt.beat,feltDuration:felt.duration};
 for(const key of Object.keys(expected))assert(Math.abs(actual[key]-expected[key])<=tolerance,`${key}: recorded placement agrees with the native audio clock`);
 assert.equal(piano.beat,0);assert(feltOn>switchAt&&feltOff>feltOn,'Continuous forward input timing');
 return {expected,actual,toleranceBeats:tolerance,source:'Native audio-clock command timestamps; one control tick tolerance, not a latency benchmark'};
}
