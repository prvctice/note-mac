/* One line of text that several owners write (docs/state-machines/README.md pattern 8, ts-ui #18). Each writer is an
   owner with a rule, instead of the last writer winning one slot and a stale message staying until someone else
   writes:
   - hold(owner, text, priority): a line that lasts while its owner's state does; release(owner) ends it. The highest
     priority held line shows (the newest among equals).
   - say(text, ms, priority): a passing line, shown over held lines of no higher priority for `ms`, then the held line
     under it comes back (or nothing). It never cuts short a passing line of higher priority (an error keeps its
     moment over a later notice), and an empty say ends only a passing notice (or a state line), never an error.
   The line renders through `show`, so each surface keeps its own element, live-region and styling rules. */

/** A message in forms, longest first (DIRECTION.md: hints are shortened, never cut), carried as one string through the
    lines: formsText(...) joins them, printForms(el, text) prints the longest that fits el's one line (else the shortest). */
export const FORM_SEP = '\u001f';
export const formsText = (...forms: string[]): string => forms.filter(Boolean).join(FORM_SEP);
export const firstForm = (text: string): string => text.split(FORM_SEP)[0];
export function printForms(el: HTMLElement, text: string): string {
  const list = text ? text.split(FORM_SEP) : [''];
  for (const f of list) { el.textContent = f; if (el.scrollWidth <= el.clientWidth + 1) return f; }
  return el.textContent || '';
}
/** One voice says what went wrong and what to do next (finding 12): a refusal in its forms. The engine's and the app's
    refusals that do not say what to do get their next step here; any other line keeps its words, its first sentence as
    its short form. */
const NEXT: [RegExp, (text: string) => string[]][] = [
  [/in use by another app/i, () => ['The input is in use by another app. Close it there, then Arm again.', 'Input in use by another app']],
  [/^Record something before exporting/i, () => ['Record something before exporting. Play or record a take, then export again.', 'Record something before exporting.', 'Nothing to export yet']],
  [/^Stop recording before exporting/i, () => ['Stop recording before exporting. Press ● or Space to stop, then export again.', 'Stop recording before exporting.', 'Stop recording first']],
  [/^One export at a time/i, () => ['One export at a time: this one is still going.', 'Still exporting']],
];
export function refusalForms(text: string): string {
  if (!text || text.includes(FORM_SEP)) return text;
  for (const [re, forms] of NEXT) if (re.test(text)) return formsText(...forms(text));
  const first = text.split(/(?<=[.!?…])\s/)[0];
  return first !== text ? formsText(text, first) : text;
}

/** How much a line matters: an error over a notice over a state line. */
export const PRIORITY = {state: 0, notice: 1, error: 2} as const;
export type Priority = typeof PRIORITY[keyof typeof PRIORITY];
export interface MessageLine {
  hold(owner: string, text: string, priority?: Priority): void;
  release(owner: string): void;
  say(text: string, ms?: number, quiet?: boolean, priority?: Priority): void;
  /** What shows now. */
  readonly text: string;
}
/** `show(text, quiet)` paints the line; quiet: shown, not announced. */
export function createMessageLine(show: (text: string, quiet: boolean) => void, timers: {set(fn: () => void, ms: number): unknown; clear(id: unknown): void} = {set: (fn, ms) => setTimeout(fn, ms), clear: id => clearTimeout(id as ReturnType<typeof setTimeout>)}): MessageLine {
  const held = new Map<string, {text: string; priority: Priority}>();
  let passing: {text: string; priority: Priority; quiet: boolean} | null = null, timer: unknown, text = '';
  function top(): {text: string; priority: Priority} | null {
    let best: {text: string; priority: Priority} | null = null;
    for (const line of held.values()) if (!best || line.priority >= best.priority) best = line; // newest wins a tie
    return best;
  }
  function render() {
    const under = top();
    if (passing && (!under || passing.priority >= under.priority)) { text = passing.text; show(text, passing.quiet); return; }
    text = under?.text ?? '';
    show(text, true);
  }
  return {
    hold(owner, line, priority = PRIORITY.state) {
      held.delete(owner);
      if (line) held.set(owner, {text: line, priority});
      // A line held now is the newest news: it ends a passing line that matters no more.
      if (line && passing && passing.priority <= priority) { timers.clear(timer); passing = null; }
      render();
    },
    release(owner) { if (held.delete(owner)) render(); },
    say(line, ms = 3200, quiet = false, priority = PRIORITY.notice) {
      if (passing && passing.priority > (line ? priority : PRIORITY.notice)) return;
      timers.clear(timer);
      passing = line ? {text: line, priority, quiet} : null;
      if (passing) timer = timers.set(() => { passing = null; render(); }, ms);
      render();
    },
    get text() { return text; },
  };
}

let status: MessageLine | null = null;
/** The instrument's status line (#instrument-status and #audio-status). Its writers are owners: the audio engine holds
    its state line ('audio'); a notice or an error passes over it for its moment and then gives it back, so an old
    error no longer stays until someone else writes. */
export function statusLine(): MessageLine {
  return status ??= createMessageLine(text => {
    for (const id of ['instrument-status', 'audio-status']) { const el = document.getElementById(id); if (el) el.textContent = firstForm(text); }
  });
}
