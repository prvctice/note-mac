/* Text in dots: how a screen prints words in one of the Display's faces (display-glyphs.ts FACE_S, FACE_L, FACE_B), shared
   by the kit's screens (kit.ts) and the Home plate's (src/ui/home/home-songs.ts). A character a face lacks is the small
   face's, or a blank cell (glyphIn). Text is never shrunk and never wrapped: what does not fit ends in the face's
   ellipsis. */
import {glyphIn} from './display-glyphs.js';
import type {Face} from './note-display.js';

/** A text's dots in a face, from column 0: {w, dots}. '−' prints as '-' where a face has no minus of its own. */
export function textDots(face: Face, text: string): {w: number; dots: number[]} {
  const dots: number[] = []; let x = 0;
  for (const ch of text) {
    const {g, dy} = glyphIn(face, ch);   // a character the face lacks is the small face's, or a blank cell
    for (let i = 0; i < g.dots.length; i += 2) dots.push(x + g.dots[i], g.dots[i + 1] + dy);
    x += g.w + 1;
  }
  return {w: Math.max(0, x - 1), dots};
}
/** A text's width in dots in a face (as textDots prints it). */
export function textWidth(face: Face, text: string): number { let w = 0; for (const ch of text) w += glyphIn(face, ch).g.w + 1; return Math.max(0, w - 1); }
/** The longest head of `text` that fits `cols` dots, ending in the face's ellipsis when cut: never shrunk, never wrapped. */
export function fitText(face: Face, text: string, cols: number): string {
  if (textWidth(face, text) <= cols) return text;
  const chars = [...text];
  while (chars.length && textWidth(face, chars.join('').trimEnd() + '…') > cols) chars.pop();
  return chars.length ? chars.join('').trimEnd() + '…' : '';
}
/** Dots moved by (dx, dy). */
export const shifted = (d: {dots: number[]}, dx: number, dy: number): number[] => d.dots.map((v, i) => i % 2 ? v + dy : v + dx);
