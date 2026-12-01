---
date: 2026-12-01
status: accepted
scope: ci
---

# CI: Rust caches that outlive runner image updates, and a timeout on every job

## Context

**The cache key follows the runner image.** `Swatinem/rust-cache` (v2.9.3)
builds the environment part of its key from the `rustc -vV` of every
toolchain `rustup toolchain list` shows, plus the `CARGO*`, `RUST*` and
compiler variables. Our builds use the toolchain of `rust-toolchain.toml`
(1.97.1), but the GitHub images also carry a stable Rust of their own. When
an image moves from 1.100.0 to 1.100.1, every key changes, nothing is
restored, and each job builds cold until a run on main saves under the new
key. Images roll out over hours, so one run can mix both:

- Pull request #843 (run 46726595018): every cache missed, and the
  JavaScript job took 646 s against 381 to 425 s warm (12.3 minutes to the
  end of WebKit against 7.3 to 9.9).
- Main run 46745649680, the first after #844: "JavaScript reference CLI and
  samples" ran on an image with 1.100.1, found no cache and took 402 s
  (215 to 266 s warm). In the same run, the package build and the first
  Linux Rust shard ran on 1.100.0 and restored theirs.

**No job has a timeout.** The default is six hours. On 2026-12-01, "Demo
page in WebKit" usually took 52 to 107 s. But its `apt` download of
WebKit's system libraries (137 MB) crawled on 4 of 19 attempts: one ended
at 1402 s, and three were cancelled at 407, 865 and 930 s. #856 then
removed that job from CI and the release. The class stays: nothing bounds
a stalled download or a hung test in the other jobs.

## Decision

1. **One toolchain on the runner.** A composite action,
   `.github/actions/pinned-rust`, replaces the
   `rustup show active-toolchain` step before each of the nine
   `rust-cache` steps (six in `ci.yml`, three in `full-checks.yml`). It
   installs the pinned toolchain as before, then uninstalls every other
   toolchain. The environment hash then holds 1.97.1 and the variables only.
   The key changes when `rust-toolchain.toml`, `Cargo.lock` or a manifest
   changes (rust-cache hashes those into the last part of the key), not
   when GitHub updates an image. Jobs without a Rust cache (the release,
   the full checks' `stack`) keep their step. The action must not be
   named `rust-toolchain`. rust-cache hashes every `**/rust-toolchain` it
   finds, and a directory of that name brings its `action.yml` into every
   key. The first run of this pull request showed it.
2. **A timeout on every job of `ci.yml`**, well above its longest normal
   run over the 112 green runs among the last 140, a cold cache included:

   | Jobs | Longest seen | Timeout |
   | --- | --- | --- |
   | The Rust and Python tests (every platform, main included) | 1841 s (`Python tests (macos-latest, 2/3)`, main run 46505627065: its wheel took 21 minutes to build cold) | 60 min |
   | Lint, Timings, the two JavaScript builds | 634 s (lint, cold, on this pull request) | 30 min |
   | "JavaScript package and demo" | 96 s since #844 (798 s as the single job before it) | 10 min |
   | Plan | 10 s | 5 min |

   The first version of this spec looked at 16 runs only (longest 564 s)
   and gave the tests 30 minutes. The review found the 1841 s run: main's first run after
   the merge builds cold on every platform, five macOS jobs at once, so
   the tests get an hour. That still bounds a stall at one hour instead of
   six.

Not done:

- `add-rust-environment-hash-key: false`: in v2.9.3 it drops the
  `Cargo.lock` hash too. The key would never change, and the cache would
  never be saved again.
- A fresh `RUSTUP_HOME` holding the pinned toolchain only: `RUSTUP_HOME` is a
  `RUST*` variable, so its path would enter the hash. More moving parts for
  the same result.
- Timeouts in `full-checks.yml` and `release.yml`: they run on demand,
  with someone watching.

## Plan

One pull request: the action, the nine call sites, the timeouts, the CI
section of `docs/DEVELOPMENT.md`, this spec. Its own CI shows the effect:

- Every `rust-cache` step logs one toolchain under "Cache Key", on Linux,
  macOS and Windows. Nothing is restored, since the keys are new.
- The cost of the uninstall on each platform.
- The cold jobs end under their timeouts.

After the merge, main's first run saves the new keys (one cold run). The
next pull request restores them with a full match.

## Outcome

Measured on this pull request. Every key is new, so both runs built cold:

| | Run 46753468555 (head 85c850aa) | Run 46756236463 (head 4bdc9b6f) |
| --- | --- | --- |
| Toolchains in "Cache Key", Linux, macOS, Windows | 1.97.1 only | 1.97.1 only |
| The toolchain step | 7 to 14 s | 9 to 14 s |
| Files of the key besides the manifests | `.cargo/config.toml`, the action's `action.yml`, `Cargo.lock`, `rust-toolchain.toml` | `.cargo/config.toml`, `Cargo.lock`, `rust-toolchain.toml` |
| Longest job (Rust smoke, Windows; timeout 30 min) | 659 s | 694 s |
| End of the run | 12.4 min (WebKit included) | 11.8 min |

- Each job uninstalled the image's stable toolchain (`stable-x86_64-unknown-linux-gnu`, `stable-aarch64-apple-darwin`, `stable-x86_64-pc-windows-msvc`). The step took no longer than `rustup show active-toolchain` did before: 9 to 14 s on run 46741366048.
- The lockfile part of the key is `fd054876` again, the same as main's: once renamed, the action is out of the key's files.
- Cold, every job stayed under half its timeout: lint 627 and 634 s, the Linux Rust shards at most 602 s, the JavaScript builds 283 to 406 s, the JavaScript check 74 s. These are pull request runs, where macOS and Windows run the smoke only. The full suites of main, cold on every platform, were not measured here.
- Still to check after the merge: main's first run (cold, full suites) ends under its timeouts and saves the new keys, and the next pull request restores them with a full match.

## Links

- [The JavaScript checks of CI: two builds side by side](2026-12-01-parallel-javascript-builds.md)
- [A faster build job](2026-11-21-faster-build-job.md)
- [A faster CI for pull requests](2026-11-28-faster-pull-request-ci.md)
