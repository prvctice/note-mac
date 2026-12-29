/* The Display's dot-matrix glyphs (note-display.ts): its three faces (the small 5×7 type, the big figures, the micro
   labels) and the caps' values, the transport's and the rail's icon bitmaps (with ↻ and the count-in's metronome at any
   angle), the NOTE mark sampled from assets/note-logo.svg's geometry, and the metronome's raster. Pure: computed once,
   cached by angle or size; no DOM. */
import type {Face, Glyph, Bitmap, MarkGlyph, MarkBox, IconName, Display, Metro} from './note-display.js';

// Faces. Rows are space-separated, '#' lit. The small face is a 5×7 body with an eighth row
// for descenders; the big face is 7×11 figures. Glyphs set proportionally with one dark column
// between them; figures are tabular.
const SMALL = {
  ' ': '.. .. .. .. .. .. ..',
  '!': '# # # # # . #',
  '"': '#.# #.# ... ... ... ... ...',
  '#': '.#.#. .#.#. ##### .#.#. ##### .#.#. .#.#.',
  '$': '..#.. .#### #.#.. .###. ..#.# ####. ..#..',
  '%': '##... ##..# ...#. ..#.. .#... #..## ...##',
  '&': '.##.. #..#. #.#.. .#... #.#.# #..#. .##.#',
  "'": '# # . . . . .',
  '(': '..# .#. #.. #.. #.. .#. ..#',
  ')': '#.. .#. ..# ..# ..# .#. #..',
  '*': '..... ..#.. #.#.# .###. #.#.# ..#.. .....',
  '+': '..... ..#.. ..#.. ##### ..#.. ..#.. .....',
  ',': '.. .. .. .. .. .# .# #.',
  '-': '.... .... .... #### .... .... ....',
  '.': '. . . . . . #',
  '/': '..... ....# ...#. ..#.. .#... #.... .....',
  '0': '.###. #...# #..## #.#.# ##..# #...# .###.',
  '1': '..#.. .##.. ..#.. ..#.. ..#.. ..#.. .###.',
  '2': '.###. #...# ....# ...#. ..#.. .#... #####',
  '3': '##### ...#. ..#.. ...#. ....# #...# .###.',
  '4': '...#. ..##. .#.#. #..#. ##### ...#. ...#.',
  '5': '##### #.... ####. ....# ....# #...# .###.',
  '6': '..##. .#... #.... ####. #...# #...# .###.',
  '7': '##### ....# ...#. ..#.. .#... .#... .#...',
  '8': '.###. #...# #...# .###. #...# #...# .###.',
  '9': '.###. #...# #...# .#### ....# ...#. .##..',
  ':': '. . # . . # .',
  ';': '.. .. .# .. .. .# .# #.',
  '<': '...# ..#. .#.. #... .#.. ..#. ...#',
  '=': '..... ..... ##### ..... ##### ..... .....',
  '>': '#... .#.. ..#. ...# ..#. .#.. #...',
  '?': '.###. #...# ....# ...#. ..#.. ..... ..#..',
  '@': '.###. #...# #.### #.#.# #.### #.... .####',
  'A': '.###. #...# #...# ##### #...# #...# #...#',
  'B': '####. #...# #...# ####. #...# #...# ####.',
  'C': '.###. #...# #.... #.... #.... #...# .###.',
  'D': '####. #...# #...# #...# #...# #...# ####.',
  'E': '##### #.... #.... ####. #.... #.... #####',
  'F': '##### #.... #.... ####. #.... #.... #....',
  'G': '.###. #...# #.... #.### #...# #...# .####',
  'H': '#...# #...# #...# ##### #...# #...# #...#',
  'I': '### .#. .#. .#. .#. .#. ###',
  'J': '..### ...#. ...#. ...#. ...#. #..#. .##..',
  'K': '#...# #..#. #.#.. ##... #.#.. #..#. #...#',
  'L': '#.... #.... #.... #.... #.... #.... #####',
  'M': '#...# ##.## #.#.# #.#.# #...# #...# #...#',
  'N': '#...# #...# ##..# #.#.# #..## #...# #...#',
  'O': '.###. #...# #...# #...# #...# #...# .###.',
  'P': '####. #...# #...# ####. #.... #.... #....',
  'Q': '.###. #...# #...# #...# #.#.# #..#. .##.#',
  'R': '####. #...# #...# ####. #.#.. #..#. #...#',
  'S': '.#### #.... #.... .###. ....# ....# ####.',
  'T': '##### ..#.. ..#.. ..#.. ..#.. ..#.. ..#..',
  'U': '#...# #...# #...# #...# #...# #...# .###.',
  'V': '#...# #...# #...# #...# #...# .#.#. ..#..',
  'W': '#...# #...# #...# #.#.# #.#.# #.#.# .#.#.',
  'X': '#...# #...# .#.#. ..#.. .#.#. #...# #...#',
  'Y': '#...# #...# .#.#. ..#.. ..#.. ..#.. ..#..',
  'Z': '##### ....# ...#. ..#.. .#... #.... #####',
  '[': '### #.. #.. #.. #.. #.. ###',
  '\\': '..... #.... .#... ..#.. ...#. ....# .....',
  ']': '### ..# ..# ..# ..# ..# ###',
  '^': '..#.. .#.#. #...# ..... ..... ..... .....',
  '_': '..... ..... ..... ..... ..... ..... ..... #####',
  '`': '#. .# .. .. .. .. ..',
  'a': '..... ..... .###. ....# .#### #...# .####',
  'b': '#.... #.... #.##. ##..# #...# #...# ####.',
  'c': '.... .... .### #... #... #... .###',
  'd': '....# ....# .##.# #..## #...# #...# .####',
  'e': '..... ..... .###. #...# ##### #.... .###.',
  'f': '..## .#.. .#.. ###. .#.. .#.. .#..',
  'g': '..... ..... .#### #...# #...# .#### ....# .###.',
  'h': '#.... #.... #.##. ##..# #...# #...# #...#',
  'i': '# . # # # # #',
  'j': '..# ... ..# ..# ..# ..# ..# ##.',
  'k': '#... #... #..# #.#. ##.. #.#. #..#',
  'l': '#. #. #. #. #. #. .#',
  'm': '..... ..... ##.#. #.#.# #.#.# #.#.# #.#.#',
  'n': '..... ..... #.##. ##..# #...# #...# #...#',
  'o': '..... ..... .###. #...# #...# #...# .###.',
  'p': '..... ..... ####. #...# #...# ####. #.... #....',
  'q': '..... ..... .#### #...# #...# .#### ....# ....#',
  'r': '.... .... #.## ##.. #... #... #...',
  's': '.... .... .### #... .##. ...# ###.',
  't': '.#.. .#.. ###. .#.. .#.. .#.. ..##',
  'u': '..... ..... #...# #...# #...# #..## .##.#',
  'v': '..... ..... #...# #...# #...# .#.#. ..#..',
  'w': '..... ..... #...# #...# #.#.# #.#.# .#.#.',
  'x': '..... ..... #...# .#.#. ..#.. .#.#. #...#',
  'y': '..... ..... #...# #...# #...# .#### ....# .###.',
  'z': '..... ..... ##### ...#. ..#.. .#... #####',
  '{': '..# .#. .#. #.. .#. .#. ..#',
  '|': '# # # # # # #',
  '}': '#.. .#. .#. ..# .#. .#. #..',
  '~': '..... ..... .#... #.#.# ...#. ..... .....',
  '♯': '.#.#. ##### .#.#. .#.#. ##### .#.#. .....',
  '♭': '#... #... #.#. ##.# #..# #.#. ##..',
  // A chord's marks (src/ui/chords.ts: B°, Bø7, in the Display's key place).
  '°': '.#. #.# .#. ... ... ... ...',
  'ø': '..... ....# .###. #..## #.#.# ##..# ####.',
  '·': '. . . # . . .',
  '−': '.... .... .... #### .... .... ....',
  '∞': '..... ..... .#.#. #.#.# .#.#. ..... .....',
  // The shortcut marks a screen Menu prints (kit.ts): command, shift, option, delete.
  '⌘': '##.## #.#.# .###. .#.#. .###. #.#.# ##.##',
  '⇧': '..#.. .#.#. #...# ##.## .#.#. .#.#. .###.',
  '⌥': '##... ..#.. ..#.. ...#. ...## ..... .....',
  '⌫': '........ ..###### .#.#.#.# #...#..# .#.#.#.# ..###### ........',
  // The arrows a shortcut names (⌥↑ ⌥↓: a note's velocity).
  '↑': '..#.. .###. #.#.# ..#.. ..#.. ..#.. ..#..',
  '↓': '..#.. ..#.. ..#.. ..#.. #.#.# .###. ..#..',
  '…': '..... ..... ..... ..... ..... ..... #.#.#',
  '▶': '#... ##.. ###. #### ###. ##.. #...',
  '■': '..... ##### ##### ##### ##### ##### .....'
};
const BIG = {
  ' ': '....... ....... ....... ....... ....... ....... ....... ....... ....... ....... .......',
  '0': '..###.. .#...#. #.....# #.....# #.....# #.....# #.....# #.....# #.....# .#...#. ..###..',
  '1': '...#... ..##... .#.#... ...#... ...#... ...#... ...#... ...#... ...#... ...#... .#####.',
  '2': '..###.. .#...#. #.....# ......# .....#. ....#.. ...#... ..#.... .#..... #...... #######',
  '3': '..###.. .#...#. #.....# ......# .....#. ...##.. .....#. ......# #.....# .#...#. ..###..',
  '4': '.....#. ....##. ...#.#. ..#..#. .#...#. #....#. ####### .....#. .....#. .....#. .....#.',
  '5': '####### #...... #...... #.###.. ##...#. ......# ......# ......# #.....# .#...#. ..###..',
  '6': '...##.. ..#.... .#..... #...... #.###.. ##...#. #.....# #.....# #.....# .#...#. ..###..',
  '7': '####### ......# .....#. .....#. ....#.. ....#.. ...#... ...#... ...#... ...#... ...#...',
  '8': '..###.. .#...#. #.....# #.....# .#...#. ..###.. .#...#. #.....# #.....# .#...#. ..###..',
  '9': '..###.. .#...#. #.....# #.....# #.....# .#...## ..###.# ......# .....#. ....#.. ..##...',
  '.': '.. .. .. .. .. .. .. .. .. ## ##',
  ':': '.. .. .. ## ## .. .. ## ## .. ..',
  '-': '..... ..... ..... ..... ..... ##### ..... ..... ..... ..... .....',
  // For a panel display's one large value (kit.ts): the plus sign, and the lower case its value words need.
  '+': '....... ....... ...#... ...#... ...#... ####### ...#... ...#... ...#... ....... .......',
  a: '....... ....... ....... ....... .#####. ......# ......# .###### #.....# #....## .####.#',
  c: '....... ....... ....... ....... ..####. .#..... #...... #...... #...... .#..... ..####.',
  h: '#...... #...... #...... #...... #.###.. ##...#. #.....# #.....# #.....# #.....# #.....#',
  i: '... .#. ... ... ##. .#. .#. .#. .#. .#. ###',
  m: '....... ....... ....... ....... ###.##. #..#..# #..#..# #..#..# #..#..# #..#..# #..#..#',
  o: '....... ....... ....... ....... ..###.. .#...#. #.....# #.....# #.....# .#...#. ..###..',
  r: '....... ....... ....... ....... #.####. ##..... #...... #...... #...... #...... #......',
  t: '..... .#... .#... .#... ##### .#... .#... .#... .#... .#... ..###'
};
export function face(defs: Record<string, string>, rows: number): Face {
  const out = {rows} as Face;
  for (const ch of Object.keys(defs)) {
    const lines = defs[ch].split(' '), dots: number[] = [];
    lines.forEach((line, r) => { for (let c = 0; c < line.length; c++) if (line[c] === '#') dots.push(c, r); });
    out[ch] = {w: lines[0].length, dots};
  }
  return out;
}
// The labels' micro face ("visual", "sound", "bpm", "key", "note"): lowercase, a 4-dot x-height (the small
// face's is 5), ascenders two above it and one descender, three dots wide (m five); its baseline sits on the
// small face's, so a label reads a step smaller over its value at the same pitch.
const MICRO = {
  ' ': '.. .. .. .. .. .. ..',
  a: '... ... ##. ..# #.# .## ...', b: '#.. #.. ##. #.# #.# ##. ...', d: '..# ..# .## #.# #.# .## ...', e: '... ... .#. ### #.. .## ...',
  i: '# . # # # # .', k: '#.. #.. #.# ##. #.# #.# ...', l: '#. #. #. #. #. .# ..', m: '..... ..... ##.#. #.#.# #.#.# #.#.# .....',
  n: '... ... ##. #.# #.# #.# ...', o: '... ... .#. #.# #.# .#. ...', p: '... ... ##. #.# #.# ##. #..', s: '... ... .## #.. ..# ##. ...',
  t: '... .#. ### .#. .#. ..# ...', u: '... ... #.# #.# #.# .## ...', v: '... ... #.# #.# #.# .#. ...', y: '... ... #.# #.# .## ..# ##.',
  // For the panels' displays (kit.ts), whose labels say more than the rail's.
  c: '... ... .## #.. #.. .## ...', f: '.## .#. ### .#. .#. .#. ...', g: '... ... .## #.# .## ..# ##.', h: '#.. #.. ##. #.# #.# #.# ...',
  r: '... ... #.# ##. #.. #.. ...', w: '..... ..... #...# #.#.# #.#.# .#.#. .....', x: '... ... #.# .#. .#. #.# ...',
  '1': '.# ## .# .# .# .# ..', '2': '##. ..# ..# .#. #.. ### ...',
  '3': '##. ..# .#. ..# ..# ##. ...', '4': '#.# #.# #.# ### ..# ..# ...',
  '5': '### #.. ##. ..# ..# ##. ...', '6': '.## #.. ##. #.# #.# .#. ...',
  '·': '. . . # . . .'
};
export const FACE_S = face(SMALL, 8);
export const FACE_B = face(BIG, 11);
export const FACE_L = face(MICRO, 7);
// The transport's glyphs, ten rows each, centred on the text body.
export function bitmap(rows: string): Bitmap { const lines = rows.split(' '), dots: number[] = []; lines.forEach((l, r) => { for (let c = 0; c < l.length; c++) if (l[c] === '#') dots.push(c, r); }); return {w: lines[0].length, h: lines.length, dots}; }
export const TR = {
  rec: bitmap('...####... ..######.. .########. ########## ########## ########## ########## .########. ..######.. ...####...'),
  recRing: bitmap('...####... .##....##. .#......#. #........# #........# #........# #........# .#......#. .##....##. ...####...'),
  recOff: bitmap('...####... .##....##. .#.....##. #.....#..# #....#...# #...#....# #..#.....# .##.....#. .##....##. ...####...'),
  play: bitmap('#....... ###..... #####... #######. ######## ######## #######. #####... ###..... #.......'),
  stop: bitmap('........ ######## ######## ######## ######## ######## ######## ######## ######## ........'),
  loop: bitmap('......#... ...#####.. .##...#... .#........ #......... #........# #........# #........# .#......#. .##....##. ...####...'),
  // The sound key: a speaker sounding (two waves), and struck out while sound is off.
  speaker: bitmap('....#....... ...##....#.. #####..#..#. #####...#..# #####...#..# #####...#..# #####...#..# #####..#..#. ...##....#.. ....#.......'),
  speakerOff: bitmap('....#....... ...##....... #####.#...#. #####..#.#.. #####...#... #####..#.#.. #####.#...#. #####....... ...##....... ....#.......')
};
export const CAP = '#1c1c1b';
export const CAP_R = 6;
export const CAP_PITCH = 44; // flat key caps, no bevel; a cap and its gap make a 44px target
// ↻ at any angle: TR.loop (●'s ring, gap at the upper right, its head riding the top) turned about the ring's centre (4.5, 5.5), sampled back onto a 16-dot grid centred
// on it (each target dot takes the nearest source dot, so no holes open); at 0° it is the bitmap exactly.
// Cached by whole degrees.
const loopCache = new Map<number, Bitmap>();
export function loopGlyph(deg: number): Bitmap {
  const key = Math.round(((deg % 360) + 360) % 360); if (loopCache.has(key)) return loopCache.get(key)!;
  const src = TR.loop, has = new Set<string>(), N = 16, c0 = 7.5, sx0 = 4.5, sy0 = 5.5, th = key * Math.PI / 180, cos = Math.cos(th), sin = Math.sin(th), dots: number[] = [];
  for (let i = 0; i < src.dots.length; i += 2) has.add(src.dots[i] + ',' + src.dots[i + 1]);
  for (let r = 0; r < N; r++) for (let c = 0; c < N; c++) {
    const dx = c - c0, dy = r - c0, sx = Math.round(sx0 + cos * dx + sin * dy), sy = Math.round(sy0 - sin * dx + cos * dy);
    if (has.has(sx + ',' + sy)) dots.push(c, r);
  }
  const out = {w: N, h: N, dots};
  loopCache.set(key, out);
  return out;
}
// The count-in's metronome, nine rows (as the Display's, rasterMetronome, without the weight): a body tapering from
// 9 dots to 3 and an arm of 7 from a pivot a row up, at `deg` degrees (cached by whole degrees). Its hover swings it.
// Nine wide, not eleven (the column's keys are one width), so with its bars as a superscript
// (VALUE_SUP) it is 13 columns, the width of the column's other glyphs and their air.
const metroIconCache = new Map<number, Bitmap>();
export function metroIcon(deg: number): Bitmap {
  const key = Math.round(deg); if (metroIconCache.has(key)) return metroIconCache.get(key)!;
  const W = 9, R = 9, cx = 4, py = R - 2, a = key * Math.PI / 180, dots: number[] = [], seen = new Set<string>();
  const put = (c: number, r: number) => { const k = c + ',' + r; if (c < 0 || c >= W || r < 0 || r >= R || seen.has(k)) return; seen.add(k); dots.push(c, r); };
  for (let t = 0; t <= 7; t += .5) put(Math.round(cx + Math.sin(a) * t), Math.round(py - Math.cos(a) * t));
  for (let r = 0; r < R; r++) {
    const half = Math.floor(1 + 3.5 * r / (R - 1)); // whole dots, so the body is symmetric
    put(cx - half, r); put(cx + half, r);
    if (r === 0 || r === R - 1) for (let c = cx - half; c <= cx + half; c++) put(c, r);
  }
  const out = {w: W, h: R, dots}; metroIconCache.set(key, out); return out;
}
export const METRO_ICON_DEG = 28;
// The rail's click (a Display part come back as a cap): the Display's metronome on the rail icons' ten rows, a tall
// trapezoid nine dots wide with an arm of six from a pivot two rows up (clear of the head) and a three-dot weight on it, at `deg` degrees (cached
// by whole degrees). weight and body: its dots split, so the weight can print in its own ink.
export interface ClickBitmap extends Bitmap { weight: number[]; body: number[] }
const clickCache = new Map<number, ClickBitmap>();
export function clickIcon(deg: number): ClickBitmap {
  const key = Math.round(deg); if (clickCache.has(key)) return clickCache.get(key)!;
  const W = 9, R = 10, cx = 4, py = R - 2, a = key * Math.PI / 180, dots: number[] = [], seen = new Set<string>();
  const put = (c: number, r: number) => { const k = c + ',' + r; if (c < 0 || c >= W || r < 0 || r >= R || seen.has(k)) return; seen.add(k); dots.push(c, r); };
  const wc = Math.round(cx + Math.sin(a) * 4), wr = Math.round(py - Math.cos(a) * 4);
  for (const dc of [-1, 0, 1]) put(wc + dc, wr);
  const n = dots.length;
  for (let t = 0; t <= 6; t += .5) put(Math.round(cx + Math.sin(a) * t), Math.round(py - Math.cos(a) * t));
  for (let r = 0; r < R; r++) {
    const half = Math.round(1.5 + 2.5 * r / (R - 1));
    put(cx - half, r); put(cx + half, r);
    if (r === 0 || r === R - 1) for (let c = cx - half; c <= cx + half; c++) put(c, r);
  }
  const out = {w: W, h: R, dots, weight: dots.slice(0, n), body: dots.slice(n)}; clickCache.set(key, out); return out;
}
// The rail's sound (a Display part come back as a cap): one period of a sine, ten columns and the first again, two
// dots at each crossing and flat at the peaks. shift: the wave moved right by whole columns (its hover travels it a
// period, back where it began).
const WAVE = [[4, 5], [2, 3], [1], [1], [2, 3], [4, 5], [6, 7], [8], [8], [6, 7]];
const waveCache = new Map<number, Bitmap>();
export function waveIcon(shift: number): Bitmap {
  const key = ((Math.round(shift) % WAVE.length) + WAVE.length) % WAVE.length; if (waveCache.has(key)) return waveCache.get(key)!;
  const dots: number[] = [];
  for (let c = 0; c <= WAVE.length; c++) for (const r of WAVE[((c - key) % WAVE.length + WAVE.length) % WAVE.length]) dots.push(c, r);
  const out = {w: WAVE.length + 1, h: 10, dots}; waveCache.set(key, out); return out;
}
// The rail's icons (display.icon), on the same caps: Recall as a clock winding back, the Mixer as three faders,
// Tracks as lanes holding regions, Drums as a drum machine's grid of pads, Library as takes
// standing on a shelf, Keys as a little keyboard; and the Display's parts that come back to the rail when it cannot hold
// them: sound as a wave, the tempo as a tempo mark (a quarter note and its equals sign, ♩=), the click as the metronome.
export const ICON: Record<IconName, Bitmap> = {
  recall: bitmap('....#####... ...#.....#.. #.#.......#. ##....#....# ####..#....# ......#....# .......#...# ..#.....#..# ..#.......#. ...#.....#.. ....#####...'),
  mixer: bitmap('.#...#...#. .#..###..#. .#..###..#. .#...#...#. ###..#...#. ###..#...#. .#...#..### .#...#..### .#...#...#. .#...#...#.'),
  tracks: bitmap('.......... ######.... ######.... .......... ...####### ...####### .......... .#####.... .#####.... ..........'),
  drums: bitmap('........... ###.###.### ###.###.### ........... ###.###.### ###.###.### ........... ###.###.### ###.###.### ...........'),
  library: bitmap('..........# .##.......# .##.##...#. .##.##...#. .##.##..#.. .##.##..#.. .##.##.#... .##.##.#... ........... ###########'),
  keys: bitmap('............ ............ ############ #.##.##.##.# #.##.##.##.# #..#..#..#.# #..#..#..#.# ############ ............ ............'),
  sound: waveIcon(0),
  tempo: bitmap('...#....... ...#....... ...#....... ...#...#### ...#....... ...#...#### .###....... ####....... ###........ ...........'),
  click: clickIcon(0),
  // The Tracks band's caps, nine rows (they sit in smaller caps): mute a speaker struck out, solo headphones,
  // quantize two arrows pulled onto a line (its grid prints beside it: VALUE), the options three dots, the
  // count-in a metronome (its bars beside it), Snap a horseshoe magnet (its poles apart from its body), Follow the
  // playhead with an arrow, zoom a lens with − or +.
  mute: bitmap('....##...... ...###...... ######.#...# ######..#.#. ######...#.. ######..#.#. ######.#...# ...###...... ....##......'),
  solo: bitmap('..#####.. .##...##. ##.....## #.......# ##.....## ###...### ###...### ###...### .##...##.'),
  quantize: bitmap('....#.... ....#.... ##..#..## .##.#.##. ..###.#.. .##.#.##. ##..#..## ....#.... ....#....'),
  more: bitmap('........... ........... ........... ##..##..##. ##..##..##. ........... ........... ........... ...........'),
  countIn: metroIcon(METRO_ICON_DEG),
  snap: bitmap('##.....## ##.....## ......... ##.....## ##.....## ##.....## ###...### .#######. ..#####..'),
  follow: bitmap('###....... .#........ .#...#.... .#...##... .#######.. .#...##... .#...#.... .#........ .#........'),
  zoomIn: bitmap('..###.... .#...#... #..#..#.. #.###.#.. #..#..#.. .#...#... ..####... .....##.. ......##.'),
  zoomOut: bitmap('..###.... .#...#... #.....#.. #.###.#.. #.....#.. .#...#... ..####... .....##.. ......##.'),
  // An audio track's caps: Arm a record dot (the input opened for a take), Monitor a speaker sounding (the input heard).
  arm: bitmap('......... ...###... ..#####.. .#######. .#######. .#######. ..#####.. ...###... .........'),
  monitor: bitmap('....##...... ...###...#.. ######.#..#. ######..#.#. ######..#.#. ######..#.#. ######.#..#. ...###...#.. ....##......'),
  // The website's rail (src/app.ts): get the app, an arrow down into a tray (the About plate's Get the app key wears it too).
  download: bitmap('....##.... ....##.... ....##.... .#..##..#. ..#.##.#.. ...####... ....##.... .......... ##......## ##########')
};
// The control kit's icon keys (kit.ts), printed by the same painter as
// the rail's caps: close, plus and minus as two-dot strokes (as the tracks and drums icons are built) so they read as
// marks on a 28 px key; pop out an arrow leaving its box; the Picker's chevron; search a lens; more is the band's own;
// next an arrow pointing right in close's two-dot strokes (the first-run guide's skip key, under its close key).
// The Home plate's faced keys (src/ui/home/home-keys.ts) take larger faces in the transport's idiom, about ten rows of
// one-dot lines: a song file (a page with its corner turned), the guide (the pointer that points things out), help (a
// question mark), settings (a knob: its ring and pointer), an assistant (a four-point spark). New song takes plus.
export type KitIconName = 'close' | 'closeSmall' | 'next' | 'popOut' | 'putBack' | 'plus' | 'plusSmall' | 'minus' | 'chevron' | 'search' | 'more'
  | 'star' | 'starOn' | 'songFile' | 'guide' | 'help' | 'settings' | 'assistant' | 'download' | 'keys' | 'notesSmall';
