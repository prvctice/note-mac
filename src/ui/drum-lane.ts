/* The Drums lane: a slim row under the Tracks band's lanes that shows which drum pattern plays in each bar. It is the band's foot lane (NoteTimeline setFoot), so it shares the
   lanes' time axis: zoom, scroll, fit and the edge auto-scroll move it with them.

   One block per bar, flat in its pattern's poster ink (drum-model.ts inkFor, the drum panel's own) and labelled in its
   pair ink ("A1", or the pattern's name). Song mode: the chain's pattern in each bar (an empty bar has none). Pattern
   mode: the selected pattern in every bar to the song's end (its own length at least). A bar where a fill plays (the
   machine's auto-fill every N bars, or Fill held while it plays) says "Fill" in the fill's ink (FILL_INK). The bar the
   playhead is in pops to the playhead's cream (POP_INK). No drums, or none with a beat: no lane (null), so songs
   without drums keep the band as it was.

   Light, never an editor: a click on a block opens the drum panel at that pattern (or that bar, in Song view); a hover
   says "Bar 5 · A2". Everything comes from the drum client's published machine and playhead (drum-client.ts): the same
   data the panel's Song view draws; nothing is kept beside it but the last blocks made from it.

   Its header (transport-ui.ts) carries the drums' Mute and Solo, as a track's header does: the
   song's drums strip's (drum_machine.rs DrumStrip), the same switches as the Mixer's Drums strip. strip() reads them,
   latch() sets one (the engine's setStrip; like a track's, no undo step of its own). */
import type {DrumMachine} from '../platform/protocol.generated.js';
import type {DrumClient} from '../drums/drum-client.js';
import {NoteDeal} from './note-deal.js';
import {hasBeat, patternOf, patternLabel, inkFor, fillAt, playbackFor, stripOf, FILL_INK, POP_INK} from '../drums/drum-model.js';
import {fail} from '../desktop/client.js';
import type {TimelineFoot, TimelineFootBlock} from './note-timeline.js';
import {LIMITS} from '../record/loop-format.js';

/** A bar of the lane: its block on the time axis and what it plays. */
export interface DrumLaneBlock extends TimelineFootBlock {readonly bar: number; readonly slot: number; readonly fill: boolean}
/** Where a click on the lane takes the drum panel: Song view, a bar; Pattern view, a pattern. */
export type DrumLaneTarget = {bar: number; pattern?: undefined} | {pattern: number; bar?: undefined};

/** The lane's blocks for a machine over a song of `length` beats (`bar` beats a bar); `heldFill`: the bar Fill is held
    in while it plays (null: none). Null when the drums have no beat to play: the lane hides. */
export function drumLaneBlocks(m: DrumMachine | null, length: number, bar = 4, heldFill: number | null = null): DrumLaneBlock[] | null {
  if (!m || !hasBeat(m)) return null;
  // Never more blocks than the song can hold (loop-format LIMITS.beats): a length or a bar from a bad publish (huge,
  // infinite, NaN, a sliver of a bar) is clamped, so the lane cannot build blocks without end.
  bar = Number.isFinite(bar) && bar >= 1 ? bar : 4;
  length = Number.isFinite(length) && length > 0 ? Math.min(length, LIMITS.beats) : 0;
  const most = Math.max(1, Math.floor(LIMITS.beats / bar + 1e-9));
  const play = playbackFor(bar), out: DrumLaneBlock[] = [];
  const block = (b: number, slot: number): DrumLaneBlock => {
    const fill = b === heldFill || fillAt(m, b * bar, play), name = patternLabel(patternOf(m, slot)), {ink, pair} = fill ? FILL_INK : inkFor(slot);
    return {bar: b, slot, fill, start: b * bar, end: (b + 1) * bar, label: fill ? 'Fill' : name, ink, pair, title: 'Bar ' + (b + 1) + ' · ' + name + (fill ? ' · Fill' : '')};
  };
  if (m.mode === 'song') (m.chain || []).slice(0, most).forEach((slot, b) => { if (slot != null) out.push(block(b, slot)); });
  else {
    // A sixteenth a step: the pattern's own bars, and every bar to the song's end.
    const own = Math.max(1, Math.ceil(patternOf(m, m.selected).length / 4 / bar - 1e-9)), bars = Math.min(most, Math.max(own, Math.ceil(length / bar - 1e-9)));
    for (let b = 0; b < bars; b++) out.push(block(b, m.selected));
  }
  return out;
}

export interface DrumLaneOptions {
  client: DrumClient;
  /** The song's length in beats (the looper's). */
  length(): number;
  /** Open the drum panel at a bar (Song view) or a pattern (Pattern view). */
  open(target: DrumLaneTarget): void;
}
/** The lane as the band's foot (TimelineFoot), and the kit's name for its label. */
export interface DrumLane extends TimelineFoot {
  blocks(): readonly DrumLaneBlock[] | null;
  /** The kit's name ("Basement"), for the lane's label. */
  kit(): string;
  /** The drums' Mute and Solo (the song's drums strip). */
  strip(): {mute: boolean; solo: boolean};
  /** Set the drums' Mute or Solo: the Mixer's Drums strip's switch, the engine's one writer. */
  latch(which: 'mute' | 'solo', on: boolean): void;
  /** The machine or the kits changed (the lane may show, hide or relabel). */
  subscribe(fn: () => void): () => void;
}
export function createDrumLane(o: DrumLaneOptions): DrumLane {
  const {client} = o;
  let made: {machine: DrumMachine | null; length: number; bar: number; held: number | null; blocks: DrumLaneBlock[] | null} | null = null;
  const blocks = (): DrumLaneBlock[] | null => {
    const m = client.machine, t = client.transport, bar = t.bar || 4, length = Math.max(0, +o.length() || 0);
    // Fill held: the bar it plays in (the playhead's), while it plays.
    const held = client.view?.fill && t.beat != null ? Math.floor(t.beat / bar + 1e-9) : null;
    if (!made || made.machine !== m || made.length !== length || made.bar !== bar || made.held !== held)
      made = {machine: m, length, bar, held, blocks: drumLaneBlocks(m, length, bar, held)};
    return made.blocks;
  };
  // On a colored band the blocks are the patterns' inks as they read on it.
  let dressed: {of: DrumLaneBlock[]; deal: unknown; blocks: DrumLaneBlock[]} | null = null;
  const worn = (): DrumLaneBlock[] | null => {
    const of = blocks(), deal = NoteDeal.current;
    if (!of || !deal.band) return of;
    if (dressed?.of !== of || dressed.deal !== deal) dressed = {of, deal, blocks: of.map(b => ({...b, ...deal.on.band.block(b.ink, b.pair)}))};
    return dressed.blocks;
  };
  return {
    blocks: worn,
    get pop() { return NoteDeal.current.band?.text ?? POP_INK; },
    get popPair() { return NoteDeal.current.band?.casing; },
    pick(b) {
      const lane = b as DrumLaneBlock, m = client.machine;
      o.open(m?.mode === 'song' ? {bar: lane.bar} : {pattern: lane.slot});
    },
    kit() { const id = client.machine?.kit; return client.kits.find(k => k.id === id)?.name ?? ''; },
    strip() { const st = stripOf(client.machine); return {mute: !!st.mute, solo: !!st.solo}; },
    latch(which, on) { if (client.machine) void client.send({kind: 'setStrip', change: {[which]: on}}, client.gesture()).catch(fail); },
    subscribe(fn) { return client.subscribe(c => { if (c === 'machine' || c === 'kits' || c === 'transport') fn(); }); },
  };
}
