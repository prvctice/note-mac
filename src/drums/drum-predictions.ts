/* What the drum panel shows while its edits travel to the engine (desktop-drum-client.ts): the engine's last published
   machine with this window's unanswered edits applied on top (drum-model.ts applies them by the native side's rules).

   Cost: an edit is applied once, to the last machine shown, when it is sent: never the whole list again per send (a
   pasted lane, a knob turn of 100 moves). The list is replayed onto the engine's machine only when that machine
   publishes and differs from what was predicted for the edits it now holds (another window's edit, a refusal), or when
   an edit is refused or answered "nothing changed" after it showed a change.

   Never stuck:
     - an edit leaves the list once the engine's machine shows it (its receipt's revision has published), or when it is
       answered "no change", or refused (the shown machine is rebased on the engine's at once);
     - the engine restarting (its revision going back) or its drums going away drops every prediction;
     - edits whose result depends on the machine they meet (a free slot, a doubling, a toggle, bars moving) are not
       predicted at all: they show when the engine publishes them, so they never show twice. */
import type {DrumMachine, DrumEdit} from '../platform/protocol.generated.js';
import {applyEdit, normalMachine, sameMachine} from './drum-model.js';

/** Edits that are not idempotent: applied twice (once predicted, once in the engine's machine) they would show twice. */
export const UNPREDICTED: ReadonlySet<DrumEdit['kind']> = new Set<DrumEdit['kind']>(['toggle', 'duplicate', 'double', 'insertBars', 'deleteBars', 'makeUnique', 'recordHit', 'keepKit']);

export interface Prediction {
  readonly edit: DrumEdit;
  /** It changed the machine it was applied to (an unpredicted edit: false). */
  readonly changed: boolean;
  /** The shown machine just after it. */
  readonly after: DrumMachine | null;
  /** Answered: the revision that shows it (null: nothing changed). */
  revision: number | null;
  settled: boolean;
}

export interface Predictions {
  /** The machine to show. */
  readonly shown: DrumMachine | null;
  readonly confirmed: DrumMachine | null;
  readonly revision: number;
  /** Unanswered or unpublished edits. */
  readonly pending: number;
  /** How many edits were applied in all (tests: the cost of a burst). */
  readonly applied: number;
  /** The engine published its machine; true when the shown machine changed. */
  publish(machine: DrumMachine | null, revision: number): boolean;
  /** An edit sent: shown at once (unless UNPREDICTED). */
  predict(edit: DrumEdit): Prediction;
  /** Its receipt: true when the shown machine changed. */
  settle(p: Prediction, drum: number | null, revision: number): boolean;
  /** Refused (never reached the engine): true when the shown machine changed. */
  refuse(p: Prediction): boolean;
}

export function createPredictions(machine: DrumMachine | null = null, revision = -1): Predictions {
  let confirmed = machine, rev = revision, shown = machine, applied = 0;
  let list: Prediction[] = [];
  const apply = (m: DrumMachine | null, e: DrumEdit): DrumMachine | null => { applied++; return applyEdit(m, e)?.machine ?? null; };
  /** shown = the engine's machine plus every prediction still waiting. */
  function rebase(): boolean {
    const before = shown;
    let m = confirmed;
    const next: Prediction[] = [];
    for (const p of list) {
      if (!p.changed) { next.push(p); continue; }
      const after = apply(m, p.edit) ?? m;
      next.push({...p, after}); m = after;
    }
    // Keep identity (settle() holds the objects it handed out): copy the new `after`s back.
    list.forEach((p, i) => { (p as {after: DrumMachine | null}).after = next[i].after; });
    shown = m;
    return !sameMachine(before, shown);
  }
  const drop = (p: Prediction): void => { const i = list.indexOf(p); if (i >= 0) list.splice(i, 1); };
  return {
    get shown() { return shown; },
    get confirmed() { return confirmed; },
    get revision() { return rev; },
    get pending() { return list.length; },
    get applied() { return applied; },
    publish(m, r) {
      // The engine restarted (its revision went back) or its drums went away: nothing waiting can be trusted.
      if (r < rev || (m == null && confirmed != null)) list = [];
      confirmed = m; rev = r;
      // What it now shows leaves the list; the newest of those says what was predicted for the engine's machine.
      let lastShown: Prediction | null = null;
      list = list.filter(p => {
        const done = p.settled && (p.revision == null || p.revision <= r);
        if (done && p.changed) lastShown = p;
        return !done;
      });
      const expected = lastShown ? (lastShown as Prediction).after : null;
      // The engine's machine is what was predicted for those edits: the rest are already on top of it.
      if (expected && m && sameMachine(normalMachine(m), expected)) return false;
      if (!list.length) { const before = shown; shown = m; return !sameMachine(before, shown); }
      return rebase();
    },
    predict(edit) {
      if (UNPREDICTED.has(edit.kind)) { const p: Prediction = {edit, changed: false, after: shown, revision: null, settled: false}; list.push(p); return p; }
      const after = apply(shown, edit);
      const p: Prediction = {edit, changed: after != null, after: after ?? shown, revision: null, settled: false};
      list.push(p);
      if (after) shown = after;
      return p;
    },
    settle(p, drum, r) {
      if (!list.includes(p)) return false;
      p.settled = true; p.revision = drum == null ? null : r;
      // Answered "nothing changed": it goes now. Had it shown a change, the shown machine was wrong: rebase.
      if (drum == null) { drop(p); return p.changed ? rebase() : false; }
      // Already published (the receipt came after its revision): it goes; it is idempotent, so what shows holds.
      if (r <= rev) drop(p);
      return false;
    },
    refuse(p) {
      if (!list.includes(p)) return false;
      drop(p);
      return p.changed ? rebase() : false;
    },
  };
}
