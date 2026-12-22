/* The looper's one transport phase as the page reads it (docs/architecture.md, "State and phases"). The engine publishes
   it (rust/src/looper.rs Phase: the desktop host's snapshot and the website's looper both carry it); every word, light
   and rule on the page reads it here, never state, waiting and countIn again. */

/** What the transport is doing: the looper's published phase (protocol LoopPhase). */
export type TransportPhase = 'empty' | 'paused' | 'playing' | 'countIn' | 'waiting' | 'recording' | 'overdubbing';
const PHASES: readonly TransportPhase[] = ['empty', 'paused', 'playing', 'countIn', 'waiting', 'recording', 'overdubbing'];

/** A publication's phase. A publisher too old to carry one (a stored test fixture) is read the engine's way, here only. */
export function phaseOf(s: {phase?: string; state?: string; waiting?: boolean; countIn?: boolean} | null | undefined): TransportPhase {
  if (!s) return 'empty';
  if (s.phase && (PHASES as readonly string[]).includes(s.phase)) return s.phase as TransportPhase;
  if (s.waiting) return 'waiting';
  if (s.countIn) return 'countIn';
  return (PHASES as readonly string[]).includes(s.state || '') ? s.state as TransportPhase : 'empty';
}
/** A recording pass is under way: counting in, waiting for its first note, or recording (the engine's Phase::in_pass).
    The one "pass in progress" rule: the transport caps, the narration and the songs all ask it. */
export const inPass = (p: TransportPhase): boolean => p === 'countIn' || p === 'waiting' || p === 'recording' || p === 'overdubbing';
/** Time moves: the tracks play, record, count in or wait for a first note (▶ reads ■). */
export const runs = (p: TransportPhase): boolean => p !== 'empty' && p !== 'paused';
/** A take is capturing now (past its count-in and first note). */
export const capturing = (p: TransportPhase): boolean => p === 'recording' || p === 'overdubbing';

/** What a timeline edit may do now: the engine's edit rule (the native host's gate, rust/native-audio loop_host.rs
    apply_note_action), read from the published phase. Every edit while no pass runs; during an overdub (its count-in
    too) only a locate; nothing during a first take. The timeline neither previews nor plans what the engine would
    refuse. */
export type EditGate = 'open' | 'locate' | 'closed';
/** What an edit tried while the gate is not open says. */
export const PASS_REFUSAL = 'Stop recording to edit.';
export function editGate(s: {phase?: string; state?: string; waiting?: boolean; countIn?: boolean} | null | undefined): EditGate {
  if (!inPass(phaseOf(s))) return 'open';
  return s?.state === 'overdubbing' ? 'locate' : 'closed';
}

/** A transport request the page sent and the engine has not answered yet (the desktop host; the website's looper answers
    at once). Its kind is the looper action; `track`/`value` what it asked for. It ends when the engine's answered ticket
    reaches it, or after INTENT_MS. */
export interface TransportIntent { action: string; track: number | null; value: number | null; ticket: number; at: number }
export const INTENT_MS = 2000;
