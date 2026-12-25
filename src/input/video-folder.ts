/* Local footage. File references stay in memory for this session so the same folder can
   be played in either visual. A scene owns only its two decoders and their object URLs. */
import {closeClip, holdAt} from '../core/film-media.js';

export interface FolderState {
  clipId: number;
  position: number;
  count: number;
  skipped: number;
}

interface Clip {
  id: number;
  file: File;
  video: HTMLVideoElement;
  frames: number;
  playing: boolean;
  close(): void;
}

const byName = new Intl.Collator(undefined, {numeric: true, sensitivity: 'base'});
const path = (file: File) => file.webkitRelativePath || file.name;
export function videoFiles(files: File[]): File[] {
  return files.filter(f => f instanceof File && f.size > 0 &&
    !path(f).split('/').some(part => part.startsWith('.')) &&
    (/^video\//i.test(f.type) || /\.(mp4|m4v|mov|webm|mkv|ogv|avi|mpg|mpeg|3gp)$/i.test(f.name)))
    .sort((a, b) => byName.compare(path(a), path(b)) || path(a).localeCompare(path(b)));
}

// The panel bridge writes JSON to local storage. Only send counts and the current
// position through it. The pop-out sends the chosen Files directly, never as JSON.
export const FOLDER_CHANNEL = 'note.visual.folder.v1';
export const videoLibrary = {
  files: [] as File[],
  index: 0,
  clear() { this.files = []; this.index = 0; },
};
if (typeof window !== 'undefined') window.addEventListener('pagehide', () => videoLibrary.clear());

// Give each playing clip a fresh address, even when the playlist wraps. A late
// seek from the pop-out can then never touch a preload or the next clip.
// Keep playback ticks out of the persistent panel bridge and song state.
let nextClipId = 0;
const clockName = (id: number) => FOLDER_CHANNEL + '.clock.' + id;
type ClipTime = {seconds: number; duration: number};
function clipTime(v: HTMLVideoElement): ClipTime {
  return {seconds: v.currentTime, duration: Number.isFinite(v.duration) ? v.duration : 0};
}
function seek(v: HTMLVideoElement, seconds: number) {
  if (!Number.isFinite(seconds) || !Number.isFinite(v.duration) || v.duration <= 0 || v.ended) return;
  // A click at the right edge should present the last frame before advancing.
  v.currentTime = Math.max(0, Math.min(seconds, v.duration - .05));
}
function listen(v: HTMLVideoElement, update: () => void) {
  const events = ['timeupdate', 'durationchange', 'seeked'];
  for (const event of events) v.addEventListener(event, update);
  return () => { for (const event of events) v.removeEventListener(event, update); };
}

// The docked panel can follow the element directly. A separate window has
// only the clip ID and receives times over a short-lived channel.
let playing: Clip | null = null;
function publishClock(clip: Clip) {
  playing = clip;
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel(clockName(clip.id)) : null;
  const send = () => channel?.postMessage(clipTime(clip.video));
  let off: (() => void) | undefined;
  if (channel) channel.onmessage = ({data}) => {
    if (data === 'read') {
      off ??= listen(clip.video, send);
      send();
    } else if (data === 'close') {
      off?.();
      off = undefined;
    } else seek(clip.video, data);
  };
  return () => {
    if (playing === clip) playing = null;
    off?.();
    channel?.close();
  };
}

export function followFolderClip(id: number, show: (time: ClipTime) => void) {
  const clip = playing;
  if (clip?.id === id) {
    const update = () => { if (playing === clip) show(clipTime(clip.video)); };
    update();
    return {close: listen(clip.video, update), seek(seconds: number) { if (playing === clip) seek(clip.video, seconds); }};
  }
  if (typeof BroadcastChannel !== 'function') return null;
  const channel = new BroadcastChannel(clockName(id));
  channel.onmessage = ({data}) => { if (data && typeof data === 'object') show(data); };
  channel.postMessage('read');
  return {close() { channel.postMessage('close'); channel.close(); }, seek: (seconds: number) => channel.postMessage(seconds)};
}

/** The folder in a video export (src/core/film.ts): from the start of the clip on screen, each clip through once, in order
    and round again, held at the picture each film frame needs. The live player is left as it is. */
export class FilmFeed {
  /** What a scene reads as its live source; no frame count (-1): it goes by the video's time. */
  feed: {video: HTMLVideoElement; frames: number} | null = null;
  private readonly files = [...videoLibrary.files];
  private index = videoLibrary.index;
  private at = 0;
  private url = '';
  /** Move on by `step` seconds; false once no file here plays. */
  async prepare(step: number): Promise<boolean> {
    if (this.feed) this.at += step;
    while (this.files.length) {
      const video = this.feed?.video ?? this.open();
      if (!await holdAt(video, this.at) || !video.videoWidth) {
        this.close();
        this.files.splice(this.index, 1);
        this.index = this.files.length ? this.index % this.files.length : 0;
        continue;
      }
      const length = video.duration;
      if (!Number.isFinite(length) || length <= 0 || this.at < length) return true;
      this.at %= length;
      if (this.files.length === 1) continue;
      this.close();
      this.index = (this.index + 1) % this.files.length;
    }
    return false;
  }
  private open(): HTMLVideoElement {
    const video = document.createElement('video');
    video.muted = true; video.playsInline = true; video.preload = 'auto';
    this.at = 0;
    this.url = URL.createObjectURL(this.files[this.index]);
    video.src = this.url;
    this.feed = {video, frames: -1};
    return video;
  }
  close(): void {
    if (this.feed) closeClip(this.feed.video);
    if (this.url) URL.revokeObjectURL(this.url);
    this.feed = null; this.url = '';
  }
}

export class FolderPlayer {
  private current: Clip | null = null;
  private pending: Clip | null = null;
  private readonly files = videoLibrary.files;
  private skipped = 0;
  private stopped = false;
  constructor(private changed: () => void, private failed: (message: string) => void) {}

  get feed() { return this.current; }
  state(): FolderState {
    return {clipId: this.current?.id ?? 0, position: videoLibrary.index + 1, count: this.files.length, skipped: this.skipped};
  }
  stop() {
    this.stopped = true;
    this.current?.close();
    this.pending?.close();
    this.current = this.pending = null;
  }
  start() { this.cue(videoLibrary.index, true); }
  step(direction: number) {
    if (this.stopped || !this.files.length) return;
    const from = this.pending?.playing ? this.files.indexOf(this.pending.file) : videoLibrary.index;
    this.cue((from + direction + this.files.length) % this.files.length, true);
  }
  private cue(index: number, play: boolean) {
    if (this.stopped) return;
    const file = this.files[index];
    if (!file) return;
    if (this.pending?.file !== file) {
      this.pending?.close();
      this.pending = null;
    }
    if (this.current?.file === file) {
      const v = this.current.video;
      v.loop = this.files.length === 1;
      if (play) {
        v.currentTime = 0;
        const clip = this.current;
        void v.play().catch(() => this.skip(clip));
      }
      if (!this.pending && this.files.length > 1) this.cue((index + 1) % this.files.length, false);
      return;
    }
    const clip = this.pending ??= this.prepare(file);
    if (!play || clip.playing) return;
    clip.playing = true;
    void clip.video.play().catch(() => this.skip(clip));
  }
  private prepare(file: File): Clip {
    const video = document.createElement('video');
    const url = URL.createObjectURL(file);
    const callbacks = typeof video.requestVideoFrameCallback === 'function';
    let callback: number | undefined, closed = false;
    const timer = window.setTimeout(() => this.skip(clip), 15000);
    let closeClock: (() => void) | undefined;
    const clip: Clip = {
      id: ++nextClipId, file, video, frames: callbacks ? 0 : -1, playing: false,
      close() {
        closed = true;
        closeClock?.();
        clearTimeout(timer);
        if (callback !== undefined) video.cancelVideoFrameCallback(callback);
        video.pause();
        video.removeAttribute('src');
        video.load();
        URL.revokeObjectURL(url);
      }
    };
    // A paused preload may report a frame. Only hand off after play() and
    // actual video output, so advancing never puts a black frame on Video Out.
    const present = () => {
      if (closed) return;
      if (callbacks) callback = video.requestVideoFrameCallback(present);
      if (video.readyState < 2 || !video.videoWidth || video.paused || video.seeking) return;
      if (callbacks) clip.frames++;
      if (!clip.playing || clip !== this.pending) return;
      clearTimeout(timer);
      this.current?.close();
      this.current = clip;
      closeClock = publishClock(clip);
      this.pending = null;
      videoLibrary.index = this.files.indexOf(file);
      if (this.files.length === 1) video.loop = true;
      else this.cue((videoLibrary.index + 1) % this.files.length, false);
      this.changed();
    };
    video.muted = true;
    video.playsInline = true;
    video.preload = 'auto';
    video.addEventListener('loadeddata', () => {
      if (closed) return;
      if (!video.videoWidth) this.skip(clip);
      else if (!clip.playing) clearTimeout(timer);
    }, {once: true});
    video.addEventListener('error', () => this.skip(clip), {once: true});
    video.addEventListener('ended', () => {
      if (clip === this.current && !this.pending?.playing) this.step(1);
      else if (clip === this.pending) this.skip(clip);
    });
    if (callbacks) callback = video.requestVideoFrameCallback(present);
    else video.addEventListener('playing', present);
    video.src = url;
    return clip;
  }
  private skip(clip: Clip) {
    if (this.stopped || (clip !== this.pending && clip !== this.current)) return;
    const index = this.files.indexOf(clip.file);
    if (clip === this.current) this.current = null;
    else this.pending = null;
    clip.close();
    this.files.splice(index, 1);
    this.skipped++;
    if (!this.files.length) {
      videoLibrary.clear();
      this.failed('No playable video in this folder. Try an H.264 MP4 or MOV.');
      return;
    }
    videoLibrary.index = this.current ? this.files.indexOf(this.current.file) : index % this.files.length;
    this.cue(index % this.files.length, !this.current || this.current.video.ended || clip.playing);
    this.changed();
  }
}
