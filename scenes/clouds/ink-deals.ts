/* Cumulus ink colour chain: the clouds and their ground keep changing, walking La Duelle's poster palette.

   La Duelle (soleil/src/palette.ts) deals a block a ground from the whole palette and an ink from that ground's curated
   pair list, and consecutive blocks never share a ground. Here a look ENTERS in its approved colourway (deal 0) and then
   walks a fixed chain of steps, alternating:
     cloud step   the clouds are dealt new inks from the inks allowed on the current ground;
     ground step  the ground changes to an ink G' on which the newest cloud inks are allowed, G' not the previous ground,
                  not one of the last three, never dark after dark, and not an ink any cloud in view wears.

   Allowed on a ground G: PAIRS[G] without offblack, plus cream and white where they read on G (contrast 1.6 or more),
   minus any ink below contrast 1.6 against G (low-contrast pairings vanish as clouds). Grounds: every ink except
   offblack and white. A deal gives each cloud group a lit and a shadow ink (lighter = lit) at contrast 1.45 or more:
     C  one group, one pair;
     D  deck and towers, two different pairs sharing one ink (three inks);
     S  one pair across all sheets, the middle sheet led by the other ink (the thin sheets went to confetti otherwise).
   The chain is fixed per look and seed: deterministic choices (hash32), each step preferring a clear change (fewest
   shared inks, a ground of another hue family, cloud inks that contrast strongly with the ground). */
import {hash32} from '../gl/random.js';
import {COLOURWAYS, INK, inkRGB, type InkName} from './looks-ink.js';
import {glideChoice} from './ink-colour.js';

export type Comp = 'S' | 'C' | 'D';
/** Cloud groups by body index, per composition. */
export const GROUPS: Record<Comp, number[][]> = {C: [[0]], D: [[0], [1, 2, 3]], S: [[0], [1], [2, 3]]};

/** La Duelle's curated pairs (soleil/src/palette.ts PAIRS, copied; note-deal.ts holds the same list without the last two). */
export const PAIRS: Record<InkName, InkName[]> = {
  vermilion: ['sunny', 'cream', 'offblack', 'royal', 'pink'], orange: ['offblack', 'navy', 'cream', 'plum'],
  magenta: ['grass', 'sunny', 'cream', 'skyblue'], crimson: ['pink', 'sunny', 'cream', 'skyblue'],
  hotpink: ['offblack', 'navy', 'sunny', 'cream'], pink: ['crimson', 'royal', 'offblack', 'forest'],
  gold: ['offblack', 'plum', 'crimson', 'white'], sunny: ['royal', 'vermilion', 'offblack', 'grass'],
  grass: ['cream', 'sunny', 'offblack', 'royal'], forest: ['cream', 'pink', 'gold', 'skyblue'],
  royal: ['sunny', 'cream', 'white', 'skyblue'], navy: ['gold', 'cream', 'skyblue', 'sunny'],
  skyblue: ['crimson', 'navy', 'offblack', 'royal'], plum: ['pink', 'gold', 'cream', 'skyblue'],
  chocolate: ['cream', 'gold', 'pink'], olive: ['offblack', 'cream', 'navy'],
  cream: ['vermilion', 'royal', 'offblack', 'forest', 'crimson'], offblack: ['sunny', 'white', 'vermilion', 'skyblue', 'pink'],
  white: ['offblack', 'vermilion', 'royal', 'crimson']
};
/** Every ink may be a ground except offblack (heavy) and white (La Duelle avoids it as a field). */
export const GROUNDS = (Object.keys(PAIRS) as InkName[]).filter(k => k !== 'offblack' && k !== 'white');
const DARK = new Set<InkName>(['navy', 'plum', 'chocolate', 'forest']);
const FAMILY: Partial<Record<InkName, string>> = {
  vermilion: 'red', orange: 'red', crimson: 'red', magenta: 'pink', hotpink: 'pink', pink: 'pink', gold: 'yellow', sunny: 'yellow',
  olive: 'yellow', grass: 'green', forest: 'green', royal: 'blue', navy: 'blue', skyblue: 'blue', plum: 'brown', chocolate: 'brown', cream: 'cream'
};

