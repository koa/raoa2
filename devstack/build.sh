#!/bin/bash
# usage: build.sh client|viewer|all
#  client: Rust client (trunk release) into raoa-viewer-client-rust/target/classes/resources/next and into the jar in ~/.m2 (the viewer reads /next/ from it at its start)
#  viewer: compiles raoa-viewer (needs the libs installed: mvn -o -DskipTests install -pl raoa-libs,raoa-libs-elastic)
. "$(dirname "$0")/env.sh"
MVN="mvn -o -q -DskipTests -Dskip.installnodenpm -Dskip.npm -Dexec.skip=true"
export TERM=vt52 CARGO_NET_GIT_FETCH_WITH_CLI=true
set -e
what=${1:-all}
if [ "$what" = client ] || [ "$what" = all ]; then
  (cd "$REPO_ROOT/raoa-viewer-client-rust" && CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/sandbox/cast-target-rel} trunk build --release 2>&1 | tail -2)
  (cd "$REPO_ROOT" && $MVN -pl raoa-viewer-client-rust install)
fi
if [ "$what" = viewer ] || [ "$what" = all ]; then (cd "$REPO_ROOT" && $MVN -pl raoa-viewer compile); fi
echo "build $what done (restart the viewer: devstack/viewer.sh stop; devstack/viewer.sh start)"
