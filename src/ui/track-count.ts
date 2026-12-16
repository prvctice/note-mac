/* The Tracks band's request for one track more or fewer, and the removal's Undo (second state-machine pass A3).

   The engine owns the track count and answers each loop command's ticket (TransportIntent, record/transport-phase.ts)
   in the same state that shows what the command did. The band asks (TrackAsk 'adding' / 'removing', with the ticket
   the looper host issued) and reads the outcome once that ticket is answered: the count moved by one (the new track is
   armed; a removal is toasted with Undo) or it did not (refused: the request just ends). No timer decides it.

   A removal can be undone from its toast only while it is the song's latest change: the Undo is the removal's own undo
   step (the looper's revision is still the one the removal published), and the toast goes as soon as any later change
   publishes, so its Undo never undoes something else. */
import type {TransportIntent} from '../record/transport-phase.js';

export type TrackAsk =
  | {readonly kind: 'none'}
  | {readonly kind: 'adding' | 'removing'; readonly from: number; readonly ticket: number | null; readonly word: string};
/** What a settled request did. */
export type TrackAskOutcome =
  | {readonly kind: 'waiting'}
  | {readonly kind: 'added'; readonly track: number}
  | {readonly kind: 'removed'; readonly word: string; readonly revision: number}
  | {readonly kind: 'refused'};
/** The band's view of the looper that settles a request. */
export interface TrackCountView {
  /** Tracks shown (the song's count). */
  readonly count: number;
  /** The looper host's unanswered requests. */
  readonly pending: readonly TransportIntent[];
  /** The loop's revision now. */
  readonly revision: number;
}
export const NO_ASK: TrackAsk = {kind: 'none'};

/** Ask: a request stands until the engine answers it, so a second press while one stands asks nothing (null). */
export function askTrack(ask: TrackAsk, kind: 'adding' | 'removing', from: number, word = ''): TrackAsk | null {
  if (ask.kind !== 'none') return null;
  return {kind, from, ticket: null, word};
}
/** The ticket the looper host gave the request (its newest unanswered intent of that action). */
export function ticketed(ask: TrackAsk, pending: readonly TransportIntent[]): TrackAsk {
  if (ask.kind === 'none' || ask.ticket != null) return ask;
  const action = ask.kind === 'adding' ? ask.word || 'addTrack' : 'removeTrack';
  for (let i = pending.length - 1; i >= 0; i--) if (pending[i].action === action) return {...ask, ticket: pending[i].ticket};
  return ask;
}
/** The one transition: a request ends when its ticket is no longer unanswered (answered, or let go by the host after
    INTENT_MS), and its outcome is what the count did. A request without a ticket (the host had no loop state yet)
    ends at once. */
export function settleTrackAsk(ask: TrackAsk, view: TrackCountView): {ask: TrackAsk; outcome: TrackAskOutcome} {
  if (ask.kind === 'none') return {ask, outcome: {kind: 'refused'}};
  if (ask.ticket != null && view.pending.some(i => i.ticket === ask.ticket)) return {ask, outcome: {kind: 'waiting'}};
  if (ask.kind === 'adding' && view.count === ask.from + 1) return {ask: NO_ASK, outcome: {kind: 'added', track: view.count - 1}};
  if (ask.kind === 'removing' && view.count === ask.from - 1) return {ask: NO_ASK, outcome: {kind: 'removed', word: ask.word, revision: view.revision}};
  return {ask: NO_ASK, outcome: {kind: 'refused'}};
}
/** The removal's toast may undo only while the loop is as the removal left it. */
export const removalUndoable = (removedAt: number | null, revision: number): boolean => removedAt != null && removedAt === revision;
