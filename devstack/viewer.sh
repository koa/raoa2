#!/bin/bash
# usage: viewer.sh start|stop|log   (profile local, port $VIEWER_PORT, serves /next/ from the installed client jar)
. "$(dirname "$0")/env.sh"
case "${1:-start}" in
  start)
    [ -d "$RAOA_REPOSITORY/.meta.git" ] || "$DEVSTACK/repo.sh"
    "$DEVSTACK/token.sh" >/dev/null   # keys must exist before the start
    cd "$REPO_ROOT" && RAOA_DIR=$RAOA_DIR RAOA_REPOSITORY=$RAOA_REPOSITORY SERVER_PORT=$VIEWER_PORT LC_ALL=C.utf8 \
      RAOA_VIEWER_CLIENT_PROPERTIES_GOOGLE_CLIENT_ID=local-test MAVEN_OPTS="-Djava.net.preferIPv4Stack=true -Dmaven.wagon.http.retryHandler.count=0" \
      start_bg viewer mvn -o -pl raoa-viewer spring-boot:run -Dskip.installnodenpm -Dskip.npm -Dexec.skip=true \
        -Dspring-boot.run.profiles=local -Dspring-boot.run.jvmArguments=-Djava.net.preferIPv4Stack=true
    wait_http "http://127.0.0.1:$VIEWER_PORT/config" 180 && echo "viewer ready on $VIEWER_PORT" ;;
  stop) stop_bg viewer ;;
  log) tail -n "${2:-40}" "$DEV_ROOT/logs/viewer.log" ;;
esac
