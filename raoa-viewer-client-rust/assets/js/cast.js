"use strict";

// Controls a Chromecast with the Default Media Receiver of Google Cast: the photos and videos of the presentation
// are a queue on the Chromecast itself, which keeps running without this page. Another browser can join the running
// session, add photos and steer it. The Rust client (src/cast) uses `window.raoaCast`.
//
// The Cast sender SDK is only loaded when `init()` is called (the cast page), and only works in Chrome and Edge.
// The factory takes the window, so the tests can pass a fake SDK (cast.test.mjs).

// A message to the Chromecast may have 64 KB; an item with its signed link is about 0.7 KB. A long list therefore goes
// in several requests.
const BATCH = 40;
const SDK_TIMEOUT_MS = 8000;
const SDK_URL = "https://www.gstatic.com/cast/sdk/libs/sender/1.0/cast_framework.js?loadCastFramework=1";

function createRaoaCast(win) {
  const listeners = new Set();
  let initPromise = null;
  let available = false;
  // why the SDK is not usable (shown on the page), empty while it is
  let problem = "";

  const chromeCast = () => win.chrome && win.chrome.cast;
  const context = () => win.cast.framework.CastContext.getInstance();
  const sessionObj = () => {
    const session = available ? context().getCurrentSession() : null;
    return session ? session.getSessionObj() : null;
  };
  // the media session of the running receiver: also one that this page did not start but joined
  const mediaSession = () => {
    const session = sessionObj();
    if (!session) {
      return null;
    }
    return session.getMediaSession ? session.getMediaSession() || (session.media && session.media[0]) || null : (session.media && session.media[0]) || null;
  };

  function itemOf(media) {
    const custom = media.customData || {};
    return {
      itemId: media.itemId,
      album: custom.album || "",
      entry: custom.entry || "",
      name: custom.name || "",
      video: Boolean(custom.video),
    };
  }

  /** The state for the page: plain data, no SDK objects. */
  function state() {
    const result = {
      available,
      problem,
      // NO_DEVICES_AVAILABLE, NOT_CONNECTED, CONNECTING or CONNECTED; empty without the SDK
      devices: available ? String(context().getCastState() || "") : "",
      connected: false,
      deviceName: "",
      playerState: "IDLE",
      currentItemId: null,
      items: [],
    };
    if (!available) {
      return result;
    }
    const session = sessionObj();
    if (!session) {
      return result;
    }
    result.connected = true;
    result.deviceName = (session.receiver && session.receiver.friendlyName) || "";
    const media = mediaSession();
    if (media) {
      result.playerState = media.playerState || "IDLE";
      result.currentItemId = media.currentItemId === undefined ? null : media.currentItemId;
      result.items = (media.items || []).map(itemOf);
    }
    return result;
  }

  function notify() {
    const current = state();
    listeners.forEach((listener) => {
      try {
        listener(current);
      } catch (e) {
        console.error("cast listener failed", e);
      }
    });
  }

  let watchedMedia = null;
  function watchMedia() {
    const media = mediaSession();
    if (media && media !== watchedMedia) {
      watchedMedia = media;
      media.addUpdateListener(() => notify());
    }
  }

  function call(fn) {
    return new Promise((resolve, reject) => {
      fn(resolve, (error) => reject(new Error(error && error.description ? error.description : String(error && error.code || error))));
    });
  }

  function init() {
    if (initPromise) {
      return initPromise;
    }
    initPromise = new Promise((resolve) => {
      let timer = null;
      const setup = (isAvailable, reason) => {
        clearTimeout(timer);
        if (!isAvailable || !win.cast || !win.cast.framework) {
          // the SDK says why in its second argument (for example an insecure page or a missing cast component)
          const detail = reason ? (reason.description || reason.code || JSON.stringify(reason)) : "";
          problem = (win.isSecureContext === false ? "insecure" : "unsupported") + (detail ? ": " + detail : "");
          resolve(false);
          notify();
          return;
        }
        const ctx = context();
        ctx.setOptions({
          receiverApplicationId: chromeCast().media.DEFAULT_MEDIA_RECEIVER_APP_ID,
          // an open page joins the session of this browser again after a reload
          autoJoinPolicy: chromeCast().AutoJoinPolicy.ORIGIN_SCOPED,
        });
        ctx.addEventListener(win.cast.framework.CastContextEventType.SESSION_STATE_CHANGED, () => {
          watchMedia();
          notify();
        });
        // devices appear and disappear in the network
        ctx.addEventListener(win.cast.framework.CastContextEventType.CAST_STATE_CHANGED, () => notify());
        available = true;
        watchMedia();
        resolve(true);
        notify();
      };
      // an exception inside the callback of the SDK would leave the page waiting for ever
      const start = (isAvailable, reason) => {
        try {
          setup(isAvailable, reason);
        } catch (e) {
          clearTimeout(timer);
          console.error("cast init failed", e);
          problem = "error: " + (e && e.message ? e.message : String(e));
          resolve(false);
          notify();
        }
      };
      if (win.cast && win.cast.framework) {
        start(true);
        return;
      }
      win.__onGCastApiAvailable = start;
      // browsers without Cast support may never call back
      timer = setTimeout(() => {
        problem = "timeout";
        resolve(false);
        notify();
      }, SDK_TIMEOUT_MS);
      const script = win.document.createElement("script");
      script.src = SDK_URL;
      script.async = true;
      script.onerror = () => {
        clearTimeout(timer);
        problem = "blocked";
        resolve(false);
        notify();
      };
      win.document.head.appendChild(script);
    });
    return initPromise;
  }

  /** Opens the device picker of the browser. A running session on the chosen device is joined. */
  function requestSession() {
    return context().requestSession().then((error) => {
      if (error) {
        throw new Error(String(error));
      }
      watchMedia();
      notify();
    });
  }

  /**
   * @param {{url: string, contentType: string, album: string, entry: string, name: string, video: boolean}} item
   * @param {number} seconds how long a photo stays
   */
  function queueItem(item, seconds) {
    const c = chromeCast().media;
    const info = new c.MediaInfo(item.url, item.contentType);
    info.streamType = c.StreamType.BUFFERED;
    info.metadata = item.video ? new c.GenericMediaMetadata() : new c.PhotoMediaMetadata();
    info.metadata.title = item.name;
    const queueItem = new c.QueueItem(info);
    queueItem.autoplay = true;
    queueItem.preloadTime = 5;
    if (!item.video) {
      queueItem.playbackDuration = seconds;
    }
    queueItem.customData = {album: item.album, entry: item.entry, name: item.name, video: item.video};
    return queueItem;
  }

  const shuffled = (list) => {
    const copy = list.slice();
    for (let i = copy.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [copy[i], copy[j]] = [copy[j], copy[i]];
    }
    return copy;
  };

  /** Replaces the queue on the Chromecast and starts with the first item. Repeats the queue endlessly. */
  async function load(items, seconds, shuffle) {
    const session = sessionObj();
    if (!session) {
      throw new Error("Kein Chromecast verbunden");
    }
    const queue = (shuffle ? shuffled(items) : items).map((item) => queueItem(item, seconds));
    const request = new (chromeCast().media.QueueLoadRequest)(queue.slice(0, BATCH));
    request.repeatMode = chromeCast().media.RepeatMode.ALL;
    request.startIndex = 0;
    await call((ok, err) => session.queueLoad(request, ok, err));
    watchMedia();
    notify();
    if (queue.length > BATCH) {
      // the rest behind the first part; the show runs already
      await insertAll(queue.slice(BATCH), undefined);
    }
  }

  /**
   * Adds items to the running queue: `next` puts them behind the item that is shown now, otherwise at the end.
   * Without a running queue the items start a new one.
   */
  async function add(items, seconds, next) {
    const media = mediaSession();
    if (!media || !media.items || media.items.length === 0) {
      return load(items, seconds, false);
    }
    let insertBefore;
    if (next) {
      const ids = media.items.map((i) => i.itemId);
      const position = ids.indexOf(media.currentItemId);
      // insertBefore: the id of the item that follows; empty at the end
      if (position >= 0 && position + 1 < ids.length) {
        insertBefore = ids[position + 1];
      }
    }
    await insertAll(items.map((item) => queueItem(item, seconds)), insertBefore);
  }

  /** Inserts queue items in parts of `BATCH`, in their order (every part goes before the same following item). */
  async function insertAll(queue, insertBefore) {
    const media = mediaSession();
    for (let i = 0; i < queue.length; i += BATCH) {
      const request = new (chromeCast().media.QueueInsertItemsRequest)(queue.slice(i, i + BATCH));
      if (insertBefore !== undefined) {
        request.insertBefore = insertBefore;
      }
      await call((ok, err) => media.queueInsertItems(request, ok, err));
    }
    notify();
  }

  const withMedia = (action) => {
    const media = mediaSession();
    if (!media) {
      return Promise.reject(new Error("Es läuft keine Präsentation"));
    }
    return call((ok, err) => action(media, ok, err)).then(() => notify());
  };

  const c = () => chromeCast().media;

  return {
    init,
    requestSession,
    state,
    load,
    add,
    next: () => withMedia((m, ok, err) => m.queueNext(ok, err)),
    previous: () => withMedia((m, ok, err) => m.queuePrev(ok, err)),
    pause: () => withMedia((m, ok, err) => m.pause(new (c().PauseRequest)(), ok, err)),
    resume: () => withMedia((m, ok, err) => m.play(new (c().PlayRequest)(), ok, err)),
    jumpTo: (itemId) => withMedia((m, ok, err) => m.queueJumpToItem(itemId, ok, err)),
    remove: (itemIds) => withMedia((m, ok, err) => m.queueRemoveItems(new (c().QueueRemoveItemsRequest)(itemIds), ok, err)),
    /** Ends the connection of this page; `stopCasting` also ends the presentation on the Chromecast. */
    disconnect: (stopCasting) => {
      context().endCurrentSession(Boolean(stopCasting));
      notify();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

if (typeof window !== "undefined") {
  window.raoaCast = createRaoaCast(window);
}
if (typeof module !== "undefined") {
  module.exports = {createRaoaCast};
}
