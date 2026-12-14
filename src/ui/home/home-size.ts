/* The Home plate's two sizes (docs/ui-pass/start-screen-mock/NOTES.md: fixed per window, whatever the number of songs).
   The large plate: the mark's screen and the songs' side by side at the Display's pitch 3, the six keys in a row with
   their legends under them. The small window (a page under 1200 wide or 760 high: the 960 × 680 minimum) is laid out
   again, not squeezed: shorter screens at pitch 2.5 (the mark's square and a little smaller, three songs and the count of
   the rest) and the keys in a 3 × 2 grid with their legends beside them, so the plate is a row shorter and the scene
   shows above and below it. The narrow window (a page under 700 wide: the desktop window goes down to 640) has the small
   plate's screens and dots at the Display's own pitch 2 and its keys in two columns of three, so the plate stands whole
   inside the window (DIRECTION.md, The narrow window). The two screens are separate windows, parted by the frame's own
   gutter (--frame-edge, the room between a docked panel and the scene). Sizes in dots; a screen is exactly its dots. */
export interface HomeSize {
  readonly name: 'large' | 'small' | 'narrow';
  /** The mark's screen: cols × rows dots at pitch, and the mark's height in dots. */
  readonly mark: {cols: number; rows: number; pitch: number; markRows: number};
  /** The songs' screen: cols × rows dots at pitch. */
  readonly songs: {cols: number; rows: number; pitch: number};
  /** The keys: a row (legends under the caps) or a grid (legends beside). */
  readonly keys: 'row' | 'grid';
}
const LARGE: HomeSize = {name: 'large', mark: {cols: 77, rows: 89, pitch: 3, markRows: 44}, songs: {cols: 169, rows: 89, pitch: 3}, keys: 'row'};
const SMALL: HomeSize = {name: 'small', mark: {cols: 60, rows: 60, pitch: 2.5, markRows: 36}, songs: {cols: 170, rows: 60, pitch: 2.5}, keys: 'grid'};
const NARROW: HomeSize = {name: 'narrow', mark: {cols: 60, rows: 60, pitch: 2, markRows: 36}, songs: {cols: 170, rows: 60, pitch: 2}, keys: 'grid'};

/** The plate's size for a page of this width and height (the height under the page's own title strip, if any). */
export function homeSize(width: number, height: number): HomeSize {
  return width < 700 ? NARROW : width < 1200 || height < 760 ? SMALL : LARGE;
}
