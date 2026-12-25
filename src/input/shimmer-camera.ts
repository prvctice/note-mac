/* The main window owns the feed, even when Visual is popped out. Only short-lived choices go
   over the panel bridge. Never save the source in a song or start capture on scene load. */
import {ROADS, ShimmerRoads} from './shimmer-roads.js';
import {desktopVideoFolders} from '../desktop/capabilities.js';
import {FilmFeed, FolderPlayer, videoFiles, videoLibrary, type FolderState} from './video-folder.js';

export interface CameraState {
  folder?: FolderState;
  hasFolder?: boolean;
  /** null outside Live, empty when choosing again after losing a stream. */
  road: string | null;
  playingRoad?: string;
  shuffling?: boolean;
  available: boolean;
  phase: 'off' | 'choose' | 'opening' | 'live';
  device: string;
  devices: {value: string; label: string}[];
  mirror: boolean;
  error: string;
}

interface Feed {
  video: HTMLVideoElement;
  stream: MediaStream;
  id: string;
  frames: number;
  callback?: number;
}

/** WebKit can omit facingMode on Macs. Only infer it for a known front camera.
    A Continuity Camera can use an iPhone's rear lens, so a phone name alone is insufficient. */
function facesPlayer(track: MediaStreamTrack, deviceLabel: string): boolean {
  const facing = track.getSettings().facingMode;
  if (facing) return facing === 'user';
  const label = track.label || deviceLabel;
  if (/\b(?:rear|back|environment|desk view|virtual|obs)\b/i.test(label)) return false;
  return /\b(?:front(?:[- ]facing)?|facetime|built[- ]?in camera|macbook|imac|studio display|isight)\b/i.test(label);
}

function close(feed: Feed | null): void {
  if (!feed) return;
  if (feed.callback !== undefined) feed.video.cancelVideoFrameCallback(feed.callback);
  feed.stream.getTracks().forEach(t => t.stop());
  feed.video.pause();
  feed.video.srcObject = null;
}

function message(error: unknown): string {
  switch ((error as DOMException)?.name) {
    case 'NotAllowedError': case 'SecurityError': return 'Allow camera access in privacy settings, then choose Camera again.';
    case 'OverconstrainedError': case 'NotFoundError': return 'Camera not found. Connect a camera and try again.';
    case 'NotReadableError': return 'Camera unavailable. Close other apps using it and try again.';
    default: return 'Couldn’t start the camera. Check the connection and try again.';
  }
}

export class ShimmerCamera {
  private active = false;
  private current: Feed | null = null;
  private roads: ShimmerRoads | null = null;
  private folder: FolderPlayer | null = null;
  private pending: Feed | null = null;
  private generation = 0;
  private listing = 0;
  private timeout?: number;
  private opening = false;
  private error = '';
  private mirrored = false;
  // Session only. A manual choice for one device must not flip the next camera.
  private mirrorChoices = new Map<string, boolean>();
  private devices: {id: string; value: string; label: string}[] = [];
  private serial = 0;
  private listeners = new Set<() => void>();

  get feed() { return this.folder?.feed ?? this.roads?.feed ?? this.current; }
  /** The source for a video export: the folder's clips from their files. Null for a camera or a stream, whose past
      pictures are gone (the visual's own clips are filmed instead), and with no live source. */
  filmFeed(): FilmFeed | null { return this.folder ? new FilmFeed() : null; }
  /** A camera or a stream is chosen: a video export cannot replay it. */
  get unrepeatable(): boolean { return !!this.current || !!this.roads?.feed; }
  // Keep the road camera's telemetry strip outside the picture, at any stage aspect.
  get frameScale(): number {
    const road = this.roads?.feed;
    return road && 'videoWidth' in road.video ? .86 : 1;
  }
  get sourceId(): string { return this.folder ? 'folder' : this.roads?.feed?.id ?? 'camera'; }
  get mirror(): boolean { return this.mirrored; }
  state(): CameraState {
    const hasFolder = videoLibrary.files.length > 0;
    if (this.folder) return {available: this.active, phase: this.folder.feed ? 'live' : 'opening',
      road: null, folder: this.folder.state(), hasFolder, device: '', devices: [], mirror: false, error: this.error};
    if (this.roads) return {hasFolder, available: this.active, phase: this.roads.opening ? 'opening' : this.roads.feed ? 'live' : 'choose',
      shuffling: this.roads.shuffling, playingRoad: this.roads.feed?.id, road: this.roads.selection, device: '', devices: [], mirror: false, error: this.roads.error};
    const device = this.devices.find(d => d.id === this.current?.id);
    return {hasFolder, available: this.active, phase: this.opening ? 'opening' : this.current ? 'live' : this.devices.length ? 'choose' : 'off',
      road: null, device: device?.value ?? '', devices: this.devices.map(({value, label}) => ({value, label})),
      mirror: this.mirror, error: this.error};
  }
  subscribe(fn: () => void): void { this.listeners.add(fn); }
  private changed(): void { for (const fn of this.listeners) fn(); }

