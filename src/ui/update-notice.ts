/* Release checks go through native HTTPS. Only the test hook can use the
 * browser mock server. A new release arrives by itself (native, src-tauri/src/
 * update.rs) and the title strip stays empty until it is here and checked; one
 * click then updates. Where it may not download by itself (a metered network,
 * little disk room, a folder NOTE cannot write, or the setting off), the strip
 * says the release is out and Update reviews it first. */
import {h, key, iconKey, dealKit, openMenu} from './kit.js';
import type {MenuItem} from './kit.js';
import {alert, confirm} from './notify.js';
import {NoteStorage} from '../core/storage.js';
import {checkForUpdate, due, isNewer, readMemory, writeMemory, noticeFor, FIRST_CHECK_MS, TICK_MS} from '../desktop/update-check.js';
import {DESKTOP_BRIDGE_VERSION} from '../desktop/protocol.js';
import type {SettingsAbout} from '../desktop/settings.js';

const CHANGED = 'note-update-checks';
export const updateChecksOn = (): boolean => NoteStorage.readText('updateChecks') !== '0';
export function setUpdateChecks(on: boolean): void {
  NoteStorage.write('updateChecks', on ? '1' : '0');
  window.dispatchEvent(new Event(CHANGED));
}
export const updateDownloadsOn = (): boolean => NoteStorage.readText('updateDownloads') !== '0';
export function setUpdateDownloads(on: boolean): void {
  NoteStorage.write('updateDownloads', on ? '1' : '0');
  window.dispatchEvent(new Event(CHANGED));
}
const memory = () => readMemory(NoteStorage.readText('update'));
type Offer = {latest: string; available: boolean; digest: string; bytes: number; notes: string; location: string; downloaded: boolean};
type Request = {action: 'check' | 'backups' | 'progress' | 'backupList'} | {action: 'restore'; name: string} | {action: 'install' | 'fetch'; version: string; digest: string} | {action: 'stop'; discard: boolean};
function native<T>(request: Request): Promise<T> {
  const invoke = (window as unknown as {__TAURI__: {core: {invoke<T>(name: string, args: Record<string, unknown>): Promise<T>}}}).__TAURI__.core.invoke;
  return invoke<T>('desktop_update', {version: DESKTOP_BRIDGE_VERSION, request});
}

/* A clicked update's steps: they take over the strip and the buttons. */
const phases = {
  preparing: 'Preparing update…', verifying: 'Verifying update…',
  saving: 'Saving…', backup: 'Backing up…', restarting: 'Restarting…',
};
type Ready = {version: string; digest: string; notes: string};
// ready: here and checked. fetching: arriving by itself. out: not fetched by itself.
export type Progress = {phase: keyof typeof phases | 'idle'} | {phase: 'downloading'; percent: number}
  | ({phase: 'ready'} & Ready) | {phase: 'fetching'; version: string; percent: number | null; paused: boolean}
  | {phase: 'out'; version: string};
const busyWords = (p: Progress): string =>
  p.phase === 'downloading' ? 'Downloading ' + p.percent + '%' : p.phase in phases ? phases[p.phase as keyof typeof phases] : '';
/** What Settings says is happening. */
export function updateStatus(p: Progress): string {
  if (p.phase === 'ready') return 'NOTE ' + p.version + ' is ready';
  if (p.phase === 'out') return 'NOTE ' + p.version + ' is out';
  if (p.phase !== 'fetching') return busyWords(p);
  if (p.percent === null) return p.paused ? 'Download paused' : 'Checking the download…';
  return (p.paused ? 'Paused at ' : 'Downloading ') + p.percent + '%';
}

/** The main window and Settings can each start an update. A newly opened
 * window picks up the current phase without requesting another offer. */
