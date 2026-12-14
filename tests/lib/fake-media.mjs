// Stand-ins for a scene's browser media in Node: a WebGL 2 context that accepts every call (a Proxy: constants are
// numbers, objects are fresh tokens, shaders compile and programs link with no uniforms), <video> elements the test
// moves (readyState, error, ended) and images that load or fail. For lifecycle tests of the footage scenes (Shimmer,
// Signal): what they do with their clips, never what they draw.
//   const media = installFakeMedia();  media.videos (every <video> made, in order), media.images;
//   media.record = (name, args) => ...  sees every WebGL call that is not a query (to count uploads, draws).
export function installFakeMedia() {
  const media = {videos: [], images: []};
  const constants = new Map();
  const glTarget = {};
  const gl = new Proxy(glTarget, {
    get(_, name) {
      if (typeof name !== 'string') return undefined;
      if (/^[A-Z0-9_]+$/.test(name)) { if (!constants.has(name)) constants.set(name, 0x9000 + constants.size); return constants.get(name); }
      if (name === 'getShaderParameter') return () => true;
      if (name === 'getProgramParameter') return (_p, what) => what === gl.ACTIVE_UNIFORMS ? 0 : true;
      if (name === 'isContextLost') return () => false;
      if (name === 'getExtension') return () => ({});
      if (name === 'clientWaitSync') return () => gl.ALREADY_SIGNALED;
      if (name === 'getError') return () => 0;
      if (name === 'getParameter') return () => 4096;
      if (name === 'canvas') return null;
      // Every other call returns a fresh token; media.record(name, args), when a test sets it, sees each one.
      return (...args) => { media.record?.(name, args); return {}; };
    }
  });
  media.gl = gl;
  const listeners = () => {
    const map = new Map();
    return {
      addEventListener(type, fn, options) { if (!map.has(type)) map.set(type, []); map.get(type).push({fn, once: !!options?.once}); },
      removeEventListener(type, fn) { const list = map.get(type); if (list) map.set(type, list.filter(l => l.fn !== fn)); },
      fire(type) { const list = map.get(type) || []; map.set(type, list.filter(l => !l.once)); for (const l of list) l.fn({type}); this['on' + type]?.({type}); },
    };
  };
  class FakeVideo {
    constructor() {
      Object.assign(this, listeners());
      this.readyState = 0; this.paused = true; this.ended = false; this.seeking = false; this.currentTime = 0; this.duration = NaN;
      this.videoWidth = 0; this.videoHeight = 0; this.error = null; this.src = ''; this.attributes = {};
      media.videos.push(this);
    }
    play() { this.paused = false; return Promise.resolve(); }
    pause() { this.paused = true; }
    load() {}
    removeAttribute(name) { if (name === 'src') this.src = ''; }
    /** The test: the video has its first frame (or metadata only: readyState 1). */
    arrive(readyState = 2) { this.readyState = readyState; this.videoWidth = 1920; this.videoHeight = 1080; this.duration = 20; this.fire('loadedmetadata'); if (readyState >= 2) this.fire('loadeddata'); }
    /** The test: the download or decode failed. */
    fail() { this.error = {code: 4}; this.fire('error'); }
  }
  class FakeImage {
    constructor() { Object.assign(this, listeners()); this.complete = false; this.naturalWidth = 0; this.naturalHeight = 0; this.src = ''; media.images.push(this); }
    decode() { return Promise.resolve(); }
    arrive() { this.complete = true; this.naturalWidth = 1920; this.naturalHeight = 1080; this.fire('load'); }
    fail() { this.complete = true; this.fire('error'); }
  }
  globalThis.Image = FakeImage;
  globalThis.devicePixelRatio = 1;
  globalThis.document = {createElement: tag => tag === 'video' ? new FakeVideo() : tag === 'img' ? new FakeImage() : media.canvas()};
  media.canvas = () => ({...listeners(), width: 0, height: 0, clientWidth: 640, clientHeight: 360, style: {}, dataset: {},
    getContext: () => gl, getBoundingClientRect: () => ({left: 0, top: 0, width: 640, height: 360})});
  return media;
}
