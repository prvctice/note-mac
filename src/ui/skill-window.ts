/* A skill's own window (docs/ui-pass/skills-mock/skill-window.png and skill-window-yours.png, approved 2026-12-01):
   Settings → Skills → Open… shows a skill's recipe in a small native window of its own (src-tauri/src/panels.rs: a
   dialog, `panel-skill`, 560 × 640, not the asking window's child, so it stays to be read beside the assistant you talk
   to when Settings closes), loaded as panel.html?desktop=1&panel=skill and booted by src/panel-app.ts. One at a time:
   the skill it shows is the shared store's (note.skill-window.v1), so a second Open… brings it back showing that one.

   The kit shell: the head is the skill's tile (a solid block of its pair) and its name, then its keys: NOTE's own are
   read only, with Copy to Yours (the copy then shows here); Yours have Show in Finder (edit it in any text editor) and
   Remove… (asked first, the kit's confirm: a native alert). The body: what it gives in one line, its steps under Recipe
   (Helvetica, word-heavy; only the step numbers are matrix figures in small windows, in its ink), then its own opening
   words (About) and its notes for the assistant. The recipe is the page's natural height, so the screen keeps its room: what to say to your
   assistant, in lamps in the skill's ink; the notes scroll under the recipe with the shell's More cue. The readout line:
   NOTE's own say so and who can run it; Yours name the file and when it last ran.

   Read again when the window comes back to the front (an edit in a text editor shows at once). Escape closes it (no
   Menu open); ⌘R is never the webview's reload. The hooks the tests read: #skill-window (data-skill, data-state). */
import {h, key, section, shell, MORE_H} from './kit.js';
import type {DisplayPart, KitShell} from './kit.js';
import {skillsBridge, skillWindow, skillsChanged, reason, type SkillFull, type SkillSummary} from '../desktop/skills.js';
import {settingsBridge, type SettingsAssistant} from '../desktop/settings.js';
import {NoteStorage} from '../core/storage.js';
import {alert, confirm} from './notify.js';
import {glyphOf, tile, skillInk, placeOf, sayGraphic, stepNumber, ranWords, typeset} from './skills-ui.js';

/** Who can run a skill now: the assistants connected to this copy. */
function readyWords(a: SettingsAssistant | null): string {
  if (!a) return '…';
  const on = [a.claudeCode.state === 'connected' && 'Claude Code', a.claudeApp.state === 'connected' && 'Claude app', a.codex.state === 'connected' && 'Codex'].filter(Boolean);
  return on.join(' · ') || 'no assistant yet';
}

