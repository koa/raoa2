// Tests of cast.js with a fake Cast SDK: node --test assets/js/cast.test.mjs
import {test} from "node:test";
import assert from "node:assert/strict";
import {createRequire} from "node:module";

const {createRaoaCast} = createRequire(import.meta.url)("./cast.js");

class Plain {
  constructor(...args) {
    this.args = args;
  }
}

function fakeWindow({withSession = true, items = [], currentItemId = null} = {}) {
  const calls = [];
  const updateListeners = [];
  const media = {
    items,
    currentItemId,
    playerState: "PLAYING",
    addUpdateListener: (l) => updateListeners.push(l),
    queueInsertItems: (request, ok) => (calls.push(["insert", request]), ok()),
    queueNext: (ok) => (calls.push(["next"]), ok()),
    queuePrev: (ok) => (calls.push(["prev"]), ok()),
    queueJumpToItem: (id, ok) => (calls.push(["jump", id]), ok()),
    queueRemoveItems: (request, ok) => (calls.push(["remove", request]), ok()),
    pause: (request, ok) => (calls.push(["pause"]), ok()),
    play: (request, ok) => (calls.push(["play"]), ok()),
  };
  const session = {
    receiver: {friendlyName: "Wohnzimmer"},
    status: "connected",
    sessionUpdates: [],
    addUpdateListener(l) { this.sessionUpdates.push(l); },
    getMediaSession: () => media,
    queueLoad: (request, ok, err) => {
      calls.push(["load", request]);
      if (request.fail) err({description: "kaputt"}); else ok();
    },
  };
  const stateListeners = [];
  let options;
  const context = {
    setOptions: (o) => (options = o),
    addEventListener: (type, l) => stateListeners.push(l),
    requestSession: () => Promise.resolve(null),
    getCastState: () => "NOT_CONNECTED",
    getCurrentSession: () => (withSession ? {getSessionObj: () => session} : null),
    endCurrentSession: (stop) => calls.push(["end", stop]),
  };
  const media_ = {
    MediaInfo: class { constructor(url, type) { this.url = url; this.contentType = type; } },
    QueueItem: class { constructor(info) { this.media = info; } },
    QueueLoadRequest: class { constructor(items) { this.items = items; } },
    QueueInsertItemsRequest: class { constructor(items) { this.items = items; } },
    QueueRemoveItemsRequest: class { constructor(ids) { this.ids = ids; } },
    PauseRequest: Plain,
    PlayRequest: Plain,
    PhotoMediaMetadata: class {},
    GenericMediaMetadata: class {},
    StreamType: {BUFFERED: "BUFFERED"},
    RepeatMode: {ALL: "REPEAT_ALL"},
    DEFAULT_MEDIA_RECEIVER_APP_ID: "CC1AD845",
  };
  const win = {
    chrome: {cast: {media: media_, AutoJoinPolicy: {ORIGIN_SCOPED: "origin_scoped"}}},
    cast: {framework: {CastContext: {getInstance: () => context}, CastContextEventType: {SESSION_STATE_CHANGED: "state", CAST_STATE_CHANGED: "cast"}}},
  };
  return {win, calls, media, session, updateListeners, stateListeners, options: () => options};
}

const photo = (n, extra = {}) => ({url: `https://x/${n}.jpg`, contentType: "image/jpeg", album: "a", entry: String(n), name: `Foto ${n}`, video: false, ...extra});

test("without the SDK the cast is not available", async () => {
  const doc = {head: {appendChild: (script) => script.onerror()}, createElement: () => ({})};
  const cast = createRaoaCast({document: doc});
  assert.equal(await cast.init(), false);
  assert.deepEqual(cast.state(), {available: false, problem: "blocked", devices: "", connected: false, sessionStatus: "", lastError: "", idleReason: "", deviceName: "", playerState: "IDLE", currentItemId: null, items: []});
});

test("init sets the default receiver and joins the session of the same origin", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  assert.equal(await cast.init(), true);
  assert.equal(f.options().receiverApplicationId, "CC1AD845");
  assert.equal(f.options().autoJoinPolicy, "origin_scoped");
});