export const KIT_ICON: Record<KitIconName, Bitmap> = {
  close: bitmap('##......## .##....##. ..##..##.. ...####... ....##.... ....##.... ...####... ..##..##.. .##....##. ##......##'),
  // close a step down, for a 22 px key in the title strip (the update notice's dismiss, src/ui/update-notice.ts).
  closeSmall: bitmap('##..## .####. ..##.. ..##.. .####. ##..##'),
  // Lines of text, the same size: a ready update's release notes.
  notesSmall: bitmap('###### ...... ###### ...... ####.. ......'),
  next: bitmap('....##.... .....##... ......##.. .......##. ########## ########## .......##. ......##.. .....##... ....##....'),
  popOut: bitmap('....##### .......## ......#.# .....#..# ##..#.... #..#....# #.......# #.......# #########'),
  // Put back: pop out's mirror, the arrow coming into its box.
  putBack: bitmap('........# .......#. ...#..#.. ...#.#... ##.##.... #..####.# #.......# #.......# #########'),
  plus: bitmap('....##.... ....##.... ....##.... ....##.... ########## ########## ....##.... ....##.... ....##.... ....##....'),
  // The small plus (the Add track key, a step down from the kit's keys): the same two-dot strokes, eight dots across.
  plusSmall: bitmap('...##... ...##... ...##... ######## ######## ...##... ...##... ...##...'),
  minus: bitmap('.......... .......... .......... .......... ########## ########## .......... .......... .......... ..........'),
  chevron: bitmap('#.....# .#...#. ..#.#.. ...#...'),
  search: bitmap('..###.... .#...#... #.....#.. #.....#.. #.....#.. .#...#... ..####... .....##.. ......##.'),
  more: ICON.more,
  // A favorite's star: its outline, and filled once it is one.
  star: bitmap('.....#..... ....#.#.... ....#.#.... ####...#### .#.......#. ..#.....#.. ..#..#..#.. .#..#.#..#. .#.#...#.#. .##.....##.'),
  starOn: bitmap('.....#..... ....###.... ....###.... ########### .#########. ..#######.. ..#######.. .####.####. .###...###. .##.....##.'),
  songFile: bitmap('######... #....##.. #....#.#. #....#### #.......# #.......# #.......# #.......# #.......# #########'),
  guide: bitmap('#........ ##....... ###...... ####..... #####.... ######... #######.. ####..... ##.##.... #...##... ....##...'),
  help: bitmap('.#####. ##...## .....## ....##. ...##.. ...##.. ....... ...##.. ...##..'),
  settings: bitmap('...#####... ..#.....#.. .#...#...#. #....#....# #....#....# #....#....# #.........# #.........# .#.......#. ..#.....#.. ...#####...'),
  assistant: bitmap('.....#..... .....#..... ....###.... ...#####... ..#######.. ########### ..#######.. ...#####... ....###.... .....#..... .....#.....'),
  // The website's About plate (src/ui/web-about.ts): get the app (the rail's download cap), keep playing (the rail's
  // keys).
  download: ICON.download,
  keys: ICON.keys,
};
// A cap's value beside its glyph (quantize's grid, the count-in's bars): figures three dots wide and five tall,
// centred on the glyph two columns after it.
export const VALUE = face({'0': '### #.# #.# #.# ###', '1': '.# ## .# .# .#', '2': '##. ..# .#. #.. ###', '4': '#.# #.# ### ..# ..#',
  '6': '.## #.. ### #.# ###', '8': '### #.# ### #.# ###', 'T': '### .#. .#. .#. .#.', '/': '..# ..# .#. #.. #..', '–': '... ... ### ... ...', ' ': '... ... ... ... ...'}, 5);
