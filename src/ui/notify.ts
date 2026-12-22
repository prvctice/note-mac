/* Alerts and toasts, which pop up as in a normal app. Every message outside a panel is one of two kinds, as in a normal Mac app:

   - An ALERT: anything that failed, was refused or needs a decision. On the desktop a native alert attached to the
     window that asked (src-tauri/src/alert.rs desktop_alert): the sentence as its message, what to do next as its
     informative text, OK. On the website the kit's own: a small modal sheet in the casing with the same two lines and
     OK. One at a time: the same alert asked for again while it shows is not stacked.
   - A TOAST: short news that needs no answer ("Track 1 cleared · ⌘Z to undo"). A small plate in its own layer over
     everything in the main window (the page's top layer), at the top centre of the scene (never over the panel, the rail,
     the band or the keys), in the casing with a hairline and a shadow so it clearly floats; it holds about 4 s (longer
     while the pointer is over it), fades, and at most two stack. It is announced once (a polite live region) unless the
     caller's own live region already speaks it (quiet). A keyed toast (an export or a capture carried while its window
     is closed) is replaced in place by the next with its key and stays until it is dismissed or replaced.

   Neither is laid out in the band or the scene: nothing reserves room for them. Persistent states (recording on the rail,
   a panel's display) stay where they are. Messages come in forms (message-line.ts FORM_SEP): a toast prints the longest
   that fits; an alert takes the longest, its first sentence as the message and the rest as what to do next.
   A toast may carry one key that undoes what it reports (o.action: "Track 3 removed", Undo); pressed, it runs and the
   toast goes.
   Hooks the tests read: #note-toasts > .note-toast (data-key; .note-toast-key, its key), .note-alert (the website's), window.__noteAlerts (every
   alert asked for: {message, detail}). */
import {DESKTOP_BRIDGE_VERSION} from '../desktop/protocol.js';
import {dealKit, h, key} from './kit.js';
import {FORM_SEP, printForms} from './message-line.js';

export const TOAST_MS = 4000;
/** Everything said outside a panel, in order, for the tests and diagnostics: window.__noteSaid ({kind, text}), and
    window.__noteLast() the newest text ('' when the newest is a state that ended). kind state: a state that lasts, which
    is spoken (a live region) but not printed. */
type Said = {kind: 'toast' | 'alert' | 'state'; text: string};
function log(kind: Said['kind'], text: string): void {
  if (typeof window === 'undefined') return;
  const w = window as unknown as {__noteSaid?: Said[]; __noteLast?: () => string};
  const list = (w.__noteSaid ||= []); list.push({kind, text: text.split(FORM_SEP)[0]}); if (list.length > 200) list.splice(0, 100);
  w.__noteLast ||= () => w.__noteSaid?.at(-1)?.text ?? '';
}
/** A state that lasts (the count-in, waiting for the first note, recording): spoken by its owner's live region, printed
    nowhere; '' when it ends. Logged for the tests. */
export function state(text: string): void { log('state', text); }
const FADE_MS = 200, MOST = 2;
type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const invoke = (): Invoke | null => (globalThis as {__TAURI__?: {core?: {invoke?: Invoke}}}).__TAURI__?.core?.invoke ?? null;

export interface ToastOptions {
  /** Shown, not announced: the caller's own live region speaks it. */
  quiet?: boolean;
  /** One toast per key: the next with the key replaces it in place. */
  key?: string;
  /** Stays until dismissed or replaced (a keyed state carried for a closed window). */
  hold?: boolean;
  ms?: number;
  /** One key on the toast's right that undoes what it reports ("Track 3 removed", Undo): pressed, it runs and the toast
      goes. The only key a toast takes; anything more is an alert or a panel. */
  action?: {label: string; run(): void};
}
export interface AlertOptions { detail?: string; kind?: 'info' | 'warning' | 'error' }

