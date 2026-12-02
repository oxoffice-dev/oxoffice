---
date: 2026-11-25
status: shipped
scope: ci
---

# Full checks on demand

## Context

The full checks (debug assertions on the three platforms, the whole render
corpus, every producer's copy, every scaling call, the release-wheel stack)
ran on a schedule, `nightly.yml`, cron 02:23 UTC. The cron rarely fired at
that time: the scheduled runs of 2026-11-24 and 2026-11-25 started at 12:37
and 11:27 UTC, about ten hours late, in the middle of the working day, beside
the CI of pull requests. A run takes about 90 minutes (the full test jobs:
1h07 to 1h30).

The schedule did not cover the case that matters most. #650 took
`Run.add_picture` out of `GROWING` (the calls whose cost grows with the
body), but the call still grows. The CI of pull requests did not catch it,
because its QUICK set does not time that call. v0.6.0 was released from a
later commit without a full checks run on it: the release does not require
one, and the last green run was older than #650. The next scheduled run
found the regression after the release had shipped (#653).

The workflow's display name was already "Full checks"; the file, the issue
label (`ci-nightly`) and the docs still said nightly.

## Decision

- No schedule. The full checks run on demand: `workflow_dispatch` on any
  branch or tag, and `workflow_call` from another workflow.
- When to run them: on the commit to release (docs/RELEASE.md, unchanged:
  still a habit, not a gate), and on a pull request whose change the CI of
  pull requests does not cover (a call that leaves or joins `GROWING`, the
  corpus walks, a snapshot, the render).
- The issue report stays, opt-in: a dispatch on `main` with `report=true`
  opens or comments one issue, closed by the next green reporting run.
- Renamed: `nightly.yml` -> `full-checks.yml`, label `ci-nightly` ->
  `ci-full-checks` (renamed on GitHub, so the issues that already carry it
  keep it), issue title "Full checks failing".
- Not done: a gate in the release workflow, a pull request label that
  starts the full checks. Both stay possible through `workflow_call`.

Trade-off: a regression the CI of pull requests misses now waits for the
next manual run, at the latest the next release, and may sit among more
commits than one day's.

## Plan

One pull request: the workflow file renamed, its `schedule` trigger
removed, the report job keyed on `inputs.report` alone; every mention in
`ci.yml`, `release.yml`, the test helpers, `docs/DEVELOPMENT.md` and
`docs/RELEASE.md`. Checked with `actionlint`; a renamed workflow can only
be dispatched once it is on `main`, so the first run is the one after the
merge, on `main` with `report=true`. The dated specs keep their wording;
the CI spec of 2026-11-22 gets a line that links here.

After the merge, in this order: merge #654 (the fix of #653), rename the
label on GitHub (`gh label edit ci-nightly --name ci-full-checks
--description "The full checks failed on main"`), so that #653 and the
closed issues keep it, then dispatch `full-checks.yml` on `main` with
`report=true`. A failing run before the rename would create the new label
and a second issue; a green one would leave #653 open.

## Amendment 2026-11-27: Linux only, sharded, a fixed budget

The run before 0.8.0 (45964533681) took 3 h 43: the full tests 223
minutes on Windows, 191 on macOS, 143 on Linux (the Rust tests then the
Python tests, one after the other). The maintainer asked for a drastic cut and no more growth.

- The Rust and Python full tests run on Linux only: the render is the same
  bytes on every platform (ci.yml already skips it on macOS and Windows) and
  the workflow walks are platform-free; ci.yml runs every test on the three.
- The Rust tests run as four shards side by side (render, writings,
  compare, the rest), split by libtest name filters; the Python tests run in
  their own job, beside them. The writings walk alone took 88 minutes under
  debug assertions (every edit checks the whole document there): it runs
  with the `scaling` profile, without them, as in the CI of pull requests.
- Scaling runs on Linux and Windows (Windows stands for the other
  platforms); the macOS runners, the scarcest, run nothing here.
- Budget: about an hour, the longest job. A set added takes the place of
  another or runs a sample (docs/DEVELOPMENT.md, CI).

## Amendment 2026-12-01: drop the redundant Python job

Once the `python` job switched to the `scaling` profile (without debug
assertions), it ran the exact same wheel build and `pytest` suite as the
Linux Python shards of `ci.yml`, adding ~8 minutes of duplicate runner work
without any extra coverage. `full-checks.yml` drops the `python` job and
keeps `rust` (debug assertions + `OXOFFICE_RENDER=full` +
`OXOFFICE_WORKFLOWS=full`), `scaling` (Linux and Windows, `OXOFFICE_SCALING=full`),
and `stack` (release fat-LTO `< 1 MiB`).

## Amendment 2026-12-02: fewer combinations, and debug assertions for Python

The run 46952401280 took 28 minutes, 7 jobs. The longest was `writings`, 24
minutes of it in one test; and nothing ran the Python tests under debug
assertions, where two of them failed on `main` unseen (#887). The plan was to
split `writings` in two shards. The maintainer asked to reduce what the tests
compute instead.

- **Writings: three per Word document, not nine.** The walk tried 49
  documents in 9 writings, 441 pairs, and `writings-known.toml` has been
  empty since #689. The differences it listed before were of two kinds: in
  `default-namespace` and `empty-with-end-tag`, every document showed them;
  in `other-prefixes`, only some documents did (the contracts, the manual,
  the newsletters), with one shape of `tag-spacing` of the same cause. So
  each document keeps `other-prefixes` and two of the eight others, taken in
  turn; what a pull request runs (the producer shapes, two copies) keeps all
  nine. 165 pairs run, and a test fails if the copies of a main producer
  no longer meet every writing. Given up: a difference in one of the eight
  that a single document shows, unless its turn falls on it. Presentations
  and workbooks keep every pair (two minutes in all).
- **One job for the Rust tests under debug assertions**, in place of
  `render`, `compare` and `rest`, which each built the same binaries. It
  builds at `opt-level` 1, set in the workflow alone: the build takes 9
  minutes in place of 4, and the 110 comparison tests 5 in place of 19.
  `writings` stays at 0: its build would take 9 minutes in place of 2, for 11
  minutes of test in place of 24 before the sampling.
- **Windows times the quick scaling set** (one call per area), not every
  call: 7 minutes in place of 23. Given up, knowingly: the slower runner has
  caught growths that the 5 ms floor of the check hides on Linux
  (`Run.add_tab` and `Run.add_break` on Windows alone, #859, fixed by #863;
  `Settings.track_revisions` on macOS alone, #623). Such a growth now shows
  only if its call is in `QUICK`. The full set took 18 to 33 minutes on
  Windows over six runs of 2026-12-02, over the budget in three of them.
- **New: the Python tests of the Word edits made in place, under debug
  assertions**, on Linux. The bindings check there
  that each in-place edit saves what the staged route saves and that every
  kept handle names its element, and the tests that make a publication fail
  on request are skipped on any other wheel. A sample, as the whole Word
  suite takes 31 minutes (1,144 tests, all passing in run 46970399838):
  `test_docx_block_handles.py`, `test_docx_tracked_changes.py`,
  `test_docx_comment_edits.py` and every `test_docx_*_in_place.py`, but for
  two parametrised tests of them that take 3 minutes and that `ci.yml` runs
  on its wheels (the reads of the saved file after an edit, the removals
  that keep the staged route).
- Budget: about 23 minutes a job on an ordinary runner, not an hour. The
  three runs that measured this took 24, 25 and 27 minutes: the runners differ
  by half, and the release wheel, unchanged, took 19, 23 and 27. The Rust
  tests under debug assertions took 17, 19 and 27 for the same 2,362 tests.

The timings before and after are in the pull request.

## Links

- [One CI for pull requests and main](2026-11-22-one-ci-for-pull-requests-and-main.md)
- #650, #653, #654, #859, #887
