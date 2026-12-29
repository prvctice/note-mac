/* What the notes do: the cat hears them, their names are written over the brow or out past the cheeks, and each one pulls
   the screen's three beams off their stripes around itself for as long as it sounds. No drawing happens here. */
import type {SceneRegistryNote} from '../../src/core/scene-registry.js';
import {Cat, clamp, ease} from './cat.js';
import {HIGH, nameOf, type} from './letters.js';

/** At most this many names, rings and pulls at once (the shaders' arrays). */
export const MOST = 8;
/** How much of the letters' sheet one name has. */
export const SHEET = 40;
/* What the frame takes in at the face, in distances between the eyes, and how many spots stand on top of each other. */
const TALL = 1.56, CLOSE = 1.6, AIM = -.235, SPOTS = 138;

export interface View {
  width: number; height: number;
  /** The face the frame takes in, and where its middle falls, in distances between the eyes. */
  frame: [number, number]; aim: [number, number];
  /** Pixels between spots along the diagonal, and across one letter dot; the picture's size in letter dots. */
  pitch: number; dot: number; across: number; down: number;
}
/** Always too close to see the head. A tall window holds the two eyes and no more. */
export function viewOf(width: number, height: number): View {
  const tall = Math.max(TALL, CLOSE * height / width), wide = tall * width / height;
  const pitch = Math.max(5, height / SPOTS), dot = pitch * Math.SQRT1_2;
  // The cat sits a little to the left. A narrow window follows it there, so that both eyes stay in.
  return {width, height, frame: [wide, tall], aim: [-.2 * clamp((2.5 - wide) / .8), AIM], pitch, dot, across: width / dot, down: height / dot};
}

interface Name { midi: number; x: number; y: number; width: number; column: number; age: number; off: number; split: number; strength: number }
interface Pull { midi: number; vel: number; x: number; y: number; held: boolean; age: number; power: number; way: 1 | -1 }

export class Play {
  readonly cat = new Cat();
  readonly sheet = new Uint8Array(SHEET * MOST * HIGH);
  /** The letters changed since they were last drawn with. */
  written = false;
  readonly slots = new Float32Array(MOST * 4);
  readonly states = new Float32Array(MOST * 4);
  readonly touch = new Float32Array(MOST * 4);
  readonly pulls = new Float32Array(MOST * 4);
  view = viewOf(16, 9);
  time = 0;
  pose = this.cat.step(1 / 60);
  names: Name[] = [];
  private rings: {at: number[]; age: number; vel: number}[] = [];
  private held: Pull[] = [];
  private recent: number[] = [];
  private wash: {age: number; size: number} | null = null;
  private struck = 0;

  clear(): void { this.names = []; this.rings = []; this.held = []; this.recent = []; this.wash = null; this.cat.reset(); }

