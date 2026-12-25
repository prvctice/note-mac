/* NoteDeal supplies the Display and Tracks with one of eight curated colour combinations.

   A deal gives an ink to each Display role, left to right:
     labels     every quiet label ("visual", "sound", "bpm", "key"), printed as a tint of its ink just strong
                enough to read at 3:1 (labelTint); an ink that needs more than LABEL_MAX cannot be one
     visual, sound, time, tempo (bpm and key), metronome (lit)   the parts' values
     loop       ↻ when on      flip   the metronome's reduced-motion beat (the mark stays white)
     on         what is selected: the rail icons when on (their panel or band open, the keys showing) and the
                Display part whose panel is open. A lit cap's glyph prints in its ink (on, loop, the metronome's,
                record's vermilion) on a face of that ink at ON_TINT over the cap (face()), flat, no glow
   and six track pairs, tracks: [[bg, fg] × 6]: Track 1's to Track 6's notes as solid poster blocks (bg) with their
   letters (fg), one per track (src/core/tracks.ts ENGINE_TRACKS). The first two are each deal's own; later tracks come from the
   deal's own Display inks where they keep apart, else the palette's gold, hotpink and orange (never grass: the Drums
   lane's first pattern stands under the last track in it).

   The rules every deal holds (holds(); tests/note-deal.cjs):
     - Display roles use only inks that read as text on the #141414 panel at 4.5:1 or more (TEXT); vermilion is
       kept for record. Neighbouring parts (visual, sound, time, tempo, metronome) never share an ink.
     - A track pair is one of the curated PAIRS; its letters read on its block at 4.5:1 or more; the
       block reads as a solid shape on the band (#121312–#1a1a19) at 3:1 or more; vermilion stays record's, cream
       the sounding note's and white the ring's. Every two blocks are clearly distinct (100 apart in RGB), a later
       block is never sunny where the first two are not (the ring) nor grass (the Drums lane), and at least one echoes an ink of the deal's
       Display, so the screen and the tracks read as one poster.

   NoteDeal.current          this page's deal: {id, ink(role), tracks: [{bg, fg} × 6], roles}. ?deal=<id
                             or index> pins one; otherwise a load never repeats the previous load's deal
                             (sessionStorage note.display-deal.v1).
   NoteDeal.deal(pin)        a deal by id or index, resolved the same way (the page's own when pin is null).
   NoteDeal.share()          the main window's: writes this page's deal for its pop-out windows (storage.ts panelDeal).
   NoteDeal.pin(id)          makes a deal this page's (before anything paints): a floating panel window wears its main
                             window's deal (the shared id); an id no holding deal has changes nothing.
   NoteDeal.wear(dress)      what this page makes of its deal from now on (a case's inks, look.ts; null: the deal as it
                             is). Tells the subscribers.
   NoteDeal.subscribe(fn)    fn(deal) after the colors changed: every part that keeps a color takes it again there. Returns
                             the unsubscribe. The one seam for a live change of color.
   NoteDeal.INK, PAIRS, DEALS, ROLES, PANEL, BAND, CAP, TRACK_INKS, contrast(a, b), labelTint(hex), face(ink) (a lit cap's face),
   holds(deal) -> [broken rules] */
import type {NoteStorageApi} from '../core/storage.js';
import type {CaseInks, Ground} from './cases.js';
export type Role = 'labels' | 'visual' | 'sound' | 'time' | 'tempo' | 'metronome' | 'loop' | 'flip' | 'on';
/** A deal as curated: an ink name per Display role, and six track pairs [block, letters]. */
export type DealSpec = {id: string; tracks: string[][]} & Record<Role, string>;
/** Where an ink stands: the case itself, the Tracks band, a panel (or a pop-up), a dot-matrix screen. In the black case
    they are all black; a colored one is worn dark or light (cases.ts). */
