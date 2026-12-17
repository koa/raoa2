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
const SDK_URL = "https://www.gstatic.com/cv/js/sender/v1/cast_sender.js?loadCastFramework=1";

function createRaoaCast(win) {
  const listeners = new Set();
  let initPromise = null;
  let available = false;
  // why the SDK is not usable (shown on the page), empty while it is
  let problem = "";
  // what happened, with the time since the start; shown on the page so that a failure on a device can be read
  // without a console (`diagnostics()`)
  const started = Date.now();
  const events = [];
  const log = (text) => {
    events.push(((Date.now() - started) / 1000).toFixed(2) + " s  " + text);
    if (events.length > 80) {
      events.shift();
    }
  };
  const show = (value) => {
    try {
      return typeof value === "string" ? value : JSON.stringify(value);
    } catch (e) {
      return String(value);
    }
  };

  // the last command that the Chromecast refused (empty after a command that worked) and the last reason of the
  // receiver to stop playing (for example LOAD_FAILED when it cannot fetch a photo): shown on the page
  let lastError = "";
  let idleReason = "";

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
      // `connected`, `disconnected` or `stopped`: the SDK keeps the session object after the connection broke
      sessionStatus: "",
      lastError,
      idleReason,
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
    result.sessionStatus = String(session.status || "");
    // a session whose connection broke is not usable, even though the SDK still hands it out
    result.connected = !session.status || session.status === "connected";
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
  let lastPlayer = "";
  function watchMedia() {
    const media = mediaSession();
    if (media && media !== watchedMedia) {
      watchedMedia = media;
      log("media session " + show(media.mediaSessionId));
      media.addUpdateListener((alive) => {
        const player = (media.playerState || "") + "/" + (media.idleReason || "");
        if (player !== lastPlayer) {
          lastPlayer = player;
          log("player " + player + ", item " + show(media.currentItemId) + ", " + (media.items || []).length + " items" + (alive === false ? ", media session ended" : ""));
        }
        idleReason = media.playerState === "IDLE" && media.idleReason ? String(media.idleReason) : "";
        notify();
      });
    }
  }
  let watchedSession = null;
  function watchSession() {
    const session = sessionObj();
    if (session && session !== watchedSession) {
      watchedSession = session;
      log("session " + show(session.sessionId) + " status " + show(session.status));
      if (session.addUpdateListener) {
        session.addUpdateListener((alive) => {
          log("session update, alive " + show(alive) + ", status " + show(session.status));
          notify();
        });
      }
    }
  }

  function call(fn) {
    return new Promise((resolve, reject) => {
      fn(
        (value) => {
          lastError = "";
          resolve(value);
        },
        (error) => {
          const text = error && error.description ? error.description : String(error && error.code || error);
          lastError = text;
          log("command failed: " + show(error && error.code) + " " + text);
          notify();
          reject(new Error(text));
        }
      );
    });
  }

  function init() {
    if (initPromise) {
      return initPromise;
    }
    initPromise = new Promise((resolve) => {
      let timer = null;
      log("init: start, SDK " + SDK_URL);
      // errors of scripts the SDK loads itself (for example cast_sender.js of the browser) do not reach our script
      if (win.addEventListener) {
        win.addEventListener(
          "error",
          (event) => {
            const target = event.target;
            if (target && target.src) {
              log("script error: " + target.src);
            } else if (event.message) {
              log("error: " + event.message + (event.filename ? " (" + event.filename + ")" : ""));
            }
          },
          true
        );
      }
      const setup = (isAvailable, reason) => {
        clearTimeout(timer);
        log("callback __onGCastApiAvailable(" + show(isAvailable) + ", " + show(reason === undefined ? null : reason) + ")");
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
        ctx.addEventListener(win.cast.framework.CastContextEventType.SESSION_STATE_CHANGED, (event) => {
          log("session state " + show(event && event.sessionState) + (event && event.errorCode ? " error " + event.errorCode : ""));
          watchSession();
          watchMedia();
          notify();
        });
        // devices appear and disappear in the network
        ctx.addEventListener(win.cast.framework.CastContextEventType.CAST_STATE_CHANGED, (event) => {
          log("cast state " + show(event && event.castState));
          notify();
        });
        if (win.addEventListener) {
          win.addEventListener("online", () => log("browser online"));
          win.addEventListener("offline", () => log("browser offline"));
          win.document.addEventListener("visibilitychange", () => log("page " + win.document.visibilityState));
        }
        available = true;
        log("init: ready");
        watchSession();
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
          log("init failed: " + (e && e.stack ? e.stack : String(e)).slice(0, 400));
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
      probe();
      // browsers without Cast support may never call back
      timer = setTimeout(() => {
        problem = "timeout";
        log("init: no callback of the SDK after " + SDK_TIMEOUT_MS / 1000 + " s");
        resolve(false);
        notify();
      }, SDK_TIMEOUT_MS);
      const script = win.document.createElement("script");
      script.src = SDK_URL;
      script.async = true;
      script.onload = () => log("SDK script loaded");
      script.onerror = () => {
        clearTimeout(timer);
        log("SDK script could not be loaded");
        problem = "blocked";
        resolve(false);
        notify();
      };
      win.document.head.appendChild(script);
    });
    return initPromise;
  }

  /** A text with everything that helps to find out why the Cast does not work (for the page, to copy). */
  function diagnostics() {
    const nav = win.navigator || {};
    const lines = [];
    const add = (name, value) => lines.push(name + ": " + value);
    const safe = (fn) => {
      try {
        return show(fn());
      } catch (e) {
        return "(" + e.message + ")";
      }
    };
    add("time", new Date().toISOString());
    add("page", safe(() => win.location.href));
    add("secure context", safe(() => win.isSecureContext));
    add("user agent", safe(() => nav.userAgent));
    add("platform", safe(() => (nav.userAgentData ? nav.userAgentData.platform + " " + show(nav.userAgentData.brands) : nav.platform)));
    add("online", safe(() => nav.onLine));
    add("language", safe(() => nav.language));
    add("window.chrome", safe(() => typeof win.chrome));
    add("chrome.cast", safe(() => (win.chrome && win.chrome.cast ? "present, isAvailable=" + win.chrome.cast.isAvailable + ", keys=" + Object.keys(win.chrome.cast).length : "missing")));
    add("chrome.cast.media", safe(() => typeof (win.chrome && win.chrome.cast && win.chrome.cast.media)));
    add("cast.framework", safe(() => (win.cast && win.cast.framework ? "present, version " + win.cast.framework.VERSION : "missing")));
    add("cast state", safe(() => (available ? context().getCastState() : "(SDK not ready)")));
    add("session state", safe(() => (available ? context().getSessionState() : "(SDK not ready)")));
    add("our state", safe(() => ({available, problem})));
    add("scripts", safe(() => Array.from(win.document.scripts).map((el) => el.src).filter((src) => /gstatic|cast|extension/.test(src))));
    lines.push("", "events:");
    return lines.concat(events).join("\n");
  }

  /** Asks the SDK address without running it: tells a blocked network from a script that cannot start. */
  function probe() {
    if (!win.fetch) {
      return Promise.resolve();
    }
    const started = Date.now();
    return win
      .fetch(SDK_URL, {mode: "no-cors", cache: "no-store"})
      .then((response) => log("probe of the SDK address: answer " + response.type + " after " + (Date.now() - started) + " ms"))
      .catch((e) => log("probe of the SDK address failed: " + e.message));
  }

  /** Opens the device picker of the browser. A running session on the chosen device is joined. */
  function requestSession() {
    log("requestSession");
    return context().requestSession().then((error) => {
      log("requestSession answered " + show(error === undefined ? "ok" : error));
      if (error) {
        throw new Error(String(error));
      }
      watchSession();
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
    diagnostics,
    probe,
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
