## Commits

- One focused commit per logical change; split unrelated work (e.g. a refactor and the feature
  built on it) into separate commits.
- Subject: short, lowercase, imperative, no trailing period (e.g. `fix viewer config loading`).
- Body: why the change was needed and anything non-obvious, wrapped at ~72 columns.
- Update this file in the same commit as the change it describes.
- Commits by Claude end with the `Co-Authored-By: Claude …` trailer, without a session link.
- Push to `master` only when asked: every push runs `mvn deploy` in GitHub Actions
  (`.github/workflows/maven.yml`) and publishes snapshot Maven artifacts to Nexus, the images
  (jib) to `ghcr.io/koa/<module>` and the Helm chart to `oci://ghcr.io/koa/charts/raoa`.
  Snapshots and releases share these registries and differ only by tag/version. An hourly
  cleanup (`cleanup.yaml`) deletes ghcr snapshots older than 23h, keeping releases (plain
  `X.Y.Z` tag) and the newest snapshot per package.
- The workflow caches `~/.m2`, `~/.npm` and the Rust parts (`~/.cargo/bin` with `trunk`, crates,
  `raoa-viewer-client-rust/target`; key = `Cargo.lock`). Without it `cargo install trunk` compiles trunk in every
  build (several minutes). Changing `Cargo.lock` keeps the older cache as a base (incremental build).
  The Maven cache is restored and saved in two steps (`cache/restore`, `cache/save` with `if: always()`), so the
  downloads survive a failed run. The release calls the plugin by its full name
  (`org.apache.maven.plugins:maven-release-plugin:3.3.1:prepare`, version also in the pom): with the short `release:`
  Maven asks every plugin group of the spring boot parent for its `maven-metadata.xml`, and Maven Central answers 429 to
  that on the runners (`No plugin found for prefix 'release'`); a failed release run is repeated with "Run workflow".
## Releases

- Releases are built only by GitHub Actions (manual `workflow_dispatch` of `maven.yml` on
  `master`, which runs `release:prepare release:perform`; optional inputs `releaseVersion` and
  `developmentVersion`). The local working tree plays no part; uncommitted local
  files don't matter for a release.
- The Helm chart is consumed by separate deployment charts (e.g. `raoa-prod`) as a dependency
  pinned to a released version (`repository: oci://ghcr.io/koa/charts`; releases up to 0.0.41
  exist only on Nexus).

## Runtime

- The Spring Boot modules load their config from Kubernetes ConfigMaps at startup
  (`spring.config.import=kubernetes:`), not from mounted files. Use
  `spring-cloud-starter-kubernetes-fabric8-config`: the `-client-config` variant (official Java
  client 19) failed the TLS handshake against the Talos API server (`protocol_version`).
- Photos have signed links too (`AlbumEntry.signedThumbnailUri(maxLength, validForSeconds)`, kind `thumbnail`; the video
  link `videoStreamUri` takes `validForSeconds` as well; at most 24 h, without it `raoa.viewer.media-url-validity`) for
  devices without a login, planned for a Chromecast (Default Media Receiver). Those two paths (`/thumbnail`,
  `/videothumbnail`) answer every origin with CORS headers (`ResourceServerConfig.corsConfigurationSource`, no credentials);
  all other paths stay closed to foreign origins.
- Download of the originals as a zip (`AlbumListController.downloadOriginals`, `POST /rest/album-download/{album}`, form fields `exp`, `sig` and
  `entries` = the photo ids separated by commas (one field: Tomcat limits the number of parameters); none = the whole album): the zip is streamed, not compressed (zip64 for more than 4 GB). A browser form cannot send an
  authorization header and a long list does not fit in a url, so the right to read the album is a **ticket** that `MediaUrlSigner` signed for the
  album (kind `download`, entry `*`, valid 10 minutes; the stream may run longer) and that the client asks for with its login (GraphQL
  `Album.downloadTicket { uri exp sig }`). The path is excluded from csrf in `ResourceServerConfig` (the ticket is the proof). A photo
  link, a ticket of another album, an expired or a tampered one is 403; the ticket opens nothing else. `MediaEndpointSecurityTest` covers it
  (checked by breaking the ticket check, the kind and the csrf exclusion on purpose: the test fails each time).
- Access to the media endpoints (`/rest/album/{album}/{entry}/thumbnail|videothumbnail|original`):
  `ResourceServerConfig` has **no** `authorizeHttpRequests` rule, so the filter chain refuses nothing that has no token: it only
  establishes a login (bearer token from the header or the cookie `access_token`, expired or expiry-less tokens are dropped, a
  token the decoder refuses gives 401; basic auth with a temporary password) and every controller has to ask
  `AuthorizationManager.currentUser(SecurityContextHolder.getContext())` itself (empty = 401, no right to the album = 403).
  That reads the thread-local context, which is why it works only in this servlet app (`starter-web` next to `webflux`).
  `/thumbnail` and `/videothumbnail` take a signature (`exp`, `sig`) instead of a login; a signature that is present but
  wrong, expired or for another album, entry, kind or size is 403 and is never replaced by a valid login; originals take no
  signature (the zip of the originals has its own ticket, see above). `MediaEndpointSecurityTest` runs all of this through the real filter chain with really signed tokens
  (MockMvc, only index and files mocked; no `spring-security-test` needed): a new endpoint that serves files belongs in it.
  Checked by breaking the code on purpose (no login check, no expiry check, falling back to the login): the test fails each time.
- Video previews are streamed through signed links (`MediaUrlSigner`, GraphQL `AlbumEntry.videoStreamUri`), because a
  video tag cannot send an authorization header. The link carries expiry and an HMAC, so any viewer instance can check
  it without shared state. All instances must use the same key: `raoa.viewer.media-url-secret`, otherwise it is derived
  from the google client secret (already shared by all instances). Without both, every instance signs with its own
  random key and links only work on the instance that issued them (a warning is logged).
- The coordinator runs its `@Scheduled` jobs on 4 threads (`spring.task.scheduling.pool.size`): `Poller.poll()` loops
  as long as albums are pending and would otherwise block `runCommits` (import commits) and `updateUsers`.
- Video previews exist from 800 pixels up (`FileAndScale.hasVideo()`); the 100 pixel size has only the still image, because
  the client plays videos in the single view only. The poller and the media processor use the same rule, otherwise an
  entry would never count as processed.
- `BareGitAccess` caches the master ref and tree for 20 s. Every update (`createUpdater`, `updateMetadata`) starts with `forgetCachedState()` and reads the metadata without the short cache (`freshMetaSupplier`), otherwise a commit of another pod within those seconds fails with `IllegalStateException: Lock Failure committing .raoa.json` (the expected old ref is stale; seen when setting the cover) or overwrites its change. `updateMetadata` also tries again 3 times on a lock failure. `readObject` is deferred wherever it is stored in a field: without `defer` it keeps the cache entries of the constructor. `BareAlbumListTest.updatesAnAlbumThatAnotherProcessCommittedToMeanwhile` covers it.
- Old album repositories (made by the sync scripts) have `HEAD` pointing to `refs/heads/nomaster`. `BareGitAccess` reads `refs/heads/master` and so must update exactly that ref (`MASTER_REF`), not `HEAD`: an update of `HEAD` writes to `nomaster` and the check of the old id against master fails with "Lock Failure" every time (seen when setting a cover). `BareAlbumListTest.updatesMasterAlsoWhenHeadPointsToAnotherBranch` covers it.
- The list of the albums (`BareAlbumList`, `RefreshingCache`) is read from the repository directory (every album: its
  metadata from the disk; tens of seconds for 545 albums on a hard disk). An old list is answered while a new one is
  read after 5 minutes (and after an import commit); only the first read, `createAlbum` and an unknown album id wait.
  The git servlet of the viewer waits at most 10 s for it (`HttpRepositoryResolver`), so a list that has to be read
  first fails the git request with a 500. Prometheus: `raoa_album_scan_seconds` (duration, count),
  `raoa_album_scan_albums`, `raoa_album_scan_age_seconds` (-1 = not read yet), `raoa_album_scan_failures_total`.
  Albums that another process created (the viewer, seen by the coordinator) are found within seconds: at most every 5 s
  a request compares the directory names with the last scan (cheap, no repository is opened) and reads only the new
  directories. A repository whose metadata cannot be read is skipped (warning) until the next full scan.