export type SurfaceName = 'case' | 'band' | 'panel' | 'screen';
export interface SurfaceReading {
  /** Any ink as it reads there (the ink itself in the black case). */
  ink(ink: string): string;
  /** A solid block of an ink there, with its letters, and the ink for words beside it (as given in the black case). */
  block(ink: string, pair: string): {ink: string; pair: string; word: string};
}
/** A deal resolved to colours: ink(role) and the tracks' #rrggbb pairs. */
export interface ResolvedDeal {
  id: string;
  roles: DealSpec;
  /** A role's ink on the black screens. */
  ink(role: Role): string;
  /** Only on a colored band: screen, the track's ink on a black screen (else bg); part, the block behind the notes (else
      the band's tint of bg); mark, what is drawn over it; pop, a sounding note. */
  tracks: {bg: string; fg: string; name: string; screen?: string; part?: string; mark?: string; pop?: string}[];
  /** The color each surface wears (cases.ts); null where it is black: all three in the black case, the band and the
      panels in a dark one. */
  case: CaseInks | null; band: CaseInks | null; panel: Ground | null;
  /** The inks as they read on each surface. */
  on: Record<SurfaceName, SurfaceReading>;
}
export interface NoteDealApi {
  INK: Record<string, string>; PAIRS: Record<string, string[]>; DEALS: DealSpec[]; ROLES: Role[]; NEIGHBOURS: Role[]; TEXT: string[];
  PANEL: string; BAND: string[]; CAP: string; ON_TINT: number; LABEL_MAX: number; TRACK_INKS: number;
  contrast(a: string, b: string): number;
  labelTint(hex: string): number;
  face(ink: string, over?: string): string;
  holds(d: DealSpec): string[];
  deal(pin?: string | number | null): ResolvedDeal;
  pin(id: string | null | undefined): ResolvedDeal;
  share(): void;
  wear(dress: ((dealt: ResolvedDeal) => ResolvedDeal) | null): void;
  subscribe(fn: (deal: ResolvedDeal) => void): () => void;
  readonly current: ResolvedDeal;
}
/** What a deal reads from its page: ?deal= and this tab's last deal (the storage layer's displayDeal). */
export interface DealPage {
  location?: {search?: string};
  NoteStorage?: Pick<NoteStorageApi, 'read' | 'write'>;
}

