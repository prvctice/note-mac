// Each projection always has a picture. A dissolve replaces one source
// inside a projection while the other two keep moving independently.
const interval = 8.85, fade = 3.05;
const name = (id: number) => '0' + id;
/** How long to wait after this many refusals in a row, in ms. */
const pause = (refusals: number) => Math.min(30000, 500 * 2 ** (refusals - 1));

// The three clips every visit opens on. Reading them from disk is most of the wait for the first picture, so
// their bytes are kept (about 38 MB) when the scene is put away, and choosing Blue Hour again does not wait.
const openers = [4, 7, 2];
const kept = new Map<number, Blob>();

function waitFor(video: HTMLVideoElement, kind: 'loadeddata'|'seeked', signal: AbortSignal) {
  return new Promise<void>((resolve,reject)=>{
    const done = (event?: Event) => {
      clearTimeout(timer);
      video.removeEventListener(kind,done);
      video.removeEventListener('error',done);
      signal.removeEventListener('abort',done);
      if (event?.type === kind) resolve();
      else reject(Error('Blue Hour could not read a video frame.'));
    };
    const timer = setTimeout(done,12000);
    video.addEventListener(kind,done);
    video.addEventListener('error',done);
    signal.addEventListener('abort',done);
  });
}

class Shot {
  video = document.createElement('video');
  controller = new AbortController();
  url = '';
  loaded = false;
  /** When the clip failed to load, for the projection to try it again. */
  failedAt: number | null = null;
  private refusals = 0;
  private refusedAt = 0;
  private loading?: Promise<void>;
  constructor(readonly index: number, rate: number) {
    this.video.defaultPlaybackRate = rate;
  }
  load(){
    if(!this.loading){
      this.loading = this.open();
      // A queued shot can fail before the transition starts.
      this.loading.catch(()=>{ this.failedAt = performance.now(); });
    }
    return this.loading;
  }
  async open(){
    const {video,controller:{signal}} = this;
    if(signal.aborted)return;
    video.preload='auto'; video.playsInline=true; video.muted=true;
    // WebKit's media loader requests byte ranges. The desktop asset handler
    // returns whole files, so give the decoder a seekable blob for each deck.
    // Awaited even when kept: a visit abandoned at once must find its signal aborted below.
    let blob = await kept.get(this.index);
    if(!blob){
      const path = new URL('./assets/'+name(this.index)+'.mp4',import.meta.url);
      const response = await fetch(path,{signal});
      if(!response.ok)throw Error('Could not load Blue Hour clip '+name(this.index));
      blob = await response.blob();
      if(openers.includes(this.index))kept.set(this.index,blob);
    }
    if(signal.aborted)return;
    this.url = URL.createObjectURL(blob.slice(0,blob.size,'video/mp4'));
    const decoded = waitFor(video,'loadeddata',signal);
    video.src = this.url;
    await decoded;
    video.playbackRate = video.defaultPlaybackRate;
    this.loaded = true;
  }
  play(){
    const v=this.video;
    if(!this.loaded || !v.paused || v.ended)return;
    if(this.refusals && performance.now()-this.refusedAt<pause(this.refusals))return;
    v.play().then(()=>{this.refusals=0;},e=>{
      if(e.name==='AbortError')return;
      this.refusals++;
      this.refusedAt=performance.now();
    });
  }
  async seek(time: number){
    await this.load();
    const {video,controller:{signal}}=this;
    if(signal.aborted)return;
    video.pause();
    // Aim inside the requested 24 fps picture rather than at a sample boundary.
    const at=(Math.floor(time*24+1e-6)+.45)/24;
    if(Math.abs(video.currentTime-at)<.001)return;
    const sought=waitFor(video,'seeked',signal);
    video.currentTime=at;
    await sought;
  }
  dispose(){
    this.controller.abort();
    this.video.pause();this.video.removeAttribute('src');this.video.load();
    if(this.url)URL.revokeObjectURL(this.url);
  }
}


class Projection {
  current: Shot;
  next: Shot;
  slot = 0;
  turn = 0;
  overlap = false;
  mix = 0;
  private failures = 0;
  ready: Promise<void>;
  constructor(private ids:number[], private rate:number, private offset:number){
    this.current = new Shot(ids[0], rate);
    this.next = new Shot(ids[1], rate);
    this.ready = offset ? this.current.seek(offset) : this.current.load();
  }
  pause(){ this.current.video.pause(); this.next.video.pause(); }
  dispose(){ this.current.dispose(); this.next.dispose(); }

  private advance(){
    this.current.dispose();
    this.current = this.next;
    this.turn++;
    this.next = new Shot(this.ids[(this.turn+1)%this.ids.length], this.rate);
    this.next.load();
    this.slot = 1-this.slot;
    this.overlap = false;
    this.mix = 0;
  }
  private dissolve(local:number){
    const t = Math.min(1, Math.max(0,local/fade));
    this.mix = t*t*(3-2*t);
  }
  live(){
    this.current.play();
    if(this.next.loaded)this.failures = 0;
    if(this.next.failedAt !== null && performance.now()-this.next.failedAt >= pause(this.failures+1)){
      this.failures++;
      const id = this.next.index;
      this.next.dispose();
      this.next = new Shot(id,this.rate);
      this.next.load();
      this.overlap = false;
      this.mix = 0;
    }
    if(this.current.video.currentTime >= interval && this.next.loaded)this.overlap = true;
    if(this.overlap){
      this.next.play();
      this.dissolve(this.next.video.currentTime);
      if(this.mix >= 1)this.advance();
    }
  }
  async prepare(seconds:number){
    // A film owns fresh reels and visits frames in chronological order.
    const clock = this.offset + seconds * this.rate;
    if(clock >= (this.turn+1)*interval+fade)this.advance();
    const time = clock-this.turn*interval;
    this.overlap = time >= interval;
    this.dissolve(time-interval);
    await Promise.all([this.current.seek(time), this.overlap ? this.next.seek(time-interval) : null]);
  }
}

export class Reels {
  // White Sun, Last Light, Ferry Glass / Washback, Green Wall, Breakwater /
  // Red Wake, Night Sound. Stagger the seams so the whole image never cuts.
  layers = [new Projection([4,6,5],.74,0), new Projection([7,1,3],.709,3.4),
            new Projection([2,8],.773,5.6)];
  ready = Promise.all(this.layers.map(l=>l.ready)).then(()=>{
    // The first picture needs only the three current shots. Once they are decoded
    // and cued, preload the next shots in order of their first dissolve.
    for(let i=this.layers.length-1;i>=0;i--) this.layers[i].next.load();
  });
  source(){return this.layers.map(l=>name(l.current.index)).join('+');}
  times(){return this.layers.map(l=>l.current.video.currentTime);}
  pause(){for(const l of this.layers)l.pause();}
  dispose(){for(const l of this.layers)l.dispose();}
  live(){for(const l of this.layers)l.live();}
  async prepare(seconds:number){await Promise.all(this.layers.map(l=>l.prepare(seconds)));}
}
