#!/bin/bash
# graphql against the local viewer as superuser: gql.sh '{ listAlbums { id name } }'
. "$(dirname "$0")/env.sh"
python3 -c 'import json,sys;print(json.dumps({"query":sys.argv[1]}))' "$1" | curl -s -H "Authorization: Bearer $("$DEVSTACK/token.sh")" -H 'content-type: application/json' -d @- "http://127.0.0.1:$VIEWER_PORT/graphql"
