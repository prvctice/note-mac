/* The 5 by 7 letters every early terminal used. Only note names are ever spelled, so A to G, the sharp, the digits and a
   minus are all there is. No font file is involved. */
const LETTERS = `
A .###. #...# #...# ##### #...# #...# #...#
B ####. #...# #...# ####. #...# #...# ####.
C .###. #...# #.... #.... #.... #...# .###.
D ####. #...# #...# #...# #...# #...# ####.
E ##### #.... #.... ####. #.... #.... #####
F ##### #.... #.... ####. #.... #.... #....
G .###. #...# #.... #.### #...# #...# .###.
0 .###. #...# #...# #...# #...# #...# .###.
1 ..#.. .##.. ..#.. ..#.. ..#.. ..#.. .###.
2 .###. #...# ....# ..##. .#... #.... #####
3 ####. ....# ....# .###. ....# ....# ####.
4 #..#. #..#. #..#. ##### ...#. ...#. ...#.
5 ##### #.... ####. ....# ....# #...# .###.
6 .###. #.... #.... ####. #...# #...# .###.
7 ##### ....# ...#. ..#.. ..#.. ..#.. ..#..
8 .###. #...# #...# .###. #...# #...# .###.
9 .###. #...# #...# .#### ....# ....# .###.
- ..... ..... ..... .###. ..... ..... .....
`;
const SHARP = '.#.#. ##### .#.#. .#.#. .#.#. ##### .#.#.'.split(' ');
const letters = new Map(LETTERS.trim().split('\n').map(line => [line[0], line.slice(2).split(' ')]));
const NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

export const HIGH = 7;
/** A key's name, middle C being C4. */
export const nameOf = (midi: number): string => NAMES[(midi % 12 + 12) % 12] + (Math.floor(midi / 12) - 1);
/** Sets a name in letter dots: its width, and a function that says whether a dot is lit. */
export function type(text: string): {width: number; lit(x: number, y: number): boolean} {
  const signs = [...text];
  return {width: signs.length * 6 - 1, lit: (x, y) => {
    const sign = signs[Math.floor(x / 6)], column = x % 6;
    return column < 5 && (sign === '#' ? SHARP : letters.get(sign))?.[y][column] === '#';
  }};
}
