/* The drum machine's model on the page: the same data the native side owns (rust/src/drum_machine.rs, through the
   generated types), read by the panel, and its edits applied here exactly as DrumMachine::apply applies them. Two uses:
   the in-memory client (drum-client.ts) is the whole engine for tests and until the native protocol answers, and the
   desktop client predicts an edit's result so a paint shows at once, before the native state comes back.

   Pure data and pure functions: no DOM, no clocks. applyEdit never changes its input; it returns the next machine, or
   null when the edit changes nothing or is refused (as apply's None). Every machine it returns is normal: default fields
   left out, as the Rust side serializes them, so two machines compare by their JSON. */
import type {DrumMachine, DrumPattern, DrumLane, DrumStep, DrumVoice, DrumEdit, DrumCondition, DrumLockParam, DrumLocks,
  DrumStepChange, DrumView, DrumStrip, DrumPadSample, DrumKitSound} from '../platform/protocol.generated.js';

export type {DrumMachine, DrumPattern, DrumLane, DrumStep, DrumVoice, DrumEdit, DrumCondition, DrumLockParam, DrumLocks, DrumView, DrumStrip,
  DrumPadSample, DrumKitSound};

export const VOICES = 12;
/** Each voice's General MIDI note, in pad order (drum_machine.rs PADS). */
export const PADS: readonly number[] = [36, 37, 38, 39, 42, 46, 41, 45, 48, 49, 51, 56];
export const VOICE_NAMES: readonly string[] = ['Kick', 'Rim', 'Snare', 'Clap', 'Closed hat', 'Open hat', 'Low tom', 'Mid tom', 'High tom', 'Crash', 'Ride', 'Perc'];
/** The families the grid separates with a gap (never a colour): kick to clap, hats, toms, cymbals and perc. */
export const FAMILY: readonly number[] = [0, 0, 0, 0, 1, 1, 2, 2, 2, 3, 3, 3];
export const BANKS = 'ABCDEFGH';
export const BANK_PATTERNS = 16;
export const SLOTS = BANKS.length * BANK_PATTERNS;
export const MAX_STEPS = 64;
export const STEP_TICKS = 240;
export const MAX_NUDGE = 230;
export const RATES: readonly number[] = [0.5, 0.75, 1, 1.5, 2];
export const MIN_SWING = 50, MAX_SWING = 75;
export const MAX_RATCHET = 8;
export const MAX_CHAIN = 1024;
export const DEFAULT_VELOCITY = 0.8;
export const DEFAULT_KIT = 'note-kit-basement';
/** The longest pattern name, in characters (drum_machine.rs MAX_NAME). */
export const MAX_NAME = 24;
const HAT_CHOKE = 1, MAX_CHOKE = 8;
const LOCK_RANGE: Record<DrumLockParam, [number, number]> = {tune: [-24, 24], pan: [-1, 1], decay: [0, 1], tone: [0, 1], drive: [0, 1], level: [0, 1]};
export const LOCK_PARAMS: readonly DrumLockParam[] = ['tune', 'decay', 'tone', 'drive', 'level', 'pan'];

/** The drums' mixer strip (drum_machine.rs DrumStrip): absent from a machine at its defaults. */
export const DEFAULT_STRIP: Readonly<DrumStrip> = {level: 0, pan: 0, mute: false, solo: false};
export const STRIP_LEVEL: readonly [number, number] = [-60, 6];
export const stripOf = (m: DrumMachine | null): DrumStrip => ({...DEFAULT_STRIP, ...(m?.strip || {})});
/** A slot's name: bank letter and number, A1 … H16. */
export function slotName(slot: number): string { return BANKS[Math.floor(slot / BANK_PATTERNS)] + (slot % BANK_PATTERNS + 1); }
/** A pattern name as stored (drum_machine.rs sanitize_name): control characters become spaces, runs of spaces one,
    trimmed, at most 24 characters; null when nothing is left (the pattern goes by its slot label). */
export function sanitizeName(name: unknown): string | null {
  if (typeof name !== 'string') return null;
  let out = '';
  for (const ch of name) {
    const c = /\p{Cc}/u.test(ch) ? ' ' : ch;
    if (c === ' ' && (out === '' || out.endsWith(' '))) continue;
    out += c;
  }
  out = Array.from(out.replace(/ +$/, '')).slice(0, MAX_NAME).join('').replace(/ +$/, '');
  return out || null;
}
/** A pad sample's display name as stored (drum_machine.rs sample_name): as a pattern name, at most 64 characters. */
export function sampleName(name: unknown): string | null {
  if (typeof name !== 'string') return null;
  let out = '';
  for (const ch of name) {
    const c = /\p{Cc}/u.test(ch) ? ' ' : ch;
    if (c === ' ' && (out === '' || out.endsWith(' '))) continue;
    out += c;
  }
  out = Array.from(out.replace(/ +$/, '')).slice(0, 64).join('').replace(/ +$/, '');
  return out || null;
}
/** A usable pad sample (drum_machine.rs PadSample::new): a SHA-256 hash and a display name. */
function padSample(s: DrumPadSample | null | undefined): DrumPadSample | null {
  if (!s || typeof s.hash !== 'string' || !/^[0-9a-f]{64}$/.test(s.hash)) return null;
  const name = sampleName(s.name);
  return name ? {hash: s.hash, name} : null;
}
/** The user sample voice `voice` plays (DrumMachine::voice_sample), if any. */
export function voiceSample(m: DrumMachine | null, voice: number): DrumPadSample | null {
  const i = m?.voices[voice]?.sample;
  return i == null ? null : m?.samples?.[i] ?? null;
}
/** A pattern's label: its own name, or its slot's. */
export const patternLabel = (p: DrumPattern): string => p.name || slotName(p.slot);
export const bankOf = (slot: number): number => Math.floor(slot / BANK_PATTERNS);