const lin = (v: number): number => (v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4));
export function luminance(name: InkName): number {
  const n = parseInt(INK[name].slice(1), 16), r = ((n >> 16) & 255) / 255, g = ((n >> 8) & 255) / 255, b = (n & 255) / 255;
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}
export const contrast = (a: InkName, b: InkName): number => { const x = luminance(a), y = luminance(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };

// MIN_PAIR 1.45: below it the two cloud inks speckle without form (seen: sunny/skyblue on crimson, cream/pink on
// chocolate, white/sunny); MIN_ON_GROUND 1.6: below it a cloud ink vanishes into the field.
const MIN_ON_GROUND = 1.6, MIN_PAIR = 1.45;
/** The lowest contrast a cloud's lit ink may have with any in-between ground of a glide it is seen against. */
const MIN_GLIDE = 1.5;
const allowedCache = new Map<string, InkName[]>();
/** Cloud inks allowed on a ground. `loose`: cream and white join at contrast 1.3 (only for a look whose walk is
    otherwise trapped: C1's cream ground reaches only sunny and back). */
export function allowedOn(g: InkName, loose = false): InkName[] {
  const key = g + (loose ? '~' : '');
  const hit = allowedCache.get(key);
  if (hit) return hit;
  const list: InkName[] = PAIRS[g].filter(i => i !== 'offblack');
  const out = list.filter(i => i !== g && contrast(i, g) >= MIN_ON_GROUND);
  for (const w of ['cream', 'white'] as InkName[]) if (!out.includes(w) && w !== g && contrast(w, g) >= (loose ? 1.3 : MIN_ON_GROUND)) out.push(w);
  allowedCache.set(key, out);
  return out;
}

/** A cloud deal: per group [lit ink, shadow ink]; deal 0 (approved) has pairs null. */
export interface Deal { index: number; pairs: [InkName, InkName][] | null; inks: InkName[]; name: string }
export type Step = {kind: 'cloud'; deal: Deal} | {kind: 'ground'; ground: InkName};
export interface Chain { approvedGround: InkName; approvedInks: InkName[]; deal0: Deal; steps: Step[]; text: string[]; loose: boolean; strict: boolean; minGlide: number }

const cache = new Map<string, Chain>();
/** The colour chain of a look ('D3'), `length` steps, cloud step first. */
export function chainFor(id: string, seed: number, length = 60): Chain {
  const key = id + ':' + seed;
  const hit = cache.get(key);
  if (hit) return hit;
  const which = id[0] as Comp, cw = COLOURWAYS[which][Number(id[1]) - 1], groups = GROUPS[which];
  const approvedInks = [...new Set(cw.bodies.flat())] as InkName[];
  const deal0: Deal = {index: 0, pairs: null, inks: approvedInks, name: 'approved ' + groups.map(bs => [...new Set(bs.flatMap(b => cw.bodies[Math.min(b, cw.bodies.length - 1)]))].join('/')).join(' + ')};
  let loose = false, strict = true, minGlide = MIN_GLIDE;
  const light = (a: InkName, b: InkName): [InkName, InkName] => luminance(a) >= luminance(b) ? [a, b] : [b, a];
  // Every deal of this composition on ground g.
  const dealsOn = (g: InkName): {pairs: [InkName, InkName][]; inks: InkName[]}[] => {
    const al = allowedOn(g, loose), pairs: [InkName, InkName][] = [];
    for (let i = 0; i < al.length; i++) for (let j = i + 1; j < al.length; j++) if (contrast(al[i], al[j]) >= MIN_PAIR) pairs.push(light(al[i], al[j]));
    const out: {pairs: [InkName, InkName][]; inks: InkName[]}[] = [];
    if (which === 'C') for (const p of pairs) out.push({pairs: [p], inks: [...p]});
    if (which === 'S') for (const p of pairs) out.push({pairs: [p, [p[1], p[0]], p], inks: [...p]});
    if (which === 'D') {
      // Two different pairs sharing one ink, or one pair with the towers led by the other ink.
      for (const p of pairs) for (const q of pairs) {
        if (p === q) continue;
        const inks = [...new Set([...p, ...q])];
        if (inks.length === 3) out.push({pairs: [p, q], inks});
      }
      for (const p of pairs) out.push({pairs: [p, [p[1], p[0]]], inks: [...p]});
    }
    return out;
  };
  const grounds: InkName[] = [cw.ground as InkName];
  const deals: Deal[] = [deal0];
  const uses = new Map<string, number>();
  const jit = (a: number, b: number): number => (hash32(seed * 7919 + a * 977 + b * 31 + id.charCodeAt(0) * 13 + Number(id[1])) % 1000) / 1000;
  // A next ground for these cloud inks, given the walk so far (null if none).
  const nextGrounds = (inks: InkName[], inView: Set<InkName>, gs: InkName[], strict: boolean): InkName[] => GROUNDS.filter(g =>
    g !== gs[gs.length - 1] && !(strict && gs.slice(-3).includes(g)) && !inView.has(g) && !(DARK.has(g) && DARK.has(gs[gs.length - 1]))
    && inks.every(i => allowedOn(g, loose).includes(i)));
  const steps: Step[] = [], text: string[] = [];
  // Depth-first with backtracking: each step tries its candidates best first; a dead end undoes the step before it.
  // Strict rules (not one of the last three grounds) always; the walk is short enough that it always finds a way.
  let budget = 50000;
  const key2 = (d: {pairs: [InkName, InkName][]}): string => d.pairs.map(p => p.join('/')).join(' ');
  const extend = (n: number): boolean => {
    if (n === length) return true;
    if (--budget < 0) return false;
    const g = grounds[grounds.length - 1];
    if (n % 2 === 0) {
      const prev = deals[deals.length - 1], prev2 = deals[deals.length - 2];
      const view = new Set<InkName>([...prev.inks, ...(prev2?.inks ?? [])]);
      const ranked: [number, {pairs: [InkName, InkName][]; inks: InkName[]}][] = [];
      dealsOn(g).forEach((d, ci) => {
        const k = key2(d);
        if ((prev.pairs && key2(prev as {pairs: [InkName, InkName][]}) === k) || (prev2?.pairs && key2(prev2 as {pairs: [InkName, InkName][]}) === k)) return;
        if (grounds.length > 1 && glideChoice(inkRGB(grounds[grounds.length - 2]), inkRGB(g), d.pairs.map(p => inkRGB(p[0]))).min < minGlide) return;
        const ways = nextGrounds(d.inks, new Set([...view, ...d.inks]), grounds, strict).length;
        if (!ways) return;
        const shared = d.inks.filter(i => prev.inks.includes(i)).length;
        const weak = Math.min(...d.inks.map(i => contrast(i, g)));
        // Fewer shared inks, unused, strong on the ground, leaving many ways on.
        ranked.push([shared * 2 + (uses.get(k) ?? 0) * 3 + (weak < 2 ? 1 : 0) - Math.min(4, ways) * 0.5 + jit(n, ci), d]);
      });
      ranked.sort((x, y) => x[0] - y[0]);
      for (const [, d] of ranked) {
        const k = key2(d);
        uses.set(k, (uses.get(k) ?? 0) + 1);
        const deal: Deal = {index: deals.length, pairs: d.pairs, inks: d.inks, name: d.pairs.map(p => p.join('/')).join(' + ')};
        deals.push(deal); steps.push({kind: 'cloud', deal}); text.push(g + ': ' + deal.name);
        if (extend(n + 1)) return true;
        deals.pop(); steps.pop(); text.pop(); uses.set(k, (uses.get(k) ?? 1) - 1);
      }
      return false;
    }
    const cur = deals[deals.length - 1], prev = deals[deals.length - 2], prev2 = deals[deals.length - 3];
    const view = new Set<InkName>([...cur.inks, ...(prev?.inks ?? []), ...(prev2?.inks ?? [])]);
    // The glide from g to the new ground runs while the clouds are in this deal: its in-between grounds must keep
    // contrast 1.5 with the deal's lit inks (it continues while the next deal arrives: checked at that cloud step).
    const lits = (cur.pairs ?? []).map(p => inkRGB(p[0]));
    const ranked = nextGrounds(cur.inks, view, grounds, strict).filter(c => !lits.length || glideChoice(inkRGB(g), inkRGB(c), lits).min >= minGlide).map((c, ci) => [
      (FAMILY[c] === FAMILY[g] ? 3 : 0) + grounds.filter(x => x === c).length * 2 - Math.min(...cur.inks.map(i => contrast(i, c))) * 0.3 + jit(n, ci), c] as [number, InkName]);
    ranked.sort((x, y) => x[0] - y[0]);
    for (const [, c] of ranked) {
      grounds.push(c); steps.push({kind: 'ground', ground: c}); text.push(c + ': ' + cur.name);
      if (extend(n + 1)) return true;
      grounds.pop(); steps.pop(); text.pop();
    }
    return false;
  };
  let best: {steps: Step[]; text: string[]} = {steps: [], text: []};
  // Keep the longest walk found if the budget runs out (it has not, for the nine looks at seed 7).
  const tryLen = (len: number): boolean => { length = len; budget = 50000; steps.length = 0; text.length = 0; deals.length = 1; grounds.length = 1; uses.clear(); return extend(0); };
  // Normal rules first; a trapped look loosens cream/white, then allows a ground from three steps back.
  const full = length;
  // Last resorts (C1's cream ground): glides seen against lower-contrast clouds.
  outer: for (const [l, st, mg] of [[false, true, MIN_GLIDE], [true, true, MIN_GLIDE], [true, false, MIN_GLIDE], [true, false, 1.25], [true, false, 0]] as [boolean, boolean, number][]) {
    loose = l; strict = st; minGlide = mg;
    for (const len of [full, 24]) if (tryLen(len)) { best = {steps: steps.slice(), text: text.slice()}; break outer; }
  }
  const chain = {approvedGround: cw.ground as InkName, approvedInks, deal0, steps: best.steps, text: best.text, loose, strict, minGlide};
  cache.set(key, chain);
  return chain;
}

/* ---- the takeover chain (round 6) ----
   A sequence of inks X0, X1, X2 … : layer m has ground X(m), its clouds lit X(m+1) and shaded X(m+2); when the lit ink
   covers the sky it becomes the ground and the shaded ink becomes the clouds. Rules: X(n+1) and X(n+2) are allowed on
   X(n) (PAIRS without offblack and white, plus cream where it reads, every ink at contrast 1.6 or more on the ground),
   X(n+2) is allowed on X(n+1); offblack and white never appear (every chain ink becomes a ground); never two dark inks
   in a row; no ink within four steps of itself. */
const DARK_TAKE = new Set<InkName>(['navy', 'plum', 'chocolate', 'forest']);
const takeAllowed = new Map<InkName, InkName[]>();
/** Inks that pair with g, read both ways round (i on g or g on i in PAIRS; a poster pairing reads either way), plus
    cream where it reads, all at contrast 1.6 or more. */
export function allowedTake(g: InkName): InkName[] {
  const hit = takeAllowed.get(g);
  if (hit) return hit;
  const list = GROUNDS.filter(i => i !== g && (PAIRS[g].includes(i) || PAIRS[i].includes(g)) && contrast(i, g) >= 1.6);
  if (!list.includes('cream') && g !== 'cream' && contrast('cream', g) >= 1.6) list.push('cream');
  takeAllowed.set(g, list);
  return list;
}
const oklabOf = (n: InkName): number[] => {
  const v = parseInt(INK[n].slice(1), 16), f = (c: number): number => { c /= 255; return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4); };
  const r = f((v >> 16) & 255), g = f((v >> 8) & 255), b = f(v & 255);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b), m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b), s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
};
const inkDist = (a: InkName, b: InkName): number => { const x = oklabOf(a), y = oklabOf(b); return Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]); };
const FAMILY_TAKE: Partial<Record<InkName, string>> = {
  vermilion: 'red', orange: 'red', crimson: 'red', magenta: 'pink', hotpink: 'pink', pink: 'pink', gold: 'yellow', sunny: 'yellow',
  olive: 'yellow', grass: 'green', forest: 'green', royal: 'blue', navy: 'blue', skyblue: 'blue', plum: 'brown', chocolate: 'brown', cream: 'cream'
};
export interface TakeChain { inks: InkName[]; note: string }
const takeCache = new Map<string, TakeChain>();
/** The takeover chain for a look ('D1'), `length` inks: X0 the ground, X1 the lit clouds, X2 the shaded clouds … */
export function takeChain(id: string, seed: number, length = 40): TakeChain {
  const key = id + ':' + seed, hit = takeCache.get(key);
  if (hit) return hit;
  const which = id[0] as Comp, cw = COLOURWAYS[which][Number(id[1]) - 1];
  const ground = cw.ground as InkName, inks = [...new Set(cw.bodies.flat())] as InkName[];
  const lit = inks.reduce((a, b) => (luminance(b) > luminance(a) ? b : a)), shade = inks.reduce((a, b) => (luminance(b) < luminance(a) ? b : a));
  const jit = (a: number, b: number): number => (hash32(seed * 7919 + a * 977 + b * 31 + id.charCodeAt(0) * 13 + Number(id[1])) % 1000) / 1000;
  const X: InkName[] = [];
  let budget = 0;
  const ok = (n: number, c: InkName): boolean => {
    // c goes at position n.
    if (X.slice(Math.max(0, n - 4)).includes(c)) return false;
    if (n >= 1 && DARK_TAKE.has(c) && DARK_TAKE.has(X[n - 1])) return false;
    if (n >= 1 && !allowedTake(X[n - 1]).includes(c)) return false;          // lit on its ground / shade on its lit
    // The shade sits inside the lit clouds; on the ground it must still read (the strict rule, shade paired with the
    // ground as well, leaves no chain longer than seven inks: PAIRS has no such cycles).
    if (n >= 2 && contrast(c, X[n - 2]) < 1.5) return false;
    return true;
  };
  const extend = (n: number): boolean => {
    if (n === length) return true;
    if (++budget > 200000) return false;
    const cands = (n === 0 ? [ground] : GROUNDS.filter(c => ok(n, c))).map((c, i) => {
      let s = jit(n, i) * 0.6;
      if (n === 0) s = 0;
      // Enter as near the approved colourway as the rules allow: each of the first two inks as near as possible to one
      // of the approved cloud inks (the lit one first).
      else if (n === 1) s += Math.min(inkDist(c, lit) * 1.0, ...inks.map(i => inkDist(c, i) * 1.2)) * 4;
      else if (n === 2) s += Math.min(...inks.filter(i => i !== X[1]).map(i => inkDist(c, i)), 1) * 4;
      else s += (FAMILY_TAKE[c] === FAMILY_TAKE[X[n - 1]] ? 1.5 : 0) + (c === 'cream' ? 0.8 : 0) - Math.min(4, contrast(c, X[n - 1])) * 0.2
        + (allowedTake(X[n - 2]).includes(c) ? -0.6 : 0);   // prefer a shade that pairs with the ground too
      return [s, c] as [number, InkName];
    }).sort((a, b) => a[0] - b[0]);
    for (const [, c] of cands) {
      X.push(c);
      if (extend(n + 1)) return true;
      X.pop();
    }
    return false;
  };
  let note = '';
  if (!extend(0)) {
    // The approved ground cannot start a chain (its allowed inks do not pair with each other): start from the nearest
    // ground that can.
    const starts = GROUNDS.slice().sort((a, b) => inkDist(a, ground) - inkDist(b, ground));
    for (const g0 of starts) {
      X.length = 0; budget = 0;
      X.push(g0);
      if (extend(1)) { note = 'approved ground ' + ground + ' cannot start a chain; starts on ' + g0; break; }
    }
  }
  if (X[1] !== lit || X[2] !== shade) note += (note ? '; ' : '') + 'approved clouds ' + inks.join('/') + ' (lit ' + lit + ') → lit ' + X[1] + ', shade ' + X[2];
  const out = {inks: X.slice(), note};
  takeCache.set(key, out);
  return out;
}

