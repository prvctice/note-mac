/* The main loop: about 60 pictures a second, in which the active scene draws (through the scene host, which isolates a
   scene that throws) and the take's film copies what it drew, in the same task (WebGL drawing buffers are not
   preserved). Import-only (main.js runs the app's loop).

   The cap: every requestAnimationFrame callback measures the display's refresh interval (the median of the recent
   callback gaps); on a screen faster than 60 Hz only every Nth callback draws, N = the whole number of refreshes in a
   60th of a second (120 Hz: every 2nd, 144 Hz: every 2nd, 240 Hz: every 4th; 60 Hz and below, and 90-110 Hz: every
   one). A callback draws once a frame's worth of time (N refreshes, less half a refresh) has passed since the last
   drawn frame, so the cadence stays even and a dropped refresh does not shift it. Skipped callbacks only ask for the
   next one: no scene frame, no film copy. frame(now), which a video export's film calls itself, always draws.

   Each drawn frame: before() (the take's scene check, the opening scene's arrival), the clock (now: the frame's
   timestamp; dt: seconds since the previous drawn frame, at most 1/30), resize() (the playing surface),
   expression(dt) (the scenes' shared musical envelopes), scene(seconds) (unclamped), stats(ms), then the next frame
   is asked for, then after(). A step that throws is reported once per step (report()) and the frame carries on: the
   next frame is always asked for. halted() stops the loop for good (?audioOnly pages, the recovery screen).

   The run state (docs/architecture.md, "State and phases") is the loop's own: stopped, running {token} or held. Every
   callback it asks for carries the token of the run that asked; one from an earlier run (asked for before a hold)
   does nothing, so exactly one chain of callbacks draws. start() while running is a no-op; hold() (a film) stops the
   chain, release() starts a new one. frame(now), the film's own drawing, never asks for a callback.

   The cap itself is createFrameCap(): the interface's own canvases that redraw on every requestAnimationFrame while the
   music plays (the Display, the timeline, the Mixer's live meters) ask the same cap whether a callback draws, so on a
   120 Hz screen they too draw about 60 pictures a second. */

