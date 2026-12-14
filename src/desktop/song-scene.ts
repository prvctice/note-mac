/* The scene travels with the song (docs/files/PLAN.md, "Mixer, room and scene travel with the song"). The song's mix is
   native (rust/src/song_mix.rs; the session keeps the open song's: rust/native-audio/src/control/song_mix_host.rs), but
   only the page knows which scene it shows, so it says so: one Message, `scene` ({id, look, subject}), each time the
   scene, its look or its subject changes. `chosen` says whether the player chose it (the song is then due to be saved)
   or the page only reports what it shows (as it loads, or after a song opened with a scene of its own).

   The other way: a song that opens with a scene of its own moves the music lane's `sceneOpened`; the page then shows
   that scene. The mixer and the sound controls need nothing here: they read the session's settings, which the song's
   mix has become. */
import {desktopSend, snapshot, subscribe} from './client.js';
import type {VisualSource} from '../ui/panels/visual-panel.js';

/** The scene as a song keeps it. */
export interface SongScene { id: string; look?: string; subject?: string }

/** The scene `visual` shows now (null before its first scene). */
export function sceneOf(visual: VisualSource): SongScene | null {
  const s = visual.state();
  if (!s) return null;
  return {id: s.scene, ...(s.look ? {look: s.look} : {}), ...(s.subjectValue != null ? {subject: s.subjectValue} : {})};
}
/** `scene` as a song stored it, if it is one this page can show. */
export function readScene(scene: unknown): SongScene | null {
  const o = scene && typeof scene === 'object' ? scene as Record<string, unknown> : null;
  if (!o || typeof o.id !== 'string') return null;
  return {id: o.id, ...(typeof o.look === 'string' ? {look: o.look} : {}), ...(typeof o.subject === 'string' ? {subject: o.subject} : {})};
}

/** Report the scene to the native session as it changes, and show a song's own scene when one opens. */
export function connectSongScene(visual: VisualSource, o: {settle?: number} = {}): () => void {
  const settle = o.settle ?? 400;
  let sent = '', timer = 0, first = true, seenOpened: number | null = null;
  /** A song's scene being shown: its report is the page's own until it shows (a scene loads in its own time). */
  let showing: {id: string; until: number} | null = null;
  const send = (chosen: boolean) => {
    const scene = sceneOf(visual);
    if (!scene) return;
    const key = JSON.stringify(scene);
    if (key === sent) return;
    sent = key;
    void desktopSend({type: 'scene', scene: scene as unknown as Record<string, unknown>, chosen}).catch(() => { sent = ''; });
  };
  // A change settles before it is said (a look stepped through quickly is one report). The first report, and the one
  // that shows a song's own scene, are the page's; every other change is the player's choice.
  const changed = () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      const now = sceneOf(visual);
      if (!now) return;
      const own = first || (!!showing && Date.now() < showing.until);
      if (showing && (now.id === showing.id || Date.now() >= showing.until)) showing = null;
      first = false;
      send(!own);
    }, settle);
  };
  const offVisual = visual.subscribe(changed);
  const show = (scene: SongScene) => {
    showing = {id: scene.id, until: Date.now() + 5000};
    visual.choose(scene.id);
    if (scene.look) visual.look(scene.look);
    if (scene.subject != null) visual.subject(scene.subject);
    changed();
  };
  const offState = subscribe(() => {
    const audio = snapshot.audio;
    if (!audio) return;
    const opened = audio.sceneOpened ?? 0;
    if (seenOpened === null) { seenOpened = opened; return; }
    if (opened === seenOpened) return;
    seenOpened = opened;
    const scene = readScene(audio.scene);
    if (scene) show(scene);
  });
  changed();
  return () => { offVisual(); offState(); clearTimeout(timer); };
}
