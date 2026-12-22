/* The scene travels with the song, as its mixer and room do. The song's mix is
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
  // Both earlier ocean entries now use the same film, with no Sky selector.
  if (o.id === 'open-water' || o.id === 'blue-hour') return {id: 'blue-hour'};
  // Match the settings migration for the retired Halation light, keeping its intensity.
  const subject = o.id === 'halation' && o.subject === 'foil' ? 'shuffle' : o.subject;
  return {id: o.id, ...(typeof o.look === 'string' ? {look: o.look} : {}), ...(typeof subject === 'string' ? {subject} : {})};
}

/** Report the scene to the native session as it changes, and show a song's own scene when one opens. */
export function connectSongScene(visual: VisualSource): () => void {
  let sent = '', first = true, seenOpened: number | null = null;
  let showing: SongScene | null = null;
  const send = (chosen: boolean) => {
    const scene = sceneOf(visual);
    if (!scene) return;
    const key = JSON.stringify(scene);
    // A newly opened song may still store an old name for the same picture.
    // Report its restored values once even if the previous song looked identical.
    if (chosen && key === sent) return;
    sent = key;
    void desktopSend({type: 'scene', scene: scene as unknown as Record<string, unknown>, chosen}).catch(() => { if (sent === key) sent = ''; });
  };
  // The shell already batches settings changes in a microtask. Put each distinct
  // choice on the native command chain now, before a save or song switch can pass it.
  const changed = () => {
    const target = showing;
    if (target) {
      // Look and subject address the scene the shell currently shows. Apply them
      // once that scene is selected, then report the complete restore as one change.
      if (visual.state()?.scene !== target.id) return;
      showing = null;
      if (target.look) visual.look(target.look);
      if (target.subject != null) visual.subject(target.subject);
    }
    send(!first && !target);
    first = false;
  };
  const offVisual = visual.subscribe(changed);
  const show = (scene: SongScene) => {
    showing = scene;
    visual.choose(scene.id);
    changed(); // The same scene may already be showing, with different choices.
    // A rejected or unknown scene won't trigger the shell's microtask. Discard
    // its choices before a later manual switch can pick them up.
    if (showing) window.setTimeout(() => { if (showing === scene) showing = null; }, 0);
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
  return () => { offVisual(); offState(); showing = null; };
}