// A typographic dash or quote prints as the face's plain one (PLAIN: the Display's "velocity 64–110").
export const glyph = (f: Face, ch: string) => f[ch] || (PLAIN[ch] && f[PLAIN[ch]]) || f['?'] || f[' '];
/** Typographic quotes print as the faces' straight ones (a song's name in “quotes” on a panel's display), and the en and
    em dashes as the hyphen (an input pair, "Inputs 3–4"; an unknown reading, "—"). */
const PLAIN: Record<string, string> = {'“': '"', '”': '"', '‘': "'", '’': "'", '–': '-', '—': '-'};
/** A character's glyph in a face, never missing (kit.ts prints any text): the face's own; else '−' as the face's '-';
    else a typographic quote or a dash as the plain one; else the small face's, sitting on the face's baseline (dy); else a
    blank cell three dots wide. */
export function glyphIn(f: Face, ch: string): {g: Glyph; dy: number} {
  if (f[ch]) return {g: f[ch], dy: 0};
  if (PLAIN[ch]) return glyphIn(f, PLAIN[ch]);
  if (ch === '−' && f['-']) return {g: f['-'], dy: 0};
  const s = FACE_S[ch] || (ch === '−' ? FACE_S['-'] : null);
  if (s) return {g: s, dy: f.rows >= 11 ? 4 : 0};
  return {g: {w: 3, dots: []}, dy: 0};
}
export function measure(f: Face, text: string) {
  let w = 0;
  for (const ch of text) w += glyph(f, ch).w + 1;
  return Math.max(0, w - 1);
}
// The longest text that fits `cols`, ending in an ellipsis when cut.
export function fit(f: Face, text: string, cols: number) {
  if (measure(f, text) <= cols) return text;
  const chars = [...text];
  while (chars.length && measure(f, chars.join('').trimEnd() + '…') > cols) chars.pop();
  return chars.join('').trimEnd() + '…';
}

