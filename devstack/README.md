# devstack: the whole software on one machine (sandbox)

Scripts to run the real software locally and to test it in a headless browser. They hold what was found by trial
and error (ports, profile `local`, keys, the Elasticsearch proxy). State lives in `$DEV_ROOT` (default
`/sandbox/devstack`: pids, logs, keys, thumbnails, the repository copy); it is **not** in git and is lost with the container.

| Script | What it does |
|---|---|
| `stack.sh up [all]` / `down` / `status` | Elasticsearch + proxy + viewer (`all`: coordinator too) |
| `es.sh start|stop|status` | Elasticsearch 8.15.5 on 9201, `esproxy.mjs` on 9200 (adds `_shards` to open-PIT answers, the 8.18 client needs it) |
| `viewer.sh start|stop|log` | `raoa-viewer`, profile `local`, port `$VIEWER_PORT` (8090; an older stack may use 8080) |
| `coordinator.sh start|stop|log` | `raoa-job-coordinator` (poller, commits, local media processor), port `$COORD_PORT` (8092). **Two coordinators on one ES compete**: start one only |
| `repo.sh [source]` | `$DEV_ROOT/repo` from the sample albums in `/photos`: `git clone --bare --shared` (seconds, no space, the originals stay untouched); viewer.sh calls it when the directory is missing |
| `token.sh [sub]` | login token (24 h) of the superuser; makes the RSA key pair in `$RAOA_DIR` on first use |
| `gql.sh '<query>'` | GraphQL as superuser: `devstack/gql.sh '{ listAlbums { id name entryCount } }'` |
| `build.sh client|viewer|all` | Rust client (`trunk build --release`, then `mvn install` of the jar that the viewer reads `/next/` from) / compile the viewer. Restart the viewer afterwards |
| `browser/chromium.sh start|stop` | headless Chromium, debugging port 9333 |
| `browser/real.mjs` | `open(path)` = a page of the new client at the real viewer, signed in as superuser (token in localStorage `jwt`); `page.click(label)`, `page.shot(file)`, `page.evaluate` |
| `browser/test-download-real.mjs <album>` | example/test: the download dialog against the real viewer (zip and directory) |
| `browser/mock.sh`, `mock-server.mjs` | a mock viewer (graphql with 40 fake entries, fake originals, zip, failing files) for fast UI tests without backend; serves a client build from `$MOCK_DIST` (`trunk build --config Trunk.cast.toml`, which is untracked and points `dist` there) |

## First time in a fresh container

1. Elasticsearch: download `elasticsearch-8.15.5-linux-x86_64.tar.gz` from `artifacts.elastic.co` **with node** (the proxy lets only node through),
   unpack to `/sandbox/es3`, set in `config/elasticsearch.yml`: `discovery.type: single-node`, `xpack.security.enabled: false`, `xpack.ml.enabled: false`,
   `http.host: 127.0.0.1`, `http.port: 9201`, `path.data: /tmp/es-data`. ES from 8.16 does not start here (seccomp).
2. Build tools as in the root `CLAUDE.md` (section Build in der Sandbox): libs installed (`mvn -o -DskipTests install -pl raoa-libs,raoa-libs-elastic,…`), `wasm-bindgen-cli`, `npm run build` in the client's `node`.
3. `devstack/stack.sh up` (first start on an empty ES: viewer first, then `coordinator.sh start`, it indexes the albums; big albums take hours,
   the sample album "Bülach 2025" has 2198 files, only the part that the poller has read is in the index).
4. `devstack/browser/chromium.sh start`, then a test with `real.mjs`.

## Good to know

- The coordinator makes previews of **all** albums in the background: the sample albums fill about 66 GB of `$RAOA_DIR/thumbnails`, which filled the disk of the sandbox once (git then failed with "Out of diskspace"). Start it only when previews are needed (`coordinator.sh stop` afterwards) and delete `$RAOA_DIR/thumbnails` when done; they are made again.

- After a change of the Spring or dependency versions: `viewer.sh`/`coordinator.sh` run `mvn -o`, so the `spring-boot-maven-plugin` of the new version must be in `~/.m2` (fetch it once online with
  the truststore of CLAUDE.md, e.g. `mvn -pl raoa-viewer org.springframework.boot:spring-boot-maven-plugin:<version>:help`; Maven reaches Maven Central, curl and node do not), and `$DEV_ROOT/processor.cp`
  has to be made again (delete it, `coordinator.sh` rebuilds it online/offline), otherwise the local media processor runs with the old jars.
- `esproxy.mjs` also adds `unassigned_primary_shards` to `/_cluster/health` (ES 8.15 omits it, the 8.18 client requires it): without it the coordinator's `elasticsearch` health indicator, and so its readiness, is DOWN here.

- The superuser is `raoa.superuser` of `application.properties` (`sub` of the token); the ES user of it exists once the coordinator has created it.
- Without a coordinator run there are no previews: the grid shows file names instead of pictures. Originals, zip and `git clone` work anyway.
- Real checks done with it: zip of a 2.3 GB selection (valid, `unzip -t`), `git clone --branch master http://<user>:<temporary password>@127.0.0.1:8090/git/<album>`
  of the 11 GB album (3.5 min), directory download of 124 originals (2.3 GB, one video of 1.4 GB). A clone over http cannot use `-s`
  (only for local paths), a local `git clone -s <repo dir>` works but does not go through the viewer.
- The sandbox Chromium saves a download with a non-ascii `filename*` as "download" (it fails to decode any UTF-8 name here, also in the minimal case);
  a real browser does not. Do not change the server for it.
- Stop only what this setup started (`stack.sh down` uses the pid files); other java/node processes in the sandbox may belong to something else.
- `esproxy.mjs` rewrites the request headers `compatible-with=9` to `8`: the 9.x client of Spring Boot 4 asks for the api of version 9, which every ES 8 (also the 8.15.5 here, status 400) refuses; the cluster runs ES 9, which takes it.
