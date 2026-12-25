/* Export video…'s options step (desktop): the kit Menu of the film's picture, 1080p or 720p at 30 or 60 fps (the one used
   last lit; 1080p · 30 fps until one is chosen), under a title naming the visual it films: the one on screen. Choosing one
   opens the save sheet (the export: src/desktop/export.ts exportRun, the Export window). A visual on a camera
   or a stream says first that its own clips are filmed instead. Opened from File →
   Export video…, the Library's song rows (Export → Video…, ⋯ → Export video…) and the Tracks band's Song Menu. */
import {openMenu, type KitMenu, type MenuItem} from './kit.js';
import {filmStage} from '../core/film.js';
import {exportRun, FILM_CHOICES, filmWord, lastFilm, rememberFilm, type FilmChoice} from '../desktop/export.js';

export interface VideoOptions {
  /** The open song's name (the file's default name). */
  name: string;
  /** A refusal before the save sheet (one export at a time, nothing to play), where it was asked. */
  say(text: string): void;
  /** Opened from the keyboard: the lit choice takes focus. */
  keyboard?: boolean;
  onClose?(): void;
}
/** What the step offers for the visual on screen: its title, and the choices and what is filmed in place of a live source. */
export function videoItems(start: (film: FilmChoice) => void): MenuItem[] {
  const v = filmStage()?.visual() ?? {name: 'the visual', note: null}, last = lastFilm();
  return [{title: 'Film ' + v.name + ' at'}, ...(v.note ? [{label: v.note, disabled: true, run: () => {}}] : []),
    ...FILM_CHOICES.map(c => ({label: filmWord(c), checked: c.height === last.height && c.fps === last.fps, run: () => { rememberFilm(c); start(c); }}))];
}
/** Open the step at `opener` (a key, or a point: the menu bar's item opens it over the scene). */
export function openVideoOptions(opener: HTMLElement | {x: number; y: number}, o: VideoOptions): KitMenu {
  const start = (film: FilmChoice) => {
    void exportRun.start({kind: 'video', name: o.name, film}).catch(error => o.say(String((error as Error)?.message ?? error).replace(/^Error: /, '')));
  };
  const menu = openMenu(opener, videoItems(start), {label: 'Export video', keyboard: o.keyboard, onClose: o.onClose});
  if (o.keyboard) menu.el.querySelector<HTMLElement>('[role=menuitemradio][aria-checked=true]')?.focus();
  return menu;
}
/** Where the menu bar's Export video… opens the step: over the middle of the scene's opening. */
export function sceneMiddle(): {x: number; y: number} {
  const r = document.getElementById('instrument-rim')?.getBoundingClientRect();
  return r && r.width > 0 ? {x: r.left + r.width / 2, y: r.top + r.height / 3} : {x: innerWidth / 2, y: innerHeight / 3};
}