export function followUpdate(button: HTMLButtonElement, render?: (progress: Progress) => void): () => void {
  const win = button.ownerDocument.defaultView!;
  const label = button.querySelector('.kit-label')!, original = label.textContent;
  function apply(p: Progress) {
    const text = busyWords(p);
    button.disabled = !!text;
    button.toggleAttribute('data-updating', !!text);
    label.textContent = text || original;
    render?.(p);
  }
  let waiting = true;
  const changed = (event: Event) => {
    waiting = false;
    apply((event as CustomEvent<Progress>).detail);
  };
  win.addEventListener('note-update-progress', changed);
  // A native event takes precedence over an older, in-flight snapshot.
  void native<Progress>({action: 'progress'}).then(p => {
    if (waiting && p.phase !== 'idle') apply(p);
  }).catch(() => {});
  return () => { waiting = false; win.removeEventListener('note-update-progress', changed); };
}

export function lastCheck(): string {
  const checked = memory().checkedAt;
  return checked ? 'Last checked ' + new Date(checked).toLocaleString(undefined, {dateStyle: 'short', timeStyle: 'short'}) : 'No successful check yet';
}
export function showBackups(): Promise<void> {return native<void>({action: 'backups'});}

/** A backup of the Library, as src-tauri/src/update/backup.rs lists them (the newest first). */
export type Backup = {name: string; madeMs: number; daily: boolean; audioLeftOut: boolean};
/** Choose a backup by its date, under `anchor`, and restore it. NOTE saves, keeps the current Library as a backup of
    its own, and restarts. */