/** The colour deal of a page (`root`: the window, or a test's stand-in). */
export function createPaletteModel(root: DealPage, trackCount?: number): NoteDealApi {

  // The poster inks, and each background's curated letter inks.
  const INK: Record<string, string> = {
    vermilion: '#e44a1f', orange: '#e9822d', magenta: '#b01e9b', crimson: '#b3283e', hotpink: '#e85a9b', pink: '#f3b8df',
    gold: '#e8a33d', sunny: '#f5e345', grass: '#3e9b41', forest: '#1f5e46', royal: '#2242c8', navy: '#17206b',
    teal: '#32d3b0', violet: '#a561ff', skyblue: '#8fc7e8', plum: '#5a2c56', cream: '#f2e9d8', offblack: '#141414', white: '#ffffff'
  };
  const PAIRS: Record<string, string[]> = {
    vermilion: ['sunny', 'cream', 'offblack', 'royal', 'pink'], orange: ['offblack', 'navy', 'cream', 'plum'],
    magenta: ['grass', 'sunny', 'cream', 'skyblue'], crimson: ['pink', 'sunny', 'cream', 'skyblue'],
    hotpink: ['offblack', 'navy', 'sunny', 'cream'], pink: ['crimson', 'royal', 'offblack', 'forest'],
    gold: ['offblack', 'plum', 'crimson', 'white'], sunny: ['royal', 'vermilion', 'offblack', 'grass'],
    grass: ['cream', 'sunny', 'offblack', 'royal'], forest: ['cream', 'pink', 'gold', 'skyblue'],
    royal: ['sunny', 'cream', 'white', 'skyblue'], navy: ['gold', 'cream', 'skyblue', 'sunny'],
    teal: ['offblack'], violet: ['offblack'], skyblue: ['crimson', 'navy', 'offblack', 'royal'], plum: ['pink', 'gold', 'cream', 'skyblue'],
    cream: ['vermilion', 'royal', 'offblack', 'forest', 'crimson'], offblack: ['sunny', 'white', 'vermilion', 'skyblue', 'pink'],
    white: ['offblack', 'vermilion', 'royal', 'crimson']
  };
  const PANEL = '#141414', BAND: string[] = ['#121312', '#1a1a19'];
  const TEXT: string[] = ['sunny', 'white', 'skyblue', 'pink', 'gold', 'hotpink', 'grass']; // readable on the panel; record keeps vermilion
  const ROLES: Role[] = ['labels', 'visual', 'sound', 'time', 'tempo', 'metronome', 'loop', 'flip', 'on'];
  const CAP = '#1c1c1b', ON_TINT = .2; // the caps' face, and how much of its ink a lit cap's face takes
  const NEIGHBOURS: Role[] = ['visual', 'sound', 'time', 'tempo', 'metronome'];
  const DEALS: DealSpec[] = [
    {id: 'sunny', labels: 'skyblue', visual: 'sunny', sound: 'pink', time: 'skyblue', tempo: 'white', metronome: 'sunny', loop: 'sunny', flip: 'pink', on: 'pink',
      tracks: [['sunny', 'royal'], ['skyblue', 'navy'], ['pink', 'royal'], ['orange', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'sky', labels: 'pink', visual: 'skyblue', sound: 'white', time: 'pink', tempo: 'sunny', metronome: 'skyblue', loop: 'sunny', flip: 'sunny', on: 'sunny',
      tracks: [['skyblue', 'navy'], ['pink', 'royal'], ['gold', 'offblack'], ['hotpink', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'gold', labels: 'gold', visual: 'white', sound: 'gold', time: 'skyblue', tempo: 'pink', metronome: 'gold', loop: 'gold', flip: 'skyblue', on: 'gold',
      tracks: [['gold', 'offblack'], ['skyblue', 'navy'], ['pink', 'royal'], ['hotpink', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'hot', labels: 'pink', visual: 'sunny', sound: 'skyblue', time: 'hotpink', tempo: 'white', metronome: 'sunny', loop: 'skyblue', flip: 'hotpink', on: 'sunny',
      tracks: [['hotpink', 'offblack'], ['sunny', 'royal'], ['skyblue', 'navy'], ['pink', 'royal'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'grass', labels: 'skyblue', visual: 'pink', sound: 'white', time: 'grass', tempo: 'sunny', metronome: 'pink', loop: 'grass', flip: 'sunny', on: 'pink',
      tracks: [['grass', 'offblack'], ['pink', 'forest'], ['skyblue', 'navy'], ['gold', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'pink', labels: 'sunny', visual: 'white', sound: 'sunny', time: 'pink', tempo: 'skyblue', metronome: 'white', loop: 'pink', flip: 'skyblue', on: 'skyblue',
      tracks: [['pink', 'royal'], ['sunny', 'offblack'], ['skyblue', 'navy'], ['orange', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'night', labels: 'skyblue', visual: 'gold', sound: 'skyblue', time: 'pink', tempo: 'white', metronome: 'gold', loop: 'skyblue', flip: 'gold', on: 'gold',
      tracks: [['gold', 'offblack'], ['pink', 'royal'], ['skyblue', 'navy'], ['hotpink', 'offblack'], ['teal', 'offblack'], ['violet', 'offblack']]},
    {id: 'poster', labels: 'pink', visual: 'hotpink', sound: 'sunny', time: 'white', tempo: 'skyblue', metronome: 'hotpink', loop: 'sunny', flip: 'sunny', on: 'sunny',
      tracks: [['hotpink', 'offblack'], ['skyblue', 'navy'], ['gold', 'offblack'], ['pink', 'royal'], ['teal', 'offblack'], ['violet', 'offblack']]}
  ];

  const TRACK_INKS = trackCount ?? DEALS[0].tracks.length;
  const rgb = (hex: string) => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
  // The WCAG contrast ratio of two #rrggbb colours.
  function contrast(a: string, b: string): number {
    const lum = (hex: string) => { const [r, g, bl] = rgb(hex).map(v => v / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * bl; };
    const x = lum(a), y = lum(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05);
  }
  // A label's tint: the least alpha of its ink over the panel that reads at 3:1.
  const LABEL_MAX = .62;
  function labelTint(hex: string): number {
    const ink = rgb(hex), panel = rgb(PANEL);
    const at = (a: number) => '#' + ink.map((v, i) => Math.round(v * a + panel[i] * (1 - a)).toString(16).padStart(2, '0')).join('');
    for (let a = .3; a < 1; a += .02) if (contrast(at(a), PANEL) >= 3) return Math.round(a * 100) / 100;
    return 1;
  }
  // A lit cap's face: its ink at ON_TINT over the cap, as #rrggbb.
  function face(ink: string, over = CAP): string { const a = rgb(ink), b = rgb(over); return '#' + a.map((v, i) => Math.round(v * ON_TINT + b[i] * (1 - ON_TINT)).toString(16).padStart(2, '0')).join(''); }
  const distance = (a: string, b: string) => Math.hypot(...rgb(a).map((v, i) => v - rgb(b)[i]));
  // The rules a deal breaks (none: it holds).
  function holds(d: DealSpec): string[] {
    const broken: string[] = [];
    for (const r of ROLES) if (!TEXT.includes(d[r]) || contrast(INK[d[r]], PANEL) < 4.5) broken.push(r + ' is not a readable panel ink');
    if (labelTint(INK[d.labels] || '#000000') > LABEL_MAX) broken.push('labels need too strong a tint');
    NEIGHBOURS.forEach((r, i) => { if (i && d[r] === d[NEIGHBOURS[i - 1]]) broken.push(r + ' shares its neighbor\'s ink'); });
    for (const r of ['on', 'loop', 'metronome'] as const) if (INK[d[r]] && contrast(INK[d[r]], face(INK[d[r]])) < 3) broken.push(r + ' does not read on its lit face');
    const tracks = d.tracks || [];
    if (tracks.length !== TRACK_INKS) broken.push(TRACK_INKS + ' track pairs');
    for (const [bg, fg] of tracks) {
      if (!INK[bg] || !INK[fg]) { broken.push(bg + '/' + fg + ' is not a poster ink'); continue; }
      if (!PAIRS[bg] || !PAIRS[bg].includes(fg)) broken.push(bg + '/' + fg + ' is not a curated pair');
      if (contrast(INK[fg], INK[bg]) < 4.5) broken.push(bg + '/' + fg + ' letters below 4.5:1');
      if (Math.min(...BAND.map(b => contrast(INK[bg], b))) < 3) broken.push(bg + ' does not read as a block on the band');
      if (bg === 'vermilion') broken.push('vermilion is record\'s');
      // The sounding note lights in cream and the selection ring is white beside a sunny block: neither is a block.
      if (bg === 'cream' || bg === 'white') broken.push(bg + ' is the playhead\'s and the ring\'s');
    }
    // Every two blocks clearly apart (the first two as before; later tracks from all the others).
    tracks.forEach(([a], i) => tracks.slice(0, i).forEach(([b], j) => {
      if (INK[a] && INK[b] && distance(INK[a], INK[b]) < 100) broken.push(i < 2 ? 'the two tracks are too alike' : 'Track ' + (i + 1) + ' is too like Track ' + (j + 1));
    }));
    // The selection ring is chosen from the first two (sunny, or white beside a sunny block): a later block is never sunny
    // where the first two are not, so a two-track song keeps its ring and no ring vanishes on its own block.
    if (!tracks.slice(0, 2).some(([bg]) => bg === 'sunny') && tracks.slice(2).some(([bg]) => bg === 'sunny')) broken.push('a later sunny block would take the ring');
    // The Drums lane stands under the last track in its first pattern's grass (drum-model.ts inkFor): a later
    // track never wears it, so the two never read as one.
    if (tracks.slice(2).some(([bg]) => bg === 'grass')) broken.push('a later grass block would read as the Drums lane');
    if (!tracks.some(([bg]) => ROLES.some(r => d[r] === bg))) broken.push('no track echoes the Display');
    return broken;
  }
  for (const d of DEALS) { const b = holds(d); if (b.length) console.warn('NoteDeal: ' + d.id + ' breaks: ' + b.join('; ')); }

  const given: SurfaceReading = {ink: ink => ink, block: (ink, pair) => ({ink, pair, word: ink})}, black = {case: given, band: given, panel: given, screen: given};
  const resolve = (d: DealSpec): ResolvedDeal => ({id: d.id, roles: d, case: null, band: null, panel: null, on: black, ink: (role: Role) => INK[d[role]], tracks: d.tracks.map(([bg, fg]) => ({bg: INK[bg], fg: INK[fg], name: bg + '/' + fg}))});
  let current: ResolvedDeal | null = null;
  // A deal by id or index; with no pin, this page's: ?deal=, else at random from the holding deals, never the
  // previous load's.
  function deal(pin?: string | number | null): ResolvedDeal {
    const fair = DEALS.filter(d => !holds(d).length), find = (v: string | number) => fair.find(d => d.id === String(v)) || fair[+v];
    if (pin != null && find(pin)) return resolve(find(pin)!);
    if (current) return current;
    let chosen: DealSpec | null | undefined = null;
    try { const param = new URLSearchParams(root.location?.search || '').get('deal'); if (param != null) chosen = find(param); } catch (_) {}
    if (!chosen) {
      // This tab's last deal, through the one storage layer (storage.ts: displayDeal); without it, no memory.
      const last = root.NoteStorage?.read('displayDeal') ?? null;
      const pool = fair.filter(d => d.id !== last);
      chosen = pool[Math.floor(Math.random() * pool.length)] || fair[0];
      root.NoteStorage?.write('displayDeal', chosen.id);
    }
    return current = resolve(chosen);
  }
  // Make a holding deal this page's (a pop-out window's: its main window's), before anything has painted.
  function pin(id: string | null | undefined): ResolvedDeal {
    const d = id ? DEALS.filter(x => !holds(x).length).find(x => x.id === id) : null;
    if (d) { current = resolve(d); worn = null; }
    return wearing();
  }
  // This page's deal, for the windows it pops panels out into (they pin it).
  function share(): void { root.NoteStorage?.write('panelDeal', deal().id); }

  const followers = new Set<(deal: ResolvedDeal) => void>();
  let dress: ((dealt: ResolvedDeal) => ResolvedDeal) | null = null, worn: ResolvedDeal | null = null;
  const wearing = (): ResolvedDeal => worn ||= dress ? dress(deal()) : deal();
  function wear(next: ((dealt: ResolvedDeal) => ResolvedDeal) | null): void { dress = next; worn = null; for (const fn of [...followers]) fn(wearing()); }
  function subscribe(fn: (deal: ResolvedDeal) => void): () => void { followers.add(fn); return () => { followers.delete(fn); }; }

  return {INK, PAIRS, DEALS, ROLES, NEIGHBOURS, TEXT, PANEL, BAND, CAP, ON_TINT, LABEL_MAX, TRACK_INKS, contrast, labelTint, face, holds, deal, pin, share, wear, subscribe,
    get current() { return wearing(); }};
}
