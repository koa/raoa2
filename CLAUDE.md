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
- Keep `spring.cloud.kubernetes.config.fail-fast=true`, otherwise a failed ConfigMap read is
  swallowed and only shows up later as a confusing binding error on `raoa.*` properties.

## Environment

- Claude runs in a Podman container; anything written outside the project directory (including
  `~/.claude` memory) is lost on restart. Put durable notes here.