  setActive(active: boolean): void {
    if (this.active === active) return;
    this.active = active;
    if (active) this.changed();
    else this.stop();
  }
  setMirror(on: boolean): void {
    if (!this.current) return;
    this.mirrored = on;
    if (this.current.id) this.mirrorChoices.set(this.current.id, on);
    this.changed();
  }
  private cancel(): void {
    ++this.generation;
    clearTimeout(this.timeout);
    close(this.pending);
    this.pending = null;
    this.opening = false;
  }
  private reset(reason = ''): void {
    this.folder?.stop();
    this.folder = null;
    this.roads?.stop();
    this.roads = null;
    this.cancel();
    ++this.listing;
    close(this.current);
    this.current = null;
    this.devices = [];
    this.error = reason;
    this.mirrored = false;
    navigator.mediaDevices?.removeEventListener?.('devicechange', this.refresh);
    window.removeEventListener('pagehide', this.leave);
  }
  stop = (reason = ''): void => {
    this.reset(reason);
    this.changed();
  };
  private leave = () => this.stop();

  playFolder(files?: File[]): void {
    if (!desktopVideoFolders || !this.active) return;
    const clips = files ? videoFiles(files) : videoLibrary.files;
    if (!clips.length) {
      this.error = 'No videos found. Choose a folder with MP4 or MOV clips.';
      this.changed();
      return;
    }
    this.reset();
    if (files) {
      videoLibrary.files = clips;
      videoLibrary.index = 0;
    }
    window.addEventListener('pagehide', this.leave);
    this.folder = new FolderPlayer(() => this.changed(), reason => this.stop(reason));
    this.folder.start();
    this.changed();
  }
  stepFolder(direction: number): void {
    if (direction === 1 || direction === -1) this.folder?.step(direction);
  }

  shuffleCameras(on: boolean): void { this.roads?.setShuffle(on); }
  startRoad(value: string): void {
    const road = ROADS.find(r => r.value === value);
    if (!this.active || !road) return;
    if (!this.roads) {
      // Release any local camera immediately, even while the network is still opening.
      this.reset();
      this.roads = new ShimmerRoads(() => this.changed());
      window.addEventListener('pagehide', this.leave);
    }
    this.roads.open(road);
  }

  // The system may hide device names until it grants access. Keep IDs private to this instance.
  private refresh = async (): Promise<void> => {
    const feed = this.current;
    const request = ++this.listing;
    let cameras: MediaDeviceInfo[] = [];
    try { cameras = (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'videoinput' && d.deviceId); }
    catch { /* A working default camera can still play without enumeration. */ }
    if (request !== this.listing || feed !== this.current) return;
    const choices = cameras.map((d, i) => ({id: d.deviceId, label: d.label || 'Camera ' + (i + 1)}));
    if (feed) {
      const track = feed.stream.getVideoTracks()[0];
      if (!feed.id && track.label) feed.id = cameras.find(d => d.label === track.label)?.deviceId ?? '';
      if (!choices.some(d => d.id === feed.id)) choices.unshift({id: feed.id, label: track.label || 'Default camera'});
    } else if (!this.opening && !choices.length) {
      this.stop('No camera connected. Connect a camera and try again.');
      return;
    }
    this.devices = choices.map(d => ({...d, value: this.devices.find(old => old.id === d.id)?.value ?? String(++this.serial)}));
    this.changed();
  };

  private chooseDevice(reason: string): void {
    this.cancel();
    this.error = reason;
    navigator.mediaDevices.addEventListener?.('devicechange', this.refresh);
    this.changed();
  }