const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const clamp = (v: number, lo: number, hi: number): number | null => finite(v) ? Math.min(hi, Math.max(lo, v)) : null;
const whole = (v: unknown, lo: number, hi: number): v is number => finite(v) && Number.isInteger(v) && v >= lo && v <= hi;

export function defaultVoice(index: number): DrumVoice {
  return {level: 0.8, pan: 0, tune: 0, decay: 0.5, tone: 0.5, drive: 0, mute: false, solo: false, choke: index === 4 || index === 5 ? HAT_CHOKE : 0};
}
export function blankPattern(slot: number, length = 16): DrumPattern {
  return {slot, length, swing: MIN_SWING, lanes: Array.from({length: VOICES}, () => ({}))};
}
export function blankMachine(): DrumMachine {
  return {kit: DEFAULT_KIT, mode: 'pattern', selected: 0, seed: 0x5eed, accent: 0.25, voices: Array.from({length: VOICES}, (_, i) => defaultVoice(i)), patterns: []};
}
export function newStep(at: number): DrumStep { return {at, velocity: DEFAULT_VELOCITY}; }

// ===== Normal form: defaults left out, as serde skips them.
function normalStep(s: DrumStep): DrumStep {
  const out: DrumStep = {at: s.at, velocity: s.velocity};
  if (s.probability != null && s.probability !== 100) out.probability = s.probability;
  if (s.ratchet != null && s.ratchet !== 1) out.ratchet = s.ratchet;
  if (s.nudge) out.nudge = s.nudge;
  if (s.condition && s.condition.kind !== 'always') out.condition = s.condition;
  const locks = normalLocks(s.locks);
  if (locks) out.locks = locks;
  if (s.flam) out.flam = true;
  return out;
}
function normalLocks(l: DrumLocks | undefined): DrumLocks | undefined {
  if (!l) return undefined;
  const out: DrumLocks = {};
  for (const p of LOCK_PARAMS) if (finite(l[p])) out[p] = l[p];
  return Object.keys(out).length ? out : undefined;
}
function normalLane(l: DrumLane): DrumLane {
  const out: DrumLane = {};
  if (l.length != null) out.length = l.length;
  if (l.rate != null && l.rate !== 1) out.rate = l.rate;
  if (l.swing != null) out.swing = l.swing;
  const steps = (l.steps || []).map(normalStep).sort((a, b) => a.at - b.at);
  if (steps.length) out.steps = steps;
  return out;
}
function normalPattern(p: DrumPattern): DrumPattern {
  const out: DrumPattern = {slot: p.slot, length: p.length, swing: p.swing, lanes: []};
  const name = sanitizeName(p.name);
  if (name) out.name = name;
  const accents = [...new Set(p.accents || [])].sort((a, b) => a - b);
  if (accents.length) out.accents = accents;
  out.lanes = Array.from({length: VOICES}, (_, i) => normalLane(p.lanes[i] || {}));
  // Field order as serde writes it.
  return {slot: out.slot, ...(out.name ? {name: out.name} : {}), length: out.length, swing: out.swing,
    ...(out.accents ? {accents: out.accents} : {}), lanes: out.lanes};
}
export function isBlank(p: DrumPattern): boolean { return JSON.stringify(normalPattern(p)) === JSON.stringify(blankPattern(p.slot)); }
/** A machine in normal form (the shape the native side publishes). */
export function normalMachine(m: DrumMachine): DrumMachine {
  const out: DrumMachine = {kit: m.kit, mode: m.mode, selected: m.selected, seed: m.seed, accent: m.accent, voices: m.voices.map(v => ({...v})), patterns: []};
  // The sample table: only what the voices use, in voice order (DrumMachine::tidy).
  const samples: DrumPadSample[] = [];
  out.voices.forEach((v, i) => {
    const s = voiceSample(m, i);
    if (!s) { delete v.sample; return; }
    let at = samples.findIndex(x => x.hash === s.hash && x.name === s.name);
    if (at < 0) { samples.push({hash: s.hash, name: s.name}); at = samples.length - 1; }
    v.sample = at;
  });
  if (m.fillEvery != null) out.fillEvery = m.fillEvery;
  out.patterns = m.patterns.map(normalPattern).filter(p => !isBlank(p)).sort((a, b) => a.slot - b.slot);
  const chain = [...(m.chain || [])];
  while (chain.length && chain[chain.length - 1] == null) chain.pop();
  if (chain.length) out.chain = chain;
  const s = stripOf(m), strip: DrumStrip = {level: s.level, pan: s.pan, mute: s.mute, solo: s.solo, ...(s.reverb ? {reverb: s.reverb} : {}), ...(s.lowCut ? {lowCut: s.lowCut} : {})};
  const plain = JSON.stringify(strip) === JSON.stringify(DEFAULT_STRIP);
  // Field order as serde writes it, so JSON comparisons hold.
  return {kit: out.kit, mode: out.mode, selected: out.selected, seed: out.seed, accent: out.accent,
    ...(out.fillEvery != null ? {fillEvery: out.fillEvery} : {}), voices: out.voices, patterns: out.patterns, ...(out.chain ? {chain: out.chain} : {}),
    ...(plain ? {} : {strip}), ...(samples.length ? {samples} : {})};
}
export const sameMachine = (a: DrumMachine | null, b: DrumMachine | null): boolean => JSON.stringify(a) === JSON.stringify(b);

