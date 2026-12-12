# CI

How the workflows are built and why, for whoever changes them or reads a red
run. What a pull request needs is in [DEVELOPMENT.md](DEVELOPMENT.md#the-loop).

- Pin every GitHub Action by its full commit SHA, with the tag as a comment:
  `uses: actions/checkout@<sha> # v7.0.1`. Never a bare tag or branch.
- Python tools used by CI live in `.github/requirements/*.in` and are
  compiled with hashes: `uv pip compile --universal --python-version 3.12
  --generate-hashes X.in -o X.txt`, installed with `pip install
  --require-hashes -r X.txt`.
- **One CI for pull requests and main** (`ci.yml`): the same jobs run on
  every pull request, drafts and stacked ones included, every push to
  `main` and every dispatch. Each job is meant to end in under five
  minutes ([the spec](../specs/2026-12-11-one-suite-under-five-minutes.md)).
  - **Lint** is two jobs side by side: "Format and clippy", and "Licences,
    WebAssembly, PowerPoint without render" (the WebAssembly bindings build
    the facade, so an edit must not need the rendering crates).
  - **Linux runs the whole suites**, each split into shards that run side by
    side. The Rust tests run with cargo-nextest in 5 shards (`--partition
    hash:N/5`, by test name, the tests of one binary included;
    `.config/nextest.toml`) and a `render` leg: the `render::` tests run
    together in one libtest process that renders the corpus once, not once
    per test. The Python tests run in 6 shards (`OXOFFICE_SHARD=N/6`,
    `conftest.py`: a test goes to the shard its id's checksum picks) and
    three legs for the two guide files, which the shards leave out: they
    are a few long tests, one runs every block of a guide, and in a shard
    one of them would be that shard's floor. The Word examples are a leg,
    the rest of that file another, the output page the third. Python
    legs run `pytest -n auto --dist worksteal`
    (pytest-xdist, one worker per CPU, an idle worker taking the tests
    queued behind a long one). Every Python shard builds the wheel itself.
    The legs are written in the `matrix` of the `rust` and `python` jobs,
    so that they start with the run and wait for no job;
    `scripts/check_ci_legs.py`, a step of the lint job, refuses shards
    that are not whole and a guide file with no leg.
  - **macOS and Windows run the system tests on every commit**, on a build
    made there: the Rust tests in `mod system` blocks plus the stack tests
    (`cargo nextest run --profile system`, in `.config/nextest.toml`; the
    leg builds only the crates that hold a `mod system` block,
    `scripts/system_crates.sh`, and fails under a floor of 57 tests: 59 on
    macOS, 57 on Windows, where two are for Unix only), and the Python tests
    marked
    `system` (`pytest -m system`: the test files named in the `SYSTEM` list
    of `conftest.py`; a name that is no file is refused). They reach the
    operating system: files and paths, the command line as a process, the
    stack of a thread, system fonts, error mapping. A Rust test is one
    because of where it sits, a Python test file because the list names it
    ([TESTING.md](TESTING.md#system-tests)).
  - **`whole`** (a dispatch input, also how `full-checks.yml` calls
    `ci.yml`) runs only the whole Rust and Python suites on macOS and
    Windows, in shards (2 and 3 on macOS, 3 and 4 on Windows, each platform
    with the guide legs), and nothing else. For a change to platform
    code:
    `gh workflow run ci.yml --ref BRANCH -f whole=true`.
  - **The JavaScript package and the demo page** run when the `scope` job's
    `js` output says so (the paths in [JAVASCRIPT.md](JAVASCRIPT.md), every
    push to `main`; a pull request that touches none of them only runs the
    wasm32 `cargo check` of the `checks` job): three builds side by side, `js-package` (the three
    WebAssembly modules, post-processed side by side in
    `scripts/build_js_package.py`; its own cache), `js-reference` (the CLI
    for the reference PDFs and the font list) and `js-samples` (the wheel
    and the samples of the page), both on the `test` cache they only read,
    then two checks side by side:
    the smoke test of the packed tarball against that CLI, and the demo
    page in Chrome. The builds hand their output on as artifacts; the CLI
    and the wheel build in two jobs because in one they outlast the package
    build. See
    [the spec](../specs/2026-12-01-parallel-javascript-builds.md).
  - **The budget**: the `budget` job ("Five-minute budget") lists the
    duration of every job of the run on the run page and writes a warning
    for each job over 300 seconds. It never fails a run, and a timeout is
    not the budget.
  - Tests build without debug assertions (`--profile scaling`). Debug
    assertions run in every local debug build and `cargo test`, in the
    PowerPoint tests without `render` of the second lint job, and in the
    full checks (the Rust tests but the writings walk, and the Python tests
    of the Word edits made in place).
  - The scaling tests count bytes in the Python jobs, on a wheel built with
    `--features alloc-counter` (see
    [TESTING.md](TESTING.md#scaling-tests)).
  A push to `main` runs in full, beside the runs before it, so every merge
  has its own verdict. See
  [the spec](../specs/2026-11-28-faster-pull-request-ci.md) and
  [the earlier one](../specs/2026-11-22-one-ci-for-pull-requests-and-main.md).
- **The suite stays under five minutes a job.** When the budget job warns
  for a job on several runs, add a shard (the `matrix` of its
  job) or make the tests cheaper. A test leaves the per-commit suite only
  with a spec that says what replaces it.
- **The full checks** (`full-checks.yml`, "Full checks", about 25 minutes,
  no schedule) hold what a commit does not run, on Linux but for the last
  set:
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
    `ci.yml`;
  - the scaling tests in their timed mode (`OXOFFICE_SCALING=timed`, `-n 0`,
    two shards of about 9 minutes): the CI counts the bytes every call
    allocates and does not see a cost that grows in time and allocates
    nothing, the clock does ([TESTING.md](TESTING.md#scaling-tests));
  - the stack of a release-profile wheel over the whole corpus;
  - the whole Rust and Python suites on macOS and Windows (`ci.yml` called
    with `whole`).

  The render is the same bytes on every platform and the walks are
  platform-free, so macOS and Windows run the whole suites and no more.
- **The full checks do not grow.** Their budget is about 23 minutes a
  job on an ordinary runner (a slow one takes up to 27, for the unchanged
  jobs too); a set added to them takes the place of another or runs a
  sample, and the pull request that adds one says which, with the timings
  of a run on its branch. Before splitting a job, look at what it computes
  twice and at the `opt-level` of its build.
- **When they run**: the release runs them as a gate, beside its build
  jobs ([RELEASE.md](RELEASE.md)); and on dispatch on any branch or tag,
  for a pull request whose change the CI of a commit does not cover (a
  change to the corpus walks, a snapshot, the render), or on `main` between
  two releases: `gh workflow run full-checks.yml --ref REF`. On a pull
  request, dispatch them once it is ready for review, beside the review:
  the push that answers the review dispatches them again only if it
  changes what only they cover. A timed test that fails on a shared runner
  is noise until it fails again, locally or in a second run. To find the
  commit that broke it, push a branch at each candidate commit and run it
  there.
- **Merge only once `gh pr checks` is all green**: `main` requires no status
  check, so nothing stops a merge whose macOS or Windows run is red or still
  queued. Those two run the system tests, not the whole suites, so a
  failure only one platform shows outside them surfaces at the release (or
  with `-f whole=true`), and a red CI run on `main` opens no issue: whoever merged watches the run on `main`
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
  full checks restore them and save nothing. The cache is the `scaling`
  build folder, the workspace's crates included, so that a pull request
  rebuilds only the crates its change reaches and the ones that depend on
  them (`.github/actions/workspace-cache`, `scripts/ci_source_dates.py`,
  [the spec](../specs/2026-12-12-workspace-compile-cache.md)). One leg a
  platform holds the build of the wheel and of the tests: `test` on Linux
  (the whole workspace), `system` on macOS and Windows (the crates of the
  system tests: fewer crates selected means other features of the
  third-party crates). Its name holds the OS, the toolchain, `Cargo.lock`,
  every `Cargo.toml`, the workflow, the crates and the commit (a change to a
  manifest or to the workflow starts a cache from nothing, once); a run restores the newest one
  of its leg. The
  filling Python leg on `main` (the first shard on Linux, the system leg on
  macOS and Windows) compiles the Rust tests right after its wheel, and saves
  once both builds have succeeded; the `cache-prune` job keeps the two newest
  of each leg. It asks for `actions: write`, and a called workflow cannot
  hold more than its caller grants, even for a skipped job: each link of
  `release.yml` -> `full-checks.yml` -> `ci.yml` grants it, or the run
  fails at startup. A checkout dates every file now, which makes cargo
  rebuild
  everything: the restore step dates a file whose content is the cached
  build's at 2001-01-01, and leaves the others at the checkout (a changed
  file is always newer than the artifacts, so a cache can be slow and never
  stale). A pull request that saved would write about 2 GB of caches that only
  its own later runs could read: five of them would fill the 10 GB of the
  Actions cache and evict `main`'s.
- **A crate with no unit test builds none** (`[lib] test = false`), and
  `scripts/check_test_targets.py` (lint) fails when such a crate gets a
  `#[test]`.
- **The cache key changes only with the code**: `Swatinem/rust-cache`
  (the lint and checks jobs, the JavaScript build) hashes the version of
  every installed toolchain, and the runner images carry a stable Rust of
  their own, so every job that restores a Rust cache first installs the
  toolchain of `rust-toolchain.toml` and removes the others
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
- **Python tests run in parallel**, so a test writes only under `tmp_path`
  (or `tmp_path_factory`). The scaling tests run in them like the others:
  they count allocated bytes, which the load of the runner does not change.
- On macOS the test jobs set `MACOSX_DEPLOYMENT_TARGET=11.0`, the value
  maturin builds the wheel with, meant to let `cargo test` share the units
  both builds have in common. On a warm run it did not: the workspace
  crates still compile twice (their features differ, and on macOS
  something not found yet), see
  [the spec's outcome](../specs/2026-11-21-faster-build-job.md#outcome).
- Dependabot opens the monthly updates. Review them like any change: the
  maintainer, or the agent that merges them, answers the review's findings.