/* ---- the four-ink takeover chain (round 7) ----
   As takeChain, but four dot inks are on screen at once: layer m has ground X(m), winning ink X(m+1), next ink X(m+2)
   and accents X(m+3), X(m+4). On top of takeChain's rules, every accent reads on the ground it is seen against:
   contrast(X(n), X(n−3)) ≥ 1.5 and contrast(X(n), X(n−4)) ≥ 1.5. The chain enters on `ground` with the inks nearest
   `prefer` (the approved tableau's inks, in order: winning, next, accents). */
const take4Cache = new Map<string, TakeChain>();
/** Muted inks: as grounds (every chain ink becomes one) at most one in three and never two in a row (round 8). */
const MUTED = new Set<InkName>(['olive', 'chocolate', 'forest', 'navy', 'plum', 'cream']);
export function takeChain4(ground: InkName, prefer: InkName[], seed: number, length = 60): TakeChain {
  for (const strict of [2, 1, 0]) {
    const c = takeChain4At(ground, prefer, seed, length, strict);
    if (c.inks.length === length) return strict === 2 ? c : {inks: c.inks, note: (c.note ? c.note + '; ' : '') + 'muted-ink rule relaxed to level ' + strict};
  }
  return takeChain4At(ground, prefer, seed, length, 0);
}
function takeChain4At(ground: InkName, prefer: InkName[], seed: number, length: number, strict: number): TakeChain {
  const key = ground + ':' + prefer.join(',') + ':' + seed + ':' + length + ':' + strict, hit = take4Cache.get(key);
  if (hit) return hit;
  const jit = (a: number, b: number): number => (hash32(seed * 7919 + a * 977 + b * 31 + ground.length * 13) % 1000) / 1000;
  const X: InkName[] = [];
  let budget = 0;
  const ok = (n: number, c: InkName): boolean => {
    if (X.slice(Math.max(0, n - 4)).includes(c)) return false;
    if (n >= 1 && DARK_TAKE.has(c) && DARK_TAKE.has(X[n - 1])) return false;
    if (n >= 1 && !allowedTake(X[n - 1]).includes(c)) return false;
    if (n >= 2 && contrast(c, X[n - 2]) < 1.5) return false;
    if (n >= 3 && contrast(c, X[n - 3]) < 1.5) return false;
    if (n >= 4 && contrast(c, X[n - 4]) < 1.5) return false;
    if (strict >= 1 && MUTED.has(c) && n >= 1 && MUTED.has(X[n - 1])) return false;
    if (strict >= 2 && MUTED.has(c) && n >= 2 && MUTED.has(X[n - 2])) return false;
    return true;
  };
  const extend = (n: number): boolean => {
    if (n === length) return true;
    if (++budget > 400000) return false;
    const cands = (n === 0 ? [ground] : GROUNDS.filter(c => ok(n, c))).map((c, i) => {
      let s = jit(n, i) * 0.6;
      if (n === 0) s = 0;
      else if (n <= prefer.length) s += Math.min(...prefer.slice(n - 1).map((p, j) => inkDist(c, p) * (1 + 0.3 * j))) * 4;
      else s += (FAMILY_TAKE[c] === FAMILY_TAKE[X[n - 1]] ? 1.5 : 0) + (c === 'cream' ? 0.8 : 0) - Math.min(4, contrast(c, X[n - 1])) * 0.2
        + (allowedTake(X[n - 2]).includes(c) ? -0.6 : 0) + (X.slice(Math.max(0, n - 9)).includes(c) ? 1.2 : 0) + (MUTED.has(c) ? 1.6 : 0) + (n >= 5 && X[n - 5] === c ? 2.5 : 0) + (n >= 6 && X[n - 6] === c ? 1.2 : 0);
      return [s, c] as [number, InkName];
    }).sort((a, b) => a[0] - b[0]);
    for (const [, c] of cands) {
      X.push(c);
      if (extend(n + 1)) return true;
      X.pop();
    }
    return false;
  };
  let note = '';
  if (!extend(0)) note = 'no chain from ' + ground;
  const want = prefer.join('/'), got = X.slice(1, 1 + prefer.length).join('/');
  if (want !== got) note += (note ? '; ' : '') + 'approved inks ' + want + ' → ' + got;
  const out = {inks: X.slice(), note};
  take4Cache.set(key, out);
  return out;
}

