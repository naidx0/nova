// phone.py puts the build's list of public files and its version above this line.
const home = self.registration.scope
const prefix = "nova-page:" + home + "|"
const cache = prefix + version
const program = new Set(files.map(file => new URL(file, home).href))

self.addEventListener("message", event => {
    if (event.data !== "home" || !event.ports[0] || !event.source?.url?.startsWith(home)) return
    event.waitUntil((async () => {
        const cookie = await self.cookieStore?.get({name:"__Secure-nova-home", url:home + "sw.js/home"}).catch(() => null)
        event.ports[0].postMessage(cookie?.value)
    })())
})

self.addEventListener("install", event => {
    // A missing file keeps the previous version intact until a complete one arrives.
    event.waitUntil(caches.open(cache).then(store =>
        store.addAll([...program].map(url => new Request(url, {cache:"reload"})))))
})
self.addEventListener("activate", event => {
    event.waitUntil((async () => {
        for (const key of await caches.keys()) {
            if (key.startsWith(prefix) && key !== cache) await caches.delete(key)
        }
        await self.clients.claim()
    })())
})
self.addEventListener("fetch", event => {
    const request = event.request
    const url = request.url === home ? home + "index.html" : request.url
    if (request.method !== "GET" || !program.has(url) || request.headers.has("range")) return
    event.respondWith(caches.match(url, {cacheName:cache}).then(hit => hit || fetch(request)))
})
