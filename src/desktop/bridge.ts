// Platform composition only. Preserve the original frontend-facing interfaces.
export { desktop, desktopCanPlay, desktopSend } from './client.js';
export { createDesktopAudio } from './audio.js';
export { createDesktopBus } from './bus.js';
export { createDesktopClick } from './click.js';
export { createDesktopLooperHost } from './tracks.js';
export { createDesktopInstruments } from './instruments.js';
