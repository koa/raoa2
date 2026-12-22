// forwards 9200 to ES on 9201, lets the client of version 9 talk to ES 8.15 (header compatible-with) and adds fields that ES 8.15 omits but the 8.18 client requires: _shards in the answer of open
// point in time, unassigned_primary_shards in the cluster health (health indicator of the coordinator)
import http from 'node:http';
// like ES 8 (also the 8.19 of the cluster) it refuses the api version 9 (compatible-with=9) with status 400: the application has to ask for 8 (RaoaElasticConfiguration)
const isNine = (v) => typeof v === 'string' && /compatible-with=9/.test(v);
http.createServer((req, res) => {
  if (isNine(req.headers.accept) || isNine(req.headers['content-type'])) {
    res.writeHead(400, {'content-type': 'application/json'});
    res.end(req.method === 'HEAD' ? undefined : JSON.stringify({error: {type: 'media_type_header_exception', reason: 'Accept version must be either version 8 or 7, but found 9'}, status: 400}));
    return;
  }
  const headers = {...req.headers};
  for (const k of ['accept', 'content-type']) if (headers[k] === undefined) delete headers[k];
  const up = http.request({host: '127.0.0.1', port: 9201, method: req.method, path: req.url, headers}, r => {
    if (req.method === 'GET' && /^\/_cluster\/health/.test(req.url)) {
      const chunks = []; r.on('data', c => chunks.push(c)); r.on('end', () => {
        let body = Buffer.concat(chunks);
        try { const j = JSON.parse(body.toString()); if (j.unassigned_primary_shards === undefined) { j.unassigned_primary_shards = 0; body = Buffer.from(JSON.stringify(j)); } } catch {}
        const h = {...r.headers, 'content-length': body.length}; delete h['transfer-encoding'];
        res.writeHead(r.statusCode, h); res.end(body);
      });
    } else if (req.method === 'POST' && /\/_pit/.test(req.url)) {
      const chunks = []; r.on('data', c => chunks.push(c)); r.on('end', () => {
        let body = Buffer.concat(chunks);
        try { const j = JSON.parse(body.toString()); if (j.id && !j._shards) { j._shards = {total: 1, successful: 1, skipped: 0, failed: 0}; body = Buffer.from(JSON.stringify(j)); } } catch {}
        const h = {...r.headers, 'content-length': body.length}; delete h['transfer-encoding'];
        res.writeHead(r.statusCode, h); res.end(body);
      });
    } else { res.writeHead(r.statusCode, r.headers); r.pipe(res); }
  });
  up.on('error', e => { res.statusCode = 502; res.end(String(e)); });
  req.pipe(up);
}).listen(9200, '127.0.0.1');