let layer: HTMLElement | null = null, said: HTMLElement | null = null;
function ensureLayer(): HTMLElement {
  if (layer?.isConnected) return layer;
  layer = dealKit(h('div', 'kit note-toasts')); layer.id = 'note-toasts'; layer.setAttribute('popover', 'manual');
  said = h('p', 'note-sr'); said.setAttribute('role', 'status'); said.setAttribute('aria-live', 'polite');
  document.body.append(layer, said);
  return layer;
}
/** The layer stays the top of the top layer: shown again after anything else entered it. */
function raise(el: HTMLElement): void {
  try { if (el.matches(':popover-open')) el.hidePopover(); el.showPopover(); } catch (_) { /* no popover support: fixed over the page */ }
}
interface Toast { el: HTMLElement; key: string | null; timer: number; hold: boolean; ms: number }
const toasts: Toast[] = [];
function remove(t: Toast): void {
  const at = toasts.indexOf(t); if (at < 0) return;
  toasts.splice(at, 1);
  t.el.inert = true;
  clearTimeout(t.timer); t.el.classList.add('leaving');
  const finish = () => { t.el.remove(); if (!toasts.length && layer) try { layer.hidePopover(); } catch (_) { /* not shown */ } };
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) finish();
  else setTimeout(finish, FADE_MS);
}
function arm(t: Toast): void { clearTimeout(t.timer); if (!t.hold) t.timer = window.setTimeout(() => remove(t), t.ms); }

/** Short news in a toast (forms, longest first). '' with a key dismisses that key's toast. */
export function toast(text: string, o: ToastOptions = {}): void {
  if (typeof document === 'undefined') return;
  const k = o.key ?? null;
  if (!text) { if (k) dismiss(k); return; }
  const box = ensureLayer();
  let t = k ? toasts.find(x => x.key === k) : undefined;
  if (!t) {
    const el = h('div', 'note-toast'); el.dataset.key = k ?? '';
    t = {el, key: k, timer: 0, hold: !!o.hold, ms: o.ms ?? TOAST_MS};
    const tt = t;
    el.addEventListener('pointerenter', () => clearTimeout(tt.timer));
    el.addEventListener('pointerleave', () => { if (!tt.el.inert && !tt.hold) tt.timer = window.setTimeout(() => remove(tt), 1500); });
    toasts.push(t); box.append(el);
    while (toasts.length > MOST) remove(toasts[0]);
  }
  t.hold = !!o.hold; t.ms = o.ms ?? TOAST_MS;
  raise(box);
  // Its words, then its one key (an action), or the words alone.
  t.el.replaceChildren();
  const words = o.action ? h('span', 'note-toast-text') : t.el;
  if (o.action) {
    const act = o.action, tt = t, k = key(act.label, {compact: true, run: () => { if (!tt.el.inert) { remove(tt); act.run(); } }});
    k.classList.add('note-toast-key'); t.el.classList.add('with-key'); t.el.append(words, k);
  } else t.el.classList.remove('with-key');
  printForms(words, text);
  t.el.title = text.split(FORM_SEP)[0];
  if (!o.quiet && said) said.textContent = text.split(FORM_SEP)[0];
  log('toast', text);
  arm(t);
}
/** A keyed toast goes. */
export function dismiss(k: string): void { const t = toasts.find(x => x.key === k); if (t) remove(t); }

/** The message and what to do next, from forms or a plain sentence: its first sentence, then the rest. */
export function alertParts(text: string, detail?: string): {message: string; detail: string} {
  const full = text.split(FORM_SEP)[0].trim();
  if (detail != null) return {message: full, detail};
  const [first, ...rest] = full.split(/(?<=[.!?])\s+/);
  return {message: first, detail: rest.join(' ')};
}
let showing = '';
/** Something failed, was refused or needs a decision: a native alert on the desktop, the kit's own on the website.
    Resolves once it is dismissed. */
export function alert(text: string, o: AlertOptions = {}): Promise<void> {
  if (!text || typeof document === 'undefined') return Promise.resolve();
  const parts = alertParts(text, o.detail), id = parts.message + '\n' + parts.detail;
  if (showing === id) return Promise.resolve();
  showing = id;
  const w = window as unknown as {__noteAlerts?: {message: string; detail: string}[]};
  (w.__noteAlerts ||= []).push(parts); log('alert', parts.message + (parts.detail ? ' ' + parts.detail : ''));
  const done = () => { if (showing === id) showing = ''; };
  const call = invoke();
  if (call) return call<void>('desktop_alert', {version: DESKTOP_BRIDGE_VERSION, request: {message: parts.message, detail: parts.detail || null, kind: o.kind ?? 'warning'}})
    .catch(error => { console.warn('The alert did not show.', error); toast(text); }).finally(done);
  return webAlert(parts).finally(done);
}
/** A decision before something that cannot be undone here (deleting a kit): the native alert with the action's word on
    its default key beside Cancel (the kit's own sheet on the website). Resolves true when the action was chosen. */
