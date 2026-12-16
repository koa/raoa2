"use strict";

// Keeps the app itself (page, script, wasm, styles under /next/) so that the client starts without a connection.
// The data (albums, entries, previews) is kept by the app in IndexedDB and the Cache API, not here.

const CACHE = "raoa-next-v2";
// files of older builds (their names carry a hash) are dropped when the cache grows past this; one build has about
// 120 files (PatternFly fonts and images), only the albums are big and they are not kept here (cache "thumbnails")
const MAX_ENTRIES = 300;
const SHELL = "/next/";

// the oldest kept files go first (keys() lists them in the order they were stored)
function trim(cache) {
  return cache.keys().then((keys) => {
    const old = keys.filter((key) => new URL(key.url).pathname !== SHELL);
    return Promise.all(old.slice(0, Math.max(0, keys.length - MAX_ENTRIES)).map((key) => cache.delete(key)));
  });
}

self.addEventListener("install", (event) => {
  // an unreachable page must not stop the installation
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.add(SHELL))
      .catch(() => {})
      .then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((key) => key.startsWith("raoa-next-") && key !== CACHE).map((key) => caches.delete(key))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin || !url.pathname.startsWith("/next/")) {
    return;
  }
  if (request.mode === "navigate") {
    // every address of the client is answered with the same page: the network first, the kept page when offline
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (response.ok) {
            const copy = response.clone();
            caches.open(CACHE).then((cache) => cache.put(SHELL, copy));
          }
          return response;
        })
        .catch(() => caches.match(SHELL).then((cached) => cached || Response.error()))
    );
    return;
  }
  // scripts, styles, images: the kept copy at once, renewed in the background
  event.respondWith(
    caches.open(CACHE).then((cache) =>
      cache.match(request).then((cached) => {
        const update = fetch(request)
          .then((response) => {
            if (response.ok) {
              cache.put(request, response.clone()).then(() => trim(cache));
            }
            return response;
          })
          .catch(() => cached || Response.error());
        return cached || update;
      })
    )
  );
});