// ===== The NOTE mark, sampled from assets/note-logo.svg (64×64, stroke 4): a rectangle
// 43.6752×24.894 at (10.9117, 38.7259) turned -30° about that corner, and a closed ring of four
// cubic curves. A dot is lit where its centre lies within half a stroke (plus MARK_TUNE, in
// dots) of either path. Nothing is drawn by hand: change the SVG's numbers here and the dots follow.
const MARK_RECT = {x: 10.9117, y: 38.7259, w: 43.6752, h: 24.894, deg: -30};
const MARK_RING: number[][] = [[21.7637, 13.5823], [29.5332, 9.09663], [39.3665, 11.6847], [43.7505, 19.2778], [48.1344, 26.871],
  [45.459, 36.6809], [37.6895, 41.1666], [29.92, 45.6522], [20.0867, 43.0643], [15.7028, 35.4711], [11.319, 27.878],
  [13.9944, 18.0681], [21.7637, 13.5823]];
// A dot is lit where its centre lies within half a stroke plus MARK_TUNE (in dots) of either path,
// and at a tint over the next MARK_SOFT dots (0: none). MARK_FINE: the mark's dots per text dot.
// At the text's own pitch the mark is 17 dots tall and its ring and box knot into one tangle
// two mark dots per text dot, on the same
// grid lines and the same content height, keep it the mark at a glance. The stroke is drawn a
// touch thinner than the SVG's so the dots stay separate, as the type's do.
export const MARK_STROKE = 4;
export const MARK_TUNE = .1;
export const MARK_SOFT = 0;
export const MARK_FINE = 2;
/** The first segments are the box's four sides; the ring's curves follow. */
const MARK_BOX_SEGMENTS = 4;
const markSegments = (() => {
  const {x, y, w, h, deg} = MARK_RECT, t = deg * Math.PI / 180;
  const u = [Math.cos(t), Math.sin(t)], v = [-Math.sin(t), Math.cos(t)];
  const p0 = [x, y], p1 = [x + u[0] * w, y + u[1] * w], p2 = [p1[0] + v[0] * h, p1[1] + v[1] * h], p3 = [x + v[0] * h, y + v[1] * h];
  const segs: number[][][] = [[p0, p1], [p1, p2], [p2, p3], [p3, p0]];
  for (let s = 0; s + 3 < MARK_RING.length; s += 3) {
    const [a, b, c, d] = MARK_RING.slice(s, s + 4);
    let prev = a;
    for (let i = 1; i <= 48; i++) {
      const k = i / 48, m = 1 - k, wa = m * m * m, wb = 3 * m * m * k, wc = 3 * m * k * k, wd = k * k * k;
      const p = [wa * a[0] + wb * b[0] + wc * c[0] + wd * d[0], wa * a[1] + wb * b[1] + wc * c[1] + wd * d[1]];
      segs.push([prev, p]); prev = p;
    }
  }
  return segs;
})();
function toSegment(px: number, py: number, [a, b]: number[][]) {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const k = Math.max(0, Math.min(1, ((px - a[0]) * dx + (py - a[1]) * dy) / (dx * dx + dy * dy)));
  return Math.hypot(a[0] + k * dx - px, a[1] + k * dy - py);
}
// The inked extent: every segment's points, out by half a stroke.
export const MARK_BOX: MarkBox = (() => {
  const xs = markSegments.flatMap(s => [s[0][0], s[1][0]]), ys = markSegments.flatMap(s => [s[0][1], s[1][1]]), r = MARK_STROKE / 2;
  return {x0: Math.min(...xs) - r, y0: Math.min(...ys) - r, x1: Math.max(...xs) + r, y1: Math.max(...ys) + r};
})();
const markCache = new Map<string, MarkGlyph>();
// The mark as a glyph `rows` dots tall: {w, dots: [c, r, …], levels: [level, …]}.
export function mark(rows: number, tune = MARK_TUNE, soft = MARK_SOFT): MarkGlyph {
  const key = rows + ':' + tune + ':' + soft;
  if (markCache.has(key)) return markCache.get(key)!;
  const {x0, y0, x1, y1} = MARK_BOX, scale = rows / (y1 - y0), cols = Math.ceil((x1 - x0) * scale - .25);
  const ox = x0 - ((cols - (x1 - x0) * scale) / 2) / scale, core = MARK_STROKE / 2 * scale + tune, dots: number[] = [], levels: number[] = [];
  const keys: number[] = [], dist: number[] = [], mx = (x0 + x1) / 2, my = (y0 + y1) / 2, far = Math.hypot(x1 - x0, y1 - y0) / 2;
  for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
    const px = ox + (c + .5) / scale, py = y0 + (r + .5) / scale;
    let best = Infinity, at = 0;
    markSegments.forEach((seg, i) => { const e = toSegment(px, py, seg); if (e < best) { best = e; at = i; } });
    const d = best * scale; // in dots
    const level = d <= core ? 1 : soft > 0 ? Math.max(0, 1 - (d - core) / soft) : 0;
    if (level > .08) { dots.push(c, r); levels.push(Math.round(level * 8) / 8); keys.push(at); dist.push(Math.hypot(px - mx, py - my) / far); }
  }
  // For the animators: the dots in order along the outline (the box, then the ring), each one's distance from the
  // mark's centre (0–1), and which part each belongs to (1 the ring, 0 the box: the mark in two inks, mark-view.ts).
  const order = keys.map((k, i) => [k, i]).sort((a, b) => a[0] - b[0]).map(e => e[1]);
  const ring = keys.map(k => k >= MARK_BOX_SEGMENTS ? 1 : 0);
  const out = {w: cols, dots, levels, order, dist, ring};
  markCache.set(key, out);
  return out;
}

