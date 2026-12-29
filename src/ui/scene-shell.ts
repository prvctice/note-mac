/* Scene shell. The scene readout, the Display's visual door (#scene-browse: it opens the Visual panel, where a scene and
   then one of its looks and its subject are chosen: src/ui/panels/visual-panel.ts, over the source this shell serves), a
   scene's notice (it could not load; Reload in a stale tab), MIDI program-change selection, first-gesture audio unlock and
   the per-scene accent. There is no fine-tuning surface: a scene is chosen, then a look. The scene stays playable under
   all of it. No words describe a scene or how to play it over the scene. */
import {shimmerCamera, signalCamera, videoInput} from '../input/shimmer-camera.js';
import {notice} from './notify.js';
import type {NoticeKind} from './notify.js';
import {createMessageLine, printForms, PRIORITY, type Priority} from './message-line.js';
import type {SceneNoticeDetail} from './scene-notice.js';
import {NoteSceneNotice} from './scene-notice.js';
import {NoteDeal} from './note-deal.js';
import {NoteStorage} from '../core/storage.js';
import {NoteStore} from '../core/store.js';
import {windowEvent} from '../core/events.js';
import type {Instrument} from '../core/instrument.js';
import type {VisualSource, VisualState} from './panels/visual-panel.js';

/** The scene shell's API: the Visual panel's source, stepping scenes and looks, and the scene's status line (the Tracks
    band says a failed loop save here; the test facade steps scenes). */
export interface NoteShellApi {
  /** The scenes, the one on screen, its looks and subject, and the choices (the Visual panel's source). */
  readonly visual: VisualSource;
  /** The next or previous scene (no key: the test facade drives it); false when a film take asks first. */
  step(delta: number): boolean;
  applyLook(lookId: string): boolean;
  applySubject(value: string): boolean;
  /** One polite line on the scene (#scene-status), cleared after `ms`. quiet: shown, not announced (a line another
      live region already speaks, such as the looper's states, or one that counts). A notice by default: it keeps its
      moment over held lines; the transport's own narration passes at state priority, so its next held line ends it. */
  /** kind: news (a toast, the default) or a refusal or failure (an alert): the caller's to say (notify.ts). */
  say(text: string, ms?: number, quiet?: boolean, priority?: Priority, kind?: NoticeKind): void;
  /** A line `owner` holds on the scene while its state lasts (shown, not announced). A passing say() covers it for its
      moment, then the newest held line comes back (README row 24: a waiting line never goes blank under another). */
  hold(owner: string, text: string): void;
  /** `owner`'s held line goes; the line under it (another owner's) shows again, or nothing. */
  release(owner: string): void;
}

// What it reads: the scene catalogue (scene-catalog.js's window.NoteScenes, a classic <head> script), the instrument's
// scene calls, the storage layer and the store, and the scene notice.
type SceneValues = Record<string, unknown>;
// The catalog's records (src/globals.d.ts).
type ShellScene = CatalogSceneRecord;
type ShellLook = SceneLook;
type ShellSubject = SceneSubject;
type ShellSubjectOption = SceneSubject['options'][number];

export interface SceneShellOptions {
  instrument: Pick<Instrument, 'sceneWorld' | 'getSceneSettings' | 'applySceneSettings' | 'recordingActive' | 'ensureAudio' | 'ctx'>;
}

