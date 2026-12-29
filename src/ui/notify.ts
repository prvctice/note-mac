/* What NOTE tells the person outside a panel. Everything goes through here, and every message is kept for this run
   (src/core/messages.ts). Three levels, each a line at the top centre of the scene, and beside them the alert:

   - NEWS, toast(): short news that needs no answer ("Track 1 cleared · ⌘Z to undo"). A small plate in its own layer over
     everything in the window (the page's top layer), in the casing with a hairline and a shadow so it clearly floats. It
     holds about 4 s (longer while the pointer is over it), fades, and at most two lines stack. It may carry one key that
     undoes what it reports ("Track 3 removed", Undo). A keyed one is replaced in place by the next with its key; a held
     one (an export or a capture carried while its window is closed) stays until it is dismissed or replaced.
   - NEEDS ATTENTION, attention(): the same line with a lamp in the selection ink and, where something helps, one key.
     After SCENE_MS it leaves. One that is still so moves to the title strip until ended() (message-strip.ts); where there
     is no strip (the website, full screen) it stays on the scene.
   - WORK AT RISK, risk(): the solid red bar, above the others, until ended(). Only for real loss.
   - An ALERT, alert(): what the person asked for was refused or failed, or needs a decision. On the desktop a native
     alert attached to the window that asked (src-tauri/src/alert.rs desktop_alert): the sentence as its message, what to
     do next as its informative text, OK. On the website the kit's own: a small modal sheet in the casing with the same two
     lines and OK. One at a time: the same alert asked for again while it shows is not stacked. Not kept in the list.

   News and attention are announced once, politely (unless the caller's own live region already speaks them: quiet); work
   at risk at once. No line is laid out in the band or the scene: nothing reserves room for them. Messages come in forms
   (message-line.ts FORM_SEP): a line prints the longest that fits; an alert takes the longest, its first sentence as the
   message and the rest as what to do next.
   A panel's own window shows the news of what was done in it and passes everything on to the main window's list
   (message-relay.ts).
   Hooks the tests read: #note-toasts > .note-toast (data-key, data-level; .note-toast-key, its key), .note-alert (the
   website's), window.__noteAlerts (every alert asked for: {message, detail}). */
import {DESKTOP_BRIDGE_VERSION} from '../desktop/protocol.js';
import {dealKit, h, key} from './kit.js';
import {FORM_SEP, firstForm, printForms} from './message-line.js';
import {createMessages, type Level, type Message, type MessageInput} from '../core/messages.js';

export const TOAST_MS = 4000;
/** How long a problem stays on the scene. */
export const SCENE_MS = 6000;
/** Everything said outside a panel, in order, for the tests and diagnostics: window.__noteSaid ({kind, text}), and
    window.__noteLast() the newest text ('' when the newest is a state that ended). kind state: a state that lasts, which
    is spoken (a live region) but not printed. */