- An upload without a matching album reads the autoadd index again (at most every 15 s, `BareAlbumList.albumOf`) and
  `ImportController` answers it with an `UploadResult` without album (no empty 200); the import page lists such files.
- `docs/ereignisse-zwischen-pods.md` lists every event that one pod has to tell another and that is passed on only by
  polling or cache expiry today (new album, autoadd, new album version, commit jobs, users); keep it in step when such a
  cache or poll is added or changed, it is the requirement list for a later messaging solution.
- The git server of the viewer (`GitServlet`, `/git/*`) builds the pack for a clone without searching deltas (`PackConfig.setDeltaCompress(false)` through
  `raoa.viewer.git-delta-compression=false`, in `RaoaViewerApplication`): photos and videos are compressed already, and the search
  (JGit phases "Getting sizes" and "Compressing objects") read every object of the repository once more, minutes for a 70 GB
  album on the hard disk. Existing deltas are still reused. "Finding sources" (one header read per object) stays.
- The hourly repack job (`cronjob-repack.yaml`, script in `configmap-repack-script.yaml`) keeps every repository as one big pack with a bitmap
  index plus a few small packs. Only a pack with a bitmap makes a clone start at once (measured on a 74 GiB album: minutes in "Finding
  sources" before, immediately after `git repack -a -d -b`), because counting the objects then needs no walk. A full `repack -a -d -b` rewrites the whole
  repository (31 min for 8 small dev albums, hours for a big one), so it runs only when a repository has no bitmap yet or more than 5 packs; a repository that
  gets no bitmap (no commit) is not tried again until its packs change (git config `raoa.repackState`). New objects are only packed on their own
  (`git repack -d`, seconds, the big pack and its bitmap stay): the viewer and the coordinator commit all the time, and repacking everything for
  every loose object ran the job for hours every hour. Loose objects that stay after a repack are unreachable (measured on a production album: 9 loose,
  `prune-packable: 0`, `git prune --dry-run` lists them): repack never removes them, so the job runs `git prune --expire=<repack.pruneExpire>` (default `1.day.ago`: the objects of a push or
  commit exist before its ref is set, which takes hours at most; git itself uses 2 weeks) once a day per repository (git config `raoa.pruneTime`).
- Repack and transfer (`TransferLease` in raoa-libs, `GitTransferFilter` in the viewer, the script of the repack job): `git repack -d` deletes the old packs as soon as the new one is written, and a clone or fetch that reads them breaks off. Both sides announce themselves with a file in the directory of the repository: the viewer writes `raoa-transfer.<process id>.lease` for as long as a request of `/git/<album>/…` runs (touched every 15 s, 30 s after the last request it is removed; a process that is gone leaves a file that counts as dead after 3 minutes), the job writes `raoa-repack.lock` before it repacks or prunes a repository (touched every minute, dead after 3 minutes). A transfer writes its lease first and then looks for the lock, the job writes the lock first and then looks for leases (`find -mmin -3`): one of them sees the other. The viewer answers 503 with `Retry-After: 300` for a repository that is being repacked (a clone or fetch fails and has to be started again: the sync script does so at its next run), the job leaves a repository with a transfer for its next run (`transfer running, left for the next run`) and deletes leases older than an hour. Mind the volume: it is shared by the pods and the job, the clocks of the nodes should be in step by far less than 3 minutes. A lease that cannot be written (read only volume) is only logged; the transfer then runs without protection. `TransferLeaseTest` and `GitTransferFilterTest` cover it; the script was run by hand with real repositories (lease, stale lease, lock during the repack, lock removed afterwards).
- Paired instances (`Peer` in `raoa-libs-elastic`, index `peer_1`, `PeerService`; plan in `docs/known-issues.md`, "Synchronisation"): an instance that this one synchronizes with has one `Peer` document per pairing, **in Elasticsearch only**. It must not become a `User`: users are a copy of the `.meta` repository, `updateUserData` deletes every stored user that is not in it, and a user in `.meta` would be synchronized to the other instance. A pairing holds two accesses: the other instance logs in with basic auth, user name = `Peer.id`, password = a token (`Peer.inboundTokenHash` is its SHA-256; `ResourceServerConfig` asks the temporary passwords of the users first and then `PeerService.authenticate`), and the access into the other instance (`remoteId`, `outboundToken`, encrypted). The login gives a virtual `User` (`Peer.asUser`, never stored) with `readAll`: it reads every album including `.meta` (`DefaultAuthorizationManager`), it is neither editor nor superuser, so it cannot push and manages nothing. The e-mail `peer:<name>` is there because the download counters take it as a tag and refuse null. `User.readAll` is not written to the user files when false (`@JsonInclude(NON_DEFAULT)`).
- Pairing (`PairingService`, `PeerController`, `PeerGraphql`; GraphQL `peers`, `createPairingCode`, `acceptPairingCode`, `removePeer`, `setPeerPaused`, only for the managers of the users): instance A makes a code (`raoa-pair:` + base64url of `<address>\n<secret>`, the secret is stored only as SHA-256 in `pairing_invitation_1`, valid once for 15 minutes); the user hands it in on instance B (`acceptPairingCode`, with B's own address; both addresses are what the other side can reach, `scheme://host[:port]`, the client sends its `location.origin`). B posts `{secret, own address, own pairing id, own token}` to `POST /rest/pairing/redeem` of A (no login, the secret is the proof, csrf excluded, every refusal is 403, a missing `raoa.peer.secret` 501), A answers with its own id and token. Both save a `Peer`. Failures are values, not GraphQL errors (`PairingError`: `NOT_CONFIGURED`, `INVALID_CODE`, `REJECTED`, `UNREACHABLE`). `Peer.status` asks `GET /rest/peer/status` of the other instance with the stored token (only for a login of a pairing). The outgoing token is encrypted with AES-GCM (`PeerCipher`), key from `raoa.peer.secret` (helm `security.peerSecret`, viewer and coordinator the same; `PeerProperties`); lost or changed, the instances have to be paired again. The packages of the viewer that Spring scans are listed in `@ComponentScan` of `RaoaViewerApplication`: a new package needs its class there (the first start failed with "No qualifying bean PairingService"). Tested by hand on one instance paired with itself (code, accept, second use refused, status, pause, remove, the token in Elasticsearch is only hash and ciphertext); a real second instance is not tried yet.
- `ch.bergturbenthal.raoa.libs.properties.Properties` had three `@NonNull` fields, so Lombok made a constructor with parameters and Spring Boot bound through it: `raoa.time-zone`, `raoa.max-concurrent`, `raoa.async-thread-count` and `raoa.superuser` were **never read from the configuration**, the defaults applied (30 concurrent, the default zone of the JVM). It now has a no-args constructor next to the required-args one (`@NoArgsConstructor @RequiredArgsConstructor`), so Boot binds through the setters; `PropertiesTest` binds every field. **Effect on the cluster at the first deploy:** the chart's `timeZone` (Europe/Zurich) and `raoa.max-concurrent: "20"` now count. The pods have no `TZ`, so the JVM zone is probably UTC: camera times without a zone (`ElasticSearchDataViewService`, `BareAlbumList` album names) are then read as Zurich time, and photos that are processed after the deploy get a different `createTime` than the ones before (1 or 2 hours). To keep the old behaviour set `timeZone: UTC` in the deployment chart until the data is migrated.
- A media processor job must end: the coordinator sets `activeDeadlineSeconds` on the **pod** (`raoa.coordinator.job-deadline`, helm
  `processorJobDeadline`, default 3 h) and `backoffLimit` 2 on the job. The deadline of a pod counts from its start, that of a job from its
  creation, and a video job waits for the single `devic.es/video` while it is pending: with the job deadline the later ones would fail without
  having run. Kubernetes cannot end a pod whose node is gone, so the coordinator's minute poll (`KubernetesMediaProcessor.deleteIfStuck`) also
  reports a job as failed and deletes it when a pod that is neither finished nor failed started more than the deadline plus 15 min ago. It reads
  the pods through the `view` cluster role that the service account has (the role `job-coordinator` only has the jobs).
- Autoscaling of the viewer (`hpa` in `values.yaml`): target 150 % of the CPU request (250m, i.e. 375m per pod), a pod is added only after
  120 s of load (`hpa.scaleUpStabilizationSeconds`) and at most one per minute, scale down after 20 minutes. The former 20 % (50m)
  was crossed by a single download of an original and scaled from 1 to 5 pods, which does not help: a download stays on one pod.
  A deployment chart that sets its own `hpa.metrics` (raoa-prod) has to follow.
- Previews (thumbnail dir `<album uuid>/<size>/<ab>/<rest of the object id>.jpg|.mp4`) are named after the object id of the file in the
  git tree, so a replaced or deleted photo, a deleted album, the 100 pixel video previews of earlier versions and unfinished
  temp files (`*-tmp.jpg`, `*-tmp.mp4`, uuid names) stay behind. `ThumbnailCleanup` (coordinator, every `interval`, default 6 h)
  removes them: a media file in the tree of the album keeps its previews; files younger than `min-age` (24 h) stay; an album whose
  tree reads as empty is left alone; the directory of a vanished album goes only when it was missing in two runs in a row (the album
  list skips a repository that cannot be read for a moment). **Dry run is the default**
  (`raoa.coordinator.thumbnail-cleanup.dry-run`, helm `thumbnailCleanup.dryRun`): it logs and sets `raoa_thumbnail_cleanup_orphan_files/bytes`;
  switch it off when those numbers look right. Further metrics: `raoa_thumbnail_cleanup_seconds`, `_deleted_files_total`,
  `_deleted_bytes_total`, `_failures_total`, `_last_run`.
- Grafana dashboard: `templates/dashboard-raoa.yaml` (`monitoring.dashboard.enabled`, default off because raoa-prod has its own
  copy under the name `raoa`): downloads per user, autoscaling (needs kube-state-metrics), CPU, heap, album scan and preview cleanup.
  The legends are Helm-escaped (`{{`{{user}}`}}`), render it with `helm template` and parse the JSON when changing it.
- Probes of coordinator and media-processor jobs: coordinator readiness `/actuator/health/readiness`, liveness `/actuator/health/liveness`, the job pod liveness `/actuator/health/liveness` (the plain `/actuator/health` also reports Elasticsearch, so a broken ES would restart the pods). The readiness of the coordinator also holds `elasticsearch` (Boot's own indicator; no work without the index, `management.endpoint.health.group.readiness.include` in the coordinator properties, a wrong name stops the start), the liveness does not (a restart does not bring ES back); the job pod has only the liveness. `management.endpoint.health.probes.enabled` is set in the common helm config and in the coordinator properties.
- Probes of the viewer pod: `/actuator/health/readiness` (readinessState, elasticSearch and `albumList`: down until the
  list of the albums has been read once) and `/actuator/health/liveness` (livenessState, elasticSearch). The group
  members are named in `application.properties`; a name that does not exist stops the application at the start.
- Own Spring properties live only in `@ConfigurationProperties` classes (`Properties` in libs, `ViewerProperties`,
  `CoordinatorProperties`, `JobProperties`, `VideoEncoderProperties`), with typed fields (`Duration`, `DataSize`, enums,
  `File`), not as `@Value` strings. An empty string binds to `File("")`: map it to null in the setter.
- Experimental video encoding (`VideoEncoding` in the media processor, settings in `VideoEncoderProperties`): `raoa.processor.video-encoder` =
  `legacy` (default, exact former ffmpeg command, production unchanged), `software`, `vaapi`, `nvenc`, `qsv` or
  `auto` (probes nvenc, vaapi, qsv with a 1 s test encode). `raoa.processor.vaapi-kbps-per-megapixel` (default 4000, 0 = constant qp 24) sets the vaapi bitrate by picture size; `vaapi` decodes and scales on the cpu and only encodes on the card (`raoa.processor.vaapi-hw-decode=true` lets the card decode too (cpu scales); `raoa.processor.vaapi-full-hardware=true` does everything on the card, but that hangs on the amd igpu of the dev environment from 1280x720); `raoa.processor.hwenc-stall-timeout` (duration, default 2m, at least 10s) kills a hardware encode that prints no progress and redoes it in software; `raoa.processor.hwenc-log-file` (helm `videoEncoder.logFile`, e.g. `/cache/hwenc.log`) appends the results to a file, since the job pods are deleted; `raoa.processor.vaapi-device` defaults to
  `/dev/dri/renderD128`. A failing hardware encode falls back to libx264 for that file; after 3 failures in a row the
  processor stays on software. All diagnostics carry the log prefix `[hwenc]` (ffmpeg build, devices, per-file
  `encoder=… exit=… took=…`, stderr tail on failure). Helm: `videoEncoder.mode/vaapiDevice/vaapiHwDecode/vaapiKbpsPerMegapixel/logFile/supplementalGroups` (default `[44]`, the group `video` of the device that the generic-device-plugin hands out as `devic.es/video`; it goes into the pod `securityContext` of the job, so the processor opens the device as user 1000 and needs no root); the `raoa.processor.*` values go to the ConfigMap `<name>-media-processor`, which every job reads at its start (no coordinator restart needed, a changed value counts for the next job), not to the env of the job template. The node selection for videos is `raoa.coordinator.video-resource-name` (one resource, default `devic.es/video`, empty = none; helm `videoEncoder.deviceResource`; requested only by video jobs; the plugin was called `squat.ai/video` before, a Map property would have been merged with its default).
- Data from external sources that an album keeps in a hidden file (`AlbumResultsSource`, `AbstractStoredResults` in raoa-libs; settings `raoa.timescoring.*` and `raoa.fnch.*` in libs `Properties`, they were `raoa.viewer.timescoring.*` before):
  - Timescoring results (`TimescoringService`, GraphQL `Album.timescoring`): an album names its event in the label `timescoring-event` (`FRA/HARAS.20250917.20250921`, or the address of the results page). The files Dressage, Marathon and Cones of `results.menuitslagen.nl` (`raoa.timescoring.base-url`) are kept in `.timescoring.json`; the stamp files `*.json_update` avoid downloading unchanged files.
  - Riders of Swiss Equestrian (`FnchService`, GraphQL `Album.fnch`): label `fnch-competition-id`, file `.fnch.json` = `{event, fetchedAt, riders:[id]}`. The browser used to read `info.swiss-equestrian.ch` for every event (one request per class) and ran into 429; the service asks one request after the other with `raoa.fnch.request-pause` (500 ms). A group made later is linked from the stored file without another download (the button "Gruppen von Swiss Equestrian aktualisieren" only reads `Album.fnch`; albums of one event: the first that has data).
  - Who asks: the **coordinator** (`AlbumResultsPoller`, every 2 minutes over all albums, `refreshIfDue`). Queries (`Album.timescoring`, `Album.fnch`) only read the stored file and never write: a reader must not trigger a commit. Schedule (`AbstractStoredResults.isDue`): the data is final only days after the event, so a source is asked every `refresh-interval` (1 day, per run of the coordinator) as long as the data changed within `stable-period` (14 days; a copy that stayed the same that long is never asked again); timescoring while the event runs (day before the start to the day after the end) every `live-interval` (10 min) and before the event not at all; a failed read keeps the copy and waits a minute. Only a change is committed (`fetchedAt` = moment of the last change, which the results page shows).
  - An administrator can ask one album at once: GraphQL `refreshAlbumResults(albumId)` (the viewer reads the sources itself; same right as `updateAlbum`: `canUserManageUsers`), button "Jetzt abrufen" in the album settings. Every change is a commit in the album, so clients see a new album version.
- Subscriptions (`albumModified`, websocket `/graphqlws`, protocol `graphql-transport-ws`): a browser cannot send a header with a websocket, so the client sends the token in the parameters of `connection_init` (`{"Token": …}`); `WebSocketAuthInterceptor` (listed in `@Import` of `RaoaViewerApplication`, the scan does not reach the root package) decodes it like a http token and hands the security context to the request through the Reactor context (key `SecurityContext.class.getName()`; a thread local set in `intercept` does not reach the data fetcher). Without a valid token the connection is anonymous and sees no album. Test locally with node: connect, `connection_init`, `subscribe`.
- Keep `spring.cloud.kubernetes.config.fail-fast=true`, otherwise a failed ConfigMap read is
  swallowed and only shows up later as a confusing binding error on `raoa.*` properties.

## Rust client (`raoa-viewer-client-rust`)

- The new client is the default: `raoa.viewer.new-ui` (`ViewerProperties`) is `true`, so a browser without a stored choice (`localStorage` `raoa.ui`) is sent from the classic page to `/next/…` by the start script of `index.html` (`toNext` knows every page that has a counterpart; the script exists in both index pages and has to be changed in both). The classic client stays at `/`: `?ui=classic` (stored), the link "Klassische Oberfläche" in the new client, or `raoa.viewer.new-ui=false` for everybody without a choice.

- UI elements come from `patternfly-yew` (Button, Checkbox, TextInput, FormSelect, SearchInput, Card, List, Tabs,
  Modal, Alert, Avatar, Flex/Stack, ToggleGroup, ExpandableSection); own CSS (`node/src/local.scss`) only for what
  PatternFly does not have (photo grid, single view, overlay, header). Exceptions with a reason: the tag input of the
  album uses a native `<input list>` (TextInput has no `list` for the suggestions of existing tags), the dimming
  backdrop of the sign-in window is written by hand (patternfly-yew offers it only through its BackdropViewer
  service, the window is shown by state), and the elements on the photo (arrow buttons, tags, selection tick) have
  their own colors so that they read on any photo in both themes.
- Types in the Rust client: errors are enums with concrete variants (`thiserror`, `#[error("…")]`), never `String`; the
  text is made when it is shown (`Display`, `.to_string()` in the `html!`), so a page keeps the error (`DataAccessError`,
  `CastError`, `FsError`, `UploadError`, `OidcError`, a page's own `Notice`/`AdminNotice`) and not its text. Data that is
  not changed after it was made is `Box<str>` / `Box<[T]>` (`Rc<[T]>` when shared), not `String` / `Vec<T>`; `String` and
  `Vec` stay for data that is edited (form drafts, sets and maps that grow) and where an api demands them: route fields
  (`yew-nested-router` needs `FromStr`, which `Box<str>` lacks), GraphQL `Variables`, yew props and `html!` children
  (`AttrValue`/`String`, convert with `.to_string()` where it is drawn), functions that only format a text for display
  (`utils::locale`, `utils::storage::size`). `Box<str>::as_str()` is unstable: write `&*text` or `.as_ref()`.
- Use function components sparingly: as soon as a component needs hooks it is usually better as a struct component (`Component` with `update`/`view`, as the album page); pages and anything with state, messages or a lifecycle always are. Function components are for small pieces without hooks (a button, a badge, a row). Many function components with their own hooks quickly become hard to follow.
- Hooks (`use_state`, `use_effect_with`, …) come before any early `return` of a function component: yew panics with "Hooks are called conditionally" when a later render has a different number of hooks (`BottomTabs` returned before its `use_state` and panicked when the route changed from the album list to an album).
- Rust code is formatted with rustfmt (`raoa-viewer-client-rust/rustfmt.toml`: `max_width = 120`) and checked with clippy before every commit: `cargo fmt` (or `rustfmt --edition 2021 <files>` for single files), then the clippy command below, and read its suggestions instead of silencing them. A formatting-only change goes into its own commit. `src/cast/` and `src/main.rs` were not part of the first formatting run (another session was working in `src/cast/`): format them when that work is committed.
- `cargo clippy --target wasm32-unknown-unknown --all-targets -- --no-deps` is clean: keep it so, fix a warning instead of adding an `allow`. Exceptions that stay have a reason in a comment (generated swiper bindings get their `allow` in `build.rs`, the wrapper of the whole swiper api in `utils/swiper.rs`, `AuthRoute` because `#[derive(Target)]` writes complex types). `cargo clippy --fix` does not work here (it fails on the generated code): fix by hand.
- patternfly-yew's `SearchInput` is a controlled field: pass `value` (the text as typed, lower-case it only when
  filtering), otherwise every key press resets the field and `onchange` gets just the last character. Test inputs
  with real key events (CDP `Input.insertText`), not only with a dispatched `input` event.
- Before committing a change of the interface look at the affected pages as screenshots in a narrow (320 and 390 px), a middle (800 px) and a wide (1280 px) window, with the long texts of production (10 916 media, long names), not only with the test album; check the geometry as well (a button must not overlap text: compare `getBoundingClientRect` of the buttons with the ranges of the text nodes; clipped text and slides outside the window give false hits, so look at the picture). The album card keeps room for its button with `padding-block-end` of the card body (the button is positioned over the corner).
- Colors only as PatternFly tokens (`var(--pf-t--global--…)`), never fixed values: the dark mode (class
  `pf-v6-theme-dark` on `<html>`, set from `prefers-color-scheme` by a script in `index-yew.html`) depends on it.
- Dates and times go through `utils::locale` (language of the browser), not a fixed locale or `chrono` formats.
  The texts of the interface are German only (no translation layer yet).
- Browser apis that web-sys has only as unstable api (file system access of the import) are called through `js_sys`
  (`utils/fs.rs`), not by switching on `--cfg=web_sys_unstable_apis`. The handles of the import are stored
  in IndexedDB as they are (`UploadedFile`, store `uploaded_files`); a change of the stores raises the version in
  `StorageAccess::new`.
- Navigation (`components/main_nav.rs`): `Page` sidebar (PatternFly shows it from 1200 px) and, below that, the
  `BottomTabs` (own css `.bottom-tabs`; the hamburger is hidden). Both show what the user may use (`NavInfo`: editor,
  administrator, number of open requests). The number is read at the sign-in only; a page that changes it (the requests page) calls the `NavRefresh` context of the `NavInfoProvider`. Top level pages: Alben, Übersicht, Verwalten; they have no parent in the
  breadcrumbs. The mock harness needs `NOCSS=1`, otherwise its stand-in css breaks the page grid.
- Loading of the previews (`Image`, `DataAccess::fetch_thumbnail`): at most 6 are fetched at a time (`thumbnail_slots`; a grid asks for dozens at once and Safari answers part of them with "Load failed"), a failed fetch is tried again 4 times (pause 0.5 s, doubling) instead of leaving the picture empty until the row is drawn again, and a failing Cache API (read or `put`) only costs the cache entry: the picture is made from the answer itself. Safari cannot be run in the sandbox: test with a patched `Cache.prototype.put` and a `fetch` that fails the first request of every thumbnail.
- Offline (`DataAccess::cache_album`, IndexedDB store `offline`, set per album in the album list): loads the entries and the two preview sizes `Image` asks for (grid and screen) into the Cache API; runs only while the list page is open. Before loading it compares a rough size of the missing previews (`utils/storage.rs`, about 0.12 bytes per pixel) with the free space of `navigator.storage.estimate()`; if it does not fit the album is not marked and the list shows a warning (`DataAccessError::NotEnoughSpace`). A load with failing previews leaves the album marked "Unvollständig – erneut laden". The mock harness replaces `Cache.match` for thumbnails; set `window.__realcache` to test the cache check. "Gespeicherte Daten löschen" clears the flags with the cache.
- The functions of the album page (select, filter, zoom, settings, start lists, ranking) sit in the header line, not in a bar above the grid: `PageHeader` has an empty `#header-actions` (hidden while empty) and the album page draws its buttons into it with a portal (`yew::create_portal`; the header may be drawn after the page, `HostReady` asks again for up to 5 s). `.header-bar` is a size container: from 1100 px of header width the buttons stand in the line, narrower there is one button "Funktionen" that folds the buttons and the filters out under the header (`.actions-drop`). The filters (`FilterPanel`) are behind "Filter" and always open as a panel over the grid, nothing is pushed down; the button is filled while a filter is active. A size container has no width of its own in the flex masthead: `.header-bar` needs `flex: 1 1 0; width: 100%`.
- Start lists, ranking and results of a competition are one drop-down "Wettkampf" (`single_album/competition.rs`, `CompetitionMenu`; shown only when the album has `fnch-competition-id` or `timescoring-event`): the groups are named after the source (Swiss Equestrian, Timescoring), each item says what it holds. The filter panel has no second fold-out ("Weitere Filter" is gone). The mock harness takes labels from `MOCK_LABELS` (JSON, e.g. `fnch-competition-id`); the service worker of the page has to be unregistered after a new build, otherwise the old client is shown. The menu reads the stored album details first and then asks the server (`refresh_album_details`, which also stores them): the stored labels are refreshed only when the album list loads a changed version, so a removed label kept its entry for good.
- Buttons appear only when they make sense (`utils/availability.rs`: `Availability` kept by the page, fed by `Sources`): the presentation buttons only while a presentation window of this browser is open (`PresentationWatch` pings the `BroadcastChannel` every 2 s, `Presentation` answers `alive`; gone after 5 s without an answer), the Chromecast buttons only while connected (`cast::api::subscribe`, `state.available && state.connected`; connect on the page `/cast`), the tag editor and "Auswählen" only for an editor (`currentUser.canEdit`, the server rule of the mutations), "Als Titelbild" only for a user manager. A new action button must be bound to the matching flag. In the menu "Präsentation" is always there (it works offline from the stored photos), "Chromecast" only while the browser is online (`utils/online.rs`, `navigator.onLine` and its events: the Chromecast and the viewer both need the server). Browser test: stub `window.raoaCast` (`state`, `subscribe`, `init`) before the SPA opens the album, open the presentation with `Target.createTarget`, and rewrite the `UserPermissions` answer.
- Sign-in window (`components/login.rs`): the ways to sign in stand in `.login-methods` (one column, at most 20rem, centered), the Google button is rendered with its own `renderButton` call (`login/google.rs`: the crate's configuration has no `width`) at the width of its container (200–400 px) so that it matches the other buttons; the footer link is centered.
- "Klassische Oberfläche" and "Abmelden" are not in the header but in the left menu (`AccountActions`, under the user), and on narrow screens in the tab "Konto" of the bottom tabs (a sheet over the bar).
- A failed update of the album grid while the stored entries are on screen shows a warning ("gespeicherter Stand"), not the error page.
- Start lists of Swiss Equestrian (`pages/fnch`, routes `/fnch/:event[/day/:day|/startlist/:list]`): the browser reads `info.swiss-equestrian.ch` directly (as the classic client does); riders of a group with label `fnch-competitor-id` are highlighted. The album page links to it when the album has `fnch-competition-id`.
- Timescoring results (`pages/results`, route `/albums/:id/results?class=`): the page reads `Album.timescoring` (the file kept by the viewer, see `TimescoringService`), merges Dressage, Marathon and Cones per class and number (`results/model.rs`; the total of the cones is the final result; older files have the cones as a plain list and no place, the place is then computed from the points) and highlights drivers of groups with the label `timescoring-name` (names separated by `;`, compared without accents, case and word order). The label `timescoring-event` of the album is set in the album settings. The name of a driver opens his times (`ClassTable`, one line under the row): the start of the dressage test (`volgorde` of the source, with date) and the eight obstacles of the marathon (`rijders[].obstacle_results[n].created_at` = the moment the result was entered, about the end of the run; `time` = seconds the run took). Each time links to the grid with `focus` on the first photo from 30 s before it (`photo_at`: none if no photo follows within 20 minutes, so a link never leads to another hour). The cones file has no times per driver, only the start order (`volgorde`) and the run time; the start in the cones is given for the drivers of the teams (`Cones.end_team_results[].results[].drivers[].results[]` with `competition == "Cones"`, 33 of 84 in the event seen), for the others `estimate` computes it from the start order between the known ones of the class (exactly 4 minutes per place in all three classes: every known start was hit to the minute when left out) and the page marks it "ca." and "aus der Startreihenfolge berechnet"; with fewer than two known starts in a class nothing is guessed. The photo times come from the stored entries, so the camera clock has to be right.
- The size of the photos in the grid (`ZOOM_RATIOS` in `single_album/layout.rs`, localStorage `raoa.zoom`) is changed by two buttons, ctrl + wheel and the pinch of two fingers (`gestures` in `single_album/mod.rs`; the css `touch-action: pan-x pan-y` on the grid keeps the browser from zooming the page). A zoom keeps the row that is in the upper third of the screen there (`entry_in_view` sets `focus`, `scroll_to_focus` scrolls after the render): the rows change their height and the position would otherwise land somewhere else.
- The album list asks for new albums when the tab becomes visible again (not within 30 s of the last question) and every 5 minutes while it is open (`AlbumListMessage::Refresh`). In addition `utils/live.rs` (`LiveAlbums`) holds the websocket of the subscription `albumModified` while the album list or a grid is open (reconnects after 10 s, token from `DataAccess::live_token`): an event asks the list at once, re-caches an offline album and makes the grid read its album again. The `ADDED` events of the first 8 s are the server listing all albums and are ignored. The title in the header of a grid is not refreshed by it.
- A graphql mutation whose answer has `errors` is a failure even when `data` is there (`updateAlbum: null`): `graphql::query` returns `GraphqlAccessErrorDetail::Response` then (queries still tolerate partial data and only log). Before that, "Als Titelbild" showed a success on a server error.
- A token that looks valid in the browser but is refused by the server (http 401, `GraphqlAccessErrorDetail::Unauthorized`) drops the session, opens the sign-in window and repeats the call once with the new token (`DataAccess::query_signed_in`); all graphql calls of `DataAccess` go through it.
- Service worker of the new client (`assets/js/sw-yew.js`, scope `/next/`): keeps the page, script, wasm and styles (pages network first, files stale-while-revalidate) so that the client starts offline; `fetch_settings` falls back to the last `/config` answer in localStorage `raoa.config`. The data is kept by the app itself (IndexedDB, Cache API). Raise `CACHE` when the worker logic changes.
- The single view (`pages/single_entry`) holds three `swiper-slide` (previous, entry, next) and starts on the middle one: `initial-slide="1"` on the `swiper-container` is needed, a `jump_to(1)` from the code alone is undone when the web component initializes itself a moment later (the previous entry was on screen while title and buttons were those of the entry). The element and its swiper are also replaced by new ones after the first render: never keep the `Swiper` handle or an element listener from `rendered(first_render)` (a handle on the destroyed one made buttons and swipes do nothing); `SingleEntry::swiper()` reads the current one, the slide-change event is heard on the document (it bubbles) and the arrow keys on the window. The entry components in the slides carry `key={entry id}` (a playing `Video` would otherwise keep its source when the slide gets the next entry) and the route components of an album carry the album id as key (`AppRoute::switch_main`), since props like the album id are not re-read by every page.
- In the single view the counter and the details button sit at the top of the photo (at the bottom they covered the control bar of a video); the round buttons on the photo center their icon with flex (`div.overlay button`), the info button is hidden from 900 px. The badge of the bottom tab (open requests) is positioned on the icon.
- Full screen of the single view: the button in the overlay and the key `F` call `request_fullscreen` on `div.image` (photo, arrows, counter; the details panel is outside and stays hidden); `fullscreenchange` on the document keeps the icon and the swiper (`update()`) in step, Esc is the browser's. While the grid scrolls, `.scroll-label` (sticky, no height) shows day and time of the photo at the upper third (`index_in_view`, `utils::locale::day_time`), hidden 1.5 s after the last scroll; the page renders only when the text changes.
- The selection mode of the grid (`?select=`) is entered with `push`, so the back button ends it; the button "Auswählen" in the header is the switch for it (filled while on, same place on and off; going back in the history when it was pushed). The bar with the functions of the selection (and the one for unsaved changes) sticks under the header (`.top-bars`), not at the bottom. Changes of the ticked photos only `replace`. A mode change from the address must return `true` from `changed()`, otherwise the page keeps showing the old mode.
- Download and share of a video take the size chosen in the detail panel (`video_length`, 1600 or 800 pixels, default 1600); a photo is always the original. The album page links to the start lists and, as the classic client does, to the ranking on `info.fnch.ch`.
- "Als Titelbild" (single view, only for user managers: `updateAlbum` is refused for others) sends `newTitleEntry` = the **file name** of the entry; the poller looks the cover up by file name (`AlbumData.titleEntryId`), an entry id is silently ignored.
- Renaming an album (album settings, `newAlbumTitle`): the server writes the name into its index a few seconds after the commit, so after saving the page asks for the album details every 3 s (up to 10 times, `DataAccess::refresh_album_details`) until the name and the labels `fnch-competition-id` and `timescoring-event` match what was saved (a label alone left the stored details with the old value after the first answer, and the menu "Wettkampf", which reads them, kept a removed label); the stored details feed the header, the list and that menu. The results page says "konnten keine Ergebnisse geladen werden" when the viewer has none (source not reachable or event unknown), not that the label is missing.
- Video in the single view (`pages/single_entry/video.rs`): the still image with "Abspielen"; the button asks `videoStreamUri` (signed link, path and query only) and switches to a `<video controls>`; if the tag cannot load the link (403 because the pods sign with different keys, see `raoa.viewer.media-url-secret`, helm `security.mediaUrlSecret`) the file is fetched with the authorization header and played from a blob. `videoStreamUri` is null while the converted file does not exist. The converted video is 1600 px at most.
- Memberships (`components/membership_list.rs`, shared by the user and the group page): a member is "Unbegrenzt" (one `Period::UNLIMITED`) or has one or more ranges; unticking "Unbegrenzt" starts a range from today without end, removing the last range makes it unlimited again (leaving the group is the check box of the group). GraphQL `from`/`until` of the references must be `OffsetDateTime`: the `DateTime` scalar rejects an `Instant`.
- Unsaved changes (`utils/unsaved.rs`): the edit pages of user, group and album settings render `<UnsavedGuard {changed}/>` (a component, since the pages return early while loading). While it is set a click on a link asks first (capture listener on the window) and closing or reloading the tab triggers `beforeunload`. The back button of the browser cannot be stopped (the router has switched already).
- Page "Gegenstellen" (`pages/admin/peers.rs`, route `/admin/peers`, in the menu "Verwaltung" and on the page "Verwalten"): lists the paired instances (`peers`) and asks their status in a second query (`AdminPeerStatus`: the server calls the other instances, which can take up to 15 s per unreachable one, so the list comes first and the lines say "Prüfe …" meanwhile), makes a code (`createPairingCode`, shown in a `Clipboard`), takes a code (`acceptPairingCode`) and disconnects (`removePeer`, with `window.confirm`; the other instance only notices that its login is refused). Both calls send `location.origin` as the address of this instance, so the page has to be opened at the address that the other instance can reach (not `localhost`). The generated enums `PairingError` exist once per query module; `Problem` and the `problem_from!` macro in the page map them. Checked in Chromium at 320, 390, 800 and 1280 px with a long name (reachable, refused, unreachable); the status texts were made with three pairings of one instance with itself (one counterpart removed, one address changed in the index).
- Share target (Android): the manifest has `share_target` (`POST /next/share`, multipart, field `files`, `image/*` and `video/*`); it counts only for the installed PWA (WebAPK, Chrome; not Firefox, not iOS) and a changed manifest reaches the WebAPK hours later. The service worker answers the POST (`receiveShare` in `sw-yew.js`), keeps each file in the Cache API cache `raoa-share` (name, type and time in headers; the name has no prefix `raoa-next-`, so the cleanup of the app cache leaves it) and answers with a 303 to `/next/import`. The import page (`utils/shared.rs`, `upload_shared`) uploads what is in that cache when it has loaded and removes the uploaded ones from the cache; it does **not** commit by itself: as with a directory, the user confirms each album with its button "n Commit" (or ticks "Nach dem Upload committen" during the upload), because the album was chosen by the server from the time of the photo; files that failed or fit no album stay and are offered again ("geteilte Dateien warten"). Shared files have `null` as `source_file`/`source_directory` (nothing to delete on the device): once committed they leave the list by themselves (`forget_committed_shares`, after the poll and at the load), the button "n löschen" counts and deletes only files of a directory. The import card is shown also where no directory can be chosen (Android). Test: post a `FormData` to `/next/share` from a page the worker controls, then open `/next/import`; the real share sheet needs the phone.
- The presentation window (`/presentation`, `pages/presentation`) shows random photos of the IndexedDB store `diashow`
  and takes "Jetzt zeigen" of the single view over a `BroadcastChannel` (`raoa-presentation`); it works only between
  windows of the same browser and needs no server.
- Chromecast (`src/cast`, `assets/js/cast.js`, route `/cast`, buttons in the selection bar of the album and in the single
  view): the browser is only the remote control. It loads the Google Cast sender SDK lazily and starts the Default Media
  Receiver (`CC1AD845`); the queue (`QueueItem` with `playbackDuration` for photos, `repeatMode ALL`) lives on the
  Chromecast, so the presentation runs without the client and other signed-in browsers join the running session
  (`autoJoinPolicy ORIGIN_SCOPED`). The Chromecast cannot send a token: `CastEntry.graphql` asks the signed links
  (`signedThumbnailUri`, `videoStreamUri`, 24 h). Messages are limited to about 64 KB, so items go in batches of 40.
  `requestSession` must run inside the click (`ensure_session` is called synchronously in the handler, the result is
  awaited later). Chrome/Edge only, same network. Tests: `node --test assets/js/cast.test.mjs`; the real device cannot be
  tried in the sandbox. The SDK address is `cast_sender.js?loadCastFramework=1` (it loads `chrome.cast` and then the framework;
  `cast_framework.js` alone never calls back). `cast.js` goes through Trunk as `<script data-trunk>` and so has a hash in its
  name: with a fixed name the service worker and the http cache kept an old copy that did not match the new wasm. The page
  shows a diagnostics text (`raoaCast.diagnostics()`) with the SDK answer and the events; ask for it when a device fails. "Connected" needs `session.status === "connected"` (the SDK keeps handing out a session whose connection broke); a refused command (`lastError`) and the stop reason of the receiver (`idleReason`, e.g. `ERROR`) are shown on the page and logged (`command failed:`, `player …`, `session update …`).

- Helm `toolbox` (`templates/deployment-toolbox.yaml`): a deployment with git and a shell on the volumes `/data` (repositories),
  `/cache` and `/import`, **0 replicas** by default, for analyses by hand because the application images are distroless or
  have no git: `kubectl scale deploy/<fullname>-toolbox --replicas=1`, `kubectl exec -it deploy/<fullname>-toolbox -- sh`,
  scale back to 0 afterwards. Mounts read-only (`toolbox.readOnly: false` to try a repack). Not to be confused with `debug`
  (that switches on the Java debugger of viewer and coordinator).

- Java: all modules are built for **Java 25** (`java.version` in the root pom). Base images (`from` of jib, jib knows no default for 25; jib 3.4.5 also failed on class files of 25 with an ASM error, 3.5.4 is the version for 25): viewer `gcr.io/distroless/java25-debian13` (no shell: the viewer must not start other programs), coordinator `eclipse-temurin:25-jre`, media processor `ghcr.io/koa/raoa-processor-base/distroless-java-dcraw` pinned by digest (repository `koa/raoa-processor-base`, Ubuntu 24.04 with `openjdk-25-jre-headless`, dcraw and ffmpeg of jrottenberg; after a change of that repository take the digest from the run of its workflow and put it into `raoa-media-processor/pom.xml`). Since JDK 23 javac runs annotation processors (Lombok) only on request: the root pom sets `<proc>full</proc>` for the compiler plugin.

- Spring Boot 4 (on `master` since December 2026, version `0.1.0-SNAPSHOT`; the branches `spring3` and `spring-boot-4` are gone): Boot 4.2.1, Spring Cloud 2026.0.1 (2025.1.x is built for Boot 4.0), Spring Data Elasticsearch with the 9.5.7 client, Jackson 3. Things that changed: the health classes live in `org.springframework.boot.health.*` (contributors, `HealthEndpoint`, autoconfigurations; `HealthProbeGroupsTest` lists the autoconfigurations it needs, including `HealthContributorRegistryAutoConfiguration`), `ElasticsearchProperties` in `org.springframework.boot.elasticsearch.autoconfigure`, tests are JUnit 5 only (the unused testcontainers dependency that brought JUnit 4 is gone). Jackson 3 writes an `Instant` as an ISO string, but the existing indices store it as epoch millis in `double` fields (`document_parsing_exception … [createTime] of type [double]`): `RaoaElasticConfiguration.InstantLongWriter` writes the number again. The reactive client properties (`spring.data.elasticsearch.client.reactive.*`, `spring.elasticsearch.webclient.*`) and the env vars `SPRING_DATA_ELASTICSEARCH_PASSWORD`, `…_CLIENT_REACTIVE_PASSWORD`, `SPRING_ELASTICSEARCH_REST_PASSWORD` are gone; only `SPRING_ELASTICSEARCH_PASSWORD` counts. The cluster runs ES 9.5.8 (`templates/elasticsearch.yaml`, ECK; updated from 8.19.3: take a snapshot first, ES 9 does not open indices created in 7.x, and the ECK operator has to support 9.5; the server must not be older than the client, which Boot manages: 9.5.7 with Boot 4.2.1, raise the server with it). The application needs ES 9: the 9.x client sends `compatible-with=9`, which ES 8 refuses with status 400 (seen as `[es/indices.exists] Expecting a response body, but none was sent`, the HEAD answer has no body), so update the cluster before or together with the application images. Only the dev proxy rewrites the header to 8 (local ES 8.15.5).

- Tika is 3.4.0, not 4.x: Tika 4 no longer runs the external parser (`exiftool`, part of the processor image) by default, so lens model, 35 mm focal length, ISO, and for videos camera model, f-number and image size would be missing, and a NEF would get the content type `image/x-raw-nikon` instead of `image/tiff` (compared on real photos, NEFs and videos of the dev albums). Before going to 4.x, enable the external parser in a Tika config and compare again; the artifact `tika-parsers-standard-package` is `packaging pom` there (`<type>pom</type>`), and `Metadata.CONTENT_TYPE` is gone (`HttpHeaders.CONTENT_TYPE` is a `Property`).

## Environment

- Claude runs in a Podman container; anything written outside the project directory (including
  `~/.claude` memory) is lost on restart. Put durable notes here.

### Build in der Sandbox (TLS-Proxy, Freigaben pro Binary)

- Der Netzwerk-Proxy terminiert TLS mit eigener CA (`/run/openshell-supervisor-ca/material/ca.crt`).
  Node/git/curl nutzen sie per Env-Variable, Java nicht. Truststore anlegen:
  `cp /opt/java/lib/security/cacerts $D/cacerts && keytool -importcert -noprompt -alias openshell-ca
  -file /run/openshell-supervisor-ca/material/ca.crt -keystore $D/cacerts -storepass changeit`, dann
  `MAVEN_OPTS="-Djavax.net.ssl.trustStore=$D/cacerts -Djavax.net.ssl.trustStorePassword=changeit
  -Dmaven.wagon.http.retryHandler.count=0"`.
- `nexus.berg-turbenthal.ch` und `github.com` sind gesperrt: Module lokal mit `install` bauen, vorher
  einmal `mvn -N install` (Parent-POM), sonst wird er von nexus gesucht.
- Das frontend-maven-plugin kann npm nicht über java laden. Stattdessen im Client
  `npm ci --ignore-scripts` (`@sentry/cli` lädt von downloads.sentry-cdn.com, gesperrt), `npm run graphql`,
  `npx ng build --configuration production --output-path=target/classes/resources`.
- Rust-Client: `rustup default stable`, `rustup target add wasm32-unknown-unknown`. trunk will wasm-bindgen
  von github.com laden: `cargo install wasm-bindgen-cli --version 0.2.130 --locked --root /sandbox/.cargo` (Version aus
  Cargo.lock, muss bei jedem Hochziehen von `wasm-bindgen` mitgehen) und `/sandbox/.cargo/bin` im PATH vor `/usr/local/cargo/bin` setzen. Bauen mit
  `TERM=vt52 trunk build --release` (der `clear`-Hook braucht TERM). Für `cargo check`/`cargo test` allein vorher einmal
  `cd node && npm run build` (erzeugt `target/classes/resources/debug/swiper.js`, das die Bindings brauchen). Trunk schreibt nach
  `target/classes/resources/next/` (der Viewer liefert den neuen Client unter `/next/`, der alte liegt in `resources/`).
  `yew-nested-router` kommt vorläufig als `[patch.crates-io]` von `github.com/koa/yew-nested-router` (Fork mit
  Query-Parametern, Yew 0.23, fester `rev`; auch `patternfly-yew` nutzt ihn dadurch). Cargo darf github.com in der
  Sandbox nicht selbst erreichen, das `git`-Programm schon: `CARGO_NET_GIT_FETCH_WITH_CLI=true` setzen. Sobald der Fork
  auf crates.io liegt, den Patch entfernen.
- npm-Pakete mit Scope (`@patternfly/...`) scheitern in der Sandbox mit `ECONNRESET`: der Proxy lässt `registry.npmjs.org`
  nur für `node` durch und lehnt den kodierten Schrägstrich `@scope%2fname` ab, den npm benutzt. Abhilfe: ein kleiner
  Node-Weiterleiter auf `127.0.0.1`, der `%2f` zu `/` dekodiert und an `registry.npmjs.org` weiterreicht;
  dann `npm install … --registry http://127.0.0.1:<port> --replace-registry-host=never --ignore-scripts`
  (sonst schreibt npm die Weiterleiter-Adresse in `package-lock.json`).
- Der Rust-Client braucht das PatternFly-CSS in der Hauptversion von `patternfly-yew` (0.10: PatternFly 6, Klassen
  `pf-v6-…`); sonst ist die Seite ungestylt und der Hauptbereich scrollt nicht. Beide Versionen zusammen heben.
- Helm gibt es über nix: `nix shell nixpkgs#kubernetes-helm -c helm template t raoa-helm/src/main/helm/raoa [--set …]` rendert das Chart
  (vor einer Änderung an Templates oder Values prüfen, z. B. die ConfigMaps und das Job-Template des Koordinators).
- Tests, die einen lokalen Port öffnen (`TimescoringServiceFetchTest`), brauchen in der Sandbox `-DargLine=-Djava.net.preferIPv4Stack=true` (sonst `Bind Permission denied`).
- JDK 25 gibt es über nix: `nix shell nixpkgs#jdk25`; `JAVA_HOME` auf `<store path>/lib/openjdk` setzen und den Truststore (siehe oben) aus dessen `lib/security/cacerts` machen. `mvn clean` geht offline nicht (maven-clean-plugin fehlt): `target/classes` und `target/test-classes` der Module von Hand löschen, sonst meldet der Compiler "Nothing to compile" und der alte Bytecode bleibt.
- Danach `mvn -DskipTests -Dskip.installnodenpm -Dskip.npm -Dexec.skip=true -pl raoa-viewer-client,raoa-viewer-client-rust install`,
  dann die übrigen Module mit `install` und `raoa-viewer` mit `compile`/`test`.

### Lokaler Betrieb ohne Kubernetes (Profil `local`)

- **Fertiges Setup: `devstack/`** (Skripte + `README.md`): `devstack/stack.sh up` startet Elasticsearch, Proxy und Viewer (Port 8090) auf einer Kopie der Beispielalben
  aus `/photos`; `gql.sh`, `token.sh`, `build.sh`, `coordinator.sh`, Headless-Chromium mit `browser/real.mjs` für Tests gegen die echte Software. Zuerst dort nachsehen,
  die Einzelschritte unten sind der Hintergrund.

- Viewer, Koordinator und Media-Processor haben je ein `application-local.yaml` (Kubernetes aus, JWT-Prüfung im
  Viewer mit lokalem Schlüssel (`raoa.viewer.local-jwt-public-key` = `${RAOA_DIR}/jwt-public.pem`, RS256; `sub` = `raoa.superuser`), Elasticsearch auf `127.0.0.1:9200`). Der `kubernetes:`-Import steht nur noch im Profil `!local`.
  Im Profil `local` startet der `LocalMediaProcessor` den Media-Processor als lokalen Prozess
  (`raoa.coordinator.local-processor-command[n]`: java, `-Dspring.profiles.active=local`, `-cp`, Hauptklasse
  `ch.bergturbenthal.raoa.processor.media.RaoaMediaProcessor`; Classpath via
  `mvn -pl raoa-media-processor dependency:build-classpath -Dmdep.outputFile=<file>`).
- Start: `mvn -pl raoa-viewer spring-boot:run -Dspring-boot.run.profiles=local` (Port 8080), analog
  `raoa-job-coordinator` (Port 8082). `RAOA_REPOSITORY` (Standard `/photos`) und `RAOA_DIR` (Standard `/tmp/raoa`)
  setzen die Pfade. Im Repository-Root muss `.meta.git` (leeres Bare-Repo) liegen, sonst wartet der Poller.
  Beim ersten Start auf leerem Elasticsearch erst den Viewer starten und die Indizes anlegen lassen, dann den
  Koordinator (sonst `resource_already_exists_exception`).
- Echte Alben nicht verändern: Arbeitsverzeichnis mit `.meta.git` anlegen und die Alben mit
  `git clone --bare --shared <original> <ziel>` einbinden (Objekte bleiben im Original, nichts wird kopiert).
- Sandbox-Eigenheiten (nicht Teil des Projekts): kein Docker. Elasticsearch läuft als Prozess
  (`artifacts.elastic.co` per node laden). ES ab 8.16 startet in der Sandbox nicht (seccomp; 8.19 installiert den Filter immer), der 9.x-Client
  braucht aber das `_shards`-Feld der PIT-Antwort ab 8.16 und `unassigned_primary_shards` im Health: ES 8.15.5 auf Port 9201 plus Node-Proxy auf 9200, der
  die Felder ergänzt und `compatible-with=9` auf 8 umschreibt. Java kann nur IPv4-Sockets öffnen: `-Djava.net.preferIPv4Stack=true` (Zielumgebung ist Dual-Stack).
- Login: `AuthProvidersConfig` (nicht im Profil `local`; steht in `@Import` von `RaoaViewerApplication`, denn der Component-Scan erreicht das Root-Paket nicht, `ConfigurationsAreLoadedTest`) baut einen `MultiIssuerJwtDecoder`: der `iss` des Tokens wählt den
  Anbieter, der Signatur, Ablauf, Aussteller und Audience prüft; unbekannte Aussteller werden abgewiesen. Google bleibt
  (Client-ID `raoa.viewer.client-properties.google-client-id` als Audience, Schlüssel aus
  `spring.security.oauth2.resourceserver.jwt.jwk-set-uri`). Weitere OIDC-Anbieter (zum Beispiel PocketID) stehen in
  `raoa.viewer.auth-providers[n]` (`issuer`, `audience`, optional `jwk-set-uri`, sonst Discovery; Helm
  `security.authProviders`; die Liste steht als Eintrag `<fullname>-viewer.yaml` (= `SPRING_APPLICATION_NAME` + `.yaml`; `application.yaml` liest die Bibliothek nicht) in der ConfigMap, denn ConfigMap-Schlüssel dürfen keine `[ ]` enthalten). Ein Benutzer wird über `authority` (= `iss` ohne `https://`) und `sub` erkannt, ein Anbieter
  braucht also eine eigene Zugriffsanfrage. Der Admin ordnet die Anfrage in der Seite der offenen Anfragen einem
  bestehenden Benutzer zu (Mutation `assignRequestToUser`, fügt `authentications` hinzu) oder legt einen neuen an;
  `removeAuthentication` entfernt eine Anmeldung wieder (die letzte bleibt).
  `/config` liefert `loginProviders` (Google plus `auth-providers`, optional `title`); die Login-Seite zeigt je einen
  Button, `LoginService` merkt den Anbieter in localStorage `raoa.loginProvider` und konfiguriert damit `OAuthService`. Git-Push (`ReceivePack`) erlaubt weder Löschen von Refs noch
  Non-Fast-Forward.
- IPv6 ist das primäre Protokoll. Der Viewer startet mit `-Djava.net.preferIPv6Addresses=true` (Helm `preferIpv6`,
  Standard an, über `JAVA_TOOL_OPTIONS`): über IPv4 landet der öffentliche Name des Login-Anbieters im Router des Standorts
  (falsches Zertifikat, `PKIX path building failed` beim Laden der Schlüssel).
- Elasticsearch (ECK, selbstsigniertes Zertifikat) wird über den Init-Container `import-ca-certs` vertraut (Viewer,
  Koordinator, Jobs): er legt ein `cacerts` mit der ES-CA in `/opt/java/openjdk/lib/security`. Die CA kommt aus dem Secret
  `<name>-es-http-certs-public` (HTTP-CA, `ca.crt`); `<name>-es-remote-ca` ist die CA der Transportschicht und passt nicht. Der Init-Container des Koordinators nutzt dieselbe Java-Version
  wie die Anwendung (`eclipse-temurin:25-jre`), denn er kopiert `lib/security` samt `java.security` in den Pod; der des Viewers
  (Distroless-Image, anderes Java-Home) legt nur `/security/cacerts` an und der Viewer nennt es per `JAVA_TOOL_OPTIONS`. Ein JVM-weites
  Trust-All gibt es nicht mehr; neue Pods mit ES-Zugriff brauchen denselben Init-Container.
  Die Job-Pods des Media-Processors (Basis-Image distroless, anderes Java-Home als `/opt/java/openjdk`) lesen die gemountete
  `lib/security` nicht: sie bekommen den Truststore über `JAVA_TOOL_OPTIONS` (`-Djavax.net.ssl.trustStore=/security/cacerts`).
- Login im Profil `local` (`LocalJwtConfig`, per `@Import` eingebunden, da `@ComponentScan` das Root-Paket nicht
  scannt; sind `raoa.viewer.auth-providers` gesetzt, prüft er deren Tokens wie in Produktion und lässt lokal signierte weiter zu, so lässt sich ein echter PocketID-Login gegen den lokalen Viewer probieren; Java dafür mit IPv6-Stack, siehe Hinweis zu `::ffff:`-Adressen: ES dann über `[::1]`): RSA-Schlüsselpaar nach `${RAOA_DIR}/jwt-{public,private}.pem` erzeugen und ein RS256-JWT signieren mit
  `iss=https://accounts.google.com`, `sub=<raoa.superuser>`, `exp`, `name`, `email`, `email_verified=true` (fehlt
  `email_verified`, schlägt `requestAccess` mit NPE fehl). Der Superuser entsteht nur über die Mutation
  `requestAccess`; der Koordinator legt ihn im Minutentakt (`InitAdminUserIfMissing`) an und setzt danach das
  Superuser-Flag (ein weiterer Lauf).
- Ohne `RAOA_VIEWER_CLIENT_PROPERTIES_GOOGLE_CLIENT_ID` (beliebiger Text, z. B. `local-test`) liefert `/config` `googleClientId: null` und der neue Client meldet "error decoding response body". Den lokalen Media-Processor des Koordinators gibt man mit `SPRING_APPLICATION_JSON` mit (`{"raoa":{"coordinator":{"local-processor-command":["java","-Dspring.profiles.active=local","-cp","<target/classes>:<Classpath>","ch.bergturbenthal.raoa.processor.media.RaoaMediaProcessor"]}}}`). Den Viewer nach einem neuen Client-Jar (`mvn … -pl raoa-viewer-client-rust install`) neu starten, er liest `/next/` beim Start aus dem Jar.
- Browser-Tests gegen den echten Viewer: Chromium headless per CDP (`--remote-debugging-port`), Token aus dem Profil `local` in localStorage `jwt` (als JSON-String) setzen, `window.google` durch ein leeres Objekt ersetzen (`Page.addScriptToEvaluateOnNewDocument`); für Touch `Emulation.setTouchEmulationEnabled` und `Input.dispatchTouchEvent`. Websocket der Subscription: Node (`new WebSocket(url, 'graphql-transport-ws')`, `connection_init` mit `{Token}`).
- JVM-Locale: mit `LC_ALL=C.utf8` starten, sonst scheitern Dateien mit Umlauten (`InvalidPathException`).
- Grosse Alben (Zehntausende Dateien, >60 GB) brauchen Stunden: der Poller schreibt `AlbumData` erst nach der
  Verarbeitung. Für schnelle Tests im `--shared`-Klon einen Commit mit Teilmenge der Dateien erzeugen
  (`git ls-tree -r` filtern, `git update-index --index-info`, `write-tree`, `commit-tree -p HEAD`, `update-ref`).
