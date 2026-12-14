/* NOTE offline play. scripts/build-release.mjs stamps RELEASE, PRECACHE (the app shell plus the opening scene, with
   integrity) and VERSIONED (integrity for every versioned script and stylesheet in the release).
   Releases are atomic per page: a page only receives the files of the release its HTML named.
   - One cache per release (note-shell-<id>), keyed with the ?v= query. A ?v=<id> request is answered from that
     release's cache whichever worker handles it, so a new release's page loaded under the old worker stays whole.
   - A network fetch of this release's own versioned file carries its integrity: a file already replaced by a later
     deploy is answered 409 with X-Note-Stale (and a note-stale message to the page), so the scene notice offers a
     reload rather than mixing two releases in one page.
   - A new worker never takes over open pages. It waits until every page of the old release has closed, or until a
     fresh page of its own release is the only page open and asks (startup.js posts note-activate). Old caches are
     deleted on activate, when no page can still need them. No clients.claim(): an uncontrolled page stays so until it
     navigates. RELEASE.md describes the whole update lifecycle.
   Unbuilt copies (startup.js registers them only with ?sw=1) precache nothing and always try the network first. */
const RELEASE='__NOTE_RELEASE__',PRECACHE=[/*__NOTE_PRECACHE__*/];
const VERSIONED={/*__NOTE_VERSIONED__*/};
const DEV=RELEASE.startsWith('__'),PREFIX='note-shell-',CACHE=PREFIX+(DEV?'dev':RELEASE);
const scope=new URL(self.registration.scope);
const key=url=>{const u=new URL(url,scope);u.hash='';return u.href;};
const keep=res=>res&&res.ok&&res.status===200&&res.type==='basic';

self.addEventListener('install',event=>event.waitUntil((async()=>{
 if(DEV)return self.skipWaiting(); // network first, so taking over open dev pages cannot mix anything
 // Integrity makes a half-uploaded deploy fail the install (and retry later) instead of caching mixed files.
 const cache=await caches.open(CACHE);
 await Promise.all(PRECACHE.map(async([path,integrity])=>{
  const res=await fetch(new Request(new URL(path,scope),{cache:'reload',credentials:'same-origin',integrity}));
  if(!keep(res))throw Error('Precache failed: '+path+' '+res.status);
  await cache.put(key(path),res);
 }));
 if(!await caches.has(CACHE))throw Error('Release cache removed during install'); // an older worker's activate raced us
})()));

self.addEventListener('activate',event=>event.waitUntil((async()=>{
 // Activation happens only once no page of an older release is open, so no page can still need its cache.
 for(const name of await caches.keys())if(name.startsWith(PREFIX)&&name!==CACHE)await caches.delete(name);
 if(DEV)await self.clients.claim();
})()));

// startup.js sends 'note-forget' when it removes this worker (?sw=0, or an unbuilt copy without ?sw=1): stop writing.
// A fresh page sends {type:'note-activate',release}: a waiting worker of that release takes over only when that page
// is the only one open, so no page of the old release is ever switched to new files.
let forgotten=false;
self.addEventListener('message',event=>{
 const data=event.data;
 if(data==='note-forget'){forgotten=true;event.waitUntil(caches.keys().then(names=>Promise.all(names.filter(n=>n.startsWith(PREFIX)).map(n=>caches.delete(n)))));return;}
 if(data?.type!=='note-activate'||data.release!==RELEASE||DEV)return;
 // A tab closed just before this page loaded can still be listed for a moment, so look again briefly before declining.
 event.waitUntil((async()=>{
  for(let tries=0;tries<4;tries++){
   if(tries)await new Promise(resolve=>setTimeout(resolve,400));
   const all=await self.clients.matchAll({type:'window',includeUncontrolled:true});
   if(!all.some(c=>c.id===event.source?.id))return;
   if(all.length===1)return self.skipWaiting();
  }
 })());
});
async function put(request,res){try{if(keep(res)&&!forgotten)await (await caches.open(CACHE)).put(key(request.url),res);}catch(_){/* quota: play on uncached */}}
const cached=request=>caches.open(CACHE).then(cache=>cache.match(key(request.url)));

// A content-versioned file: its own release's cache, else the network (with integrity when it is this release's).
async function versioned(event,request,v){
 const own=v===RELEASE,hit=(own||await caches.has(PREFIX+v))&&await (await caches.open(PREFIX+v)).match(key(request.url));
 if(hit)return hit;
 const integrity=own&&VERSIONED[new URL(request.url).pathname.slice(scope.pathname.length)];
 let res;
 try{res=await fetch(integrity?new Request(request.url,{credentials:'same-origin',integrity}):request);}
 catch(error){
  // Integrity or the network failed. If the server answers without integrity, a later deploy replaced this file: the
  // page is stale. Say so (409 + X-Note-Stale, and a note-stale message for scene-notice.js) without handing it the bytes.
  if(!integrity)throw error;
  const live=await fetch(new Request(request.url,{credentials:'same-origin',cache:'no-store'})).catch(()=>null);
  if(!live?.ok)throw error;
  event.waitUntil(Promise.resolve(event.clientId&&self.clients.get(event.clientId)).then(c=>c?.postMessage({type:'note-stale'})).catch(()=>{}));
  return new Response('',{status:409,statusText:'Stale release',headers:{'X-Note-Stale':'1'}});
 }
 if(own)event.waitUntil(put(request,res.clone()));
 return res;
}

self.addEventListener('fetch',event=>{
 const request=event.request,url=new URL(request.url);
 if(request.method!=='GET'||url.origin!==scope.origin||!url.pathname.startsWith(scope.pathname))return;
 if(request.headers.has('range')||/\.(?:mp4|webm|m4v|mov)$/i.test(url.pathname)||['video','audio','track'].includes(request.destination))return;
 const rest=url.pathname.slice(scope.pathname.length);
 if(/^(?:api|__checks)\//.test(rest)||request.cache==='no-store')return;
 if(request.mode==='navigate'){
  // Network first, never written back: the cached entry HTML always matches this release's cached files.
  event.respondWith((async()=>{
   try{const res=await fetch(request);if(DEV)event.waitUntil(put(request,res.clone()));return res;}
   catch(error){const page=await cached(request)||await caches.open(CACHE).then(c=>c.match(key('index.html')));if(page)return page;throw error;}
  })());
  return;
 }
 if(DEV){event.respondWith(fetch(request).then(res=>{event.waitUntil(put(request,res.clone()));return res;},()=>cached(request).then(hit=>hit||Response.error())));return;}
 const v=url.searchParams.get('v');
 if(v){event.respondWith(versioned(event,request,v));return;}
 // Everything else under the app (images, data, samples): stale while revalidate in this release's cache.
 event.respondWith(cached(request).then(hit=>{
  const update=fetch(request).then(res=>{event.waitUntil(put(request,res.clone()));return res;});
  if(hit){event.waitUntil(update.catch(()=>{}));return hit;}
  return update;
 }));
});
