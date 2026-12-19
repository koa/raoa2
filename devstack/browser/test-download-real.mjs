// Download of originals against the real viewer (devstack/stack.sh up): selection -> zip and directory (OPFS stands in for the picker), whole album dialog.
//   node test-download-real.mjs <album id>
import {open, sleep} from "./real.mjs";
import fs from "node:fs";
const album = process.argv[2];
const out = "/sandbox/devstack/dl-out"; fs.rmSync(out, {recursive: true, force: true}); fs.mkdirSync(out, {recursive: true});
const modal = (p) => p.evaluate("document.querySelector('.pf-v6-c-modal-box')?.innerText.replace(/\\n+/g,' | ')");
const page = await open(`/albums/${album}`);
await page.send("Browser.setDownloadBehavior", {behavior: "allow", downloadPath: out});
await page.evaluate(`window.showDirectoryPicker = async () => { const root = await navigator.storage.getDirectory(); try { await root.removeEntry('dl', {recursive: true}); } catch (e) {} return root.getDirectoryHandle('dl', {create: true}); }; 'ok'`);
console.log("select:", await page.click("Auswählen")); await sleep(800);
// the real album has no previews without the coordinator, so there is nothing to click: take "Alle"
await page.evaluate("[...document.querySelectorAll('button')].find(b => b.innerText.trim().startsWith('Alle ('))?.click()"); await sleep(500);
console.log(await page.evaluate("document.querySelector('.sticky-bottom strong')?.innerText"));
await page.click("Herunterladen"); await sleep(500);
console.log("zip:", await page.click("Als ZIP-Datei laden")); // the download is done when the file stops growing (the sandbox Chromium names it "download" for a name with an umlaut, a real browser does not)
let last = -1;
for (let i = 0; i < 300; i++) { await sleep(2000); const size = fs.readdirSync(out).map((f) => fs.statSync(`${out}/${f}`).size).reduce((a, b) => a + b, 0); if (size > 0 && size === last) break; last = size; }
console.log(await modal(page), "| files:", fs.readdirSync(out), fs.readdirSync(out).map((f) => fs.statSync(`${out}/${f}`).size));
await page.click("Schliessen"); await sleep(300);
await page.click("Herunterladen"); await sleep(500);
await page.click("In ein Verzeichnis speichern"); for (let i = 0; i < 300; i++) { await sleep(1000); if (/Alle Dateien sind gespeichert|Wähle dasselbe/.test(await modal(page))) break; }
console.log("dir:", await modal(page));
console.log(await page.evaluate(`(async () => { const d = await (await navigator.storage.getDirectory()).getDirectoryHandle('dl'); const r = []; for await (const [n, h] of d.entries()) r.push(n + ':' + (await h.getFile()).size); return r.join(' '); })()`));
await page.shot("/sandbox/devstack/dl-real.png");
await page.evaluate("navigator.storage.getDirectory().then((r) => r.removeEntry('dl', {recursive: true}))"); // OPFS would keep the files
console.log("exceptions", JSON.stringify(page.exceptions));
page.close();
