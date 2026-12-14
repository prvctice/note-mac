// The approved mock's drum machine (docs/drums/mock/drums-mock.js DATA and SONG) as a real DrumMachine and as the edits
// that build it: A1, A2 (32 steps, the closed hat on its own 12), A3 (the fill), B1, the 24-bar song, Perc muted, the
// snare's sound. Stills and tests load it to compare the panel with the approved pictures.
const VOICES = ['Kick', 'Rim', 'Snare', 'Clap', 'Closed hat', 'Open hat', 'Low tom', 'Mid tom', 'High tom', 'Crash', 'Ride', 'Perc'];
const s = (at, v, x = {}) => ({at, v, ...x});
const twice = (hits, extra = []) => [...hits, ...hits.map(h => ({...h, at: h.at + 16, cond: undefined})), ...extra];
const DATA = {
  1: {length: 32, own: {'Closed hat': 12}, rows: {
    'Kick': twice([s(0, 1), s(7, .55, {nudge: -.18}), s(10, .9, {lock: true}), s(13, .5, {chance: .7})]),
    'Rim': twice([s(6, .45), s(14, .38, {cond: {kind: 'ratio', a: 1, b: 2}})]),
    'Snare': twice([s(4, 1), s(12, .95)], [s(14, .6, {chance: .65, ratchet: 2, nudge: .25}), s(28, .45), s(29, .6), s(30, .8), s(31, 1, {ratchet: 2})]),
    'Clap': twice([s(4, .72), s(12, .78, {lock: true})]),
    'Closed hat': [.9, .38, .66, .42, .86, .36, .7, .44, .9, .4, .64, .5].map((v, i) => s(i, v, i === 11 ? {ratchet: 3} : {})),
    'Open hat': twice([s(2, .6, {chance: .6}), s(10, .66)]),
    'Low tom': [s(31, .9)], 'Mid tom': [s(30, .75)], 'High tom': [s(29, .7)],
    'Crash': [s(0, .85, {cond: {kind: 'first'}})],
    'Perc': twice([s(3, .55), s(7, .5), s(11, .6)]),
  }},
  0: {length: 16, own: {}, rows: {
    'Kick': [s(0, 1), s(8, .8), s(10, .7)], 'Snare': [s(4, .9), s(12, .9)],
    'Closed hat': [0, 2, 4, 6, 8, 10, 12, 14].map(i => s(i, i % 4 ? .45 : .8)), 'Perc': [s(6, .5)],
  }},
  2: {length: 16, own: {}, rows: {
    'Kick': [s(0, 1), s(8, .9), s(10, .7)], 'Snare': [s(4, 1), s(12, .9), s(13, .5), s(14, .7), s(15, .9, {ratchet: 2})],
    'Clap': [s(12, .8)], 'Closed hat': [0, 2, 4, 6, 8, 10].map(i => s(i, i % 4 ? .4 : .7)),
    'Low tom': [s(14, .8), s(15, .9)], 'Mid tom': [s(13, .8)], 'High tom': [s(12, .8)],
  }},
  16: {length: 16, own: {}, rows: {
    'Kick': [s(0, 1), s(3, .6), s(8, .9), s(11, .6)], 'Clap': [s(4, .8), s(12, .85)],
    'Ride': [0, 2, 4, 6, 8, 10, 12, 14].map(i => s(i, i % 4 ? .5 : .75)), 'Perc': [s(6, .5), s(14, .5)],
  }},
};
const A1 = 0, A2 = 1, A3 = 2, B1 = 16;
export const SONG = [A2, A2, A2, A1, A2, A2, A2, A3, B1, B1, B1, B1, B1, B1, A1, A3, A2, A2, A2, A1, A2, A2, A1, A3];

function step(h) {
  const out = {at: h.at, velocity: h.v};
  if (h.chance) out.probability = Math.round(h.chance * 100);
  if (h.ratchet) out.ratchet = h.ratchet;
  if (h.nudge) out.nudge = Math.round(h.nudge * 240);
  if (h.cond) out.condition = h.cond;
  if (h.lock) out.locks = {tune: -3};
  return out;
}
function pattern(slot) {
  const d = DATA[slot];
  return {slot, length: d.length, swing: 56, lanes: VOICES.map(v => {
    const lane = {};
    if (d.own[v]) lane.length = d.own[v];
    const steps = (d.rows[v] || []).map(step).sort((a, b) => a.at - b.at);
    if (steps.length) lane.steps = steps;
    return lane;
  })};
}
const voice = i => ({level: 0.8, pan: 0, tune: 0, decay: 0.5, tone: 0.5, drive: 0, mute: i === 11, solo: false, choke: i === 4 || i === 5 ? 1 : 0});
const SNARE = {tune: -2, decay: .55, tone: .62, drive: .18, level: .74, pan: -.12};

/** The machine, in normal form. */
export function mockMachine() {
  const voices = VOICES.map((_, i) => ({...voice(i), ...(i === 2 ? SNARE : {})}));
  return {kit: 'note-kit-basement', mode: 'pattern', selected: A2, seed: 0x5eed, accent: 0.25, voices,
    patterns: [A1, A2, A3, B1].map(pattern), chain: SONG};
}
/** The same machine as edits (for an engine that starts empty): one gesture. */
export function mockEdits() {
  const edits = [];
  for (const slot of [A1, A2, A3, B1]) edits.push({kind: 'paste', to: slot, pattern: pattern(slot)});
  // The picture's A3 goes by its name.
  edits.push({kind: 'setName', pattern: A3, name: 'Fill'});
  edits.push({kind: 'setVoice', voice: 11, change: {mute: true}});
  edits.push({kind: 'setVoice', voice: 2, change: SNARE});
  for (let b = 0; b < SONG.length; b++) edits.push({kind: 'setChain', bar: b, bars: 1, pattern: SONG[b]});
  edits.push({kind: 'select', pattern: A2});
  return edits;
}
