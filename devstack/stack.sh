#!/bin/bash
# usage: stack.sh up|down|status   (up = ES + viewer; the coordinator only with `up all`)
. "$(dirname "$0")/env.sh"
case "${1:-status}" in
  up) "$DEVSTACK/es.sh" start && "$DEVSTACK/viewer.sh" start; [ "$2" = all ] && "$DEVSTACK/coordinator.sh" start ;;
  down) "$DEVSTACK/coordinator.sh" stop; "$DEVSTACK/viewer.sh" stop; "$DEVSTACK/es.sh" stop ;;
  status) for n in es esproxy viewer coordinator; do running $n && echo "$n: running (pid $(cat "$DEV_ROOT/pids/$n.pid"))" || echo "$n: not started by this setup"; done
          curl -s -m2 -o /dev/null -w "ES 9200: %{http_code}\n" 127.0.0.1:9200; curl -s -m2 -o /dev/null -w "viewer $VIEWER_PORT: %{http_code}\n" "127.0.0.1:$VIEWER_PORT/config" ;;
esac