  /** Keep the clips or previous camera on screen until the new device actually presents a frame. */
  async start(value = ''): Promise<void> {
    if (!this.active) return;
    let selected = this.devices.find(d => d.value === value);
    if ((value && !selected) || (this.current && (!selected || selected.id === this.current.id))) return;
    if (this.roads || this.folder) this.reset();
    const media = navigator.mediaDevices;
    if (!media?.getUserMedia) {
      this.stop('Camera access needs a secure connection and a supported browser.');
      return;
    }
    this.cancel();
    const request = this.generation;
    this.opening = true;
    this.error = '';
    window.addEventListener('pagehide', this.leave);
    this.changed();
    const fail = (reason: string) => {
      if (request !== this.generation) return;
      if (!this.current) {
        if (this.devices.length) this.chooseDevice(reason);
        else this.stop(reason);
        return;
      }
      this.cancel();
      this.error = reason;
      this.changed();
      void this.refresh();
    };
    try {
      // Camera starts the first item in the same list the picker displays.
      // Some browsers hide every device ID until the first permission grant.
      if (!selected) {
        await this.refresh();
        if (request !== this.generation) return;
        selected = this.devices[0];
      }
      const stream = await media.getUserMedia({audio: false, video: {
        ...(selected ? {deviceId: {exact: selected.id}} : {}),
        width: {ideal: 1280}, height: {ideal: 720}, frameRate: {ideal: 30}
      }});
      if (request !== this.generation) { stream.getTracks().forEach(t => t.stop()); return; }
      const video = document.createElement('video');
      const track = stream.getVideoTracks()[0];
      const callbacks = typeof video.requestVideoFrameCallback === 'function';
      const feed: Feed = this.pending = {video, stream, id: track?.getSettings().deviceId || selected?.id || '', frames: callbacks ? 0 : -1};
      const ended = () => {
        const reason = 'Camera disconnected. Choose Camera to reconnect.';
        if (feed === this.pending) fail(reason);
        else if (feed === this.current) {
          if (!this.opening) this.stop(reason);
          else { close(feed); this.current = null; }
        }
      };
      if (!track || track.readyState === 'ended') { ended(); return; }
      track.addEventListener('ended', ended, {once: true});
      video.addEventListener('error', ended, {once: true});
      // A stopped camera can remain connected but muted, leaving its last frame on a projector.
      track.addEventListener('mute', () => { if (this.current === feed) ended(); });
      video.addEventListener('pause', () => { if (this.current === feed) ended(); });
      if (!selected) {
        await this.refresh();
        if (request !== this.generation) return;
        // Reuse the permission stream if it matches. Otherwise switch before
        // a frame from the system default can reach the canvas or Video Out.
        const first = this.devices[0];
        if (first && !feed.id && (this.devices.length === 1 || track.label === first.label)) feed.id = first.id;
        if (first && feed.id !== first.id) return this.start(first.value);
      }
      video.muted = true;
      video.playsInline = true;
      video.srcObject = stream;
      const presented = () => {
        if (feed !== this.pending && feed !== this.current) return;
        if (callbacks) {
          feed.frames++;
          feed.callback = video.requestVideoFrameCallback(presented);
        }
        if (feed !== this.pending || track.muted || !video.videoWidth || video.readyState < 2) return;
        clearTimeout(this.timeout);
        close(this.current);
        this.current = feed;
        const label = selected?.label ?? this.devices.find(d => d.id === feed.id)?.label ?? '';
        this.mirrored = this.mirrorChoices.get(feed.id) ?? facesPlayer(track, label);
        this.pending = null;
        this.opening = false;
        this.devices = this.devices.filter(d => d.id !== '');
        if (!this.devices.some(d => d.id === feed.id)) {
          this.devices.push({id: feed.id, value: String(++this.serial), label: track.label || 'Default camera'});
        }
        media.addEventListener?.('devicechange', this.refresh);
        this.changed();
        void this.refresh();
      };
      this.timeout = window.setTimeout(() => fail('No picture from the camera. Check the connection and try again.'), 10000);
      if (callbacks) feed.callback = video.requestVideoFrameCallback(presented);
      await video.play();
      if (!callbacks && this.pending === feed) {
        track.addEventListener('unmute', presented, {once: true});
        presented();
      }
    } catch (error) {
      if (request !== this.generation) return;
      const denied = ['NotAllowedError', 'SecurityError'].includes((error as DOMException)?.name);
      if (denied && !this.current) { this.stop(message(error)); return; }
      if (!this.current) await this.refresh();
      fail(message(error));
    }
  }
}

export const shimmerCamera = new ShimmerCamera();
export const signalCamera = new ShimmerCamera();
export function videoInput(id: string): ShimmerCamera | undefined {
  return id === 'signal' ? signalCamera : id === 'shimmer' ? shimmerCamera : undefined;
}