type Said = {kind: 'toast' | 'attention' | 'risk' | 'alert' | 'state'; text: string};
function log(kind: Said['kind'], text: string): void {
  if (typeof window === 'undefined') return;
  const w = window as unknown as {__noteSaid?: Said[]; __noteLast?: () => string};
  const list = (w.__noteSaid ||= []); list.push({kind, text: firstForm(text)}); if (list.length > 200) list.splice(0, 100);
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

let layer: HTMLElement | null = null, said: HTMLElement | null = null, alarm: HTMLElement | null = null;
function ensureLayer(): HTMLElement {
  if (layer?.isConnected) return layer;
  layer = dealKit(h('div', 'kit note-toasts')); layer.id = 'note-toasts'; layer.setAttribute('popover', 'manual');
  said = h('p', 'note-sr'); said.setAttribute('role', 'status'); said.setAttribute('aria-live', 'polite');
  alarm = h('p', 'note-sr'); alarm.setAttribute('role', 'alert'); alarm.setAttribute('aria-live', 'assertive');
  document.body.append(layer, said, alarm);
  return layer;
}
/** The layer stays the top of the top layer: shown again after anything else entered it. */
function raise(el: HTMLElement): void {
  try { if (el.matches(':popover-open')) el.hidePopover(); el.showPopover(); } catch (_) { /* no popover support: fixed over the page */ }
}
interface Line {
  el: HTMLElement; message: Message; key: string | null; timer: number;
  /** It stays until its owner ends it. */
  hold: boolean; ms: number;
}
const lines: Line[] = [];
/** Every message of this window (src/core/messages.ts); the main window's holds the other windows' as well. */
export const messages = createMessages();
/** Whether the title strip can take a problem that goes on (message-strip.ts); without one it stays on the scene. */
let stripShows = () => false;
function remove(t: Line): void {
  const at = lines.indexOf(t); if (at < 0) return;
  lines.splice(at, 1);
  t.el.inert = true;
  clearTimeout(t.timer); t.el.classList.add('leaving');
  const finish = () => { t.el.remove(); if (!lines.length && layer) try { layer.hidePopover(); } catch (_) { /* not shown */ } };
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) finish();
  else setTimeout(finish, FADE_MS);
}
/** Its moment on the scene is over. A problem that goes on moves to the strip, where there is one. */
function leave(t: Line): void {
  if (t.message.ongoing && t.message.level === 'attention' && !stripShows()) return;
  remove(t);
  if (t.message.level !== 'news') messages.left(t.message);
}
function arm(t: Line, ms = t.ms): void { clearTimeout(t.timer); if (!t.hold) t.timer = window.setTimeout(() => leave(t), ms); }
/** What makes room when a third line comes: the oldest passing news, then (for a problem) a passing problem. */
const givesWay = (to: Line): Line | undefined => lines.find(x => x !== to && !x.hold && x.message.level === 'news')
  ?? (to.message.level === 'news' ? undefined : lines.find(x => x !== to && !x.hold && !x.message.ongoing));

function show(message: Message, id: string | null, o: {quiet?: boolean; hold: boolean; ms: number}): void {
  const box = ensureLayer(), text = message.text, first = firstForm(text), {level} = message;
  let t = id ? lines.find(x => x.key === id && x.message.level === level) : undefined;
  if (!t) {
    const el = h('div', 'note-toast'); el.dataset.key = id ?? ''; el.dataset.level = level;
    t = {el, message, key: id, timer: 0, hold: o.hold, ms: o.ms};
    const tt = t;
    el.addEventListener('pointerenter', () => clearTimeout(tt.timer));
    el.addEventListener('pointerleave', () => { if (!tt.el.inert) arm(tt, 1500); });
    lines.push(t);
    // Work at risk is always the top line.
    if (level === 'risk') box.prepend(el); else box.append(el);
    while (lines.length > MOST) { const old = givesWay(tt); if (!old) break; leave(old); }
  }
  t.message = message; t.hold = o.hold; t.ms = o.ms;
  raise(box);
  // A problem's lamp (work at risk is the red bar itself), its words, then its one key; news without a key is its words alone.
  const act = message.action, plain = level === 'news' && !act, tt = t;
  const words = plain ? t.el : h('span', 'note-toast-text');
  t.el.replaceChildren(); t.el.classList.toggle('with-key', !!act); t.el.classList.toggle('problem', level !== 'news');
  if (level === 'attention') t.el.append(h('i', 'lamp'));
  if (!plain) t.el.append(words);
  if (act) {
    const k = key(act.label, {compact: true, run: async () => { if (tt.el.inert) return; k.disabled = true; await messages.press(message); k.disabled = false; }});
    k.classList.add('note-toast-key'); t.el.append(k);
  }
  printForms(words, text);
  t.el.title = first;
  // Problems and news politely; work at risk at once.
  if (level === 'risk') { if (alarm && alarm.textContent !== first) alarm.textContent = first; }
  else if (!o.quiet && said) said.textContent = first;
  arm(t);
}
/** The lines follow the list: one that was dealt with, ended or moved to the strip leaves the scene, and one that waits
    comes back to it while there is no strip (full screen). */
