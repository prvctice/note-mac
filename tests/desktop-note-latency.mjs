// Key-to-engine delay on the desktop bridge (perf-1 F5, second state-machine pass): a live note is sent at once, never
// held behind an unrelated command's reply on the one-in-flight input lane, and carries its age (how long ago the key
// or pointer event happened, on the page's clock) so the engine records it where it was played.
// Headless: a fake Tauri bridge (tests/lib/node-desktop.mjs) whose mixer command answers after 40 ms, as a slow command
// would. Prints the measured delays. Nothing opens a window, nothing sounds.
// Run after `npm run build:ts`: node tests/desktop-note-latency.mjs
import assert from 'node:assert/strict';
import {nodeDesktop} from './lib/node-desktop.mjs';

const SLOW_MS = 40;
const sent = [];
/** Each command's start and end on the native side, in order (`start on61`, `end on61`, …; the earlier blocks' mixer
    moves are left out where they finish late). */
const handled = [];
/** Commands whose reply takes `ms` (a type, or a type and key: `on61`). */
const slow = new Map();
const desk = await nodeDesktop({answer: {
  async desktop_command(args) {
    const m = args.message, name = m.type + (m.midi ?? '');
    sent.push({type: m.type, at: performance.now(), message: m});
    handled.push('start ' + name);
    const ms = m.type === 'mixer' ? SLOW_MS : slow.get(name) ?? slow.get(m.type);
    if (ms) await new Promise(r => setTimeout(r, ms));
    handled.push('end ' + name);
    return null;
  },
}});
await desk.poll();
const client = await import('../src/desktop/client.js');

// A slow command in flight (a mixer move whose reply takes 40 ms), then a chord of three keys and their releases.
const delays = [];
void client.desktopSend({type: 'mixer', strip: 'master', key: 'level', value: -3});
await new Promise(r => setTimeout(r, 2));
const pressed = performance.now();
const notes = [60, 64, 67];
const replies = [];
for (const midi of notes) replies.push(client.desktopSend({type: 'on', midi, velocity: 0.7, x: null, y: null}));
for (const midi of notes) replies.push(client.desktopSend({type: 'off', midi}));
await Promise.all(replies);
for (const s of sent.filter(s => s.type === 'on' || s.type === 'off')) delays.push(s.at - pressed);
const worst = Math.max(...delays), first = delays[0];
console.log(`key to engine with a ${SLOW_MS} ms command in flight: first note ${first.toFixed(1)} ms, worst of ${delays.length} ${worst.toFixed(1)} ms`);
// The notes keep their own order (an on before its off).
assert.deepEqual(sent.filter(s => s.type === 'on' || s.type === 'off').map(s => s.type + s.message.midi),
  ['on60', 'on64', 'on67', 'off60', 'off64', 'off67'], 'notes in the order played');
assert.ok(worst < SLOW_MS / 2, `a note waited on the mixer's reply: ${worst.toFixed(1)} ms`);
console.log('PASS a live note is sent without waiting on an unrelated command');

// Its age: the time since its input event, measured as it leaves (the engine records the note that much earlier).
{
  sent.length = 0;
  void client.desktopSend({type: 'mixer', strip: 'master', key: 'level', value: -4});
  while (performance.now() < 30) await new Promise(r => setTimeout(r, 5));
  globalThis.event = {timeStamp: performance.now() - 25};
  const reply = client.desktopSend({type: 'on', midi: 72, velocity: 0.5, x: null, y: null});
  globalThis.event = undefined;
  await reply;
  const on = sent.find(s => s.type === 'on');
  assert.ok(on.message.age >= 25 && on.message.age < 25 + SLOW_MS / 2, `age ${on.message.age}`);
  console.log(`a key event 25 ms before the send arrives with age ${on.message.age.toFixed(1)} ms`);
  await client.desktopSend({type: 'off', midi: 72});
}
console.log('PASS a note carries the age of its input event');

// A live drum pad carries its age the same way (desktop protocol 42): the engine records the hit where it was played.
{
  sent.length = 0;
  void client.desktopSend({type: 'mixer', strip: 'master', key: 'level', value: -5});
  globalThis.event = {timeStamp: performance.now() - 25};
  const reply = client.desktopSend({type: 'drumHit', pad: 38, velocity: 0.9});
  globalThis.event = undefined;
  await reply;
  const hit = sent.find(s => s.type === 'drumHit');
  assert.ok(typeof hit.message.age === 'number' && hit.message.age >= 25 && hit.message.age < 25 + SLOW_MS / 2, `pad age ${hit.message.age}`);
  console.log(`a pad hit 25 ms before the send arrives with age ${hit.message.age.toFixed(1)} ms`);
}
console.log('PASS a pad hit carries the age of its input event');

// A note never overtakes a command a note may not pass (a transport or instrument command) sent before it, nor does that
// command overtake a note sent before it, even while the note lane is busy: each is taken only once the other has
// answered. (Two commands in flight at once may be handled in either order by the native side.)
{
  handled.length = 0;
  slow.set('on61', 20); slow.set('loop', SLOW_MS);
  const a = client.desktopSend({type: 'on', midi: 61, velocity: 0.5, x: null, y: null});
  await new Promise(r => setTimeout(r, 2));
  const record = client.desktopSend({type: 'loop', command: 'record'});
  await new Promise(r => setTimeout(r, 2));
  const b = client.desktopSend({type: 'on', midi: 62, velocity: 0.5, x: null, y: null});
  await Promise.all([a, record, b]);
  assert.deepEqual(handled.filter(h => !h.endsWith('mixer')), ['start on61', 'end on61', 'start loop', 'end loop', 'start on62', 'end on62'],
    'a note and a transport command keep the order they were sent in');
  slow.clear();
  await client.desktopSend({type: 'off', midi: 61});
  await client.desktopSend({type: 'off', midi: 62});
}
// A note held behind such a command on the input lane is not overtaken by a later note either.
{
  handled.length = 0;
  slow.set('loop', SLOW_MS);
  const record = client.desktopSend({type: 'loop', command: 'record'});
  const on = client.desktopSend({type: 'on', midi: 63, velocity: 0.5, x: null, y: null});
  const off = client.desktopSend({type: 'off', midi: 63});
  await Promise.all([record, on, off]);
  assert.deepEqual(handled.filter(h => !h.endsWith('mixer')), ['start loop', 'end loop', 'start on63', 'end on63', 'start off63', 'end off63']);
  slow.clear();
}
console.log('PASS a note and a transport command never overtake each other');
process.exit(0);
