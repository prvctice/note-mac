// Only ids cross the panel bridge. Resolve the provider, camera and credit together
// here so a location change cannot send a request to a user-supplied URL.
function keelung(value: string, street: string, camera: string, path: string) {
  return {value, street, city: 'Keelung' as const, label: 'Keelung · ' + street, camera, mjpeg: 'https://cctv.klcg.gov.tw/' + path};
}
function taichung(value: string, street: string, camera: string, server: 1 | 3 | 6 | 7 | 8, path: string) {
  return {value, street, city: 'Taichung' as const, label: 'Taichung · ' + street, camera, mjpeg: 'https://tcnvr' + server + '.taichung.gov.tw/' + path};
}

export const ROADS = [
  keelung('keelung', 'Zhongyi Rd', 'T000026', '1c8ebc07'),
  keelung('xiao', 'Xiao’er Rd', 'T000014', '70cf7bac'),
  keelung('mingde', 'Mingde Rd', 'T000012', 'bf14f2af'),
  keelung('miaokou', 'Near Miaokou', 'T000024', 'f29f13e0'),
  keelung('aisan', 'Aisan Rd', 'T000038', '48603956'),
  keelung('ren-er', 'Ren’er Rd', 'T000044', '05c7e2d9'),
  keelung('anyi', 'Anyi Rd', 'T000057', '108ffee4'),
  keelung('north-station', 'North Station', 'T000042', '01d5a434'),
  keelung('gangxi', 'Gangxi St', 'T000043', 'a6897937'),
  keelung('overpass', 'Gangxi Overpass', 'T000022', 'a1951422'),
  keelung('zhengbin', 'Zhengbin Rd', 'T010931', 'cc6b56ab'),
  keelung('dongxin', 'Dongxin Rd', 'T000007', 'facd4662'),

  taichung('fengjia', 'Fengjia', 'C000008', 8, 'f48fa9a5'),
  taichung('wenhua', 'Wenhua Rd', 'C000091', 8, '877920f3'),
  taichung('zhongxiao', 'Zhongxiao Rd', 'C000095', 6, '3e2dd67e'),
  taichung('yizhong', 'Yizhong', 'C000353', 7, '4f63f1ac'),
  taichung('dazhi', 'Dazhi Rd', 'C000224', 8, '757a60c8'),
  taichung('station-front', 'Station Front', 'C000268', 1, '542a2cf9'),
  taichung('hsr', 'HSR Station', 'C000438', 1, '1d18107b'),
  taichung('boulevard', 'Boulevard', 'C000260', 7, '0b201317'),
  taichung('gongyuan', 'Gongyuan Rd', 'C000355', 7, 'de93a9d2'),
  taichung('wenxin', 'Wenxin Rd', 'C000035', 3, 'ffc35f62'),

  {value: 'bergen', label: 'Bergen · Lagunen', station: '1229009_2'},
  {value: 'oslo', label: 'Oslo · Ullevål', station: '0329034_1'},
  {value: 'askoy', label: 'Askøy Bridge', station: '3001098_1'},
  {value: 'storavatn', label: 'Storavatn · Roundabout', station: '3001168_2'},
] as const;
export const ROAD_CREDIT = 'Contains data from Statens vegvesen under the Norwegian Licence for Open Government Data (NLOD). '
  + 'The performer transformed the camera footage in NOTE.\nhttps://dataut.vegvesen.no/dataset/webkamera\nhttps://data.norge.no/nlod/en/2.0';

type Road = typeof ROADS[number];
type Street = Extract<Road, {mjpeg: string}>;
const SHUFFLE_MS = 30000;
const CITY_CAMERAS = ROADS.filter((r): r is Street => 'mjpeg' in r);
const creditYear = () => new Date().toLocaleDateString('en-US', {timeZone: 'Asia/Taipei', year: 'numeric'});
const license = 'Open data available for reuse under the terms of the Open Government Data License, version 1.0.\nhttps://data.gov.tw/en/license';
const citySources = {
  Keelung: {provider: 'Department of Transportation, Keelung City Government', work: 'Keelung Real-Time Traffic Information',
    source: 'https://www.klcg.gov.tw/tw/tourism/3259-110276.html'},
  Taichung: {provider: 'Transportation Bureau, Taichung City Government', work: 'Taichung City real-time road image',
    source: 'https://data.gov.tw/en/datasets/83750'},
};

export function shuffleCredit() {
  const year = creditYear();
  const sources = Object.entries(citySources).map(([city, {provider, work, source}]) => {
    const ids = CITY_CAMERAS.filter(r => r.city === city).map(r => r.camera).join(', ');
    return provider + ' (' + year + '). ' + work + ', live CCTV cameras in the shuffle pool (' + ids + ').\n' + source;
  });
  return {label: 'Keelung + Taichung · OGDL 1.0', text: 'Street footage transformed live in NOTE.\n' + sources.join('\n\n') + '\n' + license};
}

