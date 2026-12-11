# CI

How the workflows are built and why, for whoever changes them or reads a red
run. What a pull request needs is in [DEVELOPMENT.md](DEVELOPMENT.md#the-loop).

- Pin every GitHub Action by its full commit SHA, with the tag as a comment:
  `uses: actions/checkout@<sha> # v7.0.1`. Never a bare tag or branch.
- Python tools used by CI live in `.github/requirements/*.in` and are
  compiled with hashes: `uv pip compile --universal --python-version 3.12
  --generate-hashes X.in -o X.txt`, installed with `pip install
  --require-hashes -r X.txt`.
- **One CI for pull requests and main** (`ci.yml`): every pull request,
  drafts and stacked ones included, every push to `main` and every
  dispatch run lint (with the WebAssembly check and the PowerPoint tests
  without the `render` feature: the WebAssembly bindings build the facade,
  so an edit must not need the rendering crates), the Rust tests, the Python
  tests (the scaling tests count bytes in them, on a wheel built with
  `--features alloc-counter`, see [TESTING.md](TESTING.md#scaling-tests)). Tests build
  without debug assertions (`--profile scaling`). Debug assertions run in
  every local debug build and `cargo test`, in lint's pptx tests without
  `render`, and in the full checks (the Rust tests but the writings walk, and
  the Python tests of the Word edits made in place).
  - **Rust tests and Python tests are separate jobs, each split into
    shards** that run side by side: the Rust tests with cargo-nextest
    (`--partition hash:N/3`, by test name, the tests of one binary
    included; `.config/nextest.toml`; on Linux without the `render::`
    tests, which run together in a fourth leg, one libtest process that
    renders the corpus once, not once per test), the Python tests with
    `OXOFFICE_SHARD=N/4` (`conftest.py`: a test goes to the shard its
    id's checksum picks). Every Python shard builds the wheel itself.
    The number of shards is in the `plan` job of `ci.yml`.
  - **On a pull request, Linux runs the whole suites** (the Rust jobs
    take 3 to 5 minutes, the Python shards about 3 to 4), **macOS and Windows a
    smoke** each: the system tests, the Rust tests that reach
    the operating system (`cargo nextest run --profile system`, the profile
    is in `.config/nextest.toml`: files and paths, the command line as a
    process, the main thread's stack, system fonts, the clock, the system
    math library). A test is one because it sits in a module named
    `system` (see [TESTING.md](TESTING.md)), not because a list names it,
    and a few Python test files, on a wheel built there. A pull request
    took 6.9 minutes on the run that measured it (17 to 20 before),
    bounded by the Linux Rust shards, then lint (5.5 minutes).
  - **On every push to `main`, the whole suites run on Linux, macOS and
    Windows**, sharded the same way (macOS in at most 5 jobs, the org's
    cap on concurrent macOS jobs): a failure that only one platform shows
    outside the smoke shows there, after the merge. No test run is
    scheduled.
  - **The JavaScript package and the demo page** run when the `plan` job's
    `js` output says so (the paths in [JAVASCRIPT.md](JAVASCRIPT.md), every push
    to `main`): two builds
    side by side, `js-package` (the WebAssembly modules, its own cache) and
    `js-native` (the CLI for the reference PDFs, the font list, the wheel and
    the samples of the page, on the `test` cache it only reads), then "JavaScript package and
    demo" (the smoke test of the tarball against that CLI, the site, the
    Chrome check). The builds hand their output
    on as artifacts; the CLI and the wheel share one job because together
    they are shorter than the package build. A pull request that runs them
    took 6.9 and 8.2 minutes on the runs that measured it (7.3 to 9.9
    before, with a warm cache), about as long as the Linux Rust shards. See
    [the spec](../specs/2026-12-01-parallel-javascript-builds.md).
  A push to `main` runs in full, beside the runs before it, so every merge
  has its own verdict. See
  [the spec](../specs/2026-11-28-faster-pull-request-ci.md) and
  [the earlier one](../specs/2026-11-22-one-ci-for-pull-requests-and-main.md).
- **The full sets run on demand** (`full-checks.yml`, "Full checks", about
  25 minutes, no schedule), on Linux but for one job:
  - the Rust tests under debug assertions, with the whole render corpus and
    every producer's copy in the workflow walks, in one job built at
    `opt-level` 1 (the jobs of `ci.yml` build at 0): under debug assertions
    the tests compute more than the build does;
  - the writings walk, without debug assertions (they check the whole
    document at every edit), each Word document in three of the nine writings
    ([TESTING.md](TESTING.md#writings-tests));
  - the Python tests of the Word edits made in place, on a wheel with debug
    assertions: the checks of the bindings (every kept handle names its
    element) and the tests that make a publication fail on request run
    nowhere else. The other Python tests run on a wheel without them in
    `ci.yml` (a sample on a pull request, the whole suites on main);
  - the scaling tests in their timed mode (`OXOFFICE_SCALING=timed`, `-n 0`,
    two shards of about 9 minutes): the CI counts the bytes every call
    allocates and does not see a cost that grows in time and allocates
    nothing, the clock does ([TESTING.md](TESTING.md#scaling-tests));
  - the stack of a release-profile wheel over the whole corpus.

  The render is the same bytes on every platform and the walks are
  platform-free, so macOS and Windows run the tests in `ci.yml` only.
- **The full checks do not grow.** Their budget is about 23 minutes a
  job on an ordinary runner (a slow one takes up to 27, for the unchanged
  jobs too); a set added to them takes the place of another or runs a
  sample, and the pull request that adds one says which, with the timings
  of a run on its branch. Before splitting a job, look at what it computes
  twice and at the `opt-level` of its build.
- **When to run them**: before a release ([RELEASE.md](RELEASE.md)), and
  on a pull request whose change the CI of pull requests does not cover: a
  change to the corpus walks, a
  snapshot, the render. Run it on a branch or
  a tag with `gh workflow run full-checks.yml --ref BRANCH`; to find the
  commit that broke it, push a branch at each candidate commit and run it
  there. On `main` with `-f report=true`, a failure opens or comments one
  issue labelled `ci-full-checks`, closed by the next green reporting run;
  whoever sees it fixes it the same day. Another workflow can call it with
  `workflow_call`, granting `issues: write`.
- **Merge only once `gh pr checks` is all green**: `main` requires no status
  check, so nothing stops a merge whose macOS or Windows run is red or still
  queued. The smoke of those two is not the whole suites, so a failure only
  one platform shows lands on `main` by design, and a red CI run on `main`
  opens no issue: whoever merged watches the run on `main`
  (`gh run list --branch main`) and fixes a red one the same day.
- **A change of base to `main` runs nothing**, whether GitHub moves a stacked
  pull request when its base merges or the author changes it by hand. Push a
  new commit, or close and reopen the pull request, so that its last run is
  on its current base.
- The examples of
  [oxoffice-skills](https://github.com/oxoffice-dev/oxoffice-skills) are
  tested by that repository's CI, against the release the skills pin and
  every way they document to install it. To try a change here before it
  ships, run the example steps of its `tests/README.md` (not
  `check_install.py`, which checks the released packages) with a wheel
  built here installed in place of the pinned release. A change that breaks one says so in its pull
  request, and the skills follow at the next release.
- **Rust caches are saved by runs on `main` only** (pushes, a dispatch on
  `main`), even when a test fails after the compile; pull requests and the
  full checks restore them and save nothing. One key, `test`, holds the
  third-party crates of the wheel build and of the test build; on a key
  miss, the first Python shard of each platform on `main` compiles the Rust
  tests right after its wheel, so that it saves both, and only once both
  builds have succeeded. A new pull request used to save
  about 2.25 GB of caches that only its own later runs could read: five of
  them filled the 10 GB of the Actions cache and evicted `main`'s.
- **The cache key changes only with the code**: `Swatinem/rust-cache`
  hashes the version of every installed toolchain, and the runner images
  carry a stable Rust of their own, so every job that restores a Rust cache
  first installs the toolchain of `rust-toolchain.toml` and removes the others
  (`.github/actions/pinned-rust`). The key then changes with
  `rust-toolchain.toml`, `Cargo.lock` and the manifests, not with an image
  update. See
  [the spec](../specs/2026-12-01-rust-cache-key-and-job-timeouts.md).
- **Every job of `ci.yml` has a timeout** well above its longest normal
  run, a cold cache included (60 minutes for the Rust and Python tests, 30
  for the other builds, less for the short jobs): a stalled download or a
  hung test fails well before the default six hours. Run it again when the
  cause is the network.
- **Lint runs clippy without debug assertions** too (`cargo clippy
  --workspace --all-targets --all-features --profile scaling -- -D
  warnings`), on every pull request, drafts and stacked ones included:
  every crate and target on Linux, all features on, warnings denied. The
  test jobs build without debug assertions but only their own targets and
  features: an item under `#[cfg(debug_assertions)]` used or re-exported
  without the cfg, or crate-private code dead without it, fails here.
- **Python tests run in parallel** (`pytest -n auto`, pytest-xdist, one
  worker per CPU). A test writes only under `tmp_path` (or
  `tmp_path_factory`). The scaling tests run in them like the others: they
  count allocated bytes, which the load of the runner does not change.
- On macOS the test jobs set `MACOSX_DEPLOYMENT_TARGET=11.0`, the value
  maturin builds the wheel with, meant to let `cargo test` share the units
  both builds have in common. On a warm run it did not: the workspace
  crates still compile twice (their features differ, and on macOS
  something not found yet), see
  [the spec's outcome](../specs/2026-11-21-faster-build-job.md#outcome).
- Dependabot opens the monthly updates. Review them like any change: the
  maintainer, or the agent that merges them, answers the review's findings.