// ===== Reading
/** The pattern in a slot: the stored one, or a blank one. */
export function patternOf(m: DrumMachine | null, slot: number): DrumPattern {
  return m?.patterns.find(p => p.slot === slot) || blankPattern(slot, m?.barSteps || 16);
}
export function stored(m: DrumMachine | null, slot: number): boolean { return !!m?.patterns.some(p => p.slot === slot); }
/** The drums have a beat to play (DrumMachine::has_beat): Pattern mode, the selected pattern holds a step; Song mode, a
    pattern the chain plays does. Only the in-memory engine asks (memory client); on desktop the looper publishes it. */
export function hasBeat(m: DrumMachine | null): boolean {
  const holds = (slot: number): boolean => !!m?.patterns.find(p => p.slot === slot)?.lanes.some(l => (l.steps || []).length > 0);
  if (!m) return false;
  return m.mode === 'song' ? (m.chain || []).some(s => s != null && holds(s)) : holds(m.selected);
}
export const laneLength = (p: DrumPattern, voice: number): number => p.lanes[voice]?.length ?? p.length;
export const laneRate = (p: DrumPattern, voice: number): number => p.lanes[voice]?.rate ?? 1;
export function stepAt(p: DrumPattern, voice: number, at: number): DrumStep | null {
  return p.lanes[voice]?.steps?.find(s => s.at === at) || null;
}
/** The voices that sound: unmuted, and soloed when any voice is. */
export function audible(m: DrumMachine, voice: number): boolean {
  const v = m.voices[voice];
  return !!v && !v.mute && (v.solo || !m.voices.some(x => x.solo));
}
/** The slots the song's chain uses, in order of first use. */
export function chainSlots(m: DrumMachine | null): number[] {
  const out: number[] = [];
  for (const s of m?.chain || []) if (s != null && !out.includes(s)) out.push(s);
  return out;
}
/** The first slot nothing uses (DrumMachine::free_slot). */
export function freeSlot(m: DrumMachine): number | null {
  for (let s = 0; s < SLOTS; s++) if (!stored(m, s) && s !== m.selected && !(m.chain || []).includes(s)) return s;
  return null;
}

// ===== Words
const ordinal = (n: number): string => n + (n % 10 === 1 && n % 100 !== 11 ? 'st' : n % 10 === 2 && n % 100 !== 12 ? 'nd' : n % 10 === 3 && n % 100 !== 13 ? 'rd' : 'th');
/** A trig condition in words: "Every pass", "1st of 2", "Not 3rd of 4", "Fill", "First" … */
export function conditionName(c: DrumCondition | undefined): string {
  if (!c) return 'Every pass';
  switch (c.kind) {
    case 'always': return 'Every pass';
    case 'ratio': return ordinal(c.a) + ' of ' + c.b;
    case 'notRatio': return 'Not ' + ordinal(c.a) + ' of ' + c.b;
    case 'fill': return 'Fill';
    case 'notFill': return 'Not fill';
    case 'first': return 'First';
    case 'notFirst': return 'Not first';
  }
}
/** The conditions the inspector offers, in its order. */
export const CONDITIONS: readonly DrumCondition[] = [
  {kind: 'always'}, {kind: 'first'}, {kind: 'notFirst'}, {kind: 'fill'}, {kind: 'notFill'},
  {kind: 'ratio', a: 1, b: 2}, {kind: 'ratio', a: 2, b: 2}, {kind: 'ratio', a: 1, b: 4}, {kind: 'ratio', a: 2, b: 4}, {kind: 'ratio', a: 3, b: 4}, {kind: 'ratio', a: 4, b: 4},
  {kind: 'notRatio', a: 1, b: 2}, {kind: 'notRatio', a: 1, b: 4}, {kind: 'ratio', a: 1, b: 8}];
export const sameCondition = (a: DrumCondition | undefined, b: DrumCondition | undefined): boolean => conditionName(a) === conditionName(b);