messages.subscribe(() => {
  for (const t of [...lines]) {
    const m = t.message;
    if (m.level !== 'news') { if (m.place === 'gone' || m.place === 'strip' && stripShows()) remove(t); }
    // A line whose key no longer holds goes, unless the next one with its key is about to take its place.
    else if (!m.action && t.el.classList.contains('with-key') && !(m.over && messages.all[0].key === m.key && messages.all[0] !== m)) remove(t);
  }
  if (!stripShows()) for (const m of messages.all) if (m.place === 'strip' && !lines.some(t => t.message === m)) show(m, m.key, {quiet: true, hold: false, ms: SCENE_MS});
  if (alarm && !lines.some(t => t.message.level === 'risk')) alarm.textContent = '';
});
/** The title strip's part (message-strip.ts): whether it shows. Called again whenever that changes. */
export function stripChanged(shows: () => boolean): void {
  stripShows = shows;
  if (shows()) for (const t of lines) if (t.message.ongoing && t.message.level === 'attention') arm(t);
  messages.touch();
}

/** Short news in a toast (forms, longest first). '' with a key dismisses that key's toast. */
export function toast(text: string, o: ToastOptions = {}): void {
  if (typeof document === 'undefined') return;
  if (!text) { if (o.key) dismiss(o.key); return; }
  const m = tell({level: 'news', key: o.key, text, ongoing: o.hold, action: o.action});
  if (!m) return;
  show(m, o.key ?? null, {quiet: o.quiet, hold: !!o.hold, ms: o.ms ?? TOAST_MS});
  log('toast', text);
}
/** A keyed toast goes. */
export function dismiss(k: string): void {
  const t = lines.find(x => x.key === k && x.message.level === 'news'); if (t) remove(t);
  finish({level: 'news', key: k});
}
export interface ProblemOptions extends Pick<MessageInput, 'action' | 'log'> {
  /** How long it stays on the scene. */
  ms?: number;
}
function problem(input: MessageInput, ms = SCENE_MS): void {
  if (typeof document === 'undefined') return;
  const m = tell(input); if (!m) return;
  log(m.level === 'risk' ? 'risk' : 'attention', m.text);
  if (m.place === 'scene') show(m, m.key, {hold: m.level === 'risk', ms});
}
/** Something is wrong and may need the person: the same line with a lamp. `ongoing` until ended(key). */
export function attention(key: string, text: string, o: ProblemOptions & {ongoing?: boolean} = {}): void {
  problem({level: 'attention', key, text, ongoing: o.ongoing, action: o.action, log: o.log}, o.ms);
}
/** Work is being lost: the red bar, until ended(key). */
export function risk(key: string, text: string, o: ProblemOptions = {}): void {
  problem({level: 'risk', key, text, ongoing: true, action: o.action, log: o.log});
}
/** The problem is over: its line goes, wherever it is. */
export function ended(key: string): void { finish({level: 'attention', key}); }

/* A panel's own window keeps the lines of what was done in it; the list, and every problem, are the main window's. */
export type Told = {told: Omit<MessageInput, 'action'>} | {ended: {level: Level; key: string}};
let send: ((message: Told) => void) | null = null;
export function relayTo(fn: (message: Told) => void): void { send = fn; }
/** What another window told, in this one's list. */
export function fromWindow(m: Told): void {
  if ('ended' in m) messages.end(m.ended.key);
  else if (m.told.level === 'news') messages.add(m.told);
  else problem(m.told);
}
function tell(o: MessageInput): Message | null {
  if (send) { const {action: _, ...told} = o; send({told}); if (o.level !== 'news') return null; }
  return messages.raise(o);
}
function finish(e: {level: Level; key: string}): void { send?.({ended: e}); messages.end(e.key); }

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
