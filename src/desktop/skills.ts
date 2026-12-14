// Skills (docs/skills/PLAN.md, Stage B): the native side's store of recipes an assistant follows in NOTE
// (src-tauri/src/skills.rs over note_core::skills), NOTE's own and Yours, and the two small windows Settings → Skills
// opens: a skill's own window (src/ui/skill-window.ts, `panel-skill`, 560 × 640) and Ask your assistant… (the add
// pop-up, src/ui/skill-add-window.ts, `panel-skill-add`, 520 × 280), both dialogs of src-tauri/src/panels.rs.
//
// The list is read from disk on every ask, so an edit in a text editor shows at once. Windows tell each other what
// changed through the shared store: which skill the skill's window shows (note.skill-window.v1) and a ping when a skill
// was added, copied or removed (note.skills-changed.v1: Settings reads its list again and chooses the one it names).
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {NoteStorage} from '../core/storage.js';

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const invoke = (): Invoke | null => (globalThis as {__TAURI__?: {core?: {invoke?: Invoke}}}).__TAURI__?.core?.invoke ?? null;

/** The pictograms a skill may name (metadata.icon); anything else reads as `spark`. */
export type SkillIcon = 'drums' | 'keys' | 'record' | 'master' | 'arrange' | 'tape' | 'mic' | 'spark';
/** A skill as a row shows it. */
export interface SkillSummary {
  /** Its id: lowercase letters, digits and hyphens. */
  readonly name: string;
  readonly title: string;
  /** One plain line of what it gives (the row's second line). */
  readonly summary: string;
  /** What the assistant reads to decide when to use it. */
  readonly description: string;
  /** What to say to your assistant to use it; null: none (the screen shows the summary). */
  readonly say: string | null;
  readonly icon: string;
  /** NOTE's own (read only); else one of Yours. */
  readonly builtIn: boolean;
  /** When an assistant last read it, ms since 1970; null: never. */
  readonly lastRun: number | null;
}
/** A note under the steps: a paragraph, a bullet, or a heading that sets the next ones apart. */
export interface SkillNote { readonly kind: 'paragraph' | 'bullet' | 'heading'; readonly text: string }
/** A skill opened: its summary, the text before the steps, the numbered steps, the notes after them (plain text), and
    its SKILL.md (null for NOTE's own). */
export interface SkillFull extends SkillSummary {
  readonly intro: string;
  readonly steps: readonly string[];
  readonly notes: readonly SkillNote[];
  readonly path: string | null;
}

const ask = <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
  const call = invoke(); if (!call) return Promise.reject(Error('Skills are a desktop feature.'));
  return call<T>(command, args);
};
/** The native side's skills (null on the website: no skills there). */
export interface DesktopSkills {
  /** NOTE's own in their order, then Yours by title. */
  list(): Promise<SkillSummary[]>;
  read(name: string): Promise<SkillFull>;
  /** A copy among Yours (“<Title>, my version”): its summary. */
  copy(name: string): Promise<SkillSummary>;
  /** One of Yours to the Trash. */
  remove(name: string): Promise<void>;
  /** One of Yours' SKILL.md selected in Finder. */
  reveal(name: string): Promise<void>;
  /** The system's open panel (a .md file, or a skill folder by its SKILL.md), then the import: the new skill, or null
      when cancelled. Fails with a plain sentence. */
  choose(): Promise<SkillSummary | null>;
  /** Yours' folder, made if missing. */
  folder(): Promise<string>;
}
export function skillsBridge(): DesktopSkills | null {
  if (!invoke()) return null;
  return {
    list: () => ask<SkillSummary[]>('skills_list'),
    read: name => ask<SkillFull>('skill_read', {name}),
    copy: name => ask<SkillSummary>('skill_copy', {name}),
    remove: name => ask<null>('skill_remove', {name}).then(() => {}),
    reveal: name => ask<null>('skill_reveal', {name}).then(() => {}),
    choose: () => ask<SkillSummary | null>('skill_choose'),
    folder: () => ask<string>('skills_folder'),
  };
}

const dialog = (panel: string, title: string) => ({
  open: (): Promise<void> => ask<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'open', panel, title, bounds: null, kind: 'dialog'}}),
  close: (): Promise<void> => invoke() ? ask<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'close', panel, dock: false}}) : Promise.resolve(),
});
/** A skill's own window: shows `name` (it follows the store if it is open already), opened or brought to the front. */
export const skillWindow = {
  open(name: string): Promise<void> {
    NoteStorage.write('skillWindow', name);
    // Its title bar says "Skill" whichever it shows (a second Open… changes what it shows, not the native title).
    return dialog('skill', 'Skill').open();
  },
  close: dialog('skill', 'Skill').close,
  /** The skill it shows (null: none asked yet). */
  shown: (): string | null => NoteStorage.readText('skillWindow') || null,
};
/** Ask your assistant…: the add pop-up. */
export const skillAddWindow = dialog('skill-add', 'Add a skill');

/** Tell the other windows the skills changed; `chosen`: the one Settings should choose (a new one, a copy). */
export function skillsChanged(chosen: string | null = null): void {
  NoteStorage.write('skillsChanged', JSON.stringify({at: Date.now(), chosen}));
}
/** Follow the other windows' changes: fn(the skill to choose, or null). Returns the way to stop. */
export function onSkillsChanged(fn: (chosen: string | null) => void): () => void {
  const key = NoteStorage.keys.skillsChanged.key;
  const on = (e: StorageEvent) => {
    if (e.key !== key || !e.newValue) return;
    try { const v = JSON.parse(e.newValue) as {chosen?: unknown}; fn(typeof v.chosen === 'string' ? v.chosen : null); } catch (_) { fn(null); }
  };
  window.addEventListener('storage', on);
  return () => window.removeEventListener('storage', on);
}

/** A failure's plain sentence (the native side's own words). */
export const reason = (error: unknown): string => String((error as Error)?.message ?? error).replace(/^Error: /, '');