test("the state shows the device and the queue of a joined session", async () => {
  const f = fakeWindow({items: [{itemId: 1, customData: {album: "a", entry: "e1", name: "Eins"}}, {itemId: 2, customData: {album: "a", entry: "e2", name: "Zwei", video: true}}], currentItemId: 2});
  const cast = createRaoaCast(f.win);
  await cast.init();
  const s = cast.state();
  assert.equal(s.connected, true);
  assert.equal(s.deviceName, "Wohnzimmer");
  assert.equal(s.currentItemId, 2);
  assert.deepEqual(s.items.map((i) => [i.itemId, i.entry, i.video]), [[1, "e1", false], [2, "e2", true]]);
});

test("no session: not connected, commands fail with a clear message", async () => {
  const f = fakeWindow({withSession: false});
  const cast = createRaoaCast(f.win);
  await cast.init();
  assert.equal(cast.state().connected, false);
  await assert.rejects(cast.load([photo(1)], 8, false), /Kein Chromecast/);
  await assert.rejects(cast.next(), /keine Präsentation/);
});

test("load: photos get a duration, videos play to the end, the queue repeats", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.load([photo(1), photo(2, {video: true, contentType: "video/mp4"})], 8, false);
  const [, request] = f.calls.find((c) => c[0] === "load");
  assert.equal(request.repeatMode, "REPEAT_ALL");
  assert.equal(request.items[0].playbackDuration, 8);
  assert.equal(request.items[1].playbackDuration, undefined);
  assert.equal(request.items[0].autoplay, true);
  assert.deepEqual(request.items[0].customData, {album: "a", entry: "1", name: "Foto 1", video: false});
  assert.equal(request.items[0].media.metadata.title, "Foto 1");
  assert.equal(request.items[0].media.url, "https://x/1.jpg");
});

test("load with shuffle keeps all items", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  await cast.init();
  const items = Array.from({length: 20}, (_, i) => photo(i));
  await cast.load(items, 5, true);
  const [, request] = f.calls.find((c) => c[0] === "load");
  assert.deepEqual(request.items.map((i) => i.customData.entry).sort(), items.map((i) => i.entry).sort());
});

test("an error of the receiver becomes an Error with its text", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  await cast.init();
  // make load fail: the fake fails when the request has `fail`
  f.win.chrome.cast.media.QueueLoadRequest = class { constructor(items) { this.items = items; this.fail = true; } };
  await assert.rejects(cast.load([photo(1)], 5, false), /kaputt/);
});

test("add behind the current item inserts before the following one", async () => {
  const f = fakeWindow({items: [{itemId: 1}, {itemId: 2}, {itemId: 3}], currentItemId: 2});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.add([photo(9)], 5, true);
  const [, request] = f.calls.find((c) => c[0] === "insert");
  assert.equal(request.insertBefore, 3);
});

test("add behind the last item or at the end has no insertBefore", async () => {
  const f = fakeWindow({items: [{itemId: 1}, {itemId: 2}], currentItemId: 2});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.add([photo(9)], 5, true);
  await cast.add([photo(8)], 5, false);
  const inserts = f.calls.filter((c) => c[0] === "insert");
  assert.equal(inserts.length, 2);
  assert.equal(inserts[0][1].insertBefore, undefined);
  assert.equal(inserts[1][1].insertBefore, undefined);
});

test("add without a running queue starts one", async () => {
  const f = fakeWindow({items: []});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.add([photo(1)], 5, true);
  assert.ok(f.calls.some((c) => c[0] === "load"));
  assert.ok(!f.calls.some((c) => c[0] === "insert"));
});

test("steering commands reach the media session", async () => {
  const f = fakeWindow({items: [{itemId: 1}], currentItemId: 1});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.next();
  await cast.previous();
  await cast.pause();
  await cast.resume();
  await cast.jumpTo(7);
  await cast.remove([1, 2]);
  cast.disconnect(true);
  assert.deepEqual(f.calls.map((c) => c[0]), ["next", "prev", "pause", "play", "jump", "remove", "end"]);
  assert.equal(f.calls[4][1], 7);
  assert.deepEqual(f.calls[5][1].ids, [1, 2]);
  assert.equal(f.calls[6][1], true);
});