/* ---- the open chain (round 9): the whole palette ----
   Layer m has ground X(m) and five dealt inks X(m+1) … X(m+5) (X(m+1) wins and becomes the next ground). PAIRS is a
   preference now, not a rule. The rules, for an ink c placed at n:
     · no look-alikes in any active set: c is at OKLab distance ≥ LOOKALIKE from each of X(n−5) … X(n−1), and never
       forest with grass or pink with hotpink (both just over the threshold but read as one family on clouds);
     · readable: as the winning ink on its ground X(n−1), WCAG contrast ≥ 1.35; as the next ink and first accent (on
       X(n−2), X(n−3)) contrast ≥ 1.35 or a strong hue difference (OKLab distance ≥ 0.25: saturated inks of equal
       lightness read on a poster by hue); the two last accents (on X(n−4), X(n−5)) only need to be no look-alike of
       that ground (stricter rules leave no chain that covers the palette: measured);
     · no repeat within six (the active set is six different inks, and no ground repeats within six layers);
     · muted grounds (navy, plum, forest, cream) at most one in three and never two in a row;
     · offblack, white, olive and chocolate are not chain inks (white may appear as a guest cloud ink).
   Preferences: the winning ink in PAIRS[ground] either way round; inks not seen for longest first; skyblue and grass
   early (asked for by name); saturated grounds. Deterministic per seed. */
