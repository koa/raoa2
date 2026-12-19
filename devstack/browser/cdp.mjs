// minimal Chrome DevTools Protocol helper
export async function connect(port, url) {
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`, {method: "PUT"})).json();
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0; const pending = new Map(); const events = [];
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } else events.push(d); };
  const send = (method, params = {}) => new Promise((resolve, reject) => { const i = ++id; pending.set(i, (d) => d.error ? reject(new Error(JSON.stringify(d.error))) : resolve(d.result)); ws.send(JSON.stringify({id: i, method, params})); });
  const evaluate = async (expression) => { const r = await send("Runtime.evaluate", {expression, awaitPromise: true, returnByValue: true}); if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails.exception?.description || r.exceptionDetails)); return r.result.value; };
  return {send, evaluate, events, close: () => ws.close(), targetId: target.id};
}