export function confirm(text: string, o: AlertOptions & {action: string}): Promise<boolean> {
  if (!text || typeof document === 'undefined') return Promise.resolve(false);
  const parts = alertParts(text, o.detail);
  const w = window as unknown as {__noteAlerts?: {message: string; detail: string; confirm?: string}[]};
  (w.__noteAlerts ||= []).push({...parts, confirm: o.action}); log('alert', parts.message + (parts.detail ? ' ' + parts.detail : ''));
  const call = invoke();
  if (call) return call<boolean>('desktop_alert', {version: DESKTOP_BRIDGE_VERSION, request: {message: parts.message, detail: parts.detail || null, kind: o.kind ?? 'warning', confirm: o.action}})
    .then(v => v === true, error => { console.warn('The alert did not show.', error); return false; });
  return webAlert(parts, o.action);
}
/** The website's alert: a small modal sheet in the casing, its message, what to do next, and OK. */
function webAlert(parts: {message: string; detail: string}): Promise<void>;
function webAlert(parts: {message: string; detail: string}, action: string): Promise<boolean>;
function webAlert(parts: {message: string; detail: string}, action?: string): Promise<boolean | void> {
  let chosen = false;
  return new Promise(resolve => {
    const dialog = document.createElement('dialog'); dialog.className = 'kit note-alert'; dialog.setAttribute('role', 'alertdialog');
    const m = h('p', 'note-alert-message', parts.message), d = h('p', 'note-alert-detail', parts.detail);
    m.id = 'note-alert-message'; dialog.setAttribute('aria-labelledby', m.id);
    if (!parts.detail) d.hidden = true;
    const ok = key(action || 'OK', {primary: true, run: () => { chosen = true; dialog.close(); }});
    const keys = action ? [key('Cancel', {run: () => dialog.close()}), ok] : [ok];
    dialog.append(m, d, h('div', 'note-alert-keys', ...keys));
    dealKit(dialog); document.body.append(dialog);
    dialog.addEventListener('close', () => { dialog.remove(); resolve(action ? chosen : undefined); });
    try { dialog.showModal(); } catch (_) { dialog.setAttribute('open', ''); }
    ok.focus();
  });
}
/** A question with two answers, each named: the kit's own sheet on the desktop too (the native alert names only one of
    its keys). Resolves true for yes, false for no (and Escape), null when the asker closes it because the question no
    longer stands. */
export function question(message: string, detail: string, yes: string, no: string): {answer: Promise<boolean | null>; close(): void} {
  let chosen: boolean | null = false;
  const w = window as unknown as {__noteAlerts?: {message: string; detail: string; confirm?: string}[]};
  (w.__noteAlerts ||= []).push({message, detail, confirm: yes}); log('alert', message + (detail ? ' ' + detail : ''));
  const dialog = document.createElement('dialog'); dialog.className = 'kit note-alert note-question'; dialog.setAttribute('role', 'alertdialog');
  const m = h('p', 'note-alert-message', message), d = h('p', 'note-alert-detail', detail);
  m.id = 'note-question-message'; dialog.setAttribute('aria-labelledby', m.id);
  if (!detail) d.hidden = true;
  const ok = key(yes, {primary: true, run: () => { chosen = true; dialog.close(); }});
  dialog.append(m, d, h('div', 'note-alert-keys', key(no, {run: () => dialog.close()}), ok));
  dealKit(dialog); document.body.append(dialog);
  const answer = new Promise<boolean | null>(resolve => dialog.addEventListener('close', () => { dialog.remove(); resolve(chosen); }));
  try { dialog.showModal(); } catch (_) { dialog.setAttribute('open', ''); }
  ok.focus();
  return {answer, close: () => { if (dialog.open) { chosen = null; dialog.close(); } }};
}
/** Which a message is: an alert (it failed, was refused or needs a decision) or a toast (news). Its caller says. */
export type NoticeKind = 'alert' | 'toast';
/** A line of the kind its caller names (a toast's options apply to a toast). '' with a key dismisses that toast. */
export function notice(kind: NoticeKind, text: string, o: ToastOptions = {}): void {
  if (!text) { if (o.key) dismiss(o.key); return; }
  if (kind === 'alert') void alert(text); else toast(text, o);
}