const LOOKALIKE = 0.17;
const OPEN_INKS: InkName[] = ['vermilion', 'orange', 'magenta', 'crimson', 'hotpink', 'pink', 'gold', 'sunny', 'grass', 'royal', 'skyblue', 'navy', 'plum', 'forest', 'cream'];
const OPEN_MUTED = new Set<InkName>(['navy', 'plum', 'forest', 'cream']);
const SAME_FAMILY = new Set(['forest|grass', 'grass|forest', 'pink|hotpink', 'hotpink|pink']);
export const inkDistance = (a: InkName, b: InkName): number => inkDist(a, b);
/** Whether two inks may share an active set (not look-alikes). */
export const distinctInks = (a: InkName, b: InkName): boolean => a !== b && inkDist(a, b) >= LOOKALIKE && !SAME_FAMILY.has(a + '|' + b);
/** Whether ink c reads on ground g. */
export const readsOn = (c: InkName, g: InkName): boolean => contrast(c, g) >= 1.35 || inkDist(c, g) >= 0.25;
const openCache = new Map<string, TakeChain>();
export function openChain(ground: InkName, seed: number, length = 80): TakeChain {
  const key = ground + ':' + seed + ':' + length, hit = openCache.get(key);
  if (hit) return hit;
  const jit = (a: number, b: number): number => (hash32(seed * 7919 + a * 977 + b * 31 + 17) % 1000) / 1000;
  const X: InkName[] = [ground];
  let budget = 0;
  const ok = (n: number, c: InkName): boolean => {
    for (let k = 1; k <= 6 && n - k >= 0; k++) if (X[n - k] === c) return false;
    for (let k = 1; k <= 5 && n - k >= 0; k++) { if (!distinctInks(c, X[n - k]) || (k === 1 ? contrast(c, X[n - k]) < 1.35 : k <= 3 && !readsOn(c, X[n - k]))) return false; }
    if (OPEN_MUTED.has(c) && ((n >= 1 && OPEN_MUTED.has(X[n - 1])) || (n >= 2 && OPEN_MUTED.has(X[n - 2])))) return false;
    return true;
  };
  const lastSeen = (c: InkName, n: number): number => { for (let k = n - 1; k >= 0; k--) if (X[k] === c) return n - k; return 99; };
  // Coverage (checked as the chain grows): any ten consecutive layers show at least twelve inks (layers m … m+9 show
  // X(m) … X(m+14)); every saturated ink is a ground within the first sixteen layers.
  const SAT: InkName[] = ['vermilion', 'orange', 'magenta', 'crimson', 'hotpink', 'pink', 'gold', 'sunny', 'grass', 'royal', 'skyblue'];
  const covered = (n: number): boolean => {
    // Skyblue and grass (asked for by name) are on screen in the first two layers (X(0) … X(6)).
    if (n === 6 && (!X.includes('skyblue') || !X.includes('grass'))) return false;
    if (n >= 15 && new Set(X.slice(n - 14, n + 1)).size < 12) return false;
    if (n === 15) for (const c of SAT) if (!X.slice(0, 16).includes(c)) return false;
    if (n < 15) { const missing = SAT.filter(c => !X.includes(c)).length; if (missing > 16 - (n + 1)) return false; }
    return true;
  };
  const extend = (n: number): boolean => {
    if (n === length) return true;
    if (++budget > 2000000) return false;
    const cands = OPEN_INKS.filter(c => ok(n, c)).map((c, i) => {
      let s = jit(n, i) * 0.8 - Math.min(16, lastSeen(c, n)) * 0.12;
      if (allowedTake(X[n - 1]).includes(c) || PAIRS[X[n - 1]]?.includes(c)) s -= 0.5;   // the winner pairs with its ground
      if (OPEN_MUTED.has(c)) s += 0.9;
      if (n <= 4 && (c === 'skyblue' || c === 'grass')) s -= 3;
      return [s, c] as [number, InkName];
    }).sort((a, b) => a[0] - b[0]);
    for (const [, c] of cands) {
      X.push(c);
      if (covered(n) && extend(n + 1)) return true;
      X.pop();
    }
    return false;
  };
  const okAll = extend(1);
  const out = {inks: X.slice(), note: okAll ? '' : 'open chain incomplete at ' + X.length};
  openCache.set(key, out);
  return out;
}

/** Continue a long-running sky without exhausting its palette. Find a seam inside
    the solved chain where the next six slots also meet the opening ink rules.
    Keep the full prefix whenever possible and never search during a frame. */
export function cyclingInk(inks: InkName[]): (index: number) => InkName {
  const n = inks.length;
  for (let end = n; end >= 7; end--) {
    for (let start = 0; start <= end - 7; start++) {
      let ok = true;
      for (let i = 0; i < 6 && ok; i++) {
        const c = inks[start + i];
        for (let k = i + 1; k <= 6; k++) {
          const prev = inks[end + i - k];
          if (c === prev || (k <= 5 && !distinctInks(c, prev)) ||
              (k === 1 && contrast(c, prev) < 1.35) || (k >= 2 && k <= 3 && !readsOn(c, prev)) ||
              (k <= 2 && OPEN_MUTED.has(c) && OPEN_MUTED.has(prev))) { ok = false; break; }
        }
      }
      if (ok) return j => inks[j < end ? j : start + (j - start) % (end - start)];
    }
  }
  // Even a short study palette must not clamp every foreground slot to its ground.
  return j => inks[j % n];
}
