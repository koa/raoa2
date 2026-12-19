#!/bin/bash
# The mock viewer (fast UI tests without backend, see README): usage: mock.sh start|stop   Serves a client build from $MOCK_DIST.
# Build: cd raoa-viewer-client-rust && trunk build --config Trunk.cast.toml (dist dir of that file; see README)
. "$(dirname "$0")/../env.sh"
export MOCK_DIST=${MOCK_DIST:-$DEV_ROOT/mock-dist}
case "${1:-start}" in
  start) start_bg mock node "$DEVSTACK/browser/mock-server.mjs"; wait_http http://127.0.0.1:8765/config 10 ;;
  stop) stop_bg mock ;;
esac