test("subscribers are told about changes of the media session until they unsubscribe", async () => {
  const f = fakeWindow({items: [{itemId: 1}], currentItemId: 1});
  const cast = createRaoaCast(f.win);
  const seen = [];
  const stop = cast.subscribe((s) => seen.push(s.currentItemId));
  await cast.init();
  const before = seen.length;
  f.media.currentItemId = 5;
  f.updateListeners.forEach((l) => l());
  assert.equal(seen[seen.length - 1], 5);
  stop();
  f.updateListeners.forEach((l) => l());
  assert.equal(seen.length, before + 1);
});

test("a long list goes in several requests, in order", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.load(Array.from({length: 100}, (_, i) => photo(i)), 5, false);
  const [, loadRequest] = f.calls.find((c) => c[0] === "load");
  const inserts = f.calls.filter((c) => c[0] === "insert").map((c) => c[1]);
  assert.equal(loadRequest.items.length, 40);
  assert.deepEqual(inserts.map((r) => r.items.length), [40, 20]);
  const order = [...loadRequest.items, ...inserts.flatMap((r) => r.items)].map((i) => i.customData.entry);
  assert.deepEqual(order, Array.from({length: 100}, (_, i) => String(i)));
});

test("a long list added behind the shown item keeps its order before the same item", async () => {
  const f = fakeWindow({items: [{itemId: 1}, {itemId: 2}, {itemId: 3}], currentItemId: 1});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await cast.add(Array.from({length: 90}, (_, i) => photo(i)), 5, true);
  const inserts = f.calls.filter((c) => c[0] === "insert").map((c) => c[1]);
  assert.deepEqual(inserts.map((r) => [r.items.length, r.insertBefore]), [[40, 2], [40, 2], [10, 2]]);
});

test("a browser that never calls back gets a timeout", async () => {
  const doc = {head: {appendChild: () => {}}, createElement: () => ({})};
  const cast = createRaoaCast({document: doc});
  assert.equal(await cast.init(), false);
  assert.equal(cast.state().problem, "timeout");
});

test("the diagnostics name the SDK answer and the events", async () => {
  const f = fakeWindow();
  f.win.navigator = {userAgent: "UA-test", onLine: true};
  f.win.location = {href: "https://x/next/cast"};
  f.win.isSecureContext = true;
  const cast = createRaoaCast(f.win);
  await cast.init();
  const text = cast.diagnostics();
  assert.match(text, /user agent: UA-test/);
  assert.match(text, /secure context: true/);
  assert.match(text, /init: ready/);
});

test("a session whose connection broke is not shown as connected", async () => {
  const f = fakeWindow();
  const cast = createRaoaCast(f.win);
  await cast.init();
  assert.equal(cast.state().connected, true);
  f.session.status = "disconnected";
  f.session.sessionUpdates.forEach((l) => l(false));
  assert.equal(cast.state().connected, false);
  assert.equal(cast.state().sessionStatus, "disconnected");
});

test("a refused command and the reason of the receiver to stop are part of the state", async () => {
  const f = fakeWindow({items: [{itemId: 1, customData: {}}], currentItemId: 1});
  f.media.queueNext = (ok, err) => err({code: "invalid_media_session_id", description: "weg"});
  const cast = createRaoaCast(f.win);
  await cast.init();
  await assert.rejects(cast.next(), /weg/);
  assert.equal(cast.state().lastError, "weg");
  assert.match(cast.diagnostics(), /command failed: "?invalid_media_session_id/);
  f.media.playerState = "IDLE";
  f.media.idleReason = "ERROR";
  f.updateListeners.forEach((l) => l(true));
  assert.equal(cast.state().idleReason, "ERROR");
  assert.match(cast.diagnostics(), /player IDLE\/ERROR/);
});