/** Boot a skill's window: the shell, filled with the skill the store names, following it. */
export function mountSkillWindow(doc: Document): {element: HTMLElement} {
  const store = skillsBridge(), settings = settingsBridge();
  doc.body.classList.add('side-floating-window', 'skill-window-body');
  doc.title = 'Skill';
  const panel = h('aside', 'side-panel'); panel.id = 'side-panel';
  doc.body.append(panel);
  let sh: KitShell | null = null, shown = '', drawn = '', busy = false;

  function build(s: SkillFull | null, all: SkillSummary[], assistant: SettingsAssistant | null, failure = ''): void {
    const ink = skillInk(s ? placeOf(all, s.name) : 0);
    const keys: HTMLButtonElement[] = [];
    if (s?.builtIn) {
      const copy = key('Copy to Yours', {compact: true, hint: ['your own copy, to change as you like', 'your own copy'], run: () => { void copyIt(s); }}); copy.id = 'skill-copy';
      keys.push(copy);
    } else if (s) {
      const finder = key('Show in Finder', {compact: true, hint: ['edit it in any text editor', 'edit it'], run: () => { store?.reveal(s.name).catch(fault); }}); finder.id = 'skill-reveal';
      const remove = key('Remove…', {compact: true, danger: true, hint: ['moves it to the Trash', 'to the Trash'], run: () => { void removeIt(s); }}); remove.id = 'skill-remove';
      keys.push(finder, remove);
    }
    const next = shell({title: s ? typeset(s.title) : 'Skill', tools: keys, display: true});
    next.root.classList.add('skill-window'); next.root.id = 'skill-window';
    next.root.dataset.skill = s?.name ?? ''; next.root.dataset.state = s ? (s.builtIn ? 'built-in' : 'yours') : 'missing';
    next.root.style.setProperty('--kit-ink', ink.bg); next.root.style.setProperty('--kit-ink-pair', ink.fg);
    if (s) next.head.querySelector('.title')!.before(tile(glyphOf(s.icon), ink.bg, ink.fg, {solid: true, size: 28}));
    const pg = h('div', 'pg skill-page');
    if (s) {
      // The recipe: what it gives in one line (as its row says it), then the steps, numbered. A skill with no steps
      // shows its opening words in their place.
      const lede = h('p', 'skill-lede', typeset(/[.!?]$/.test(s.summary) ? s.summary : s.summary + '.'));
      const steps = h('ol', 'skill-steps', ...s.steps.map((t, i) => h('li', null, stepNumber(i + 1, ink.bg), h('span', 'step-text', typeset(t)))));
      const recipe = h('div', 'skill-recipe', lede, ...(s.steps.length ? [section('Recipe', steps)] : s.intro ? [h('p', 'skill-about', typeset(s.intro))] : []));
      pg.append(recipe);
      // Its opening words (the skill's own introduction, for you) under the steps, before its notes for the assistant.
      if (s.intro && s.steps.length) { const about = section('About', h('p', 'skill-about', typeset(s.intro))); about.classList.add('skill-notes'); pg.append(about); }
      // Its notes for the assistant: a heading starts a section of its own; bullets gather in a list.
      let into: HTMLElement | null = null, bullets: HTMLElement | null = null;
      const open = (title: string) => { into = section(title); into.classList.add('skill-notes'); pg.append(into); bullets = null; return into; };
      for (const n of s.notes) {
        if (n.kind === 'heading') { open(typeset(n.text)); continue; }
        const at = into ?? open('Notes');
        if (n.kind === 'bullet') { if (!bullets) { bullets = h('ul', 'skill-bullets'); at.append(bullets); } bullets.append(h('li', null, typeset(n.text))); }
        else { bullets = null; at.append(h('p', 'skill-note', typeset(n.text))); }
      }
    } else pg.append(h('p', 'skill-lede', failure || 'This skill is no longer there.'));
    next.body.append(pg);
    panel.replaceChildren(next.root);
    sh = next;
    const rest: DisplayPart[] = !s ? [] : s.builtIn ? [{label: 'from', value: 'NOTE · read only'}, {label: 'ready in', value: readyWords(assistant)}]
      : [{label: 'file', value: s.name + '/SKILL.md'}, {label: 'last run', value: ranWords(s.lastRun)}];
    next.display?.rest(rest);
    // The recipe is the page's natural height (the notes scroll under it, past the shell's More cue), so the screen keeps
    // its room for the phrase; measured again whenever the recipe's height changes.
    const recipe = pg.querySelector<HTMLElement>('.skill-recipe');
    const more = s && (s.notes.length || (s.intro && s.steps.length)) ? MORE_H + 8 : 0;
    const fit = () => {
      if (sh !== next || !recipe) return;
      const need = Math.ceil(recipe.getBoundingClientRect().bottom - pg.getBoundingClientRect().top + parseFloat(getComputedStyle(pg).paddingBottom || '0') + more);
      if (pg.dataset.natural === String(need)) return;
      pg.dataset.natural = pg.dataset.tall = String(need);
      next.root.dispatchEvent(new Event('kit-graphic'));   // the shell measures again (a declared height changed)
    };
    if (recipe && typeof ResizeObserver === 'function') new ResizeObserver(fit).observe(recipe);
    requestAnimationFrame(() => {
      if (sh !== next) return;
      fit();
      if (s) next.display?.graphic(s.say ? sayGraphic(s.say, ink.bg) : sayGraphic(s.summary, ink.bg, {label: 'what it gives', quoted: false}));
    });
  }

  /** The skill the store names, read again (with the list, for its ink, and the assistants, for who can run it). */
  async function load(force = false): Promise<void> {
    const name = skillWindow.shown();
    if (!store || !name) { build(null, [], null, 'Open a skill from Settings → Skills.'); return; }
    try {
      const [s, all, assistant] = await Promise.all([store.read(name), store.list(), settings ? settings.assistant().catch(() => null) : Promise.resolve(null)]);
      const key = JSON.stringify([s, all.map(x => x.name), readyWords(assistant)]);
      if (!force && key === drawn && name === shown) return;
      drawn = key; shown = name;
      build(s, all, assistant);
    } catch (e) { drawn = ''; shown = name; build(null, [], null, reason(e)); }
  }
  const fault = (e: unknown) => { void alert(reason(e), {kind: 'error'}); };
  async function copyIt(s: SkillFull): Promise<void> {
    if (!store || busy) return; busy = true;
    try { const c = await store.copy(s.name); NoteStorage.write('skillWindow', c.name); skillsChanged(c.name); await load(true); }
    catch (e) { fault(e); } finally { busy = false; }
  }
  async function removeIt(s: SkillFull): Promise<void> {
    if (!store || busy) return;
    if (!(await confirm('Remove the skill “' + s.title + '”?', {detail: 'It goes to the Trash, so you can still get it back from there.', action: 'Remove'}))) return;
    busy = true;
    try { await store.remove(s.name); skillsChanged(null); await skillWindow.close(); }
    catch (e) { fault(e); } finally { busy = false; }
  }

  // Another Open… (the store names another skill), and back to the front (an edit made meanwhile).
  window.addEventListener('storage', e => { if (e.key === NoteStorage.keys.skillWindow.key) void load(); });
  window.addEventListener('focus', () => { void load(); });
  doc.addEventListener('keydown', event => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'r') { event.preventDefault(); return; }
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
    if (event.key === 'Escape' && !doc.querySelector('.kit-pop')) { event.preventDefault(); void skillWindow.close(); }
  });
  void load(true);
  return {element: panel};
}
