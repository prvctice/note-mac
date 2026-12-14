import {VIDEO_CHANNEL, VIDEO_STATUS, videoCall, type VideoOptions, type Picture, type Pull} from './desktop/video-out.js';

const canvas = document.querySelector('canvas')!;
const ctx = canvas.getContext('2d', {alpha: false});
const channel = new BroadcastChannel(VIDEO_CHANNEL), status = new BroadcastChannel(VIDEO_STATUS);
let token = Math.floor(Math.random() * 1e9), black = true, high = false, last = 0, frames = 0, lastReport = performance.now();
let pending = false, revision = 0;

function pull() {
  if (black) return;
  channel.postMessage({kind: 'pull', token: ++token, high} satisfies Pull);
}
function configure(options: VideoOptions) {
  canvas.style.objectFit = options.fill ? 'cover' : 'contain';
  high = options.high;
  if (options.black === black) return;
  black = options.black;
  canvas.hidden = true;
  if (black) {
    ++token;
    channel.postMessage({kind: 'pause'});
  } else pull();
}
channel.onmessage = ({data}: MessageEvent<Picture>) => {
  if (black || data?.kind !== 'picture' || data.token !== token) return;
  const image = data.image;
  if (image && ctx) {
    if (canvas.width !== image.width || canvas.height !== image.height) {
      canvas.width = image.width; canvas.height = image.height;
    }
    ctx.putImageData(image, 0, 0);
    canvas.hidden = false;
    last = performance.now();
    frames++;
  }
  pull();
};
window.addEventListener('note-video', e => { revision++; configure((e as CustomEvent<VideoOptions>).detail); });
window.addEventListener('keydown', e => { if (e.key === 'Escape') void videoCall({action: 'stop'}); });
window.addEventListener('contextmenu', e => e.preventDefault());
window.addEventListener('pagehide', () => { channel.postMessage({kind: 'pause'}); channel.close(); status.close(); });
async function refresh() {
  if (pending) return;
  pending = true;
  const checked = revision;
  try {
    const s = await videoCall({action: 'status'});
    if (!s.active || checked !== revision) return;
    const wasBlack = black;
    configure(s.options);
    const now = performance.now();
    if (!black && !wasBlack && now - last > 1500) {
      canvas.hidden = true;
      pull(); // Recover after a reload, display sleep or losing the WebGL context.
    }
    status.postMessage({fps: Math.round(frames * 1000 / Math.max(1, now - lastReport)), width: canvas.width, height: canvas.height});
    lastReport = now; frames = 0;
  } catch { canvas.hidden = true; }
  finally { pending = false; }
}
void refresh();
setInterval(refresh, 1000);
