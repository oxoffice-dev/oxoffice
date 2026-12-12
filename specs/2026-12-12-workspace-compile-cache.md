---
date: 2026-12-12
status: accepted
scope: ci
---

# A compile cache that holds the workspace's crates

## Context

A CI run takes about six minutes where the goal is five (#1000). Every job
that builds compiles the workspace's own crates again: the cache holds the
third-party crates only (`Swatinem/rust-cache` drops the workspace's).

Measured on GitHub's runners (4 vCPU Linux), workspace crates cold, the
selection and profile of the Rust shards (`--cargo-profile scaling --lib
--test '*'`), with `-Ztime-passes`:

- **Linking is not the cost.** 381 CPU-s of `rustc` for about 113 s of wall:
  libs 193, unit-test recompiles of each crate 141, integration tests 47.
  Linking is 10.4 CPU-s of it (2.7 %); 53 test binaries; rust-lld (LLD 22) is
  already the default. mold 118 s, GNU ld 129 s, `strip = symbols` 113 s,
  `codegen-units` 16 or 64 109 and 111 s, against a base of 113 s. Windows
  link.exe is 14 % of the CPU and lld-link saves under 1 s of wall; macOS lld
  saves nothing. No debuginfo is built.
- **The build is CPU-bound** (381 CPU-s / 4 = 95 s of 113 s), and its critical
  path (the `oxoffice-docx` library, then its integration tests) is about as
  long: splitting a crate would not help unless it cut CPU.
- **A touched crate, rebuilt with everything else warm** (Linux, 4 vCPU):
  a leaf 4 s, `oxoffice-docx` 51 s of 114 s, `oxoffice-docx-oxml` 76 s,
  `oxoffice-core` 107 s. 38 of the last 40 merged pull requests touch
  `oxoffice-docx`.

So the only lever worth more than a few seconds is to not compile again what
a change does not reach.

## Decision

1. **One cache holds the `scaling` build folder with the workspace's crates**
   (third-party included), restored by every job that builds the tests or the
   wheel, saved by the filling Python leg of a run on `main` after both
   builds (`.github/actions/workspace-cache`). It replaces the
   `Swatinem/rust-cache` caches `test` and `system`. Its name holds the OS,
   the architecture, the toolchain, `Cargo.lock` and every `Cargo.toml`, the
   workflow, the crates of the
   workspace and the crates with system tests (a different selection means
   different features of the third-party crates), the leg and the commit; a
   restore takes the newest cache of the same name up to the commit.
2. **Freshness does not rest on the date of a checkout** (every file is dated
   now, so cargo would rebuild everything). `scripts/ci_source_dates.py`
   writes the content hash of every tracked file next to the artifacts; after
   a restore, a file with the hash of the cached build is dated 2001-01-01,
   older than any artifact, and a changed, new or removed one (and its
   directory) keeps the date of the checkout. Cargo's own comparison then
   rebuilds exactly the crates that depend on a changed file. Plain stable
   cargo, no `-Z` flag and no `RUSTC_BOOTSTRAP` (which would switch the
   third-party crates to their nightly code paths).
3. **Why a stale artifact cannot pass.**
   - A file is dated old only when its bytes are those the artifacts were built
     from; any other file is dated now, newer than every artifact.
   - Cargo's fingerprint (compiler version, flags, features, profile, the
     fingerprints of the dependencies) still decides per crate, whatever the
     name of the cache says.
   - A script that does not run, or a cache without a manifest, dates nothing:
     every crate is rebuilt. The failure is slow, never green on old code.
   - Inputs git does not track: the save step refuses to write the manifest
     when a dependency file of the build lists a file of the checkout that git
     does not track (audit at the time of writing: 1,093 inputs, none
     untracked; the only build script, that of `oxoffice-cli`, reads its own
     tracked `limitations/` folder and `OUT_DIR`; no `option_env!`).
   - A deleted or renamed source file stays in the dependency file of its
     crate, and cargo rebuilds the crate (checked: `E0583`, not a stale
     build).
   - A unit that a run did not ask for (a leg that stopped building it) keeps
     its artifact from older sources while the manifest records the new
     files, which a later run would call fresh. Two guards. The name of the
     cache holds `Cargo.lock`, every `Cargo.toml`, the workflow and the
     crates of the legs, so the graph of units a lineage of caches builds
     never changes: every run that saves asks for every unit. And the save
     step removes the fingerprint of a unit whose source file is newer than
     its build stamp (cargo's own test), so that it is built again
     (`test_a_unit_that_this_run_did_not_build_is_forgotten...`, and on a real
     checkout: media changed while only another crate is built, then built
     in the next run: recompiled).
   - Only runs on `main` save; a pull request restores. A build that saved
     is a complete one (the save step runs after both builds succeeded).
4. **Size.** Per saved set: Linux 629 MB (the Rust tests) and 384 MB (the
   wheel) measured separately, macOS 505 MB, Windows 509 MB; together in the
   shared cache about 0.8 GB on Linux. `main` keeps the newest two caches of
   each name and deletes the rest, and the `rust-cache` caches `test` and
   `system`, which nothing restores any more: at most about 4 GB of the 10 GB
   of the repository, replacing about 1.8 GB per `Cargo.lock` generation.
5. **Test binaries nothing needs.** The 12 crates whose `src/` holds no test
   get `[lib] test = false` (no unit-test compile of crates such as
   `oxoffice-pptx`, 52k lines): 8.4 CPU-s here, about 17 on a runner.
   `scripts/check_test_targets.py` (lint) fails when such a crate gets a
   test, so that it is never skipped unseen.

What we do not do: share one build between the shards with `nextest archive`
(by arithmetic the wall rises by about 35 s: the build, then an upload and a
download of about 0.5 GB, before any test), change the linker or the profile
(measured: nothing), mtimes from commit dates (a commit dated before the cache
would reuse a stale artifact).

## Plan

One pull request: the script and its tests, the action, `ci.yml` and
`full-checks.yml`, the 12 manifests and their check, `docs/CI.md`. A full
review (a cache that could give a green on old code). Measured after merge on
two warm runs of `main`, job by job; the JavaScript package build
(`wasm` profile, LTO) keeps its own cache and is looked at separately.

## Links

Issue #1000; the one-suite spec of 2026-12-11; the rust-cache key spec of
2026-12-01.
