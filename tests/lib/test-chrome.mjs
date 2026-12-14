/* The Chrome the headless harnesses run: a private copy of the installed Google Chrome with its own bundle identity.

   Why: launching /Applications/Google Chrome.app headless makes macOS (LaunchServices) treat Chrome as already running,
   so while a test runs the owner's Dock click on Chrome activates the windowless test browser and nothing opens
   (2026-11-14). A copy whose Info.plist says com.note.test-chrome / "NOTE Test Chrome" is a different app to macOS.

   How: an APFS clone of the installed bundle (cp -c: no extra disk, under half a second) in
   ~/Library/Caches/note-test-chrome, its identifier and name rewritten, and the outer bundle signed ad hoc (the
   frameworks and helpers inside keep Google's signatures). Nothing is downloaded. The copy is rebuilt when the installed
   Chrome's version changes. CHROME=<path> still overrides everything; when the copy cannot be made the harness falls
   back to the installed Chrome and says so once on stderr. */
import {execFileSync} from 'node:child_process';
import {existsSync, mkdirSync, renameSync, rmSync} from 'node:fs';
import {homedir} from 'node:os';
import {join} from 'node:path';

export const INSTALLED_APP = '/Applications/Google Chrome.app';
export const INSTALLED_CHROME = INSTALLED_APP + '/Contents/MacOS/Google Chrome';
export const TEST_ID = 'com.note.test-chrome';
const HOME = join(homedir(), 'Library', 'Caches', 'note-test-chrome');
export const TEST_APP = join(HOME, 'NOTE Test Chrome.app');
export const TEST_CHROME = join(TEST_APP, 'Contents', 'MacOS', 'Google Chrome');

const plist = (app, key) => { try { return execFileSync('plutil', ['-extract', key, 'raw', join(app, 'Contents', 'Info.plist')], {encoding: 'utf8'}).trim(); } catch (_) { return null; } };

function current() {
  return existsSync(TEST_CHROME) && plist(TEST_APP, 'CFBundleIdentifier') === TEST_ID
    && plist(TEST_APP, 'CFBundleShortVersionString') === plist(INSTALLED_APP, 'CFBundleShortVersionString');
}

function build() {
  mkdirSync(HOME, {recursive: true});
  const temp = join(HOME, `building-${process.pid}.app`);
  rmSync(temp, {recursive: true, force: true});
  try {
    execFileSync('cp', ['-cR', INSTALLED_APP, temp]);
    const info = join(temp, 'Contents', 'Info.plist');
    for (const [key, value] of [['CFBundleIdentifier', TEST_ID], ['CFBundleName', 'NOTE Test Chrome'], ['CFBundleDisplayName', 'NOTE Test Chrome']])
      execFileSync('plutil', ['-replace', key, '-string', value, info]);
    execFileSync('xattr', ['-cr', temp]);
    execFileSync('codesign', ['--force', '-s', '-', temp], {stdio: 'ignore'});
    if (current()) return; // another harness finished first
    rmSync(TEST_APP, {recursive: true, force: true});
    renameSync(temp, TEST_APP);
  } finally { rmSync(temp, {recursive: true, force: true}); }
}

let resolved = null;
/** The Chrome executable a headless harness should launch. */
export function testChrome() {
  if (resolved) return resolved;
  if (process.env.CHROME) return resolved = process.env.CHROME;
  if (process.platform !== 'darwin' || !existsSync(INSTALLED_CHROME)) return resolved = INSTALLED_CHROME;
  try { if (!current()) build(); if (current()) return resolved = TEST_CHROME; } catch (_) {}
  process.stderr.write('test-chrome: could not make the private test Chrome; using the installed Google Chrome (it blocks the Dock Chrome while tests run)\n');
  return resolved = INSTALLED_CHROME;
}