  on({midi, vel = .7, continuous}: SceneRegistryNote): void {
    // Only keys: the host's pulses (drums, a track's audio) have no note name to write.
    if (continuous || !Number.isInteger(midi)) return;
    const {across, down} = this.view;
    this.names = this.names.filter(n => n.midi !== midi);
    if (this.names.length >= MOST) this.names.splice(Math.max(0, this.names.findIndex(n => n.off)), 1);
    const word = type(nameOf(midi)), [x, y] = this.place(midi, word.width);
    const column = Array.from({length: MOST}, (_, i) => i).find(i => !this.names.some(n => n.column === i)) ?? 0;
    for (let j = 0; j < HIGH; j++) for (let i = 0; i < SHEET; i++) this.sheet[(j * MOST + column) * SHEET + i] = i < word.width && word.lit(i, j) ? 255 : 0;
    this.written = true;
    this.names.push({midi, x, y, width: word.width, column, age: 0, off: 0, split: 5 + 11 * vel, strength: 0});
    const cx = x + word.width / 2, cy = y + HIGH / 2, at = this.toFace(cx / across, cy / down);
    this.rings.push({at, age: 0, vel}); if (this.rings.length > MOST) this.rings.shift();
    for (const h of this.held) if (h.midi === midi) h.held = false;
    this.held.push({midi, vel, x: cx, y: cy, held: true, age: 0, power: 0, way: ++this.struck & 1 ? 1 : -1}); if (this.held.length > MOST) this.held.shift();
    // Three or more struck together pull the whole picture for a moment.
    this.recent = this.recent.filter(t => this.time - t < .12); this.recent.push(this.time);
    if (this.recent.length === 3) this.wash = {age: 0, size: .35 + .65 * vel * vel};
    this.cat.noteOn(midi, vel, at);
  }
  off(midi: number): void {
    const name = this.names.find(n => n.midi === midi && !n.off);
    if (name) name.off = 1e-6;
    for (const p of this.held) if (p.midi === midi) p.held = false;
    this.cat.noteOff(midi);
  }
  /** Pitch runs left to right. Names go over the brow or out past the cheeks, never on the face. In letter dots. */
  private place(midi: number, width: number): [number, number] {
    const {across, down} = this.view, u = clamp((midi - 38) / 46, .02, .98), v = .5 + .5 * Math.sin(midi * 2.39996), above = midi * 7 % 12 % 2 === 0 || u > .16 && u < .66;
    const x = Math.round(3 + u * (across - width - 6)), floor = Math.floor(down) - HIGH - 3;
    const y = Math.round(above ? 4 + v * .09 * down : Math.min(down * (.74 + .16 * v), floor));
    // Step aside for a neighbour: another line of the same strip first, then along it. Only a fistful of keys gets that far.
    const lines = above ? [y, 4, 14, 24] : [y, floor, floor - 10, floor - 20];
    const free = (x: number, y: number) => !this.names.some(n => !n.off && x < n.x + n.width + 3 && x + width + 3 > n.x && Math.abs(y - n.y) < HIGH + 3);
    for (let step = 0; step < 24; step++) for (const line of lines) {
      const at = Math.round(clamp(x + (step & 1 ? -1 : 1) * Math.ceil(step / 2) * 6, 3, across - width - 3));
      if (free(at, line)) return [at, clamp(line, 2, floor)];
    }
    return [x, y];
  }
  private toFace(x: number, y: number): [number, number] {
    const {aim, frame} = this.view;
    return [aim[0] + (x - .5) * frame[0], aim[1] + (.5 - y) * frame[1]];
  }

  step(dt: number): void {
    this.time += dt; this.pose = this.cat.step(dt);
    for (const n of this.names) {
      n.age += dt; if (n.off) n.off += dt;
      n.split = n.off ? n.split + dt * 14 : ease(n.split, 0, dt, .085);
      n.strength = n.off ? clamp(1 - n.off / .28) : clamp(n.age / .03);
    }
    this.names = this.names.filter(n => !n.off || n.off < .28);
    for (const h of this.held) {
      h.age += dt;
      const goal = h.held ? h.vel * (.42 + .58 * Math.exp(-h.age / 5)) : 0;
      h.power = ease(h.power, goal, dt, goal > h.power ? .11 : h.held ? 1.2 : .75);
    }
    this.held = this.held.filter(h => h.held || h.power > .012);
    if (this.wash && (this.wash.age += dt) > 5) this.wash = null;
    for (const r of this.rings) r.age += dt;
    this.rings = this.rings.filter(r => r.age < .8);
  }

  /** How far a chord has pulled the whole picture. */
  get stain(): number { const w = this.wash; return w ? w.size * (1 - Math.exp(-w.age / .22)) * Math.exp(-w.age / .8) : 0; }
  /** Writes what is sounding into the arrays the shaders read. */
  write(): void {
    const {dot} = this.view, {slots, states, touch, pulls} = this;
    for (const list of [slots, states, touch, pulls]) list.fill(0);
    this.held.forEach((h, i) => pulls.set([h.x * dot, h.y * dot, h.power * h.way, (h.midi % 12) / 12 * Math.PI * 2 + this.time * .16 * h.way], i * 4));
    this.names.forEach((n, i) => { slots.set([n.x, n.y, n.width, HIGH], i * 4); states.set([n.column * SHEET, n.split < .06 ? 0 : n.split, n.strength, 0], i * 4); });
    // Several at once share the strength of one, and none of them gets as far as the eyes.
    const share = 1 / Math.sqrt(Math.max(1, this.rings.length));
    this.rings.forEach((r, i) => touch.set([...r.at, .05 + .27 * (1 - Math.exp(-r.age / .20)), share * (.20 + .26 * r.vel) * (1 - r.age / .8) ** 2], i * 4));
  }
}