export function liveCredit(id: string) {
  const road = ROADS.find(r => r.value === id);
  if (!road) return null;
  if ('station' in road) return {label: 'Statens vegvesen · NLOD', text: ROAD_CREDIT};
  const {provider, work, source} = citySources[road.city];
  return {label: road.city + ' City · OGDL 1.0', text:
    provider + ' (' + creditYear() + '). ' + work + ', live CCTV ' + road.camera + ' (' + road.label + '). Footage transformed in NOTE.\n'
    + road.mjpeg + '\n' + source + '\n' + license};
}

interface RoadFeed {
  id: string;
  video: HTMLVideoElement | HTMLCanvasElement;
  frames: number;
  close(): void;
}

// WebKit decodes multipart MJPEG as an updating image. Its load event fires
// only once. Sample the picture at a bounded rate and check once a second
// for a dead connection using the full frame.
function streetFrames(road: Street, surface: HTMLCanvasElement, signal: AbortSignal, frame: () => void, fail: () => void) {
  const ctx = surface.getContext('2d', {alpha: false});
  const probe = document.createElement('canvas');
  probe.width = 80; probe.height = 48;
  const sample = probe.getContext('2d', {willReadFrequently: true});
  if (!ctx || !sample) { fail(); return; }
  // WebKit keeps the multipart request alive after removing an image's src.
  // Give it its own blank document so closing the feed releases the connection
  // without stopping the app's other loads. Only the image navigates to the provider.
  const owner = document.createElement('iframe');
  owner.hidden = true;
  owner.tabIndex = -1;
  document.body.append(owner);
  const doc = owner.contentDocument;
  if (!doc?.body) { owner.remove(); fail(); return; }
  const stream = doc.createElement('img');
  stream.crossOrigin = 'anonymous';
  stream.referrerPolicy = 'no-referrer';
  doc.body.append(stream);
  let timer: number | undefined, lastCheck = -Infinity, lastChange = performance.now();
  let previous: Uint8ClampedArray | undefined;
  const paint = () => {
    if (signal.aborted) return;
    const w = stream.naturalWidth, h = stream.naturalHeight;
    if (!w || !h) { fail(); return; }
    try {
      const now = performance.now();
      if (now - lastCheck >= 1000) {
        sample.drawImage(stream, 0, 0, probe.width, probe.height);
        const data = sample.getImageData(0, 0, probe.width, probe.height).data;
        if (!previous || data.some((x, i) => x !== previous![i])) lastChange = now;
        else if (now - lastChange > 12000) { fail(); return; }
        previous = data;
        lastCheck = now;
      }
      // Keelung has clock and junction strips. Taichung supplies a clean full frame.
      const pad = road.city === 'Keelung' ? Math.ceil(h * .1) : 0, height = h - 2 * pad;
      if (surface.width !== w) surface.width = w;
      if (surface.height !== height) surface.height = height;
      ctx.drawImage(stream, 0, pad, w, height, 0, 0, w, height);
    } catch { fail(); return; }
    frame();
    if (!signal.aborted) timer = window.setTimeout(paint, 150);
  };
  signal.addEventListener('abort', () => {
    clearTimeout(timer);
    stream.onload = stream.onerror = null;
    owner.contentWindow?.stop();
    owner.remove();
  }, {once: true});
  stream.onload = () => { stream.onload = null; paint(); };
  stream.onerror = fail;
  stream.src = road.mjpeg;
}

export class ShimmerRoads {
  private pending: RoadFeed | null = null;
  private current: RoadFeed | null = null;
  error = '';
  constructor(private changed: () => void) {}

  private remaining: Street[] | null = null;
  private shuffleTimer?: number;
  private misses = 0;

  get shuffling(): boolean { return this.remaining !== null; }

