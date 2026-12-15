// 同じアドレスにあった旧版の Service Worker を外す。旧版を開いたことのあるブラウザは、
// これが無いと古い画面を出し続ける。旧版の原稿（IndexedDB）には触らない。
self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      for (const name of await caches.keys()) await caches.delete(name)
      await self.registration.unregister()
      for (const client of await self.clients.matchAll({ type: 'window' })) client.navigate(client.url)
    })(),
  )
})
