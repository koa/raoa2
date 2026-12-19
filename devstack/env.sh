# Common settings of the local stack. `source` it; every value can be set from outside.
export DEVSTACK="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export REPO_ROOT="$(dirname "$DEVSTACK")"
export DEV_ROOT="${DEV_ROOT:-/sandbox/devstack}"          # state: pids, logs, keys, thumbnails (not in git, lost with the container)
export ES_HOME="${ES_HOME:-/sandbox/es3}"                 # Elasticsearch 8.15.5, see README (install)
export RAOA_REPOSITORY="${RAOA_REPOSITORY:-$DEV_ROOT/repo}"  # shared clones of /photos (repo.sh), the originals stay untouched
export RAOA_DIR="${RAOA_DIR:-$DEV_ROOT/dir}"              # keys, thumbnails, import
export VIEWER_PORT="${VIEWER_PORT:-8090}"
export COORD_PORT="${COORD_PORT:-8092}"
export SUPERUSER_SUB="${SUPERUSER_SUB:-$(sed -n 's/^raoa.superuser=//p' "$REPO_ROOT/raoa-viewer/src/main/resources/application.properties")}"
export PATH="/sandbox/.cargo/bin:/usr/local/cargo/bin:$PATH"
mkdir -p "$DEV_ROOT/pids" "$DEV_ROOT/logs" "$RAOA_DIR"

# running <name>: true when the pid file names a live process
running() { [ -f "$DEV_ROOT/pids/$1.pid" ] && kill -0 "$(cat "$DEV_ROOT/pids/$1.pid")" 2>/dev/null; }
# start_bg <name> <cmd...>: detached, log in $DEV_ROOT/logs/<name>.log
start_bg() { local n=$1; shift; if running "$n"; then echo "$n already runs (pid $(cat "$DEV_ROOT/pids/$n.pid"))"; return 0; fi
  nohup setsid "$@" > "$DEV_ROOT/logs/$n.log" 2>&1 & echo $! > "$DEV_ROOT/pids/$n.pid"; echo "$n started (pid $!)"; }
# stop_bg <name>: only what this setup started (pid file), the whole process group
stop_bg() { local n=$1; if running "$n"; then local p; p=$(cat "$DEV_ROOT/pids/$n.pid"); kill -- "-$p" 2>/dev/null || kill "$p"; echo "$n stopped"; else echo "$n not running"; fi; rm -f "$DEV_ROOT/pids/$n.pid"; }
# wait_http <url> <seconds>
wait_http() { for _ in $(seq "$2"); do curl -s -m2 -o /dev/null "$1" && return 0; sleep 1; done; echo "timeout waiting for $1" >&2; return 1; }
export -f running start_bg stop_bg wait_http 2>/dev/null || true
