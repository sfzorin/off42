// The build fills in the version and static resources. API calls, uploaded files and generated downloads bypass storage.
const cacheName = 'off42-editors-__CACHE_VERSION__';
const core = __CORE_FILES__;
const pages = new Set(__PAGE_URLS__);
self.addEventListener('install', event => {
  event.waitUntil(caches.open(cacheName).then(cache => cache.addAll(core)));
});
self.addEventListener('activate', event => {
  event.waitUntil((async () => {
    for (const key of await caches.keys()) {
      if (key.startsWith('off42-editors-') && key !== cacheName) await caches.delete(key);
    }
    await self.clients.claim();
  })());
});
self.addEventListener('fetch', event => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin || request.headers.has('range')) return;
  if (request.mode === 'navigate' && pages.has(url.pathname)) {
    event.respondWith((async () => {
      const cache = await caches.open(cacheName);
      try {
        const response = await fetch(request);
        if (response.ok && response.type === 'basic') await cache.put(url.pathname, response.clone());
        return response;
      } catch {
        return await cache.match(url.pathname) ?? await cache.match('/app/index.html');
      }
    })());
    return;
  }
  if (url.search || !(core.includes(url.pathname) || url.pathname.startsWith('/app/fonts/'))) return;
  event.respondWith((async () => {
    const cache = await caches.open(cacheName);
    const hit = await cache.match(request);
    if (hit) return hit;
    const response = await fetch(request);
    if (response.ok && response.type === 'basic') await cache.put(request, response.clone());
    return response;
  })());
});
