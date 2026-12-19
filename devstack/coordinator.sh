#!/bin/bash
# usage: coordinator.sh start|stop|log   Indexes the albums (poller) and runs the media processor as a local process.
# Careful: two coordinators on one Elasticsearch compete; start it only when no other one runs.
. "$(dirname "$0")/env.sh"
case "${1:-start}" in
  start)
    CP="$DEV_ROOT/processor.cp"
    [ -s "$CP" ] || (cd "$REPO_ROOT" && mvn -o -q -pl raoa-media-processor dependency:build-classpath -Dmdep.outputFile="$CP")
    JSON=$(python3 -c 'import json,sys;print(json.dumps({"raoa":{"coordinator":{"local-processor-command":["java","-Djava.net.preferIPv4Stack=true","-Dspring.profiles.active=local","-cp",sys.argv[1]+"/raoa-media-processor/target/classes:"+open(sys.argv[2]).read().strip(),"ch.bergturbenthal.raoa.processor.media.RaoaMediaProcessor"]}}}))' "$REPO_ROOT" "$CP")
    cd "$REPO_ROOT" && RAOA_DIR=$RAOA_DIR RAOA_REPOSITORY=$RAOA_REPOSITORY SERVER_PORT=$COORD_PORT LC_ALL=C.utf8 SPRING_APPLICATION_JSON=$JSON \
      MAVEN_OPTS="-Djava.net.preferIPv4Stack=true -Dmaven.wagon.http.retryHandler.count=0" \
      start_bg coordinator mvn -o -pl raoa-job-coordinator spring-boot:run -Dskip.installnodenpm -Dskip.npm -Dexec.skip=true \
        -Dspring-boot.run.profiles=local -Dspring-boot.run.jvmArguments=-Djava.net.preferIPv4Stack=true ;;
  stop) stop_bg coordinator ;;
  log) tail -n "${2:-40}" "$DEV_ROOT/logs/coordinator.log" ;;
esac
