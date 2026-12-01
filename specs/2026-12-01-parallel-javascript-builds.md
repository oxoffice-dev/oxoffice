---
date: 2026-12-01
status: accepted
scope: ci
---

# The JavaScript checks of CI: two builds side by side

## Context

A pull request that can break the JavaScript package (a crate the bindings
are built from, the lock file, the scripts, the page, the workflows) runs the
job "JavaScript package and demo" and, after it, "Demo page in WebKit"
([the package's spec](2026-12-01-javascript-package-and-demo.md)). Most pull
requests touch a core crate, so most run them, and the pair is the critical
path of the CI: every Rust and Python test job is done in about 6.5 minutes.
The one job builds three things one after the other:

| Step | #843, cold cache | main, warm cache |
| --- | --- | --- |
| Build the package (three modules, wasm-opt, npm pack) | 271 s | 189 to 205 s |
| Build the CLI for the reference PDFs (`--profile scaling`) | 156 s | 48 to 50 s |
| Smoke test (with a debug build of a `oxoffice-layout` example) | 38 s | 25 to 28 s |
| Build the Python package for the samples (maturin) | 103 s | 59 to 62 s |
| Demo page in Chrome (samples, site, check) | 46 s | 30 to 49 s |
| Job | 646 s | 381 to 425 s |
| Demo page in WebKit, after it | 87 s | 54 to 166 s |
| **From the start of the run to the end of WebKit** | **12.3 min** | **7.3 to 9.9 min** |

Pull request #843 (run 46726595018) restored no cache: its runner had Rust
1.100.1 installed beside the pinned toolchain, main's runners 1.100.0, and
rust-cache puts every installed toolchain in its key; until main saves under
the new key, every pull request builds cold. The warm column is main runs
46729156945 and 46639853317. Each cache saves on main only
([an earlier spec](2026-11-21-faster-build-job.md)); `js-package` held the
WebAssembly and the native builds together, 492 MB.

The maintainer's decision of 2026-12-01: keep every check on every pull
request that runs them today, and shorten the path by building in parallel.

## Decision

1. **The scope moves into `plan`.** The step that decides whether the
   JavaScript jobs run (the same script, the same list of paths) runs in the
   `plan` job, which now checks out the two last commits; its output `js`
   gates the jobs below. No job of its own: one more job would wait for a
   runner too.
2. **Two builds side by side, started with the test jobs:**
   - `js-package` ("JavaScript package build"): `scripts/build_js_package.py`,
     with the `js-package` cache (saved by main, WebAssembly only from the
     next key change on), uploads the tarball.
   - `js-native` ("JavaScript reference CLI and samples"): the CLI
     (`cargo build --profile scaling -p oxoffice-cli`), the list of the
     bundled fonts its example prints, the wheel, and the samples of the page
     made with it; uploads the three.
3. **The CLI and the wheel stay in one job, not two.** Together they take
   about 110 s warm, less than the package build beside them, and they share
   their workspace crates (same profile): split, each would pay its own
   start, checkout and cache restore (about 30 s and 300 MB) for no gain on
   the path, and take one more runner of the account's 20. The wheel is built
   as the Python test jobs build it (their Python 3.12, their command), so
   the job reads their `test` cache, saved by main, and adds no cache to the
   10 GB.
4. **One short job then checks**, under the old name "JavaScript package and
   demo": it downloads both, runs the smoke test (byte-for-byte PDFs against
   the CLI, the packed fonts against the native list), builds the site with
   the samples made above, runs the Chrome check and uploads the site. It has
   no Rust: `scripts/js_package_smoke.py --native-fonts FILE` reads the list
   the native job wrote instead of running `cargo run -p oxoffice-layout
   --example bundled_font_files` (the default, which the release keeps).
5. **WebKit follows that job**, as today.

Not done:

- WebKit beside the Chrome job (it needs the site only, which it could build
  from the two artifacts): about a minute less, one site built twice. Only if
  the tail stays the longest part.
- The reference PDFs from the wheel's `oxoffice` command instead of a native
  CLI: one build less, but another check than today's.
- The toolchain of the runner image in rust-cache's key, which turns every
  cache cold at each image update until main saves: a CI-wide question, not
  this one.

Jobs: a pull request that runs them has 18 jobs in `ci.yml` instead of 16
(plus "Conventional title"), 17 at once at most before `plan` and the
smoke jobs end, under the account's 20 concurrent jobs; two pull requests
at once already queue today. A push to main already runs more than 20 jobs.

## Plan

One pull request: `ci.yml`, the `--native-fonts` option of
`scripts/js_package_smoke.py`, this spec, the CI section of
`docs/DEVELOPMENT.md`. It touches `ci.yml`, so its own CI runs the new jobs:
the measurement is that run, with each build job's log showing whether its
cache was restored, against the numbers above.

## Outcome

To be measured on the pull request.

## Links

- [A JavaScript package at every release, and a web demo](2026-12-01-javascript-package-and-demo.md)
- [A faster CI for pull requests](2026-11-28-faster-pull-request-ci.md)
- [A faster build job](2026-11-21-faster-build-job.md)