export interface FrameLoopOptions {
  requestFrame(callback: (now: number) => void): void;
  halted(): boolean;
  before(): void;
  resize(): void;
  expression(dt: number): void;
  scene(seconds: number): void;
  stats(ms: number): void;
  after(): void;
  /** A step threw: called once per step name for the life of the loop (default console.error). */
  report?(step: string, error: unknown): void;
  /** The most pictures a second (default 60). */
  fps?: number;
}
/** The loop's run state: stopped (never started), running (one chain of callbacks with this token), held (a film). */
export type FrameLoopRun = {phase: 'stopped'} | {phase: 'running'; token: number} | {phase: 'held'};
export interface FrameLoop {
  /** Asks for the first frame; the frame after it starts the clock. A no-op while running. */
  start(): void;
  /** Stops the live chain (a film draws its own frames with frame()); a callback already asked for does nothing. */
  hold(): void;
  /** Ends a hold: a new chain starts (as start()). */
  release(): void;
  /** The run state now (tests, tools). */
  readonly run: FrameLoopRun;
  /** One drawn frame at timestamp `now` (ms), whatever the cap. */
  frame(now: number): void;
  /** This frame's timestamp (ms) and step (s, at most 1/30; 0 on the first). */
  readonly now: number;
  readonly dt: number;
  /** The display refresh interval the cap measured (ms; 0 until measured), and every how many refreshes it draws. */
  readonly refresh: number;
  readonly every: number;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
/** Callback gaps the refresh estimate is the median of. */
const SAMPLES = 15;
/** Gaps longer than this are a pause (a hidden tab, a long task), not the refresh. */
const PAUSE_MS = 50;

/** Every how many refreshes of `refreshMs` a loop capped at `fps` draws: the whole number of refreshes in one capped
    frame, with a little slack so a 120 Hz screen measured at 8.4 ms still counts two (90-110 Hz screens draw every one). */
export function framesPerPicture(refreshMs: number, fps = 60): number {
  if (!(refreshMs > 0) || !(fps > 0)) return 1;
  return Math.max(1, Math.floor(1000 / fps / refreshMs + 0.15));
}

/** The cap for one requestAnimationFrame loop: due(now) for every callback (its timestamp, ms) measures the refresh and
    says whether this callback draws. A loop that stops at rest and starts again keeps the measured refresh (a gap longer
    than a pause is not counted) and draws its first callback. `force`: this callback draws whatever the cap says (a
    pointer drag's feedback follows the pointer at the screen's own rate); it still counts as a drawn frame. */
export interface FrameCap {
  due(now: number, force?: boolean): boolean;
  /** The display refresh interval measured (ms; 0 until measured), and every how many refreshes the cap draws. */
  readonly refresh: number;
  readonly every: number;
}
export function createFrameCap(fps = 60): FrameCap {
  // Recent callback gaps, the last callback, the last drawn callback, and what the gaps say.
  const gaps: number[] = [];
  let lastCallback = -1, lastDrawn = -1, refresh = 0, every = 1;
  function measure(now: number): void {
    if (lastCallback >= 0) {
      const gap = now - lastCallback;
      if (gap > 0 && gap < PAUSE_MS) {
        gaps.push(gap);
        if (gaps.length > SAMPLES) gaps.shift();
        const sorted = gaps.slice().sort((a, b) => a - b);
        refresh = sorted[sorted.length >> 1];
        every = gaps.length >= 3 ? framesPerPicture(refresh, fps) : 1;
      }
    }
    lastCallback = now;
  }
  return {
    due(now: number, force = false): boolean {
      measure(now);
      if (!force && every > 1 && lastDrawn >= 0 && now - lastDrawn < every * refresh - refresh / 2 && now >= lastDrawn) return false;
      lastDrawn = now;
      return true;
    },
    get refresh() { return refresh; },
    get every() { return every; },
  };
}

export function createFrameLoop(o: FrameLoopOptions): FrameLoop {
  const cap = createFrameCap(o.fps ?? 60);
  let lastTime = 0, frameNow = 0, frameDt = 0;
  let run: FrameLoopRun = {phase: 'stopped'}, tokens = 0;
  /** The one transition function: start (stopped|held -> running with a new token; running stays), hold, release. */
  function enter(event: 'start' | 'hold' | 'release'): void {
    if (event === 'hold') { run = {phase: 'held'}; return; }
    if (event === 'release' && run.phase !== 'held') return;
    if (run.phase === 'running') return;
    const token = ++tokens;
    run = {phase: 'running', token};
    // The first callback starts the clock and is measured (not drawn): the next one draws.
    o.requestFrame(t => { if (!current(token)) return; lastTime = t; cap.due(t, true); ask(token); });
  }
  const current = (token: number): boolean => run.phase === 'running' && run.token === token;
  function ask(token: number): void { o.requestFrame(now => tick(now, token)); }
  const reported = new Set<string>();
  function report(step: string, error: unknown): void {
    if (reported.has(step)) return;
    reported.add(step);
    try {
      if (o.report) o.report(step, error);
      else console.error('The frame step "' + step + '" failed; the picture carries on.', error);
    } catch (_) { /* a report must never stop the picture */ }
  }
  function attempt(step: string, fn: () => void): void {
    try { fn(); } catch (error) { report(step, error); }
  }
  // One display refresh: measure it, then draw if a capped frame's worth of time has passed since the last drawn one.
  function tick(now: number, token: number): void {
    // A callback from a run that ended (a hold came after it was asked for) draws nothing and asks for nothing.
    if (!current(token)) return;
    if (!cap.due(now)) {
      if (!o.halted()) ask(token);
      return;
    }
    if (renderFrame(now)) ask(token);
    o.after();
  }
  function frame(now: number): void {
    renderFrame(now);
    o.after();
  }
  /** One frame's steps; false when halted (nothing drawn: the chain ends). */
  function renderFrame(now: number): boolean {
    // Embedded scene studies reuse the instrument without running this renderer.
    if (o.halted()) return false;
    try {
      attempt('before', o.before);
      const elapsedMs = now - lastTime;
      const dt = clamp(elapsedMs / 1000, 0, 1 / 30);
      lastTime = now; frameNow = now; frameDt = dt;
      attempt('resize', o.resize);
      attempt('expression', () => o.expression(dt));
      // The active scene renderer owns the frame (Galaxy included); the host isolates a throwing scene, and a host that
      // throws itself is caught here.
      attempt('scene', () => o.scene(elapsedMs / 1000));
      attempt('stats', () => o.stats(elapsedMs || 16.7));
    } catch (_) { /* every step is caught by attempt(); the next frame is asked for regardless */ }
    return true;
  }
  return {
    start() { enter('start'); },
    hold() { enter('hold'); },
    release() { enter('release'); },
    get run() { return run; },
    frame,
    get now() { return frameNow; },
    get dt() { return frameDt; },
    get refresh() { return cap.refresh; },
    get every() { return cap.every; },
  };
}