// ===== Edits (DrumMachine::apply)
type Mutable = DrumMachine;
const cloneMachine = (m: DrumMachine): Mutable => JSON.parse(JSON.stringify(m)) as Mutable;
function patternMut(m: Mutable, slot: number): DrumPattern {
  let p = m.patterns.find(x => x.slot === slot);
  if (!p) { p = blankPattern(slot); m.patterns.push(p); m.patterns.sort((a, b) => a.slot - b.slot); }
  while (p.lanes.length < VOICES) p.lanes.push({});
  return p;
}
function laneMut(m: Mutable, slot: number, voice: number): DrumLane | null {
  if (!whole(slot, 0, SLOTS - 1) || !whole(voice, 0, VOICES - 1)) return null;
  return patternMut(m, slot).lanes[voice];
}
function putStep(l: DrumLane, s: DrumStep): void {
  const steps = l.steps || (l.steps = []), i = steps.findIndex(x => x.at === s.at);
  if (i >= 0) steps[i] = s; else { steps.push(s); steps.sort((a, b) => a.at - b.at); }
}
function removeStep(l: DrumLane, at: number): boolean {
  const i = (l.steps || []).findIndex(x => x.at === at);
  if (i < 0) return false;
  l.steps!.splice(i, 1); return true;
}
function validCondition(c: DrumCondition): boolean {
  return c.kind === 'ratio' || c.kind === 'notRatio' ? whole(c.b, 2, 8) && whole(c.a, 1, c.b) : true;
}
const inRange = (v: unknown, lo: number, hi: number): v is number => finite(v) && v >= lo && v <= hi;
/** A step as a stored lane reads it (Step::read): invalid fields fall back to their defaults; null without a valid index. */
function readStep(v: unknown): DrumStep | null {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return null;
  const o = v as Record<string, unknown>;
  if (!whole(o.at, 0, MAX_STEPS - 1)) return null;
  const s: DrumStep = newStep(o.at);
  if (inRange(o.velocity, 0, 1)) s.velocity = o.velocity;
  if (whole(o.probability, 0, 100)) s.probability = o.probability;
  if (whole(o.ratchet, 1, MAX_RATCHET)) s.ratchet = o.ratchet;
  if (whole(o.nudge, -MAX_NUDGE, MAX_NUDGE)) s.nudge = o.nudge;
  const c = o.condition as DrumCondition | undefined;
  if (c && typeof c === 'object' && ['always', 'ratio', 'notRatio', 'fill', 'notFill', 'first', 'notFirst'].includes(c.kind)) {
    if (c.kind === 'ratio' || c.kind === 'notRatio') {
      if (whole(c.a, 0, 255) && whole(c.b, 0, 255) && validCondition(c)) s.condition = {kind: c.kind, a: c.a, b: c.b};
    } else s.condition = {kind: c.kind};
  }
  if (o.locks && typeof o.locks === 'object' && !Array.isArray(o.locks)) {
    const l = o.locks as Record<string, unknown>, locks: DrumLocks = {};
    for (const p of LOCK_PARAMS) { const [lo, hi] = LOCK_RANGE[p]; if (inRange(l[p], lo, hi)) locks[p] = l[p] as number; }
    s.locks = locks;
  }
  if (o.flam === true) s.flam = true;
  return s;
}
/** SetLane's change (LaneChange::apply): false when refused. */
function changeLane(l: DrumLane, c: {length?: number; rate?: number; swing?: number}): boolean {
  if (c.length != null) { if (c.length > MAX_STEPS) return false; if (c.length > 0) l.length = c.length; else delete l.length; }
  if (c.rate != null) { if (!RATES.includes(c.rate)) return false; if (c.rate !== 1) l.rate = c.rate; else delete l.rate; }
  if (c.swing != null) {
    if (c.swing !== 0 && !(c.swing >= MIN_SWING && c.swing <= MAX_SWING)) return false;
    if (c.swing !== 0) l.swing = c.swing; else delete l.swing;
  }
  return true;
}
function changeStep(s: DrumStep, c: DrumStepChange): void {
  if (c.velocity != null) { const v = clamp(c.velocity, 0, 1); if (v != null) s.velocity = v; }
  if (c.probability != null) { const v = clamp(Math.round(c.probability), 0, 100); if (v != null) s.probability = v; }
  if (c.ratchet != null) { const v = clamp(Math.round(c.ratchet), 1, MAX_RATCHET); if (v != null) s.ratchet = v; }
  if (c.nudge != null) { const v = clamp(Math.round(c.nudge), -MAX_NUDGE, MAX_NUDGE); if (v != null) s.nudge = v; }
  if (c.condition && validCondition(c.condition)) s.condition = c.condition;
  if (c.flam != null) s.flam = c.flam;
}
function edit(m: Mutable, e: DrumEdit): number | null | false {
  const validStep = (s: number) => whole(s, 0, MAX_STEPS - 1);
  switch (e.kind) {
    case 'toggle': {
      if (!validStep(e.step)) return false;
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      if (!removeStep(l, e.step)) putStep(l, newStep(e.step));
      return e.pattern;
    }
    case 'paint': {
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      const velocity = e.velocity != null ? clamp(e.velocity, 0, 1) : null;
      for (const s of e.steps.filter(validStep)) {
        const has = (l.steps || []).some(x => x.at === s);
        if (e.on && !has) putStep(l, {...newStep(s), ...(velocity != null ? {velocity} : {})});
        else if (!e.on && has) removeStep(l, s);
      }
      return e.pattern;
    }
    case 'setSteps': {
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      for (const s of l.steps || []) if (e.steps.includes(s.at)) changeStep(s, e.change);
      return e.pattern;
    }
    case 'setLock': {
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      const [lo, hi] = LOCK_RANGE[e.param];
      for (const s of l.steps || []) if (e.steps.includes(s.at)) {
        const locks = {...(s.locks || {})};
        const v = e.value != null ? clamp(e.value, lo, hi) : null;
        if (v == null) delete locks[e.param]; else locks[e.param] = v;
        s.locks = locks;
      }
      return e.pattern;
    }
    case 'setVoice': {
      const v = m.voices[e.voice]; if (!v) return false;
      for (const p of LOCK_PARAMS) {
        const x = e.change[p];
        if (x != null) { const [lo, hi] = LOCK_RANGE[p], c = clamp(x, lo, hi); if (c != null) v[p] = c; }
      }
      if (e.change.mute != null) v.mute = e.change.mute;
      if (e.change.solo != null) v.solo = e.change.solo;
      if (e.change.choke != null && e.change.choke <= MAX_CHOKE) v.choke = e.change.choke;
      return null;
    }
    case 'setLane': {
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      return changeLane(l, e.change) ? e.pattern : false;
    }
    case 'setLaneSteps': {
      const l = laneMut(m, e.pattern, e.voice); if (!l) return false;
      if (!changeLane(l, e)) return false;
      const steps: DrumStep[] = [];
      for (const s of (e.steps as unknown[]).map(readStep)) if (s && !steps.some(x => x.at === s.at)) steps.push(s);
      l.steps = steps.sort((a, b) => a.at - b.at);
      return e.pattern;
    }
    case 'setName': {
      if (!whole(e.pattern, 0, SLOTS - 1)) return false;
      const p = patternMut(m, e.pattern), name = sanitizeName(e.name);
      if (name) p.name = name; else delete p.name;
      return e.pattern;
    }
    case 'setPattern': {
      if (!whole(e.pattern, 0, SLOTS - 1)) return false;
      const p = patternMut(m, e.pattern);
      if (e.change.length != null) { if (!whole(e.change.length, 1, MAX_STEPS)) return false; p.length = e.change.length; }
      if (e.change.swing != null) { const s = clamp(e.change.swing, MIN_SWING, MAX_SWING); if (s == null) return false; p.swing = s; }
      return e.pattern;
    }
    case 'setAccent': {
      if (!whole(e.pattern, 0, SLOTS - 1) || !validStep(e.step)) return false;
      const p = patternMut(m, e.pattern), a = new Set(p.accents || []);
      if (e.on) a.add(e.step); else a.delete(e.step);
      p.accents = [...a].sort((x, y) => x - y);
      return e.pattern;
    }
    case 'paste': {
      if (!whole(e.to, 0, SLOTS - 1)) return false;
      store(m, {...JSON.parse(JSON.stringify(e.pattern)) as DrumPattern, slot: e.to});
      return e.to;
    }
    case 'duplicate': {
      const to = e.to != null ? (whole(e.to, 0, SLOTS - 1) ? e.to : null) : freeSlot(m);
      if (to == null || !whole(e.from, 0, SLOTS - 1) || e.from === to) return false;
      store(m, {...JSON.parse(JSON.stringify(patternOf(m, e.from))) as DrumPattern, slot: to});
      return to;
    }
    case 'double': {
      const src = m.patterns.find(p => p.slot === e.pattern);
      if (!src || src.length > MAX_STEPS / 2) return false;
      const p = JSON.parse(JSON.stringify(src)) as DrumPattern, n0 = src.length;
      p.length = n0 * 2;
      p.accents = (src.accents || []).filter(a => a < n0).flatMap(a => [a, a + n0]).sort((a, b) => a - b);
      p.lanes.forEach((lane, voice) => {
        const n = laneLength(src, voice);
        if (n > MAX_STEPS / 2) return;
        if (lane.length != null) lane.length = n * 2;
        const kept = (lane.steps || []).filter(s => s.at < n);
        lane.steps = [...kept, ...kept.map(s => ({...s, at: s.at + n}))].sort((a, b) => a.at - b.at);
      });
      store(m, p);
      return e.pattern;
    }
    case 'clearVoice': { const l = laneMut(m, e.pattern, e.voice); if (!l) return false; l.steps = []; return e.pattern; }
    case 'clearLocks': {
      if (!whole(e.pattern, 0, SLOTS - 1)) return false;
      if (e.voice != null && !whole(e.voice, 0, VOICES - 1)) return false;
      const p = patternMut(m, e.pattern);
      p.lanes.forEach((lane, v) => {
        if (e.voice != null && v !== e.voice) return;
        for (const s of lane.steps || []) if (!e.steps || e.steps.includes(s.at)) delete s.locks;
      });
      return e.pattern;
    }
    case 'clearPattern': {
      const i = m.patterns.findIndex(p => p.slot === e.pattern);
      if (i < 0) return false;
      m.patterns.splice(i, 1); return e.pattern;
    }
    case 'setMode': m.mode = e.mode; return null;
    case 'select': if (!whole(e.pattern, 0, SLOTS - 1)) return false; m.selected = e.pattern; return e.pattern;
    case 'setKit': if (!/^[a-z][a-z0-9_-]{0,63}$/.test(e.kit)) return false; m.kit = e.kit; return null;
    case 'setAccentAmount': { const a = clamp(e.amount, 0, 1); if (a == null) return false; m.accent = a; return null; }
    case 'setFillEvery':
      if (e.bars != null && !whole(e.bars, 2, 64)) return false;
      if (e.bars != null) m.fillEvery = e.bars; else delete m.fillEvery;
      return null;
    case 'setSeed': m.seed = e.seed; return null;
    case 'setStrip': {
      const s = stripOf(m), c = e.change;
      if (c.level != null) { const v = clamp(c.level, STRIP_LEVEL[0], STRIP_LEVEL[1]); if (v != null) s.level = v; }
      if (c.pan != null) { const v = clamp(c.pan, -1, 1); if (v != null) s.pan = v; }
      if (c.mute != null) s.mute = c.mute;
      if (c.solo != null) s.solo = c.solo;
      if (c.reverb != null) { const v = clamp(c.reverb, 0, 1); if (v != null) { if (v) s.reverb = v; else delete s.reverb; } }
      if (c.lowCut != null && !Number.isNaN(c.lowCut)) { if (c.lowCut >= 20) s.lowCut = Math.min(400, c.lowCut); else delete s.lowCut; }
      m.strip = s;
      return null;
    }
    case 'setChain': {
      if ((e.pattern != null && !whole(e.pattern, 0, SLOTS - 1)) || e.bars <= 0 || e.bar + e.bars > MAX_CHAIN) return false;
      const chain = m.chain || (m.chain = []);
      while (chain.length < e.bar + e.bars) chain.push(null);
      for (let b = e.bar; b < e.bar + e.bars; b++) chain[b] = e.pattern ?? null;
      return e.pattern ?? null;
    }
    case 'insertBars': {
      const chain = m.chain || (m.chain = []);
      if (e.bar > chain.length || e.bars <= 0 || chain.length + e.bars > MAX_CHAIN) return false;
      chain.splice(e.bar, 0, ...Array<null>(e.bars).fill(null));
      return null;
    }
    case 'deleteBars': {
      const chain = m.chain || [];
      if (e.bar >= chain.length || e.bars <= 0) return false;
      chain.splice(e.bar, e.bars);
      return null;
    }
    case 'makeUnique': {
      const chain = m.chain || [], slot = chain[e.bar];
      if (slot == null) return false;
      let start = e.bar, end = e.bar + 1;
      while (start > 0 && chain[start - 1] === slot) start--;
      while (end < chain.length && chain[end] === slot) end++;
      const to = freeSlot(m); if (to == null) return false;
      store(m, {...JSON.parse(JSON.stringify(patternOf(m, slot))) as DrumPattern, slot: to});
      for (let b = start; b < end; b++) chain[b] = to;
      return to;
    }
    case 'setSample': {
      const v = m.voices[e.voice]; if (!v) return false;
      const sample = e.sample ? padSample(e.sample) : null;
      if (e.sample && !sample) return false;
      placeSample(m, e.voice, sample);
      return null;
    }
    case 'loadKit': {
      const sound: DrumKitSound = e.sound;
      if (!/^[a-z][a-z0-9_-]{0,63}$/.test(sound.kit) || sound.voices.length !== VOICES) return false;
      const samples = sound.voices.map(v => v.sample ? padSample(v.sample) : null);
      if (sound.voices.some((v, i) => v.sample && !samples[i])) return false;
      m.kit = sound.kit;
      for (let i = 0; i < VOICES; i++) {
        const k = sound.voices[i], v = m.voices[i];
        for (const p of LOCK_PARAMS) { const [lo, hi] = LOCK_RANGE[p], c = clamp(k[p], lo, hi); if (c == null) return false; v[p] = c; }
        v.choke = Math.min(k.choke, MAX_CHOKE);
        placeSample(m, i, samples[i]);
      }
      return null;
    }
    // The kit the song names (kitSource) and its sound fingerprint are the engine's: never predicted here (a
    // setKit or loadKit's own source shows when the engine publishes it).
    case 'keepKit': return false;
    case 'recordHit': return false;
  }
}
/** Put `sample` on `voice` (none: the kit's sound); normalMachine keeps the table to what is used. */
function placeSample(m: Mutable, voice: number, sample: DrumPadSample | null): void {
  const v = m.voices[voice]; if (!v) return;
  if (!sample) { delete v.sample; return; }
  const table = m.samples ??= [];
  let at = table.findIndex(x => x.hash === sample.hash && x.name === sample.name);
  if (at < 0) { table.push(sample); at = table.length - 1; }
  v.sample = at;
}
function store(m: Mutable, p: DrumPattern): void {
  while (p.lanes.length < VOICES) p.lanes.push({});
  const i = m.patterns.findIndex(x => x.slot === p.slot);
  if (i >= 0) m.patterns[i] = p; else { m.patterns.push(p); m.patterns.sort((a, b) => a.slot - b.slot); }
}
export interface Applied { readonly machine: DrumMachine; readonly slot: number | null }
/** Apply one edit (the first edit makes the machine, as the looper does): the next machine and the slot it wrote or
    made, or null when nothing changed or it was refused. */