export async function chooseBackup(anchor: HTMLElement): Promise<void> {
  const all = await native<Backup[]>({action: 'backupList'});
  if (!anchor.isConnected) return;
  const backupDate = new Intl.DateTimeFormat(undefined, {month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit'});
  if (!all.length) { await alert('No backups yet.', {detail: 'NOTE makes one each day, and before each update.', kind: 'info'}); return; }
  const page = Math.max(3, Math.min(8, Math.floor((anchor.ownerDocument.defaultView!.innerHeight - 152) / 32)));
  const restore = async (b: Backup) => {
    const detail = 'NOTE saves your work, keeps your Library as it is now as another backup, then restarts.' +
      (b.audioLeftOut ? ' This backup has no recordings or samples; the ones you have now stay.' : '');
    if (!await confirm('Restore the backup from ' + backupDate.format(b.madeMs) + '?', {detail, action: 'Restore & Restart'})) return;
    await native({action: 'restore', name: b.name});
  };
  const show = (start: number) => {
    const items: MenuItem[] = [{title: 'Restore a backup'}];
    for (const b of all.slice(start, start + page)) items.push({label: backupDate.format(b.madeMs), shortcut: b.audioLeftOut ? 'No audio' : b.daily ? 'Daily' : undefined,
      run: () => { void restore(b).catch(error => alert('NOTE couldn’t restore that backup.', {detail: String(error).replace(/^Error: /, ''), kind: 'warning'})); }});
    if (start || start + page < all.length) items.push('-');
    if (start) items.push({label: 'Newer backups', run: () => show(start - page)});
    if (start + page < all.length) items.push({label: 'Older backups', run: () => show(start + page)});
    openMenu(anchor, items, {label: 'Restore a backup', screen: false, keyboard: true});
  };
  show(0);
}

// What this window last heard. The notice uses it, so one look is one request.
let answered: Offer | null = null;
async function check(): Promise<Offer> {
  const offer = await native<Offer>({action: 'check'});
  answered = offer;
  // A failed write must not trigger another automatic request.
  if (NoteStorage.write('update', writeMemory({...memory(), checkedAt: Date.now(), latest: offer.latest}))) {
    window.dispatchEvent(new Event(CHANGED));
  }
  return offer;
}

const RESTARTS = 'NOTE will save your work, back up your Library and the current app, then restart.';
const failed = (error: unknown) => alert('NOTE couldn’t update.', {detail: String(error).replace(/^Error: /,''), kind: 'warning'});
/** Switch to a release: the native side saves, backs up and restarts. */
async function install(button: HTMLButtonElement, version: string, digest: string): Promise<void> {
  const label = button.querySelector('.kit-label'), original = label?.textContent;
  button.disabled = true;
  try {
    if (label) label.textContent = 'Preparing update…';
    await native({action: 'install', version, digest});
  } catch (error) {
    await failed(error);
  } finally {
    // A scheduled install still has to save and back up before restarting.
    if (!button.hasAttribute('data-updating')) {
      button.disabled = false;
      if (label && original) label.textContent = original;
    }
  }
}

/** A manual check always retries immediately, including when automatic
 * checks are off, the notice was dismissed, or the last request failed. */
export async function reviewUpdate(button: HTMLButtonElement): Promise<void> {
  if (button.disabled) return;
  button.disabled = true;
  const label = button.querySelector('.kit-label'), original = label?.textContent;
  const status = (value: string) => {if (label) label.textContent = value;};
  let offer: Offer | null = null, approved = false;
  try {
    status('Checking…');
    offer = await check();
    if (!offer.available) {
      await alert('NOTE is up to date.', {detail: 'Latest public release ' + offer.latest + '.', kind: 'info'});
    } else {
      const details = [offer.notes, (offer.downloaded ? 'Already downloaded' : Math.ceil(offer.bytes / 1048576) + ' MB') + ' · ' + offer.location,
        RESTARTS].filter(Boolean).join('\n\n');
      approved = await confirm('Update to NOTE ' + offer.latest + '?', {detail: details, action: 'Update & Restart', kind: 'info'});
    }
  } catch (error) {
    await failed(error);
  }
  if (original) status(original);
  button.disabled = false;
  if (offer && approved) await install(button, offer.latest, offer.digest);
}

export interface UpdateNotice {
  readonly el: HTMLElement;
  readonly showing: string | null;
  run(over?: {url?: string; now?: number}): Promise<void>;
}
export interface UpdateNoticeOptions {
  document: Document;
  window: Window;
  about(): Promise<SettingsAbout>;
  auto: boolean;
}

export function connectUpdateNotice(o: UpdateNoticeOptions): UpdateNotice | null {
  const doc = o.document, win = o.window, strip = doc.getElementById('title-strip');
  if (!strip) return null;
  const test = new URLSearchParams(win.location.search).has('test');
  let busy: Promise<void> | null = null;
  // What the strip can say: a release out (from the check, or one the native side will not fetch by itself),
  // one ready, or a clicked update's progress.
  let showing: string | null = null, offered: string | null = null, out: string | null = null, ready: Ready | null = null;
  let progress: Progress = {phase: 'idle'};
  // The answer already acted on, whether the last check failed, and the ready version whose notice was closed.
  let acted: Offer | null = null, actedAt = 0, missed = false, closed: string | null = null, downloading: boolean | null = null;
  const words = h('span', 'update-notice-words');
  const update = key('Update', {compact: true, run: () => {
    void (ready ? install(update, ready.version, ready.digest) : reviewUpdate(update));
  }});
  update.id = 'update-now'; update.classList.add('strip-key');
  const notes = iconKey('notesSmall', 'Release notes', {compact: true, run: () => {
    const it = ready;
    if (!it) return;
    void confirm('NOTE ' + it.version, {detail: [it.notes, RESTARTS].filter(Boolean).join('\n\n'), action: 'Update & Restart', kind: 'info'})
      .then(yes => yes ? install(update, it.version, it.digest) : undefined);
  }});
  notes.id = 'update-notes'; notes.classList.add('strip-key');
  const dismiss = iconKey('closeSmall', 'Dismiss', {compact: true, run: () => {
    // A ready update comes back at the next launch; "is out" stays dismissed for that version.
    if (ready) closed = ready.version;
    else if (showing) NoteStorage.write('update', writeMemory({...memory(), dismissed: showing}));
    render();
  }});
  dismiss.id = 'update-dismiss'; dismiss.classList.add('strip-key');
  const lamp = h('i', 'lamp');
  const fill = h('i'), bar = h('span', 'update-progress', fill);
  bar.hidden = true;
  bar.setAttribute('role', 'progressbar');
  bar.setAttribute('aria-label', 'Update download');
  const el = dealKit(h('div', 'kit update-notice', lamp, words, bar, update, notes, dismiss));
  el.id = 'update-notice'; el.hidden = true; el.setAttribute('role', 'status');
  // Left of a waiting problem and the Messages key (message-strip.ts), else of Home.
  strip.insertBefore(el, strip.querySelector('.strip-problem, .messages-key-root, .home-key-root'));

  function render(): void {
    const working = busyWords(progress);
    const announce = updateChecksOn() ? updateDownloadsOn() ? out : offered : null;
    const version = ready ? (ready.version === closed ? null : ready.version) : announce === memory().dismissed ? null : announce;
    showing = version;
    const percent = progress.phase === 'downloading' ? progress.percent : null;
    update.hidden = dismiss.hidden = !!working;
    notes.hidden = !!working || !ready;
    update.title = ready ? 'Saves, backs up and restarts NOTE' : 'Review changes and update NOTE';
    lamp.hidden = percent !== null;
    bar.hidden = percent === null;
    el.hidden = !working && !version;
    if (version) el.dataset.version = version;
    else {
      if (!working && el.contains(doc.activeElement)) (doc.getElementById('home-key') ?? doc.body).focus({preventScroll: true});
      delete el.dataset.version;
    }
    words.textContent = working || (version ? 'NOTE ' + version + (ready ? ' is ready' : ' is out') : '');
    if (percent !== null) {
      fill.style.width = percent + '%';
      bar.setAttribute('aria-valuenow', String(percent));
    }
  }
  followUpdate(update, p => {
    progress = p;
    if (p.phase === 'ready') { ready = p; out = null; }
    else if (p.phase === 'fetching') { ready = null; out = null; }
    else if (p.phase === 'out') { out = p.version; ready = null; }
    else if (p.phase === 'idle') ready = null;
    render();
  });
  async function turn(over: {url?: string; now?: number}): Promise<void> {
    const on = updateChecksOn(), fetching = on && updateDownloadsOn();
    // Switched on or off since the last turn (null: the first).
    const switched = downloading !== null && downloading !== fetching;
    const about = await o.about().catch(() => null);
    if (!about?.release) { offered = null; return render(); }
    downloading = fetching;
    if (!on) {
      if (switched) await native({action: 'stop', discard: true}).catch(() => {});
      offered = out = null;
      return render();
    }
    if (test && over.url) {
      const result = await checkForUpdate({current: about.version, memory: memory(), now: over.now ?? Date.now(), url: over.url});
      if (result.asked) NoteStorage.write('update', writeMemory({...result.memory, dismissed: memory().dismissed}));
    } else if (!answered || missed || due(memory().checkedAt, Date.now()) || answered.latest !== memory().latest) {
      // After each launch, every four hours, or when another window heard of a different release. A failure
      // leaves the last success intact, and the hourly timer retries.
      missed = !await check().catch(() => null);
    }
    offered = noticeFor(memory(), about.version);
    const latest = memory().latest;
    if (out && (out !== latest || !isNewer(out, about.version))) out = null;
    if (!fetching) {
      if (switched) await native({action: 'stop', discard: false}).catch(() => {});
    } else if (answered?.available && answered.latest === latest && (answered !== acted || switched || (progress.phase === 'idle' && Date.now() - actedAt > 60_000))) {
      // A download that lost its connection is picked up by the next hourly tick.
      acted = answered;
      actedAt = Date.now();
      await native({action: 'fetch', version: answered.latest, digest: answered.digest}).catch(() => {});
    }
    render();
  }
  const notice: UpdateNotice = {
    el,
    get showing() { return showing; },
    run(over = {}) {
      const next = (busy ?? Promise.resolve()).then(() => turn(over)).catch(() => {});
      busy = next;
      void next.then(() => {if (busy === next) busy = null;});
      return next;
    },
  };
  const changed = () => {void notice.run();};
  win.addEventListener(CHANGED, changed);
  win.addEventListener('storage', event => {
    const {updateChecks, updateDownloads, update: kept} = NoteStorage.keys;
    if (event.key === updateChecks.key || event.key === updateDownloads.key || event.key === kept.key) changed();
  });
  if (o.auto) win.setTimeout(() => {changed(); win.setInterval(changed, TICK_MS);}, FIRST_CHECK_MS);
  if (test) (win as Window & {__noteUpdate?: UpdateNotice}).__noteUpdate = notice;
  return notice;
}
