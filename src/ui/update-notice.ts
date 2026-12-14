/** Release checks go through native HTTPS. Only the test hook can use the
 * browser mock server. Both Settings and the title strip recheck the signed
 * offer before the person chooses Update & Restart. */
import {h, key, iconKey, dealKit} from './kit.js';
import {alert, confirm} from './notify.js';
import {NoteStorage} from '../core/storage.js';
import {checkForUpdate, due, readMemory, writeMemory, noticeFor, FIRST_CHECK_MS, TICK_MS} from '../desktop/update-check.js';
import {DESKTOP_BRIDGE_VERSION} from '../desktop/protocol.js';
import type {SettingsAbout} from '../desktop/settings.js';

const CHANGED = 'note-update-checks';
export const updateChecksOn = (): boolean => NoteStorage.readText('updateChecks') !== '0';
export function setUpdateChecks(on: boolean): void {
  NoteStorage.write('updateChecks', on ? '1' : '0');
  window.dispatchEvent(new Event(CHANGED));
}
const memory = () => readMemory(NoteStorage.readText('update'));
type Offer = {latest: string; available: boolean; digest: string; bytes: number; notes: string; location: string};
type Request = {action: 'check' | 'backups'} | {action: 'install'; version: string; digest: string};
function native<T>(request: Request): Promise<T> {
  const invoke = (window as unknown as {__TAURI__: {core: {invoke<T>(name: string, args: Record<string, unknown>): Promise<T>}}}).__TAURI__.core.invoke;
  return invoke<T>('desktop_update', {version: DESKTOP_BRIDGE_VERSION, request});
}

export function lastCheck(): string {
  const checked = memory().checkedAt;
  return checked ? 'Last checked ' + new Date(checked).toLocaleString(undefined, {dateStyle: 'short', timeStyle: 'short'}) : 'No successful check yet';
}
export function showBackups(): Promise<void> {return native<void>({action: 'backups'});}

async function check(): Promise<Offer> {
  const offer = await native<Offer>({action: 'check'});
  // A failed write must not trigger another automatic request.
  if (NoteStorage.write('update', writeMemory({...memory(), checkedAt: Date.now(), latest: offer.latest}))) {
    window.dispatchEvent(new Event(CHANGED));
  }
  return offer;
}

/** A manual check always retries immediately, including when automatic
 * checks are off, the notice was dismissed, or the last request failed. */
export async function reviewUpdate(button: HTMLButtonElement): Promise<void> {
  if (button.disabled) return;
  button.disabled = true;
  const label = button.querySelector('.kit-label'), original = label?.textContent;
  const status = (value: string) => {if (label) label.textContent = value;};
  try {
    status('Checking…');
    const offer = await check();
    if (!offer.available) {
      await alert('NOTE is up to date.', {detail: 'Latest public release ' + offer.latest + '.', kind: 'info'});
      return;
    }
    const details = [offer.notes, Math.ceil(offer.bytes / 1048576) + ' MB · ' + offer.location,
      'NOTE will save your work, back up your Library and the current app, then restart.'].filter(Boolean).join('\n\n');
    if (!await confirm('Update to NOTE ' + offer.latest + '?', {detail: details, action: 'Update & Restart', kind: 'info'})) return;
    status('Downloading…');
    await native({action: 'install', version: offer.latest, digest: offer.digest});
  } catch (error) {
    await alert('NOTE couldn’t update.', {detail: String(error).replace(/^Error: /,''), kind: 'warning'});
  } finally {
    button.disabled = false;
    if (original) status(original);
  }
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
  let showing: string | null = null, busy: Promise<void> | null = null;
  const words = h('span', 'update-notice-words');
  const update = key('Update', {compact: true, run: () => { void reviewUpdate(update); }});
  update.id = 'update-now'; update.classList.add('strip-key');
  update.title = 'Review changes and update NOTE';
  const dismiss = iconKey('closeSmall', 'Dismiss', {compact: true, run: () => {
    if (showing) NoteStorage.write('update', writeMemory({...memory(), dismissed: showing}));
    show(null);
  }});
  dismiss.id = 'update-dismiss'; dismiss.classList.add('strip-key');
  const el = dealKit(h('div', 'kit update-notice', h('i', 'lamp'), words, update, dismiss));
  el.id = 'update-notice'; el.hidden = true; el.setAttribute('role', 'status');
  strip.insertBefore(el, strip.querySelector('.home-key-root'));

  function show(version: string | null): void {
    showing = version; el.hidden = !version;
    if (version) {
      el.dataset.version = version;
      words.textContent = 'NOTE ' + version + ' is out';
    } else {
      if (el.contains(doc.activeElement)) (doc.getElementById('home-key') ?? doc.body).focus({preventScroll: true});
      delete el.dataset.version;
    }
  }
  async function turn(over: {url?: string; now?: number}): Promise<void> {
    if (!updateChecksOn()) return show(null);
    const about = await o.about().catch(() => null);
    if (!about?.release) return show(null);
    if (test && over.url) {
      const result = await checkForUpdate({current: about.version, memory: memory(), now: over.now ?? Date.now(), url: over.url});
      if (result.asked) NoteStorage.write('update', writeMemory({...result.memory, dismissed: memory().dismissed}));
    } else if (due(memory().checkedAt, Date.now())) {
      // Failure leaves the last success intact. The hourly timer can retry.
      await check().catch(() => null);
    }
    show(updateChecksOn() ? noticeFor(memory(), about.version) : null);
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
    if (event.key === NoteStorage.keys.updateChecks.key || event.key === NoteStorage.keys.update.key) changed();
  });
  if (o.auto) win.setTimeout(() => {changed(); win.setInterval(changed, TICK_MS);}, FIRST_CHECK_MS);
  if (test) (win as Window & {__noteUpdate?: UpdateNotice}).__noteUpdate = notice;
  return notice;
}
