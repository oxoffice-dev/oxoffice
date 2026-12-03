---
date: 2026-12-03
status: accepted
scope: release
---

# Conda packages are built on each platform and published from Linux

## Context

The 0.14.1 release (run 47101556079) published everything but the two macOS
conda packages. Both were built and tested, then the upload stopped:
rattler-build 0.80.2 could not make the attestation, because fetching
Sigstore's TUF root (`tuf-repo-cdn.sigstore.dev/17.root.json`) failed with
`bad protocol version`. A re-run failed the same way; 0.14.0 had passed the
day before with the same rattler-build and runner images.

`tuf-repo-cdn.sigstore.dev` now accepts TLS 1.3 only (`curl --tls-max 1.2`
fails, `--tls-max 1.3` answers). On macOS, rattler-build goes through the
system TLS stack, which has no TLS 1.3; Linux and Windows still upload. No
issue was open upstream (prefix-dev, sigstore) on 2026-12-03. A re-run of a
release keeps the workflow of its commit, so no fix on `main` reaches it.

## Decision

- A `conda.yml` workflow, called by `release.yml` after the GitHub release
  (as `pages.yml` is) and dispatchable with the tag of an existing release:
  - `build`, one job per platform: checks the tag, checks out the tag (recipe
    and licences of the release; superseded, see Learnings: the ref the
    workflow runs on), downloads the platform's wheel from the
    release and checks it against `SHA256SUMS`, builds the package with
    `rattler-build build` (the recipe's tests run on the platform), uploads
    the `.conda` as an artifact;
  - `publish`, Linux only, environment `conda`: uploads each package with
    `rattler-build upload prefix --generate-attestation --skip-existing`, one
    package per call, after skipping the packages the channel's
    `repodata.json` already lists (rattler-build signs before it skips).
- Every platform uploads from Linux, not only macOS: one job holds the OIDC
  token, and the next TLS change on another runner cannot hit us the same
  way.
- The package is built from the published wheel, not from the build
  artifact: the same path for a release and for a dispatch, so the dispatch
  that publishes 0.14.1 tests the release path too.
- Unchanged: `wheel-check` still builds and tests each conda package into a
  local channel before anything is pushed.
- Not here: an upstream issue (maintainer decision, 2026-12-03); dropping
  attestations on macOS.

prefix.dev documents a trusted publisher by repository, workflow filename and
environment, not which token claim it compares (`workflow_ref`, the caller,
or `job_workflow_ref`, the called workflow). The channel therefore lists both
`release.yml` and `conda.yml`, environment `conda`: a dispatch of `conda.yml`
matches the second, a call from `release.yml` matches either.

## Plan

1. This pull request: `conda.yml`, the `conda` job of `release.yml` calls it,
   `docs/RELEASE.md`.
2. The maintainer adds the `conda.yml` publisher on prefix.dev (Settings,
   Repository Access).
3. After the merge, dispatch `conda.yml` with `v0.14.1`: the Linux and
   Windows packages are skipped, the macOS ones published with their
   attestations. That run is the check. (It failed on win-64, see Learnings:
   0.14.1 goes out again as build 1 on all five platforms.)

## Links

- [A short release](2026-11-22-a-short-release.md)
- [The release pushes after the builds](2026-11-21-release-pushes-after-the-builds.md)

## Learnings

- The first dispatch on `v0.14.1` (run 47112937234) built and tested both
  macOS packages, then failed on win-64 at the recipe's `oxoffice --version`:
  the launcher pip writes names the build machine's Python, and nothing
  rewrites a path inside a Windows `.exe`. Every win-64 package was shipped
  that way, since `rattler-build publish` had never run the recipe's tests
  (#896). The recipe now declares the command in `entry_points`, `build.py`
  removes pip's launcher, and the build number goes to 1.
- `conda.yml` therefore takes the recipe from the ref it runs on, not from
  the tag: a fix of the packaging reaches a release already out, as a new
  build. A `dry_run` input builds and tests on every platform without
  uploading, to check such a fix on its branch.
