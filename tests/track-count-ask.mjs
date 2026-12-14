// The Tracks band's track-count request and the removal's Undo (src/ui/track-count.ts; second state-machine pass A3):
// a request ends when the engine answers its ticket (never on a timer), its outcome is what the count did, and the
// removal toast's Undo applies only while the loop is as the removal left it.
//   node tests/track-count-ask.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {askTrack, ticketed, settleTrackAsk, removalUndoable, NO_ASK} from '../src/ui/track-count.js';

const intent = (action, ticket) => ({action, track: null, value: null, ticket, at: 0});

// ---- Remove Track 3: asked, ticketed, waiting while unanswered, removed once answered with the count one less.
let ask = askTrack(NO_ASK, 'removing', 3, 'Track 3');
assert.deepEqual(ask, {kind: 'removing', from: 3, ticket: null, word: 'Track 3'});
ask = ticketed(ask, [intent('play', 4), intent('removeTrack', 5)]);
assert.equal(ask.ticket, 5, 'the newest removeTrack intent is its ticket');
let r = settleTrackAsk(ask, {count: 3, pending: [intent('removeTrack', 5)], revision: 10});
assert.deepEqual(r.outcome, {kind: 'waiting'}, 'unanswered: still requested');
assert.equal(askTrack(r.ask, 'adding', 3), null, 'a second press while a request stands asks nothing');
r = settleTrackAsk(ask, {count: 2, pending: [], revision: 11});
assert.deepEqual(r, {ask: NO_ASK, outcome: {kind: 'removed', word: 'Track 3', revision: 11}});
console.log('ok a removal: requested until its ticket is answered, then removed with its revision');

// ---- The toast's Undo is the removal's: after any later change (a nudge, a take) it no longer undoes (A3).
assert.equal(removalUndoable(11, 11), true, 'still the latest change: Undo undoes the removal');
assert.equal(removalUndoable(11, 12), false, 'a later edit published: the toast must not undo it');
assert.equal(removalUndoable(null, 11), false);
console.log('ok the removal toast undoes only while the removal is the latest change');

// ---- Add: armed on the answer that shows one more track.
ask = ticketed(askTrack(NO_ASK, 'adding', 2), [intent('addTrack', 7)]);
r = settleTrackAsk(ask, {count: 3, pending: [], revision: 3});
assert.deepEqual(r.outcome, {kind: 'added', track: 2}, 'the new last track is armed');
console.log('ok an add arms the new track once answered');

// ---- A refused add ends at its answer; a later count change (an undo of a removal, a song opened) is not its outcome.
ask = ticketed(askTrack(NO_ASK, 'adding', 4), [intent('addTrack', 8)]);
r = settleTrackAsk(ask, {count: 4, pending: [], revision: 5});
assert.deepEqual(r, {ask: NO_ASK, outcome: {kind: 'refused'}}, 'answered with no change: refused, the request ends');
r = settleTrackAsk(r.ask, {count: 5, pending: [], revision: 6});
assert.equal(r.outcome.kind, 'refused', 'nothing is armed by a change nobody asked for');
console.log('ok a refused add ends at its answer; a later change arms nothing');

// ---- Illegal edges: no outcome without a request; an answer that moved the count by two is not "added".
assert.deepEqual(settleTrackAsk(NO_ASK, {count: 9, pending: [], revision: 1}).outcome, {kind: 'refused'});
ask = ticketed(askTrack(NO_ASK, 'adding', 1), [intent('addTrack', 9)]);
assert.equal(settleTrackAsk(ask, {count: 3, pending: [], revision: 2}).outcome.kind, 'refused', '+2 is no single add');
// A request the host could not ticket (no loop state yet) ends at once.
assert.equal(settleTrackAsk(askTrack(NO_ASK, 'adding', 1), {count: 1, pending: [intent('addTrack', 3)], revision: 0}).outcome.kind, 'refused');
console.log('ok illegal edges: nothing settles without a request; +2 is not an add; an unticketed ask ends');
