"use strict";

// Keeps the app itself (page, script, wasm, styles under /next/) so that the client starts without a connection.
// The data (albums, entries, previews) is kept by the app in IndexedDB and the Cache API, not here.

const CACHE = "raoa-next-v1";
const SHELL = "/next/";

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
              cache.put(request, response.clone());
            }
            return response;
          })
          .catch(() => cached || Response.error());
        return cached || update;
      })
    )
  );
});
