/* Ask your assistant… (docs/ui-pass/skills-mock/add-window.png, approved 2026-12-01): Settings → Skills → Yours →
   Add… → Ask your assistant… opens this small pop-up window, as Export is a pop-up, because it waits for something to
   happen outside NOTE (src-tauri/src/panels.rs: a dialog, `panel-skill-add`, 520 × 280, centred over Settings as its
   child), loaded as panel.html?desktop=1&panel=skill-add and booted by src/panel-app.ts.

   Waiting: the screen shows the line to say to your assistant, in lamps in the ink the new skill will wear, how many
   of Yours there are, and that it is watching; Cancel, and Copy (the primary key: the line onto the clipboard). It reads
   the skills about once a second while it is open. When one of Yours appears that was not there as it opened, it names
   it: "new skill", its name in lamps, who saved it (the assistant that last used NOTE) and where; Open… (its own window)
   and Done. Settings chooses it (note.skills-changed.v1).

   Escape and Cancel close it; Return presses the primary key unless another key has focus; ⌘R is never the webview's
   reload. The hooks the tests read: #skill-add-screen (data-state: waiting | added, data-skill). */
import {dealKit, display, h, key, result} from './kit.js';
import type {PanelDisplay} from './kit.js';
import {skillsBridge, skillWindow, skillAddWindow, skillsChanged, reason, type SkillSummary} from '../desktop/skills.js';
import {settingsBridge} from '../desktop/settings.js';
import {copyText} from './copy-text.js';
import {skillInk, placeOf, sayGraphic, nameGraphic} from './skills-ui.js';

/** What to say to your assistant to save a skill (the base instructions tell it to use save_skill). */
export const SAVE_PHRASE = 'Save what we just did as a NOTE skill';
const POLL_MS = 1000;
const count = (n: number) => n + (n === 1 ? ' skill' : ' skills');

/** Boot the add pop-up's page: the screen and its keys, watching the skills. */
export function mountSkillAddWindow(doc: Document): {element: HTMLElement} {
  const store = skillsBridge(), settings = settingsBridge();
  doc.body.classList.add('export-window-body', 'skill-add-body');
  doc.title = 'Add a skill';
  const hero: PanelDisplay = display(); hero.el.classList.add('export-hero');
  const sr = h('span', 'kit-sr'); sr.setAttribute('role', 'status'); sr.setAttribute('aria-live', 'polite');
  let before: Set<string> | null = null, added: SkillSummary | null = null, timer = 0, closing = false, copiedAt = 0;
  const close = () => { if (closing) return; closing = true; clearInterval(timer); void skillAddWindow.close().catch(() => { closing = false; }); };
  const cancel = key('Cancel', {run: close, hint: ['stops watching', 'stop watching']}); cancel.id = 'skill-add-cancel';
  const copy = key('Copy', {primary: true, hint: ['the line onto the clipboard', 'copies the line'], run: () => {
    void copyText(SAVE_PHRASE, 'The line could not be copied.').then(() => { copiedAt = Date.now(); hero.hint(result('copied: say it to your assistant', 'copied')); }, e => hero.hint(result(reason(e))));
  }}); copy.id = 'skill-add-copy';
  const open = key('Open…', {hint: ['opens it in a window of its own', 'its own window'], run: () => {
    const s = added; if (!s) return;
    void skillWindow.open(s.name).then(close, e => hero.hint(result(reason(e))));
  }}); open.id = 'skill-add-open';
  const done = key('Done', {primary: true, run: close, hint: ['closes this window', 'close']}); done.id = 'skill-add-done';
  const keys = h('div', 'export-keys', cancel, copy, open, done);
  const page = h('div', 'export-page skill-add-page', hero.el, keys, sr); page.id = 'skill-add-screen'; page.tabIndex = -1;
  const root = dealKit(h('div', 'kit export-window add-window', page));
  doc.body.append(root);

  function waiting(all: SkillSummary[]): void {
    const yours = all.filter(s => !s.builtIn).length;
    page.dataset.state = 'waiting'; page.dataset.skill = '';
    open.hidden = done.hidden = true; cancel.hidden = copy.hidden = false;
    // In the ink of the first of Yours' places (where a new one most often lands, and the added state's ink then).
    hero.graphic(sayGraphic(SAVE_PHRASE, skillInk(all.filter(s => s.builtIn).length).bg));
    hero.rest([{label: 'yours', value: count(yours)}]);
    if (Date.now() - copiedAt > 4000) hero.hint(['watching for a new skill', 'watching']);
    sr.textContent = 'Say to your assistant: ' + SAVE_PHRASE + '. Watching for a new skill.';
  }
  async function arrived(s: SkillSummary, all: SkillSummary[]): Promise<void> {
    added = s; clearInterval(timer);
    const used = settings ? await settings.assistant().then(a => a.lastUsed, () => null) : null;
    // Who saved it: the assistant that used NOTE last, when that was in the last few minutes.
    const by = used && Date.now() - used.at < 10 * 60_000 ? used.client : null;
    page.dataset.state = 'added'; page.dataset.skill = s.name;
    cancel.hidden = copy.hidden = true; open.hidden = done.hidden = false;
    hero.graphic(nameGraphic(s.title, skillInk(placeOf(all, s.name)).bg, 'new skill'));
    hero.rest([...(by ? [{label: 'saved by', value: by}] : []), {label: 'in', value: 'Yours'}]);
    hero.hint('');
    sr.textContent = 'Added ' + s.title + ' to Yours.';
    skillsChanged(s.name);
    done.focus({preventScroll: true});
  }
  /** Read the skills: the first read is what was there; a later one with a new one of Yours names it. */
  async function look(): Promise<void> {
    if (!store || added || closing) return;
    try {
      const all = await store.list();
      if (!before) { before = new Set(all.map(s => s.name)); waiting(all); return; }
      const fresh = all.find(s => !s.builtIn && !before!.has(s.name));
      if (fresh) await arrived(fresh, all); else waiting(all);
    } catch (e) { hero.hint(result(reason(e))); }
  }
  page.dataset.state = 'waiting';
  open.hidden = done.hidden = true;
  void look();
  timer = window.setInterval(() => { void look(); }, POLL_MS);
  doc.addEventListener('keydown', event => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'r') { event.preventDefault(); return; }
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
    if (event.key === 'Escape') { event.preventDefault(); close(); return; }
    if (event.key !== 'Enter') return;
    const primary = added ? done : copy, at = doc.activeElement;
    if (at === primary || !(at instanceof HTMLButtonElement)) { event.preventDefault(); primary.click(); }
  });
  window.addEventListener('pagehide', () => clearInterval(timer));
  copy.focus({preventScroll: true});
  return {element: root};
}
