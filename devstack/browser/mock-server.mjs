// Mock of the viewer for the browser test of the Chromecast page: serves the built client and answers graphql.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const DIST = process.env.MOCK_DIST || "/sandbox/devstack/mock-dist";
const PORT = Number(process.env.MOCK_PORT || 8765);
const log = [];
const types = {".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".css": "text/css", ".json": "application/json", ".png": "image/png", ".ico": "image/x-icon", ".woff2": "font/woff2", ".svg": "image/svg+xml"};

function png(r, g, b) {
  const w = 160, h = 90;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 3 + 1)] = 0;
    for (let x = 0; x < w; x++) {
      const o = y * (w * 3 + 1) + 1 + x * 3;
      raw[o] = (r + x) % 256; raw[o + 1] = (g + y) % 256; raw[o + 2] = b;
    }
  }
  const crcTable = Array.from({length: 256}, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (buf) => { let c = 0xffffffff; for (const byte of buf) c = crcTable[(c ^ byte) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (type, data) => { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([len, td, c]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

const ENTRIES = Array.from({length: 40}, (_, i) => ({
  id: ("e" + String(i).padStart(2, "0") + "0".repeat(37)).slice(0, 40),
  name: i % 7 === 3 ? `Video ${i} mit einem sehr langen Dateinamen ohne Leerzeichen ${"x".repeat(30)}.mp4` : `IMG_${1000 + i}_Dressur_Prüfung_mit_langem_Namen.jpg`,
  video: i % 7 === 3,
}));

const counts = {};
function crc32(buf) { let c = 0xffffffff; for (const b of buf) { c ^= b; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; } return (c ^ 0xffffffff) >>> 0; }
function makeZip(files) {
  const parts = [], central = []; let offset = 0;
  for (const f of files) {
    const name = Buffer.from(f.name), crc = crc32(f.data);
    const h = Buffer.alloc(30); h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt16LE(0x800, 6); h.writeUInt32LE(crc, 14); h.writeUInt32LE(f.data.length, 18); h.writeUInt32LE(f.data.length, 22); h.writeUInt16LE(name.length, 26);
    const c = Buffer.alloc(46); c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x800, 8); c.writeUInt32LE(crc, 16); c.writeUInt32LE(f.data.length, 20); c.writeUInt32LE(f.data.length, 24); c.writeUInt16LE(name.length, 28); c.writeUInt32LE(offset, 42);
    parts.push(h, name, f.data); central.push(c, name); offset += 30 + name.length + f.data.length;
  }
  const cd = Buffer.concat(central); const e = Buffer.alloc(22); e.writeUInt32LE(0x06054b50, 0); e.writeUInt16LE(files.length, 8); e.writeUInt16LE(files.length, 10); e.writeUInt32LE(cd.length, 12); e.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, cd, e]);
}

function graphql(body) {
  const {operationName: op, variables: v, query} = body;
  log.push({op, v});
  const data = {};
  const q = query || "";
  if (/currentUser/.test(q)) data.currentUser = {id: "u1", canEdit: true, canManageUsers: true, superuser: true, info: {name: "Test", email: "t@example.org", picture: null}, permissions: [], groupMemberships: [], visibilityPermissions: [], pendingRequests: 0};
  if (/listPendingRequests/.test(q)) data.listPendingRequests = [];
  if (/downloadTicket/.test(q)) { data.albumById = {downloadTicket: {uri: `/rest/album-download/${v.albumId}`, exp: 9999999999, sig: "sig-test"}}; return {data}; }
  if (/createTemporaryPassword/.test(q)) { data.createTemporaryPassword = {password: "tmp-pass-123", validUntil: new Date(Date.now() + 3600e3).toISOString()}; return {data}; }
  if (/temporaryPasswords/.test(q)) { data.currentUser = {id: "u1", temporaryPasswords: []}; return {data}; }
  if (/albumById/.test(q) && /albumEntry\(/.test(q)) {
    const e = ENTRIES.find((x) => x.id === v.entryId) || ENTRIES[0];
    data.albumById = {id: v.albumId, albumEntry: {id: e.id, name: e.name, contentType: e.video ? "video/mp4" : "image/jpeg",
      signedThumbnailUri: `/rest/album/${v.albumId}/${e.id}/thumbnail?maxLength=${v.photoLength}&exp=9999999999&sig=x`,
      videoStreamUri: e.video ? `/rest/album/${v.albumId}/${e.id}/videothumbnail?maxLength=1600&exp=9999999999&sig=x` : null}};
  } else if (/albumById/.test(q)) {
    data.albumById = {id: v.albumId, name: "Testalbum", entryCount: ENTRIES.length, albumTime: "2026-12-01T10:00:00Z", version: "v1", labels: JSON.parse(process.env.MOCK_LABELS || "[]"), entries: ENTRIES.map((e, i) => ({id: e.id, name: e.name, entryUri: `/rest/album/${v.albumId}/${e.id}`, targetWidth: 1600, targetHeight: 900, created: "2026-12-01T10:00:00Z", contentType: e.video ? "video/mp4" : "image/jpeg", keywords: [], cameraModel: null, exposureTime: null, fNumber: null, focalLength35: null, isoSpeedRatings: null}))};
  }
  return {data};
}

http.createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  if (url.pathname === "/mocklog") { res.setHeader("content-type", "application/json"); res.end(JSON.stringify(log.splice(0))); return; }
  if (url.pathname === "/config") { res.setHeader("content-type", "application/json"); res.end(JSON.stringify({googleClientId: "local-test", loginProviders: []})); return; }
  if (url.pathname === "/graphql" && req.method === "POST") {
    let body = ""; req.on("data", (c) => body += c); req.on("end", () => { res.setHeader("content-type", "application/json"); res.end(JSON.stringify(graphql(JSON.parse(body)))); }); return;
  }
  const orig = url.pathname.match(/^\/rest\/album\/([^/]+)\/([^/]+)\/original$/);
  if (orig) {
    const idx = Number(orig[2].slice(1, 3));
    const hits = (counts[orig[2]] = (counts[orig[2]] || 0) + 1);
    log.push({op: "original", entry: orig[2], auth: req.headers.authorization ? "yes" : "no", hits});
    if (idx === 5 && hits <= 2) { res.statusCode = 500; res.end("boom"); return; }
    if (idx === 6) { res.statusCode = 403; res.end("no"); return; }
    const data = Buffer.alloc(1000 + idx * 37, idx + 1);
    res.setHeader("content-type", "application/octet-stream"); res.setHeader("content-length", data.length);
    res.end(data); return;
  }
  if (url.pathname.startsWith("/rest/album-download/") && req.method === "POST") {
    let body = ""; req.on("data", (c) => body += c); req.on("end", () => {
      const form = Object.fromEntries(new URLSearchParams(body));
      log.push({op: "zip", path: url.pathname, form, type: req.headers["content-type"], auth: req.headers.authorization ? "yes" : "no"});
      const ids = form.entries ? form.entries.split(",") : ENTRIES.map((e) => e.id);
      const zip = makeZip(ids.map((id) => ({name: ENTRIES.find((e) => e.id === id).name, data: Buffer.alloc(1000, 7)})));
      res.setHeader("content-type", "application/zip"); res.setHeader("content-disposition", 'attachment; filename="Testalbum.zip"'); res.end(zip);
    }); return;
  }
  if (url.pathname.startsWith("/rest/")) { res.setHeader("content-type", "image/png"); res.setHeader("access-control-allow-origin", "*"); res.end(png(url.pathname.length * 7 % 200, 80, 120)); return; }
  let file = url.pathname.startsWith("/next/") ? url.pathname.slice(6) : null;
  if (file === null) { res.statusCode = 404; res.end("not found"); return; }
  let target = path.join(DIST, file || "index.html");
  if (!fs.existsSync(target) || fs.statSync(target).isDirectory()) target = path.join(DIST, "index.html");
  res.setHeader("content-type", types[path.extname(target)] || "application/octet-stream");
  res.end(fs.readFileSync(target));
}).listen(PORT, "127.0.0.1", () => console.log("mock on", PORT));