export function applyEdit(machine: DrumMachine | null, e: DrumEdit): Applied | null {
  const before = normalMachine(machine || blankMachine()), next = cloneMachine(before);
  const slot = edit(next, e);
  if (slot === false) return null;
  const tidy = normalMachine(next);
  if (machine && sameMachine(tidy, before)) return null;
  return {machine: tidy, slot};
}

// ===== The pattern ink: each pattern's identity, one poster ink with its curated letter ink (note-deal.ts
// PAIRS; the map: A1 grass, A2 sky blue, A3 magenta, B1 pink). Gold is the selection's, vermilion
// record's and cream the playhead's, so no pattern wears them.
export const INK: Readonly<Record<string, string>> = {
  vermilion: '#e44a1f', orange: '#e9822d', magenta: '#b01e9b', crimson: '#b3283e', hotpink: '#e85a9b', pink: '#f3b8df',
  gold: '#e8a33d', sunny: '#f5e345', grass: '#3e9b41', forest: '#1f5e46', royal: '#2242c8', navy: '#17206b',
  skyblue: '#8fc7e8', plum: '#5a2c56', chocolate: '#4a2c17', olive: '#8a8a2f', cream: '#f2e9d8', offblack: '#141414', white: '#ffffff'};
/** [ink, its letters], in the order patterns take them; each reads as a block on the casing and its letters on it. */
export const PATTERN_INKS: readonly (readonly [string, string])[] = [
  ['grass', 'offblack'], ['skyblue', 'navy'], ['magenta', 'sunny'], ['pink', 'royal'], ['sunny', 'royal'], ['orange', 'offblack'],
  ['royal', 'sunny'], ['hotpink', 'offblack'], ['olive', 'cream'], ['crimson', 'pink'], ['forest', 'cream'], ['plum', 'pink']];
