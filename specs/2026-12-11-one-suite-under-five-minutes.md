---
date: 2026-12-11
status: accepted
scope: tests, ci
---

# One suite, every commit, under five minutes

## Context

The suite is the gate, and it no longer runs whole on a commit. A pull
request runs a part of it (median 6.7 min, p90 8.8, 18 jobs, 67 runner
minutes), `main` runs more (about 17 min, 26 jobs), and the rest waits for
`full-checks.yml` on demand (about 29 min). Three sets of rules, and the
checks that fail most are the ones a pull request never runs: release 0.6.0
shipped a scaling regression (#653).

Measured on the suite at `ed582a0d`:

- **A job has a floor.** Setup 30 s, then the build: 105 s for the Rust
  tests on Linux, 90 s for the wheel, 170 to 180 s on Windows and macOS,
  where the tests also run 1.7 to 1.8 times slower. Five minutes leaves
  165 s of Rust tests or 180 s of Python tests to a Linux job, and about
  50 s of Linux-equivalent tests to a Windows or macOS job.
- **Test time on Linux, 4 cores.** Rust 307 s in three shards, plus 66 s of
  render; Python 813 s in four shards (2,788 cases); timings 148 s.
- **The time is in a few tests.** Rust: 10 tests are 28 % of the time, 50
  are 51 %. Python: two files are 51 % (`test_docx_tracked_changes.py`, the
  class of every call, and `test_guide_examples.py`); twenty edit-in-place
  files are another 21 % for 2,142 binding lines of their own.
- **Nothing is hot.** A native profile of the costliest Python test is flat
  (core 41 %, docx-oxml 10 %, quick-xml 9 %, allocation 9 %): each test
  opens, saves and reads whole documents again, at `opt-level` 0. Compiling
  faster code does not pay: `opt-level` 1 costs 4.6 times the build for
  tests 2.6 times faster.
- **Pruning by line coverage is capped.** The two earlier prunes
  ([11-22](2026-11-22-a-smaller-test-suite.md),
  [11-28](2026-11-28-a-slimmer-test-suite.md)) cut 35 % of the CPU and a
  review had to restore about 15 assertions. A costly test always has lines
  of its own, so coverage never removes it; and nothing changed in how tests
  are added: 1,000 more Rust tests in two weeks, Python test functions from
  139 to 648 in three.
- **Platforms.** Over 290 pushes to `main`, the whole suites on Windows and
  macOS caught two Windows-only defects (a data file with CRLF, closed as a
  class by `.gitattributes`; an OS error mapped to the wrong Python
  exception) and none on macOS. 38 `cfg` sites depend on the platform, and
  about 45 source files of 700 touch the system (files, processes, the main
  thread's stack, fonts, the system math library). The rest is the same
  code on the three systems.
- **Python covers little that Rust does not**: 0.9 % of the library lines
  (11-28). The run-once pass of the scaling file shares 50,629 of its 52,851
  lines with the class matrix.

## Decision

One workflow, the same jobs on a pull request and on `main`, each under five
minutes; `full-checks.yml` goes. A check is in the suite or it does not
exist.

1. **Linux runs everything.** Rust in three jobs, the render leg folded into
   them; Python in four, three once its tests are lighter; each with its own
   build.
2. **Windows and macOS run the system tests**, on every commit: the tests
   that reach the system (files and paths, the CLI as a process, the main
   thread's stack, fonts, error mapping in Python, a few render pages for
   the math library, which no job checks there today). The group is a place
   in the tree (`tests/system`), not a list in the workflow, and the CLI
   tests link into one binary instead of 48, so these jobs build less.
3. **Scaling is counted, not timed**, for every call on every commit: the
   extension, built with a counting allocator, reports what a call allocates
   on a document of N and of 16 N paragraphs. Deterministic, so it runs in
   the ordinary Python jobs, and the quick and full sets disappear. The
   gate was to flag the three regressions of the past when put back, and
   it does, in bytes: `Run.add_picture` at `234d8703` 4.3 times from 25 to
   400 paragraphs (1.01 once fixed), `Run.add_break` at `992afe00` 9.5 times
   (1.06), `Settings.track_revisions` before #623 9.7 times (1.2), the last
   one missed by the timing under its 5 ms floor. The bound is a growth per
   added paragraph, 256 bytes; on `main` 208 of the 317 calls allocate
   exactly the same at both sizes, and about thirty grow under the old
   floor (the style setters copy the document, 24 KB a paragraph): they
   enter `GROWING`, strict, with one issue for the class. The count does not
   see a scan that allocates nothing; no regression so far was one.
4. **The debug cross-checks run on every commit**, in one job: a wheel built
   with debug assertions runs the every-call pass, and the Rust edit tests
   run under the same profile. They are the oracle of the edit route and
   were on demand.
5. **One pass over every call in Python**: the class matrix, the run-once
   pass and the allocation count share one registry and one set of
   documents. Python tests are for the binding (handles, publication in
   place, types, errors); what a call does to a document is tested once, in
   Rust.
6. **Restructure, never prune by coverage alone.** A test gets cheaper by
   doing less work for the same assertions (shared documents, smaller
   inputs, one corpus walk, tables). A test is deleted only when another
   makes the same assertions on the same input. Every such pull request
   shows the lines covered before and after and a sample of mutants killed
   before and after. A fixture may lose size (paragraphs, pixels, the
   number of probes), never a kind of content: a first pass that emptied
   the probes lost up to 5,000 native lines a file, and was undone.
7. **One level for render and writings**: what runs on a commit is the
   check. The `subset` and `full` switches go; the documents kept are those
   the measure shows to matter, chosen once, in the tree.
8. **The wheel the tests run is built with four crates optimised**
   (`oxoffice-docx-oxml`, `oxoffice-core`, `oxoffice-numfmt`,
   `oxoffice-opc`, `opt-level` 1): they hold 58 % of the time of the Python
   tests, which open and save documents all day. Measured: the Python tests
   run 1.5 times faster for about 20 s more build (one crate, docx-oxml).
   The Rust tests gain nothing from it (their time is in docx itself) and
   keep their profile.
9. **The budget is physical.** `timeout-minutes: 6` on every job, a
   per-test ceiling in nextest and pytest, and the slowest twenty tests in
   the job summary. Rules in `CLAUDE.md` and `docs/TESTING.md`: a regression
   is a row in a table, a new file needs a reason, and a pull request that
   pushes a job near its ceiling makes room first.

Not done: `opt-level` 1; a cache of the whole target directory (works, but a
docx change still rebuilds 70 %); whole suites on Windows and macOS on
`main`. For the first five releases the release workflow runs the whole
suite on the three systems against the release wheels, as a net under
decision 2; it goes if it catches nothing.

## Plan

Three pull requests, each reviewed, each keeping CI green; no guarantee is
dropped before its replacement runs.

| Pull request | Steps | Checked by |
| --- | --- | --- |
| **Rust** | The slowest tests do less work for the same assertions; one walk of the docx corpus for three checks; the 48 command line test files link as one binary | same assertions, a mutant for each check that moved, the set of checks unchanged (three corpus tests become one, a command line test is named after its file) |
| **Python** | The class matrix and the edit-in-place files do less work; allocation count for every call, timings and full scaling retired; the test wheel with four crates optimised | native lines covered before and after, the three regressions put back are flagged by the count |
| **CI** | `tests/system` in Rust and Python; the debug cross-check job; render and writings at one level; one workflow, `full-checks.yml` deleted, lint in two jobs, the JS job under 5 min, timeouts, release gates; rules and docs | the two Windows defects of the past fail the system tests, every platform `cfg` site is reached, a divergence planted in the edit route fails the cross-check job, three runs under 5 min on each job |

What the first measures say, before any pull request merges:

- The Rust jobs already fit (about four minutes); what is over five today is
  Python (5.4 min), lint (5.6), Windows and macOS, and JS.
- Doing less work for the same assertions gives little where the test is
  already at the cost of the library: the class matrix 9 %, the slow Rust
  tests 8 % of the Rust time (one test from 53 s to 3 on a smaller real
  document), the edit-in-place files 29 %. A prune by coverage would give
  12 % at most (1,934 of 2,569 Rust tests cover every line run).
- One binary for the command line tests: 44 s of linking down to 9.
- The guide tests stay as they are: every block and every command of the
  output page already runs once, and their time is that of the commands.
  One case per block was tried (390 cases for 18): the same CPU, and locks
  between workers to share the files. They gain from the test wheel only.
- The test wheel with four crates optimised (decision 8) is not taken. On
  CI the four Python shards spend 770 s in their tests and about 80 s each
  building the wheel. Tests 1.5 times faster save about 65 s a shard; the
  four crates at `opt-level` 1 cost 78 CPU seconds more to build, 35 to 60 s
  of a runner's time (estimated from the local build, not run on CI). A gain
  of 5 to 30 s a shard does not pay for a second profile and a second copy
  of the dependencies in the cache; one more shard gives more.
- The count stands where the clock stood, with two changes from decision 3:
  the documents are N and 4 N (the calls class the same at 16 N, measured on
  all 317), and the clock stays in a timed mode of the same tests
  (`OXOFFICE_SCALING=timed`), run by the release gate: a review planted a
  loop that allocates nothing in `Run.add_break`, which the count passes and
  the timed mode fails (176 ms against 25 ms). PowerPoint has 160 of its 250
  calls growing with the deck (3 to 41 KB a slide), which the 5 ms floor of
  the clock hid; they are named, in four bands with a ceiling each.
- The system tests derived from coverage around the system and math calls:
  49 Rust tests, 29 s on Linux, against 365 tests and 149 s for the smoke
  set of today, which runs 59 % of the lines of the system files.
- The docx tests cost 4.4 times more with debug assertions: the cross-check
  job is sized on that, and is the open design point with render and
  writings.

Open risks, said plainly: the Windows and macOS build floor leaves little
room, and the system tests are where five minutes may be missed first; the
debug cross-checks and the writings walk cost 12 to 25 minutes on demand
today, and what runs of them on every commit is not decided yet.

## Outcome

What the three pull requests built (#978, #989, #996), and where it differs
from the decision above. The measures decided each difference.

- **`full-checks.yml` stays, as a gate of the release.** Running the full
  sets on every commit was measured and not taken: every corpus copy and
  every writing cost 4,500 CPU seconds against 720 for what a commit runs
  (nine more Linux jobs); the debug cross-checks cost 4.4 times the docx
  tests (four or five more Linux jobs for Rust, six or seven for Python).
  A commit keeps the level it had. The full sets were a habit before a
  release: the release workflow runs them itself, beside its builds, and
  commits, tags and publishes nothing unless they are green. Decisions 4
  and 7 are not taken as written.
- **Linux**: Rust in five shards and the render leg (not folded: under
  nextest every render test would render the corpus again); Python in six
  shards and three legs for the two guide files (the Word examples apart).
  The legs are written in the workflow, no job computes them, so that
  they start with the run; a lint step refuses shards that are not whole.
- **System tests** are `mod system` blocks in the test files (Rust) and a
  list of files in `conftest.py` (Python), not a `tests/system` folder: a
  test stays beside the tests of its subject. 59 Rust tests (57 on Windows)
  and 172 Python tests. The Rust leg builds only the six crates that hold
  one, on a cache filled with that selection: 94 s on macOS and 158 s on
  Windows, against 350 and 339 for the smoke set.
- **Scaling** is counted at N and 4 N, and timed at the gate (see the
  measures above). No test wheel profile (decision 8, see above).
- **The budget is a warning, not a timeout** (decision 9). The same job on
  the same commit varies by 30 % from one runner to the next, and a cold
  cache doubles a build: a six-minute timeout would fail changes that are
  not at fault. The `budget` job lists the duration of every job and warns
  over 300 s; the Python legs list their slowest tests.
- **The whole suites on macOS and Windows** run at the release and on
  demand (`ci.yml` with `whole`), on the test build; the release wheels are
  installed and exercised on each platform by the release as before.
- **A run takes about six minutes, not five.** No test job is over five
  minutes (the Word examples of the guide, 363 s in one leg, have a leg of
  their own: 248 s). But every job first builds the workspace's crates
  again, 100 to 165 s (the cache keeps the third-party crates only), which
  leaves two to three minutes of tests a job and no margin for a runner
  30 % slower than the last. The JavaScript chain is the longest: the
  package build (250 to 290 s), then the checks in a browser on a second
  runner (about a minute). Under five minutes needs the workspace's crates
  out of every job's build (a compile cache): #1000.
- **Light optimisation of the test build is not taken**: opt-level 1 for
  the workspace's crates makes their build 3.2 times longer (56 s to 177 s
  on four CPUs), more than the tests gain.

A run on a commit, before and after (seconds, the longest job of each
kind, caches warm):

| | Before | After |
| --- | --- | --- |
| Python, Linux | 517 | 301 (guide legs: 248, 180, 211) |
| Rust, Linux | 310 | 280 |
| Rust, macOS and Windows | 350, 339 | 97, 265 |
| Python, macOS and Windows | 182, 189 | 213, 241 |
| Timings | 310 | gone |
| JavaScript, build then checks | 255 + 104 | 291 + 57 |
| Push to `main`, longest job | 794 (Windows, whole suite) | as a pull request |
| A run, start to end | about 9 min (pull request), 13 to 17 (`main`) | about 6 min |

## Links

- [A smaller test suite](2026-11-22-a-smaller-test-suite.md),
  [A slimmer test suite](2026-11-28-a-slimmer-test-suite.md),
  [Full checks on demand](2026-11-25-full-checks-on-demand.md)
- #653, #859, #623, #887
