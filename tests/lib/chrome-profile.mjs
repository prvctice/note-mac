/* A throwaway Chrome profile for a harness, removed when the harness ends however it ends: a normal exit, a failure
   (an uncaught error or rejection still runs Node's 'exit' handlers), or SIGINT / SIGTERM / SIGHUP (scripts/test.mjs
   sends SIGTERM to a test that runs out of time, then SIGKILL; only SIGKILL itself cannot be caught). Each profile is a
   few hundred MB of cache in $TMPDIR, so one left per run piles up quickly.

     import {chromeProfile} from '../tests/lib/chrome-profile.mjs';
     const profile = chromeProfile('note-smoke-');           // the directory, under os.tmpdir()
     const chrome = spawn(path, [`--user-data-dir=${profile.dir}`, ...]);
     profile.own(chrome);                                     // killed (SIGKILL) before the directory goes
     ...
     profile.remove();                                        // optional: also done on exit

   remove() is synchronous (safe inside an 'exit' handler) and idempotent; it kills the owned processes first, so Chrome
   cannot write into the directory while it goes. */
import {existsSync, mkdtempSync, readdirSync, rmSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';

/* Chrome on macOS clones its whole app bundle (about 1,300 files) into
   $(getconf DARWIN_USER_TEMP_DIR)/../X/com.google.Chrome.code_sign_clone/code_sign_clone.XXXXXX as it starts, and
   removes the clone only on a clean exit; a harness that kills Chrome leaves one behind per launch (thousands filled the
   disk, 2026-11-11). CHROME_FLAGS turns the clone off (the MacAppCodeSignClone feature); every launcher passes them
   (chromeFlags merges them into its own --disable-features). The profile also records the clone its launch made, if
   any (markClone, once Chrome is up), and removes it after Chrome has exited.
   The clone folder is shared by every Chrome on the Mac, and nothing ties a clone to the process that made it (the
   browser and its helpers run, map and hold files from /Applications, not from the clone: checked with ps, lsof and
   codesign, 2026-11-11). So a launch's clone is judged by the launch itself: the launched process's own command line
   (ps, by its pid) says whether the feature is off. Off, it made none, whatever else appears in the folder meanwhile;
   only a launch with the feature on takes the entries that appeared during its start-up as its own. */
export const CLONE_FEATURE = 'MacAppCodeSignClone';
/** Merge the harness's own flags into a launcher's: --disable-features joined into one list. */
export function chromeFlags(flags = []) {
  const off = new Set([CLONE_FEATURE]), rest = [];
  for (const f of flags) { const m = /^--disable-features=(.*)$/.exec(f); if (m) m[1].split(',').filter(Boolean).forEach(x => off.add(x)); else rest.push(f); }
  // No keychain: the private test Chrome is re-signed ad hoc after every Chrome update, and macOS then holds its
  // keychain request (no one answers a headless prompt), which stalls every http load, loopback included (2026-11-18).
  for (const f of ['--use-mock-keychain', '--password-store=basic']) if (!rest.includes(f)) rest.push(f);
  return [...rest, '--disable-features=' + [...off].join(',')];
}
/** The folder Chrome's code-sign clones go into (macOS; null elsewhere). */
export const CLONE_DIR = (() => {
  if (process.platform !== 'darwin') return null;
  try { return resolve(execFileSync('getconf', ['DARWIN_USER_TEMP_DIR'], {encoding: 'utf8'}).trim(), '..', 'X', 'com.google.Chrome.code_sign_clone'); } catch (_) { return null; }
})();
/** The clone folder's entries now (an empty list when there is none). */
export function cloneEntries() { try { return CLONE_DIR ? readdirSync(CLONE_DIR) : []; } catch (_) { return []; } }

/** A running process's command line ('' once it has gone). */
export function commandOf(pid) { try { return execFileSync('ps', ['-ww', '-o', 'command=', '-p', String(pid)], {encoding: 'utf8'}).trim(); } catch (_) { return ''; } }
/** Whether a Chrome command line turns the code-sign clone off (any of its --disable-features lists names it). */
export function clonesOff(command) { return [...command.matchAll(/--disable-features=(\S+)/g)].some(m => m[1].split(',').includes(CLONE_FEATURE)); }
/** What is wrong with a launch's clone bookkeeping (profile.launched()): [] when the launch made no clone. */
export function cloneFaults(launched) {
  const faults = [];
  if (!launched) return ['the launch was never marked (markClone)'];
  if (!launched.command) faults.push(`no command line for the launched Chrome (pid ${launched.pid})`);
  else {
    if (!clonesOff(launched.command)) faults.push(`the launched Chrome (pid ${launched.pid}) does not turn ${CLONE_FEATURE} off: ${launched.command.slice(0, 300)}`);
    if (launched.command.includes('code_sign_clone')) faults.push(`the launched Chrome runs from a code-sign clone: ${launched.command.slice(0, 300)}`);
  }
  if (launched.clones.length) faults.push(`the launch made code-sign clone(s) for the harness to remove: ${launched.clones.join(', ')}`);
  return faults;
}

/** A process still running (a zombie, killed and not yet reaped, is not). */
function alive(pid) { try { const st = execFileSync('ps', ['-o', 'stat=', '-p', String(pid)], {encoding: 'utf8'}).trim(); return !!st && !st.startsWith('Z'); } catch (_) { return false; } }
const live = new Set();
const pause = ms => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
let hooked = false;
function hook() {
  if (hooked) return; hooked = true;
  process.on('exit', () => { for (const p of [...live]) p.remove(); });
  for (const [signal, code] of [['SIGINT', 130], ['SIGTERM', 143], ['SIGHUP', 129]]) {
    process.on(signal, () => { for (const p of [...live]) p.remove(); process.exit(code); });
  }
}

export function chromeProfile(prefix = 'note-chrome-') {
  hook();
  const dir = mkdtempSync(join(tmpdir(), prefix)), owned = [], clonesBefore = new Set(cloneEntries()), clones = [];
  let launched = null;
  const profile = {
    dir,
    own(proc) { owned.push(proc); return proc; },
    /** Once Chrome is up (the first owned process, the browser): its command line read by its pid; with the clone
        feature off it made none. With it on, the clones that appeared since this profile was made are taken as this
        launch's (its start-up is the only moment one is made), removed after Chrome exits. */
    markClone() {
      const proc = owned[0], pid = proc?.pid ?? null, command = pid ? commandOf(pid) : '';
      if (!command || !clonesOff(command)) for (const e of cloneEntries()) if (!clonesBefore.has(e) && !clones.includes(e)) clones.push(e);
      launched = {pid, command};
      return clones.slice();
    },
    clones: () => clones.slice(),
    /** The launch as markClone saw it: {pid, command, clones} (null before markClone). */
    launched: () => launched && {...launched, clones: clones.slice()},
    remove() {
      if (!live.has(profile)) return;
      live.delete(profile);
      let killed = false;
      for (const proc of owned) { try { if (proc.exitCode == null && proc.signalCode == null) { proc.kill('SIGKILL'); killed = true; } } catch (_) {} }
      // A browser killed mid-write can leave a file behind the first pass: wait a moment (synchronously, so this works
      // inside an 'exit' handler), remove, and remove again if anything reappeared.
      if (killed) pause(150);
      for (let i = 0; i < 3 && existsSync(dir); i++) { try { rmSync(dir, {recursive: true, force: true, maxRetries: 10, retryDelay: 100}); } catch (_) {} if (existsSync(dir)) pause(200); }
      // This launch's code-sign clone, if Chrome made one and did not remove it (it was killed): only once the owned
      // processes have exited, and only the entries this launch made.
      const running = owned.some(proc => proc.exitCode == null && proc.signalCode == null && alive(proc.pid));
      if (CLONE_DIR && !running) for (const e of clones) { try { rmSync(join(CLONE_DIR, e), {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); } catch (_) {} }
    }
  };
  live.add(profile);
  return profile;
}