  // Keep the clock with the video input. Closing or popping out the panel
  // must not stop playback or introduce a second timer.
  setShuffle(on: boolean): void {
    if (on === this.shuffling) return;
    if (!on) {
      this.cancelShuffle();
      if (this.current) {
        this.pending?.close();
        this.pending = null;
        this.error = '';
      } else if (!this.pending) this.error = 'Choose a location to retry.';
      this.changed();
      return;
    }
    const first = CITY_CAMERAS.find(r => r.value === this.selection);
    this.remaining = CITY_CAMERAS.filter(r => r !== first);
    this.error = '';
    if (!first) { this.advance(); return; }
    if (!this.pending) this.schedule(SHUFFLE_MS);
    this.changed();
  }
  private cancelShuffle(): void {
    clearTimeout(this.shuffleTimer);
    this.remaining = null;
    this.misses = 0;
  }
  private schedule(ms: number): void {
    clearTimeout(this.shuffleTimer);
    this.shuffleTimer = window.setTimeout(() => this.advance(), ms);
  }
  private advance(): void {
    if (!this.remaining) return;
    if (!this.remaining.length) this.remaining = [...CITY_CAMERAS];
    // Draw without replacement. At the start of a new round avoid a repeat
    // across the boundary, leaving that camera in the pool for later.
    const choices = this.remaining.filter(r => r.value !== this.current?.id);
    if (!choices.length) {
      this.remaining = [];
      this.schedule(SHUFFLE_MS);
      return;
    }
    const next = choices[Math.floor(Math.random() * choices.length)];
    this.remaining.splice(this.remaining.indexOf(next), 1);
    this.connect(next);
  }

  get feed(): Readonly<RoadFeed> | null { return this.current; }
  get selection(): string { return this.pending?.id ?? this.current?.id ?? ''; }
  get opening(): boolean { return !!this.pending; }
  stop(): void {
    this.cancelShuffle();
    this.pending?.close();
    this.current?.close();
    this.pending = this.current = null;
  }
  open(road: Road): void {
    this.cancelShuffle();
    this.connect(road);
  }
  private connect(road: Road): void {
    if (road.value === this.pending?.id) { this.changed(); return; }
    this.pending?.close();
    this.pending = null;
    this.error = '';
    if (road.value === this.current?.id) { this.changed(); return; }

    const video = 'station' in road ? document.createElement('video') : null;
    const abort = new AbortController();
    let callback: number | undefined, timer: number, closed = false;
    const callbacks = typeof video?.requestVideoFrameCallback === 'function';
    const feed: RoadFeed = {
      id: road.value, video: video ?? document.createElement('canvas'), frames: !video || callbacks ? 0 : -1,
      close() {
        closed = true;
        clearTimeout(timer);
        abort.abort();
        if (!video) return;
        if (callback !== undefined) video.cancelVideoFrameCallback(callback);
        video.pause();
        video.removeAttribute('src');
        video.load();
      }
    };
    this.pending = feed;
    const fail = () => {
      if (closed) return;
      feed.close();
      if (feed === this.pending) this.pending = null;
      if (feed === this.current) this.current = null;
      if (!this.pending && this.shuffling) {
        // Skip unavailable feeds without replacing a playing picture. Slow down
        // during a network outage instead of opening all cameras at once.
        this.error = road.label + ' is unavailable. Trying another camera…';
        this.schedule(++this.misses < 4 ? 1000 : 10000);
      } else if (!this.pending) {
        this.error = road.label + ' is unavailable. ' + (this.current ? 'Keeping the previous feed.' : 'Playing clips. Choose a location to retry.');
      }
      this.changed();
    };
    // HLS segments can be 12 s long. A stalled street feed should fail faster.
    let lastFrame = performance.now(), lastTime = -1;
    const check = () => {
      if (closed) return;
      const remaining = (video ? 25000 : 12000) - (performance.now() - lastFrame);
      if (remaining <= 0) fail();
      else timer = window.setTimeout(check, remaining);
    };
    const frame = () => {
      if (closed) return;
      if (video) {
        if (callbacks) callback = video.requestVideoFrameCallback(frame);
        if (video.readyState < 2 || !video.videoWidth || video.seeking || video.paused || video.currentTime === lastTime) return;
        lastTime = video.currentTime;
      }
      lastFrame = performance.now();
      if (feed.frames >= 0) feed.frames++;
      if (feed !== this.pending) return;
      this.current?.close();
      this.current = feed;
      this.pending = null;
      this.misses = 0;
      if (this.shuffling) this.schedule(SHUFFLE_MS);
      this.changed();
    };
    check();
    if ('mjpeg' in road) {
      streetFrames(road, feed.video as HTMLCanvasElement, abort.signal, frame, fail);
    } else if (video) {
      video.crossOrigin = 'anonymous';
      video.muted = true;
      video.playsInline = true;
      video.preload = 'auto';
      video.addEventListener('error', fail, {once: true});
      video.addEventListener('ended', fail, {once: true});
      if (callbacks) callback = video.requestVideoFrameCallback(frame);
      else video.addEventListener('timeupdate', frame);
      video.src = 'https://kamera.vegvesen.no/public/' + road.station + '/manifest.m3u8';
      void video.play().catch(fail);
    }
    this.changed();
  }
}