/** A fill's own ink and letters (magenta, its letters sunny). */
export const FILL_INK: Readonly<{ink: string; pair: string}> = {ink: INK.magenta, pair: INK.sunny};
export const ON_INK = INK.gold;
export const POP_INK = INK.cream;
export const RECORD_INK = INK.vermilion;
/** The pattern the drum machine shows: the one playing while another waits for the bar line, else the chosen one. */
export function shownPatternSlot(m: DrumMachine | null, view: {readonly pattern?: number | null; readonly queued?: number | null} | null): number {
  return view && view.queued != null && view.pattern != null && m?.mode === 'pattern' ? view.pattern : m?.selected ?? 0;
}
/** A pattern's ink and letters: by its number, each bank starting three further along the list. */
export function inkFor(slot: number): {ink: string; pair: string} {
  const [ink, pair] = PATTERN_INKS[(slot % BANK_PATTERNS + 3 * bankOf(slot)) % PATTERN_INKS.length];
  return {ink: INK[ink], pair: INK[pair]};
}

// ===== Where the playhead is (the in-memory client's DrumView; the native side's is DrumMachine::view_at)
/** How song beats are being played (drum_machine.rs Playback, without the song's repeat). Pattern mode: `switch`, a
 *  pattern chosen while playing waits for beat `at` while `from` plays on (from song beat 0, or from `fromAnchor`
 *  when it took over at a switch itself); `anchor`, the beat where the selected pattern took over at a switch, its
 *  steps and passes counted from there (null: from song beat 0). */
