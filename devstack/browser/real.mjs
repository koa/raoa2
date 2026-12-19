// Opens a page of the new client in the headless Chromium (chromium.sh) as the superuser of the local viewer.
//   import {open, sleep} from "./real.mjs";  const page = await open("/albums/<id>", {width: 390});
// page: send, evaluate, shot(file), text(), click(buttonLabel), exceptions, close(). Env: VIEWER_PORT (8090), BASE (default http://127.0.0.1:$VIEWER_PORT)
import {connect} from "./cdp.mjs";
import {execFileSync} from "node:child_process";
import fs from "node:fs";
import {fileURLToPath} from "node:url";
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const here = fileURLToPath(new URL(".", import.meta.url));
export async function open(path, {width = 1280, height = 900, base = process.env.BASE || `http://127.0.0.1:${process.env.VIEWER_PORT || 8090}`, token} = {}) {
  token ||= execFileSync(`${here}/../token.sh`, {encoding: "utf8"}).trim();
  const page = await connect(9333, "about:blank");
  const {send} = page;
  await send("Page.enable"); await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride", {width, height, deviceScaleFactor: 1, mobile: width < 600});
  await send("Page.addScriptToEvaluateOnNewDocument", {source: `window.google = {accounts: {id: {initialize() {}, renderButton() {}, prompt() {}, cancel() {}, disableAutoSelect() {}}, oauth2: {}}}; localStorage.setItem('jwt', JSON.stringify(${JSON.stringify(token)}));`});
  page.exceptions = [];
  const push = page.events.push.bind(page.events);
  page.events.push = (e) => { if (e.method === "Runtime.exceptionThrown") page.exceptions.push(JSON.stringify(e.params.exceptionDetails.exception?.description || e.params.exceptionDetails.text).slice(0, 300)); return push(e); };
  await send("Page.navigate", {url: `${base}/next${path}`});
  await sleep(3000);
  page.shot = async (name) => fs.writeFileSync(name, Buffer.from((await send("Page.captureScreenshot", {format: "png"})).data, "base64"));
  page.text = () => page.evaluate("document.body.innerText");
  page.click = (label) => page.evaluate(`(() => { const b = [...document.querySelectorAll('button')].find(b => b.innerText.trim() === ${JSON.stringify(label)}); if (!b) return 'missing: ' + ${JSON.stringify(label)}; b.click(); return 'ok'; })()`);
  return page;
}
