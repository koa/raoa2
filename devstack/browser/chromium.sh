#!/bin/bash
# headless Chromium with the debugging port 9333 (profile in $DEV_ROOT); usage: chromium.sh start|stop
. "$(dirname "$0")/../env.sh"
case "${1:-start}" in
  start) mkdir -p "$DEV_ROOT/chromium-home"; HOME=$DEV_ROOT/chromium-home start_bg chromium /usr/local/bin/chromium --headless=new --no-sandbox --no-zygote --disable-gpu \
           --disable-dev-shm-usage --window-size=1280,900 --remote-debugging-port=9333 --user-data-dir="$DEV_ROOT/chromium-profile" about:blank
         wait_http http://127.0.0.1:9333/json/version 20 ;;
  stop) stop_bg chromium ;;
esac