export interface DrumPlayback {
  bar: number;
  fill: boolean;
  switch: {from: number; fromAnchor: number | null; at: number} | null;
  anchor: number | null;
}
export const playbackFor = (bar = 4): DrumPlayback => ({bar, fill: false, switch: null, anchor: null});
const EPS = 1e-9;
/** A stretch of song beats `[lo, hi)` one pattern plays, its steps and passes counted from `anchor`. */
interface DrumRun { slot: number; lo: number; hi: number; anchor: number }
/** The runs over song beats `[lo, hi)` (drum_machine.rs runs()). */
function runs(m: DrumMachine, lo: number, hi: number, play: DrumPlayback): DrumRun[] {
  if (m.mode === 'pattern') {
    const whole = (slot: number, anchor: number | null): DrumRun => ({slot, lo: anchor ?? -Infinity, hi: Infinity, anchor: anchor ?? 0});
    const s = play.switch;
    if (!s) return [whole(m.selected, play.anchor)];
    const out: DrumRun[] = [];
    if (lo < s.at) out.push({...whole(s.from, s.fromAnchor), hi: s.at});
    if (hi > s.at) out.push(whole(m.selected, s.at));
    return out;
  }
  const chain = m.chain || [], out: DrumRun[] = [];
  for (let i = 0; i < chain.length;) {
    const slot = chain[i];
    if (slot == null) { i++; continue; }
    let j = i + 1;
    while (j < chain.length && chain[j] === slot) j++;
    const start = i * play.bar, end = j * play.bar;
    if (end > lo && start < hi) out.push({slot, lo: start, hi: end, anchor: start});
    i = j;
  }
  return out;
}
/** The run playing at song beat `beat`. */
export function runAt(m: DrumMachine, beat: number, play: DrumPlayback): DrumRun | null {
  return runs(m, beat, beat + EPS, play).find(r => beat >= r.lo - EPS && beat < r.hi - EPS) ?? null;
}
/** Whether a fill plays at song beat `beat`: held, or auto-fill on every Nth bar. */
export function fillAt(m: DrumMachine, beat: number, play: DrumPlayback): boolean {
  const n = m.fillEvery;
  return play.fill || (n != null && n > 0 && Math.max(0, Math.floor(beat / play.bar + EPS)) % n === n - 1);
}
export function viewAt(m: DrumMachine, beat: number, play: DrumPlayback): DrumView {
  const run = runAt(m, beat, play), p = run ? patternOf(m, run.slot) : null;
  const steps = Array.from({length: VOICES}, (_, v) => {
    if (!run || !p) return null;
    const d = 0.25 / laneRate(p, v), k = Math.floor((beat - run.anchor) / d + EPS);
    return k >= 0 ? k % laneLength(p, v) : null;
  });
  const view: DrumView = {mode: m.mode, selected: m.selected, pattern: run ? run.slot : null, steps, fill: fillAt(m, beat, play)};
  if (play.switch && beat < play.switch.at) view.queued = m.selected;
  return view;
}
/** A view published at song beat `from`, moved to `to` (the beat being heard, a little before or after it): each
 *  voice's step follows the grid; the pattern and fill stay as published. A run's anchor is on the grid, so steps
 *  counted between two beats need no anchor. `cycle` (beats, 0: none): the two may sit either side of its turn. */
