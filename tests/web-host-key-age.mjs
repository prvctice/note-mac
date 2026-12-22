// A key's age on the web (src/web/host.js, docs/web/WEB-SPEED.md, "Latency and recovery details"): the desktop interface sends each live
// note's On and Off with `age` (src/desktop/client.ts: ms since the key or pointer event, 0-1000), and the web host
// stamps the note where it was played: `heard` (when the player heard the music, which recording takes) is reckoned
// from the event's moment, not from when the main thread got round to the command. Before, the host ignored `age`.
// Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/web-host-key-age.mjs
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION as BRIDGE} from '../src/platform/protocol.generated.js';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';

const {createWebHost} = await hostModule();
const rig = installWebHostRig();
// The messages the host hands the song control (the interface core's note_web_control_call, kind 1), read as it reads
// them: a live pad's `heard` is where the control records it.
const controlMessages = [];
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = async (...args) => {
  const made = await instantiate(...args), instance = made.instance ?? made, x = instance.exports;
  if (typeof x.note_web_control_call !== 'function') return made;
  let input = 0;
  const exports = {...x,
    note_web_control_input: (handle, length) => (input = x.note_web_control_input(handle, length)),
    note_web_control_call: (handle, kind, at, length) => {
      if (kind === 1 && length) controlMessages.push(JSON.parse(new TextDecoder().decode(new Uint8Array(x.memory.buffer, input, length))));
      return x.note_web_control_call(handle, kind, at, length);
    }};
  return made.instance ? {...made, instance: {exports}} : {exports};
};
const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
rig.gesture('keydown'); rig.allow(); await rig.settle();
rig.context().currentTime = 5;
const send = message => host.invoke('desktop_command', {version: BRIDGE, message});
const last = type => rig.posted.filter(m => m.type === type).at(-1);

await send({type: 'on', midi: 60, velocity: 0.7, x: null, y: null});
const fresh = last('on').heard;
await send({type: 'off', midi: 60});
const freshOff = last('off').heard;
await send({type: 'on', midi: 62, velocity: 0.7, x: null, y: null, age: 30});
const aged = last('on').heard;
await send({type: 'off', midi: 62, age: 40});
const agedOff = last('off').heard;
assert.ok(Number.isFinite(fresh) && Number.isFinite(aged), `stamped: ${fresh} ${aged}`);
const earlier = (fresh - aged) * 1000, earlierOff = (freshOff - agedOff) * 1000;
console.log(`a key 30 ms old is heard ${earlier.toFixed(1)} ms earlier; a key-up 40 ms old ${earlierOff.toFixed(1)} ms earlier`);
assert.ok(Math.abs(earlier - 30) < 3, 'an On is stamped where its key was pressed');
assert.ok(Math.abs(earlierOff - 40) < 3, 'an Off where its key was let go');
// An age the page did not send, or one that is not a number, stamps now; one past a second is held to a second (as
// the desktop session does).
await send({type: 'on', midi: 64, velocity: 0.7, x: null, y: null, age: 'soon'});
assert.ok(Math.abs(last('on').heard - fresh) * 1000 < 3, 'a bad age stamps now');
// (The page's clock must be past a second for that: a stamp never goes before it began.)
while (performance.now() < 1500) await new Promise(r => setTimeout(r, 50));
await send({type: 'on', midi: 65, velocity: 0.7, x: null, y: null, age: 9000});
assert.ok(Math.abs((fresh - last('on').heard) * 1000 - 1000) < 3, 'an age past a second is held to a second');
// A live drum pad carries its age too (desktop protocol 42): the control is handed it heard where it was played.
const pads = () => controlMessages.filter(m => m.type === 'drumHit');
await send({type: 'drumHit', pad: 38, velocity: 0.9});
const freshPad = pads().at(-1).heard;
await send({type: 'drumHit', pad: 38, velocity: 0.9, age: 30});
const agedPad = pads().at(-1).heard;
assert.ok(Number.isFinite(freshPad) && Number.isFinite(agedPad), `pads stamped: ${freshPad} ${agedPad}`);
const earlierPad = (freshPad - agedPad) * 1000;
console.log(`a pad hit 30 ms old is heard ${earlierPad.toFixed(1)} ms earlier`);
assert.ok(Math.abs(earlierPad - 30) < 3, 'a pad hit is stamped where it was played');
await send({type: 'drumHit', pad: 38, velocity: 0.9, age: 9000});
assert.ok(Math.abs((freshPad - pads().at(-1).heard) * 1000 - 1000) < 3, 'a pad age past a second is held to a second');
console.log('PASS the web host stamps a key where it was played (its age), as the desktop does');
process.exit(0);
