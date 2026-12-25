/* Footage on the film's clock (a video export: src/core/film.ts). While it films, a scene's clips are paused and moved to
   the exact picture each film frame needs, before the frame is drawn (the scene's prepareFilmFrame).

   A clip opened while filming is read whole into a blob: WebKit seeks by byte ranges, which the desktop asset handler
   does not serve. */
import {filmStage} from './film.js';

/** A film is being made: the clips stay paused and prepareFilmFrame moves them. */
export const filming = (): boolean => !!filmStage()?.active;

/** The built-in collection's frame rate (scenes/signal/assets/collection, every clip). */
export const COLLECTION_FPS = 30;
/** The longest a clip may take to open or to reach a picture. */
const WAIT_MS = 15000;
const urls = new WeakMap<HTMLVideoElement, string>();
const closed = new WeakSet<HTMLVideoElement>(), presented = new WeakSet<HTMLVideoElement>();

/** Open `src` in `video`: as it is live, whole while filming. A file that cannot be read fires the video's own error. */
export function openClip(video: HTMLVideoElement, src: string): void {
  if (!filming()) { video.src = src; return; }
  void fetch(src).then(async response => {
    if (!response.ok) throw Error(String(response.status));
    const blob = await response.blob();
    if (closed.has(video)) return;
    const url = URL.createObjectURL(blob.slice(0, blob.size, 'video/mp4'));
    urls.set(video, url);
    video.src = url;
  }).catch(() => { if (!closed.has(video)) video.src = src; });
}
/** Let a clip opened with openClip go. */
export function closeClip(video: HTMLVideoElement): void {
  closed.add(video);
  video.pause(); video.removeAttribute('src'); video.load();
  const url = urls.get(video);
  if (url) { URL.revokeObjectURL(url); urls.delete(video); }
}

/** Resolves true once `test` holds (looked at on each of `events`), false when the clip fails, is let go or takes too long. */
function settled(video: HTMLVideoElement, events: readonly string[], test: () => boolean): Promise<boolean> {
  if (video.error) return Promise.resolve(false);
  if (test()) return Promise.resolve(true);
  return new Promise(resolve => {
    const all = [...events, 'error', 'emptied'];
    const finish = (ok: boolean): void => { clearTimeout(timer); for (const e of all) video.removeEventListener(e, look); resolve(ok); };
    const look = (event: Event): void => {
      if (video.error || closed.has(video)) finish(false);
      else if (event.type !== 'emptied' && test()) finish(true);
    };
    const timer = setTimeout(() => finish(false), WAIT_MS);
    for (const e of all) video.addEventListener(e, look);
  });
}
/** Wait for a new clip to present a picture, once. WebKit answers a copy made before that with black, after a second. */
function firstPicture(video: HTMLVideoElement): Promise<void> {
  if (presented.has(video) || typeof video.requestVideoFrameCallback !== 'function') return Promise.resolve();
  return new Promise(resolve => {
    const done = (): void => { clearTimeout(timer); presented.add(video); resolve(); };
    const timer = setTimeout(done, 1000);
    video.requestVideoFrameCallback(done);
  });
}
/** Hold `video` on its picture at `seconds` and wait until that picture is there. With `fps`, the time aims at the middle
    of that source frame and a picture already shown is not asked for again. False when the clip cannot show it. */
export async function holdAt(video: HTMLVideoElement, seconds: number, fps = 0): Promise<boolean> {
  const picture = firstPicture(video);
  if (!await settled(video, ['loadedmetadata', 'loadeddata'], () => video.readyState >= 1)) return false;
  if (!video.paused) video.pause();
  const last = Number.isFinite(video.duration) ? Math.max(0, video.duration - (fps ? .5 / fps : .02)) : Infinity;
  const at = Math.min(last, fps ? (Math.floor(Math.max(0, seconds) * fps + 1e-4) + .5) / fps : Math.max(0, seconds));
  const there = (): boolean => video.readyState >= 2 && !video.seeking;
  if (Math.abs(video.currentTime - at) > 1e-3) video.currentTime = at;
  if (!await settled(video, ['seeked', 'loadeddata', 'canplay'], there)) return false;
  await picture;
  return true;
}