export function advanceView(m: DrumMachine, view: DrumView, from: number, to: number, cycle = 0): DrumView {
  if (view.pattern == null) return view;
  let delta = to - from;
  if (cycle > 0) delta -= Math.round(delta / cycle) * cycle;
  const p = patternOf(m, view.pattern);
  const steps = view.steps.map((step, v) => {
    if (step == null) return step;
    const d = 0.25 / laneRate(p, v), n = laneLength(p, v);
    const moved = step + Math.floor((from + delta) / d + EPS) - Math.floor(from / d + EPS);
    return ((moved % n) + n) % n;
  });
  return {...view, steps};
}
/** One step that sounds on the grid: its song beat (before swing and nudge), pattern, step and lane pass. */
export interface DrumGridHit { beat: number; voice: number; slot: number; step: number; pass: number; velocity: number; ratchet: number; fill: boolean }
/** The steps whose grid slot is after song beat `from` up to and including `to`, sorted by beat then voice: chance,
 *  conditions (First, A:B, Fill) and mute decided as drum_machine.rs lane_hits() does; a lane's passes count from its
 *  run's anchor (the switch point, or the start of a chain run). Swing, nudge and flam are left out. */
export function gridHits(m: DrumMachine, from: number, to: number, play: DrumPlayback): DrumGridHit[] {
  const out: DrumGridHit[] = [];
  if (!(from < to)) return out;
  for (const run of runs(m, from, to, play)) {
    if (!stored(m, run.slot)) continue;
    const p = patternOf(m, run.slot), lo = Math.max(run.lo, run.anchor), hi = run.hi;
    for (let voice = 0; voice < VOICES; voice++) {
      if (!p.lanes[voice]?.steps?.length || !audible(m, voice)) continue;
      const d = 0.25 / laneRate(p, voice), n = laneLength(p, voice);
      for (let k = Math.max(0, Math.floor((from - run.anchor) / d) - 1); k <= Math.ceil((to - run.anchor) / d) + 1; k++) {
        const grid = run.anchor + k * d;
        if (grid < lo - EPS || grid >= hi - EPS || !(grid > from && grid <= to)) continue;
        const i = k % n, s = stepAt(p, voice, i);
        if (!s) continue;
        const pass = Math.max(0, Math.floor((grid - run.anchor) / (d * n) + EPS)), fill = fillAt(m, grid, play), c = s.condition;
        if (c && c.kind !== 'always') {
          const plays = c.kind === 'ratio' ? pass % c.b === c.a - 1 : c.kind === 'notRatio' ? pass % c.b !== c.a - 1
            : c.kind === 'fill' ? fill : c.kind === 'notFill' ? !fill : c.kind === 'first' ? pass === 0 : pass !== 0;
          if (!plays) continue;
        }
        if ((s.probability ?? 100) < 100 && roll(m.seed, run.slot, voice, i, pass) >= (s.probability ?? 100)) continue;
        out.push({beat: grid, voice, slot: run.slot, step: i, pass, velocity: s.velocity, ratchet: s.ratchet || 1, fill});
      }
    }
  }
  return out.sort((a, b) => a.beat - b.beat || a.voice - b.voice);
}
/** The probability roll (drum_machine.rs roll(): the same hash, 0–99), so a chance step plays the passes it would. */
export function roll(seed: number, slot: number, voice: number, step: number, pass: number): number {
  const M = (1n << 64n) - 1n;
  const mix = (x: bigint): bigint => {
    x = (x + 0x9E3779B97F4A7C15n) & M;
    x = ((x ^ (x >> 30n)) * 0xBF58476D1CE4E5B9n) & M;
    x = ((x ^ (x >> 27n)) * 0x94D049BB133111EBn) & M;
    return x ^ (x >> 31n);
  };
  let h = mix(BigInt(seed >>> 0));
  for (const v of [slot, voice, step, pass]) h = mix(h ^ BigInt(v));
  return Number(h % 100n);
}
