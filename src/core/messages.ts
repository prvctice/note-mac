/* Every message NOTE has told the person in this run, in one list (the newest first), and what became of each. Pure:
   src/ui/notify.ts draws the lines over the scene and src/ui/message-strip.ts the title strip's part, both from here.

   Three levels:
     news       something happened ("Track 2 cleared"). It fades by itself and never asks to be read later.
     attention  something is wrong or may be ("Sound is breaking up"). One that goes on (`ongoing`) waits in the title
                strip once it leaves the scene, until end(); one that is over simply leaves.
     risk       work is being lost ("Your song is not being saved"). It stays on the scene until end().

   Unread is a problem the person has not dealt with: it left the scene and its key was never pressed. Opening the list
   reads what is in it. A problem told again within REPEAT_MS, or while it goes on, updates its entry. */

export type Level = 'news' | 'attention' | 'risk';
export interface MessageAction {
  label: string;
  /** A rejected promise means it did not help: an ongoing problem is then said again. The action tells why itself. */
  run(): unknown;
  /** Pressing it ends the message (a risk's key otherwise leaves the line where it is). */
  ends?: boolean;
}
export interface MessageInput {
  level: Level;
  /** What it is about: one entry per problem. News without one is told apart by its words. */
  key?: string | null;
  /** In forms, longest first (message-line.ts). */
  text: string;
  /** It lasts until end(key). */
  ongoing?: boolean;
  action?: MessageAction | null;
  /** Its words for the app's log: never the name of a song, a recording or a file. null: already logged by the native side. */
  log?: string | null;
}
export interface Message {
  readonly level: Level;
  readonly key: string;
  text: string;
  at: number;
  ongoing: boolean;
  action: MessageAction | null;
  /** On the scene, waiting in the title strip, or neither. */
  place: 'scene' | 'strip' | 'gone';
  /** The problem ended, or the event is past. */
  over: boolean;
  unread: boolean;
  /** Dealt with or read already: leaving the scene does not make it unread. */
  settled: boolean;
}
export const REPEAT_MS = 60_000, KEEP = 20;

export type MessageList = ReturnType<typeof createMessages>;
export function createMessages(now: () => number = () => Date.now()) {
  let list: Message[] = [];
  const watchers = new Set<() => void>(), loggers = new Set<(level: Level, words: string) => void>();
  const changed = () => { for (const fn of [...watchers]) fn(); };
  const drop = (m: Message) => { list = list.filter(x => x !== m); m.place = 'gone'; };
  /** Off the scene: a problem nobody dealt with is unread. */
  const away = (m: Message, place: 'strip' | 'gone') => { if (m.place === 'scene' && m.level !== 'news' && !m.settled) m.unread = true; m.place = place; };

  return {
    /** Newest first. */
    get all(): readonly Message[] { return list; },
    get unread(): boolean { return list.some(m => m.unread); },
    /** The problem the title strip shows: the latest that left the scene and still goes on. */
    get waiting(): Message | null { return list.find(m => m.place === 'strip') ?? null; },
    subscribe(fn: () => void) { watchers.add(fn); return () => { watchers.delete(fn); }; },
    /** Each new problem's words for the log, once. */
    onLog(fn: (level: Level, words: string) => void) { loggers.add(fn); return () => { loggers.delete(fn); }; },

    raise(o: MessageInput): Message {
      const key = o.key || o.text, at = now(), news = o.level === 'news';
      const same = list.filter(m => m.key === key && (m.level === 'news') === news);
      let m = same.find(m => m.level === o.level && (!news || m.ongoing === !!o.ongoing && (m.ongoing || m.text === o.text))
        && (m.ongoing && !m.over || at - m.at < REPEAT_MS));
      // What the key said before is past: an older Undo no longer undoes what it says, a progress line has ended.
      for (const old of same) if (old !== m) {
        if (news && old.ongoing) drop(old);
        else { old.over = true; old.action = null; old.ongoing = old.unread = false; old.place = 'gone'; }
      }
      const again = !m || m.over || m.place === 'gone';
      if (!m) {
        m = {level: o.level, key, text: o.text, at, ongoing: false, action: null, place: 'scene', over: false, unread: false, settled: false};
        if (!news && o.log) for (const fn of [...loggers]) fn(o.level, o.log);
      }
      m.text = o.text; m.at = at; m.ongoing = !!o.ongoing; m.action = o.action ?? null; m.over = false;
      // One that waits in the strip changes its words there; any other is told on the scene.
      if (again) { m.place = 'scene'; m.unread = m.settled = false; }
      list = [m, ...list.filter(x => x !== m)];
      // The oldest goes; one that goes on is kept.
      while (list.length > KEEP) { const old = list.filter(x => x !== m && !x.ongoing).pop(); if (!old) break; drop(old); }
      changed();
      return m;
    },
    /** Its time on the scene is up. */
    left(m: Message): void {
      if (m.place !== 'scene') return;
      const waits = m.level === 'attention' && m.ongoing && !m.over;
      away(m, waits ? 'strip' : 'gone');
      if (!waits && m.level === 'attention') m.over = true;
      changed();
    },
    /** What it was about has ended, or its action no longer holds. */
    end(key: string): void {
      const mine = list.filter(m => m.key === key && !(m.over && !m.action)); if (!mine.length) return;
      for (const m of mine) {
        m.action = null; m.over = true;
        if (m.level !== 'news') away(m, 'gone'); else if (m.ongoing) drop(m); else m.place = 'gone';
        m.ongoing = false;
      }
      changed();
    },
    /** Its key, wherever it was pressed: the person dealt with it. A risk stays until it ends. */
    async press(m: Message): Promise<void> {
      const act = m.action; if (!act) return;
      m.settled = true; m.unread = false;
      const stays = m.level === 'risk' && !act.ends;
      if (!stays) { m.action = null; m.place = 'gone'; if (!m.ongoing || act.ends) { m.over = true; m.ongoing = false; } }
      changed();
      try { await act.run(); }
      catch (_) { if (!stays && m.ongoing && !m.over && !m.action) { m.action = act; m.place = 'strip'; changed(); } }
    },
    /** The list was opened: everything in it is read. */
    read(): void { for (const m of list) { m.unread = false; m.settled = true; } changed(); },
    /** Tell the watchers again (where a message can show has changed). */
    touch: changed,
    /** Told in another NOTE window, where its line showed: only its entry. */
    add(o: MessageInput): void { const m = this.raise(o); m.place = 'gone'; if (!o.ongoing) m.over = true; changed(); },
  };
}