/** The scene shell (src/app.ts makes it); null on a page without the field interface. */
export function createSceneShell({instrument: host}: SceneShellOptions): NoteShellApi | null {
  if (!document.body.classList.contains('field-ui')) return null;
  const Scenes = window.NoteScenes;
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string | null): HTMLElementTagNameMap[K] => { const node = document.createElement(tag); if (cls) node.className = cls; if (text != null) node.textContent = text; return node; };
  const textButton = (cls: string, text?: string, label?: string) => { const b = el('button', cls, text); b.type = 'button'; if (label) b.setAttribute('aria-label', label); return b; };
  // Its keys go through the one storage layer (storage.ts STORAGE_KEYS: sceneLooks).
  const storage = NoteStorage;
  let world: ShellScene = null!; // the scene on screen, from the first syncWorld()
  const currentScene = () => Scenes.resolve(host.sceneWorld) || Scenes.list[0];

  // ===== Looks: a few named sets of scene values, chosen after the scene.
  const savedLooks = storage.read('sceneLooks');
  const looksFor = (id: string): ShellLook[] => { const looks = Scenes.byId(id)?.looks; return Array.isArray(looks) ? looks.filter(look => look && look.id && look.values) : []; };
  const sameValue = (a: unknown, b: unknown) => typeof a === 'number' || typeof b === 'number' ? Math.abs(Number(a) - Number(b)) <= 0.001 : String(a) === String(b);
  const matches = (look: ShellLook, values: SceneValues) => Object.keys(look.values).every(key => sameValue(values[key], look.values[key]));
  function currentLook(id: string): ShellLook | null {
    const looks = looksFor(id); if (!looks.length) return null;
    const values = host.getSceneSettings(id);
    const saved = looks.find(look => look.id === savedLooks[id]);
    if (saved && matches(saved, values)) return saved; // Tie-break when two looks share values.
    let found: ShellLook | null = null;
    if (typeof Scenes.lookFor === 'function') { const lookId = Scenes.lookFor(id, values); found = looks.find(look => look.id === lookId) || null; }
    else found = looks.find(look => matches(look, values)) || null;
    return found;
  }
  function applyLook(lookId: string): boolean {
    const look = looksFor(world.id).find(item => item.id === lookId); if (!look) return false;
    savedLooks[world.id] = look.id; storage.write('sceneLooks', savedLooks);
    host.applySceneSettings(world.id, Object.assign({}, host.getSceneSettings(world.id), look.values));
    return true;
  }
  // A subject is a second, independent choice (what walks, floats or sits at the centre).
  const subjectFor = (id: string): ShellSubject | null => {
    const subject = Scenes.byId(id)?.subject;
    return subject && subject.key && Array.isArray(subject.options) && subject.options.length ? subject : null;
  };
  function currentSubject(id: string): ShellSubjectOption | null {
    const subject = subjectFor(id); if (!subject) return null;
    const values = host.getSceneSettings(id);
    const value = typeof Scenes.subjectFor === 'function' ? Scenes.subjectFor(id, values) : values[subject.key];
    return subject.options.find(option => sameValue(option.value, value)) || null;
  }
  function applySubject(value: string): boolean {
    const subject = subjectFor(world.id); if (!subject) return false;
    const option = subject.options.find(item => String(item.value) === String(value)); if (!option) return false;
    // An option may carry a set of values (Pool's None = {ducks:false}); otherwise it sets the key.
    const patch = option.values && typeof option.values === 'object' ? option.values : {[subject.key]: option.value};
    host.applySceneSettings(world.id, Object.assign({}, host.getSceneSettings(world.id), patch));
    return true;
  }

  // ===== Status: one polite region for scene messages (recording guard, "Recording Track 1 · bar 1"), set flat on the
  // picture (scene-shell.css): on a dark scene in the scene's accent, on a pale one in the accent's darkest-reading
  // poster pair ink (--scene-pair, below), so it reads at 4.5:1 or more on every scene without a halo or a panel.
  const status = el('p', 'scene-status note-voice'); status.id = 'scene-status'; status.setAttribute('role', 'status'); status.hidden = true;
  // One line, several owners (ui/message-line.ts): lines held while their owner's state lasts (the newest shows), and
  // passing say() lines over them for their moment.
  // No line is laid out on the scene any more: the status is for assistive tech only
  // (visually hidden); what the eye should see goes up as a toast or an alert (notify.ts).
  status.classList.remove('note-voice'); status.classList.add('note-sr');
  const line = createMessageLine((text, quiet) => {
    if (quiet) status.setAttribute('aria-hidden', 'true'); else status.removeAttribute('aria-hidden');
    status.hidden = !text; printForms(status, text);
  });
  // A passing scene line is a notice: it keeps its moment over the held lines (the transport's, held anew every bar
  // while a take records) and then gives the line back to them. The transport's narration says its own at state
  // priority (its next held line ends it).
  // kind: the caller says whether it is news (a toast, the default for a passing scene line) or a refusal (an alert).
  const say = (text: string, ms = 3200, quiet = false, priority: Priority = PRIORITY.notice, kind: NoticeKind = 'toast') => { line.say(text, ms, true, priority); if (text) notice(kind, text, {quiet}); };
  const hold = (owner: string, text: string) => line.hold(owner, text);
  const release = (owner: string) => line.release(owner);

  // ===== The scene door: #scene-browse, the Display's visual part (transport-ui.ts lays it over that part, after the NOTE
  // mark), opens the Visual panel (src/ui/panels/visual-panel.ts; src/app.ts makes it its door). It keeps the accessible
  // name (visual, look, subject); its words show only where the Display cannot hold the part (.rail-word).
  // The picture keeps only the status line (for assistive tech), so it carries no type.
  const readout = el('div'); readout.id = 'scene-readout';
  const browse = textButton('scene-browse'); browse.id = 'scene-browse';
  const browseName = el('span', 'scene-browse-name'), browseLook = el('span', 'scene-browse-look', 'Visual');
  browse.append(browseName, browseLook);
  readout.append(status);
  $('corner-bl').before(browse);
  const readoutAnchor = $('stats');
  document.body.insertBefore(readout, readoutAnchor && readoutAnchor.parentNode === document.body ? readoutAnchor : null);

  // ===== A scene's notice: a scene that could not load (scene-notice.js, via the scene registry) says so on this line,
  // held while it stays chosen; a look change keeps it. Leaving clears it, and returning retries the load, so the line
  // comes back only if the retry fails too.
  const howtoLine = el('p', 'scene-howto'); howtoLine.id = 'scene-howto';
  howtoLine.setAttribute('role', 'status'); document.body.append(howtoLine);
  const clearNotice = () => { howtoLine.replaceChildren(); howtoLine.classList.remove('is-showing'); document.body.classList.remove('howto-showing'); };
  window.addEventListener('note-scene-notice', event => {
    const detail: Partial<SceneNoticeDetail> = (event as CustomEvent<SceneNoticeDetail | null>).detail || {};
    if (!detail.text || !world || !(detail.scenes || []).includes(world.id)) return;
    howtoLine.textContent = detail.text;
    // A tab older than the served release: the word Reload in the line is the way out.
    const at = detail.stale ? detail.text.indexOf('Reload') : -1;
    if (at >= 0) {
      const reload = textButton('scene-howto-reload', 'Reload'); reload.onclick = () => NoteSceneNotice.reload();
      howtoLine.replaceChildren(detail.text.slice(0, at), reload, detail.text.slice(at + 6));
    }
    howtoLine.classList.add('is-showing'); document.body.classList.add('howto-showing');
  });

  // ===== The Visual panel's source (src/ui/panels/visual-panel.ts): the scenes as it lists them and which are favorites,
  // the scene on screen, its looks and subject and which are chosen; and the choices. The panel reads it here in the
  // main window and, popped out, over the panel bridge (src/app.ts serves it as 'visual').
  const visualListeners = new Set<() => void>();
  const scenesOut = Scenes.panel.map(scene => ({id: scene.id, name: scene.name, poster: scene.poster}));
  // The favorites as stored: an id this version does not know stays there, and is not shown.
  let kept = storage.read('visualFavorites');
  const favorites = () => kept.flatMap(id => scenesOut.find(scene => scene.id === id) ?? []);
  /** The scenes as the panel lists them: the favorites in the order they were added, then the rest. */
  const listed = () => { const first = favorites(); return [...first, ...scenesOut.filter(scene => !first.includes(scene))]; };
  const lookLabel = () => world.id === 'halation' ? 'Intensity' : 'Look';
  function visualState(): VisualState {
    const looks = looksFor(world.id), look = currentLook(world.id), subject = subjectFor(world.id), option = currentSubject(world.id);
    const input = videoInput(world.id);
    // Keep the default first in the catalogue and arrange the controls by strength.
    if (world.id === 'halation') looks.sort((a, b) => Number(a.values.halationHeat) - Number(b.values.halationHeat));
    return {scenes: listed(), favorites: favorites().map(scene => scene.id), scene: world.id, lookLabel: lookLabel(), looks: looks.map(l => ({id: l.id, name: l.name})), look: look ? look.id : null,
      subject: subject ? {label: subject.label, options: subject.options.map(o => ({value: String(o.value), label: o.label}))} : null,
      subjectValue: option ? String(option.value) : null,
      ...(input ? {camera: input.state()} : {})};
  }
  const visual: VisualSource = {
    state: () => world ? visualState() : null,
    subscribe(fn) { visualListeners.add(fn); return () => { visualListeners.delete(fn); }; },
    choose(id) { select(id, 'click'); },
    favorite(id, on) {
      if (!scenesOut.some(scene => scene.id === id) || kept.includes(id) === on) return;
      kept = on ? [...kept, id] : kept.filter(k => k !== id);
      storage.write('visualFavorites', kept);
      visualChanged();
    },
    look(id) { applyLook(id); },
    subject(value) { applySubject(value); },
    camera(device) {
      const input = videoInput(currentScene().id);
      if (device === null) input?.stop();
      else if (typeof device === 'string') void input?.start(device);
    },
    folder(files) { videoInput(currentScene().id)?.playFolder(files); },
    stepFolder(direction) { videoInput(currentScene().id)?.stepFolder(direction); },
    road(id) { videoInput(currentScene().id)?.startRoad(id); },
    shuffleCameras(on) { videoInput(currentScene().id)?.shuffleCameras(on); },
    mirror(on) { videoInput(currentScene().id)?.setMirror(on); },
  };
  const visualChanged = () => { for (const fn of [...visualListeners]) fn(); };

  shimmerCamera.subscribe(visualChanged);
  signalCamera.subscribe(visualChanged);

  function syncLooks() {
    const look = currentLook(world.id), subject = subjectFor(world.id), option = currentSubject(world.id);
    browse.setAttribute('aria-label', 'Visual: ' + world.name + (look ? ', ' + lookLabel().toLowerCase() + ': ' + look.name : '') +
      (subject && option ? ', ' + subject.label.toLowerCase() + ': ' + option.label : ''));
    // The Display in the rail (transport-ui.js) names the scene and look in the scene's light.
    window.dispatchEvent(windowEvent('note-scene-shown', {id: world.id, name: world.name, look: look ? look.name : '', accent: world.accent}));
    NoteStore.setSession({look: look ? look.name : ''});
    visualChanged();
  }

  // ===== Switching. A film recording ends on a scene change, so ask twice within 3s.
  let pendingSwitch: {id: string; until: number} | null = null;
  function select(id: string, via: 'click' | 'midi') {
    const target = Scenes.byId(id);
    if (!target) return false;
    if (world && target.id === world.id) return true;
    if (host.recordingActive) {
      const now = Date.now();
      if (!pendingSwitch || pendingSwitch.id !== target.id || now > pendingSwitch.until) {
        pendingSwitch = {id: target.id, until: now + 3000};
        const again = via === 'midi' ? 'Send the program change again' : 'Choose it again';
        say('Switching scenes ends your film. ' + again + ' to switch.', 3000, false, PRIORITY.notice, 'alert');
        return false;
      }
    }
    pendingSwitch = null;
    host.applySceneSettings(target.id, host.getSceneSettings(target.id));
    return true;
  }

  // ===== World tracking: the scene on screen (session.scene) and its settings (a look, a subject) from the store.
  function syncWorld() {
    const scene = currentScene();
    if (world && scene.id === world.id) { syncLooks(); return; }
    const firstSync = !world;
    world = scene;
    if (!firstSync) clearNotice();
    document.documentElement.style.setProperty('--scene-accent', scene.accent);
    // A floating panel window has no scene: it lights its dots in this one's accent (panel-app.ts).
    if (storage.readText('sceneAccent') !== scene.accent) storage.write('sceneAccent', scene.accent);
    document.documentElement.style.setProperty('--scene-pair', scenePair(scene.accent));
    document.body.dataset.scene = scene.id;
    browseName.textContent = scene.name;
    syncLooks();
  }
  /** The poster pair ink of a scene's accent: the nearest ink to it, and the first of that ink's curated pairs
      that reads on it at 7:1 or more (Ink's cream → off-black, Pool's sky blue → navy); off-black if none does. Pale
      scenes print their status line in it. 7:1 against the accent, not 4.5: a pale scene's ground is the accent's
      lightness or a little darker (Ink's paper and its vignette), and the line must still read at 4.5:1 on it. */
  function scenePair(accent: string): string {
    const rgbOf = (hex: string) => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
    const a = rgbOf(accent);
    let near = 'cream', best = Infinity;
    for (const [name, hex] of Object.entries(NoteDeal.INK)) {
      const d = rgbOf(hex).reduce((sum, v, i) => sum + (v - a[i]) ** 2, 0);
      if (d < best) { best = d; near = name; }
    }
    const pair = (NoteDeal.PAIRS[near] || []).map(name => NoteDeal.INK[name]).find(ink => ink && NoteDeal.contrast(ink, accent) >= 7);
    return pair || NoteDeal.INK.offblack;
  }
  // A Mixer drag saves the settings on every move and changes nothing of the scene, whose looks and subject take
  // milliseconds to read: the scene is read again only when something but the mixer changed.
  const seen = () => { const {mixer: _, ...rest} = NoteStore.get().settings as unknown as SceneValues; return JSON.stringify([currentScene().id, savedLooks, rest]); };
  let syncQueued = false, synced = '';
  const queueWorld = () => { if (syncQueued) return; syncQueued = true; queueMicrotask(() => {
    syncQueued = false;
    const now = seen(); if (now === synced) return;
    synced = now; syncWorld();
  }); };
  NoteStore.subscribe(['session.scene', 'settings'], queueWorld);

  // ===== MIDI program change. No computer key changes the scene or its look: the keys are the instrument's notes.
  // Next and previous go through the scenes as the Visual panel lists them, and wrap.
  function step(delta: number): boolean {
    // Read the live world, so two quick steps inside one sync tick both land.
    const scenes = listed(), n = scenes.length, at = scenes.findIndex(s => s.id === currentScene().id);
    return select(scenes[((at + delta) % n + n) % n].id, 'click');
  }
  window.addEventListener('note-midi-control', event => {
    const detail = (event as CustomEvent<{type?: string; number?: unknown} | null>).detail;
    if (!detail || detail.type !== 'program') return;
    const scene = Scenes.byProgram(Number(detail.number));
    if (scene) select(scene.id, 'midi');
  });

  // ===== First run: unlock audio on any first gesture (the first-run guide is src/ui/first-run-guide.ts).
  const unlockEvents = ['pointerdown', 'keydown', 'touchend', 'click'];
  const unlocked = () => unlockEvents.forEach(type => document.removeEventListener(type, unlock, true));
  function unlock() {
    try { host.ensureAudio(); } catch (_) { return; }
    const ctx = host.ctx as AudioContext | null; if (!ctx) return; // the live context (the page's, never offline)
    if (ctx.state === 'running') { unlocked(); return; }
    Promise.resolve(ctx.resume && ctx.resume()).then(() => { if (ctx.state === 'running') unlocked(); }, () => {});
  }
  unlockEvents.forEach(type => document.addEventListener(type, unlock, {capture: true, passive: true}));

  syncWorld();
  return {visual, step, applyLook, applySubject, say, hold, release};
}


