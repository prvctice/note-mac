/* A scene that could not load says so in one calm line, instead of leaving a dark frame. Scene loaders
   call failed() from their catch blocks; scene-shell.js shows the line where the how-to appears and holds
   it while that scene stays chosen. The keys and the Visual panel keep working throughout.
   A tab left open across a deploy is told apart: sw.js refuses the new release's files under this page's ?v=
   (409 + X-Note-Stale, and a note-stale message), and the live index names another release. That line offers
   Reload instead, since the scene is fine and only the page is old. */
import {releaseOf} from '../core/release.js';
/** What the notice uses of its page (the window, or a test's stand-in). */
export interface NoticePage {
  navigator?: Navigator;
  location?: Pick<Location, 'href' | 'reload'>;
  fetch?: typeof fetch;
  dispatchEvent?: (event: Event) => boolean;
  CustomEvent?: typeof CustomEvent;
}
export type FetchLike = (input: string, init?: RequestInit) => Promise<Pick<Response, 'text'>>;
/** online: navigator.onLine; reachable: a request outside the offline cache got through; stale: this page's release
    is no longer the one served. */
export interface NoticeState { online?: boolean; reachable?: boolean; stale?: boolean }
/** The note-scene-notice event's detail. */
export interface SceneNoticeDetail { scenes: string[]; text: string; stale: boolean; error: string }
export interface NoteSceneNoticeApi {
  OFFLINE: string; FAILED: string; STALE: string;
  message(state?: NoticeState | null): string;
  reachable(fetchFn: FetchLike | undefined, url: string): Promise<boolean>;
  served(fetchFn: FetchLike | undefined, url: string): Promise<string>;
  stale(fetchFn: FetchLike | undefined, url: string, release: string, signal?: boolean): Promise<boolean>;
  reload(): void;
  failed(scenes: string | string[], error?: {message?: string} | null): Promise<string>;
}

/** The notice for a page; `url` is this module's own URL, whose ?v= names the page's release. */
export function createSceneNotice(root: NoticePage, url: string = import.meta.url): NoteSceneNoticeApi {
  var OFFLINE = 'This scene needs a connection the first time.', FAILED = 'This scene could not load. Try another.',
    STALE = 'NOTE has been updated. Reload to open this scene.';
  // This page's release, from this module's own ?v= (src/core/release.ts; unbuilt copies have none).
  var RELEASE = releaseOf(url), reported = false, live = '';
  try { root.navigator!.serviceWorker.addEventListener('message', function (event) { if (event.data && event.data.type === 'note-stale') reported = true; }); } catch (_) {}
  // reachable: whether a network request outside the offline cache got through. stale: this page's release is no
  // longer the one served.
  function message(state?: NoticeState | null): string {
    state = state || {};
    return state.online === false || state.reachable === false ? OFFLINE : state.stale ? STALE : FAILED;
  }
  // The worker never answers no-store requests from its cache, so this asks the network itself.
  function reachable(fetchFn: FetchLike | undefined, url: string): Promise<boolean> {
    if (typeof fetchFn !== 'function') return Promise.resolve(true);
    return fetchFn(url, {method: 'HEAD', cache: 'no-store'}).then(function () { return true; }, function () { return false; });
  }
  // The release the server's index names now ('' when unknown).
  function served(fetchFn: FetchLike | undefined, url: string): Promise<string> {
    if (typeof fetchFn !== 'function') return Promise.resolve('');
    return fetchFn(url, {cache: 'no-store'}).then(function (res) { return res.text(); })
      .then(function (html) { return (/startup\.js\?v=([0-9a-f]{16})/.exec(html) || [])[1] || ''; }, function () { return ''; });
  }
  // Stale: the worker said so, or the live index names another release. Unbuilt copies are never stale.
  function stale(fetchFn: FetchLike | undefined, url: string, release: string, signal?: boolean): Promise<boolean> {
    if (!release) return Promise.resolve(false);
    return served(fetchFn, url).then(function (id) { live = id; return (signal === undefined ? reported : !!signal) || (!!id && id !== release); });
  }
  // Reload into the served release. A waiting worker of that release is asked to take over first (the activation
  // message startup.js sends; sw.js agrees only when this is the only page open), so the reload is controlled by it.
  function reload(): void {
    var nav = root.navigator || {} as Navigator, sw = nav.serviceWorker, done = false;
    function go() { if (!done) { done = true; root.location!.reload(); } }
    if (!sw || !live || typeof sw.getRegistration !== 'function') return go();
    sw.getRegistration().then(function (r) {
      if (!r || !r.waiting) return go();
      sw.addEventListener('controllerchange', go); setTimeout(go, 1500);
      r.waiting.postMessage({type: 'note-activate', release: live});
    }, go);
  }
  // scenes: the catalogue id (or ids) whose loader failed.
  function failed(scenes: string | string[], error?: {message?: string} | null): Promise<string> {
    var nav = root.navigator || {} as Navigator, ids = ([] as string[]).concat(scenes), fetchFn = root.fetch && root.fetch.bind(root), url = root.location ? root.location.href : '';
    var check = nav.onLine === false ? Promise.resolve(false) : reachable(fetchFn, url);
    return check.then(function (ok) {
      return (ok ? stale(fetchFn, url, RELEASE) : Promise.resolve(false)).then(function (old) {
        var text = message({online: nav.onLine, reachable: ok, stale: old});
        if (typeof root.dispatchEvent === 'function' && typeof root.CustomEvent === 'function')
          root.dispatchEvent(new root.CustomEvent!('note-scene-notice', {detail: {scenes: ids, text: text, stale: old, error: error && error.message || ''}}));
        return text;
      });
    });
  }
  return {OFFLINE: OFFLINE, FAILED: FAILED, STALE: STALE, message: message, reachable: reachable, served: served, stale: stale, reload: reload, failed: failed};
}

// The page's notice (globalThis is the window; in node, a page without one, which the notice tolerates).
export const NoteSceneNotice: NoteSceneNoticeApi = createSceneNotice(globalThis);
