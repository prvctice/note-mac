// The only source of pixels is the active scene. No screen capture, audio, transport or second renderer.
import {sceneGround} from '../core/film.js';

export interface VideoOptions {fill: boolean; high: boolean; black: boolean}
export interface VideoStatus {displays: [string, string][]; active: string | null; options: VideoOptions}
export type VideoRequest = {action: 'status' | 'stop'} | {action: 'start'; target: string; options: VideoOptions} |
  {action: 'change'; options: VideoOptions};
type VideoHost = {__TAURI__?: {core?: {invoke?: (name: string, args: {request: VideoRequest}) => Promise<VideoStatus>}}};
export const videoSupported = () => typeof BroadcastChannel === 'function' && !!(globalThis as VideoHost).__TAURI__?.core?.invoke;
export function videoChannel(name: string): BroadcastChannel | null {
  if (!videoSupported()) return null;
  try { return new BroadcastChannel(name); } catch { return null; }
}
export const videoCall = (request: VideoRequest): Promise<VideoStatus> => {
  const invoke = (globalThis as VideoHost).__TAURI__?.core?.invoke;
  return invoke ? invoke('desktop_video', {request}) : Promise.reject(Error('Video Out requires the Mac app.'));
};

export const VIDEO_CHANNEL = 'note.scene.pixels.v1';
export const VIDEO_STATUS = 'note.scene.status.v1';
export interface Pull {kind: 'pull'; token: number; high: boolean}
export interface Picture {kind: 'picture'; token: number; image: ImageData | null}
export function outputSize(width: number, height: number, high: boolean): [number, number] {
  const ratio = Math.min(1, (high ? 1920 : 1280) / Math.max(width, height), (high ? 1080 : 720) / Math.min(width, height));
  return [Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio))];
}

// The output asks for its next frame only after drawing the previous one. Closing or blanking it stops the
// copies automatically. Keeping the readback on a small, separate 2D canvas also avoids preserving WebGL buffers.
export function sceneSender(source: () => HTMLCanvasElement | null): (() => void) | null {
  const channel = videoChannel(VIDEO_CHANNEL);
  if (!channel) return null;
  let next: Pull | null = null, due = 0;
  let surface: HTMLCanvasElement | null = null, ctx: CanvasRenderingContext2D | null = null;
  let discard = 0;
  channel.onmessage = ({data}: MessageEvent<Pull | {kind: 'pause'}>) => {
    if (data?.kind === 'pull') next = data;
    else if (data?.kind === 'pause') next = null;
  };
  return () => {
    if (!next) {
      if (surface && performance.now() > discard) { surface.width = 1; surface = null; ctx = null; }
      return;
    }
    const now = performance.now();
    if (now + 1 < due) return;
    due = Math.max(due + 1000 / 30, now + 1000 / 60);
    discard = now + 2000;
    const req = next;
    next = null;
    let image: ImageData | null = null;
    try {
      const input = source();
      if (input && input.width && input.height) {
        const [w, h] = outputSize(input.width, input.height, req.high);
        surface ??= document.createElement('canvas');
        if (surface.width !== w || surface.height !== h) { surface.width = w; surface.height = h; }
        ctx ??= surface.getContext('2d', {alpha: false, willReadFrequently: true});
        if (ctx) {
          ctx.fillStyle = sceneGround();
          ctx.fillRect(0, 0, w, h);
          ctx.drawImage(input, 0, 0, w, h);
          image = ctx.getImageData(0, 0, w, h);
        }
      }
    } catch { surface = null; ctx = null; } // Lost context or scene transition. Try the next frame.
    try { channel.postMessage({kind: 'picture', image, token: req.token} satisfies Picture); }
    catch { /* A failed copy times out on the receiving end. */ }
  };
}
