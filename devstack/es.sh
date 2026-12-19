#!/bin/bash
# Elasticsearch 8.15.5 on 9201 plus the proxy on 9200 (adds `_shards` to the answer of open-PIT, which the 8.18 client needs).
# usage: es.sh start|stop|status
. "$(dirname "$0")/env.sh"
case "${1:-status}" in
  start)
    if curl -s -m2 127.0.0.1:9201 >/dev/null; then echo "ES answers on 9201 already"; else
      [ -x "$ES_HOME/bin/elasticsearch" ] || { echo "no ES in $ES_HOME, see devstack/README.md (install)"; exit 1; }
      start_bg es "$ES_HOME/bin/elasticsearch"; wait_http http://127.0.0.1:9201 120 || exit 1
    fi
    if curl -s -m2 127.0.0.1:9200 >/dev/null; then echo "proxy answers on 9200 already"; else start_bg esproxy node "$DEVSTACK/esproxy.mjs"; fi
    wait_http http://127.0.0.1:9200 20 && echo "ES ready" ;;
  stop) stop_bg esproxy; stop_bg es ;;
  status) curl -s -m2 127.0.0.1:9200/_cat/indices?h=index,docs.count || echo "ES down" ;;
esac