// The metronome (dots at the small face's pitch, 17 rows): a body tapering from METRO.base dots at the foot to
// METRO.top at the head, and an arm of METRO.arm dots from a pivot METRO.pivot rows up from the foot, with a
// 3×2 weight METRO.weight dots along it. The arm swings ±METRO.swing degrees.
export const METRO = {base: 15, top: 5, pivot: 3, arm: 11, weight: 7, swing: 25};
// Lit dots of the metronome at an arm angle (radians): {body: [c, r, …], arm: [c, r, …], weight: [c, r, …]}.
// Cached by the angle to a tenth of a degree (a fiftieth of a dot at the arm's tip), so a swinging arm reuses its frames.
const metroCache = new Map<number, Metro>();
export function metronome(angle: number) {
  const key = Math.round(angle * 1800 / Math.PI);
  let out = metroCache.get(key);
  if (!out) { if (metroCache.size > 1000) metroCache.clear(); metroCache.set(key, out = rasterMetronome(key * Math.PI / 1800)); }
  return out;
}
function rasterMetronome(angle: number): Metro {
  const W = METRO.base, R = 17, cx = (W - 1) / 2, body: number[] = [], arm: number[] = [], weight: number[] = [], seen = new Set<string>();
  const put = (list: number[], c: number, r: number) => { const k = c + ',' + r; if (c < 0 || c >= W || r < 0 || r >= R || seen.has(k)) return; seen.add(k); list.push(c, r); };
  // The arm and weight first, so they print over the body where they cross it.
  const py = R - 1 - METRO.pivot, sx = Math.sin(angle), sy = Math.cos(angle);
  const wc = Math.round(cx + sx * METRO.weight), wr = Math.round(py - sy * METRO.weight);
  for (const [dc, dr] of [[-1, 0], [0, 0], [1, 0], [-1, 1], [0, 1], [1, 1]]) put(weight, wc + dc, wr + dr);
  for (let t = 0; t <= METRO.arm; t += .5) put(arm, Math.round(cx + sx * t), Math.round(py - sy * t));
  for (let r = 0; r < R; r++) {
    const half = (METRO.top - 1) / 2 + ((W - METRO.top) / 2) * r / (R - 1);
    put(body, Math.round(cx - half), r); put(body, Math.round(cx + half), r);
    if (r === 0 || r === R - 1) for (let c = Math.round(cx - half); c <= Math.round(cx + half); c++) put(body, c, r);
  }
  return {body, arm, weight};
}

