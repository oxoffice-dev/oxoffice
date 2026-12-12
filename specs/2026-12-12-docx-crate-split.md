---
date: 2026-12-12
status: draft
scope: tests, ci, docx
---

# docx: a crate split or no test-mode copy, measured

## Context

The Rust build in CI is bound by CPU, spent compiling the workspace's own crates (#1000). A compile
cache of those crates is being prototyped. `oxoffice-docx` holds 238k lines, about 40 % of the code,
and most pull requests change it. Even with a cache, a pull request recompiles all of docx, its
test-mode copy and every crate above it. This spec measures the two ways to shrink that rebuild: cut
docx into crates, or stop compiling docx a second time for its unit tests.

How it was measured: `main` at `a3d84b89`, `scaling` profile (the CI test profile), `-j4` to stand in
for a 4-vCPU runner, on the 32-core box with load1 between 7 and 22. **U** is the sum of each unit's
rustc wall time, as `cargo --timings` reports it. This is the metric #1000 uses. CPU-s comes from
`/usr/bin/time`, and 1 U is about 1.3 CPU-s. Runs were repeated two or three times and the median
kept. The noise is about ±10 %.

### What one change to `oxoffice-docx/src` rebuilds in the CI test job

The CI test job runs `--lib --test '*'`, so it builds no examples.

| unit | U | CPU-s |
| --- | ---: | ---: |
| docx lib | 23.0 | 29.3 |
| docx lib, test-mode copy (132 `#[test]` in `src/`) | 17.6 | 19.5 |
| docx integration binary (`tests/docx`, 1,263 tests) | 8.8 | |
| above docx: docx-cli lib and test copy, cli tests, `oxoffice` bin, wasm, oxoffice-cli | 8.8 | |
| **docx-related rebuild** | **58.2** | **about 77** |

The test-mode copy is 30 % of it. It runs alongside the lib rather than after it, so on 4 vCPUs it
costs CPU more than critical path. Inside the lib's 32 s of rustc wall time (`-Ztime-passes`, #1000
runs): type check 4.9 s, borrow check 6.9 s, codegen 12.9 s, metadata 4.7 s.

### Where pull requests change docx

Taken from the last 60 merged pull requests (`git log --first-parent`):

- 48 rebuild docx:
  - 26 change the core (`document/` and the rest);
  - 8 change only `comparison/`;
  - 14 change only crates below it (docx-oxml, docx-layout, or shared crates).
- 8 change only tests or bindings.
- 4 do not touch it.

By top-level module, `document` is changed by 22 pull requests, `comparison` by 15 and `field` by 5.
Every other module is changed by 2 or fewer, usually inside a sweep that also changes the core.

| module | lines | PRs touching (of 36 changing docx `src`) |
| --- | ---: | ---: |
| document | 85,972 | 22 |
| comparison | 33,879 | 15 |
| field | 29,360 | 5 |
| bibliography | 17,825 | 1 |
| content_control | 9,676 | 1 |
| comments, revision, rtf, html, odt, epub | 4.4k-6.3k each | 1-2 |
| math, svg, style, diff (leaves) | 7,763 together | 0 |

### The module graph is one knot

- Every module except the four leaves names `crate::document`.
- `document` names 20 of the 25 modules: `table` 41 times, `comments` 38, `template` 27, `field` 23,
  `revision` 10, `comparison` 5.
- 99 files, holding 123k lines, contain an inherent `impl` of `Document`, `Paragraph`, `Run`, `Table`
  or `Cell`. An inherent impl cannot leave the crate that defines its type.
- The only code free of the hub is the leaves, about 3 % of the lines.

### Test-mode copies across the workspace

#1000 baselines give these rustc seconds. The `(a)` and `(b)` counts come from a static read of every
`#[test]` in `src/`:

- **(a)** uses only the public API, so it moves as it is.
- **(b)** needs crate internals.

| crate | test copy (s) | lib (s) | `#[test]` in src | (a) public | (b) internal |
| --- | ---: | ---: | ---: | ---: | ---: |
| oxoffice-docx | 22.2 | 30.3 | 132 | 23 | 109 |
| oxoffice-docx-oxml | 12.5 | 14.0 | 55 | 39 | 16 |
| oxoffice-xlsx | 4.9 | 6.2 | 47 | 2 | 45 |
| oxoffice-pptx | 3.5 | 7.3 | 0 | | |
| oxoffice-docx-layout | 2.8 | 5.5 | 11 | | |
| oxoffice-xlsx-layout | 2.1 | 1.2 | 89 | 68 | 21 |
| oxoffice-xlsx-oxml | 1.6 | 1.1 | 51 | 49 | 2 |

`pptx` has no unit tests. #1000 already proposes `[lib] test = false` for crates like it.

Most docx (b) tests pin the in-place edit harness. These include rollback under an injected refusal or
panic, staged and in-place equality, the identifier journal and the savable-body cache. About 70 of
the 109 could not be written through the public `Document` API.

## Options

### A. Cut docx into crates

- **A layer below the core.** Only the leaves qualify, about 7.8k lines or 3 % of the lib. That saves
  about 0.7 U for each pull request that changes the core.
- **comparison above the core.** The shape would be `oxoffice-docx-core`, then
  `oxoffice-docx-compare`, then `oxoffice-docx` as a re-export facade. Comparison is the only large
  module that churns on its own, and only 2k of its 34k lines sit in files with an inherent impl.
  - Prototype: a throwaway worktree with the bodies of comparison's functions stubbed, 28.7k lines
    gone. The docx lib went from 29.3 to 24.0 CPU-s (−18 %). The test copy went from 19.5 to
    19.0 CPU-s.
  - Cost model:
    - a comparison-only pull request drops from 58.2 to about 27 U;
    - a pull request that changes the core or a lower crate rises from 58.2 to 62.1 U, because it
      rebuilds the core, the compare crate and its test copy, plus the facade.
  - Over the 48 rebuilding pull requests: **58.2 → 56.1 U (−3.6 %)**.
  - What it would take:
    - `Document::compare` and `compare_with_options` become an extension trait, a break in the Rust
      API (Python and CLI are unchanged).
    - About 15 `pub(crate)` helpers of `document` and the fields comparison reads (`package` 56
      times, `document`, ...) become `#[doc(hidden)] pub`.
    - The note-custody and comment-comparison items that `revision` and `document` take from
      comparison (about 2-3k lines) move down into the core.
    - Generic core helpers get monomorphised a second time in the compare crate.
- **Conversions above the core** (rtf, odt, epub, html, bibliography, template: about 45k lines). None
  of the 60 pull requests changed them alone. A crate above the core rebuilds on every core change, so
  this is pure overhead.

### B. No test-mode copy

The lib is built once, with a hidden test module, instead of twice:

- `[lib] test = false` on the crate.
- A feature `internal-tests`, enabled by a self dev-dependency:
  `oxoffice-docx = { path = ".", features = ["internal-tests"] }`. This was checked on a toy crate with
  the pinned toolchain: the integration test sees the hidden module, a plain build does not. Cargo
  strips path-only dev-dependencies on publish.
- Each `#[cfg(test)] mod tests` becomes `#[cfg(feature = "internal-tests")] #[doc(hidden)] pub mod
  tests`, and each `#[test] fn` inside it becomes a `pub fn`. They stay next to the code they pin, with
  full access to crate internals.
  - lib.rs gathers them in one hidden `internal_tests` module through `pub use`.
  - One integration file, `tests/docx/internal.rs`, holds one `#[test]` wrapper per function.
    `#[should_panic]`, `#[ignore]` and `mod system` move to the wrapper.
- The (a) tests move as rows into the existing integration modules.
- Cost: the lib also compiles the test functions (4.8k lines, about +0.5 U) and the integration binary
  grows by the wrappers.

### Gain

This is the average over the 48 pull requests of the last 60 that rebuild docx, as docx-related
rebuild per pull request:

| | U | CPU-s, 4 vCPU | vs today |
| --- | ---: | ---: | ---: |
| today | 58.2 | 77 | |
| A: comparison crate | 56.1 | 74 | −3.6 % |
| **B: no docx test copy** | **41.1** | **54** | **−29 %** |
| A + B | 39.2 | 52 | −33 % |

- A pull request that changes `oxoffice-docx-oxml` or a crate below it (29 of 60) also drops the
  docx-oxml copy: 9.5 U more with B on docx-oxml.
- On a 4-vCPU runner with a warm workspace cache, B removes about 19.5 CPU-s from every docx rebuild,
  about 5 s of wall time.
- Once B is in, A still pays when comparison-only pull requests exceed about 6 % of the rebuilding
  ones (17 % today). It would add 1.9 U per pull request, 3 % of today, for the break in the Rust API
  and a 34k-line move.

**The local loop.** Measured on the `dev` profile, incremental, `-j6`, after a one-line edit in a
function body. Running `cargo test -p oxoffice-docx --no-run` takes 10.4-12.4 s of wall time and
26-29 U. The same holds whether the edit is in `document/replace.rs` or `comparison/tables.rs`:

| unit | U |
| --- | ---: |
| lib | 6.1-7.0 |
| test copy | 4.6 |
| integration binary | 3.2-4.3 |
| 7 examples | about 12 |

- B saves the 4.6 U of the test copy (−17 %) but little wall time, since the copy built beside the
  lib.
- A was not measured locally. Incremental rustc already rebuilds roughly what changed.
- The cheap local win needs no change: `cargo test -p oxoffice-docx --lib --test docx` skips the
  examples (about 12 U). CI already builds that way.

## Decision

- **Do not split `oxoffice-docx` into crates.** The gain for a typical pull request is 3.6 % without B
  and 3 % on top of B, under the 20 % stop rule. Look at it again only if comparison-only pull
  requests become most of the docx work.
- **B is deferred** until the compile cache of #1000 is merged. The copy builds beside the lib, not
  after it, so on a 4-vCPU job B saves about 5 s of wall time and little of the local loop. Against
  that it brings a lasting, unusual test pattern (a `pub fn` plus a wrapper for every new internal
  test) and the risk below that the lib under test differs from the shipped one.
- Measure B again once the cache is in, on a warm-cache Rust job that touches docx. Do it only if
  the docx test copy sits on that job's critical path, or if the wall gain is at least 15 s. If it
  goes ahead, the order is docx (−17.6 U per rebuilding pull request), then docx-oxml (−9.5 U on
  half of them).
- xlsx, xlsx-layout and xlsx-oxml would follow the same rule, at low priority: 8.6 s of copies
  together, and xlsx churns less.
- pptx follows #1000 (`test = false`, no tests to move).

**Risks of B, and their guards:**

- **A test that silently stops running.** With `test = false`, a `#[test]` left in `src/` never runs.
  - Guard: a check (with #1000's guard for `test = false` crates) refuses `#[test]` and `#[cfg(test)]`
    under `src/` of such a crate.
  - Each move pull request proves the test count: `cargo test -p <crate> -- --list` gives the same
    total before and after.
- **Feature unification.**
  - `cargo test --workspace` and the clippy runs with `--all-features` build docx once, with the
    feature.
  - A lone `cargo test -p oxoffice-docx-cli` builds it without the feature, as a second artifact that
    stays cached.
  - Wheels, releases and the CLI build never see it.
  - The module is `#[doc(hidden)]` and absent from `api-index.json`.
- **The lib under test is not the lib users get.** Today the integration tests run against the plain
  lib. Under B, `cargo test --workspace` switches the feature on, so they would run against the lib
  as the feature changes it. Audit at `a3d84b89`:
  - `oxoffice-docx/src` has 32 `#[cfg(test)]` gates;
  - 31 gate a `mod tests`;
  - one gates a helper outside a test module (`bibliography/update.rs:392`,
    `source_entry_for_test`).
  The audit B would need before its first pull request, run again in the guard: every
  `internal-tests` gate in `src/` sits on a test module or on a test-only helper that no non-test
  code calls. No `cfg(feature = "internal-tests")` may change a code path the product runs. The
  `cfg(debug_assertions)` checks are separate: they follow the profile, not the feature.
- **Test names change** (for example `internal::edit_in_place::...`). Entries in
  `.config/nextest.toml` that name slow or system tests are updated in the same pull request.

## Plan

Deferred, by the rule in the Decision. If the measurement on a warm cache clears that rule, run
this only after the docx pull requests in flight merge, since they edit the same `src/` files.
Each step is a pull request whose only product change is the manifest:

1. `test(docx): run the unit tests from the integration binary`
   - Add the feature, the self dev-dependency and `[lib] test = false`.
   - Move the 109 internal tests behind the feature and add their wrappers.
   - Move the 23 public tests as rows into `tests/docx`.
   - Add the guard.
   - Proof:
     - `scripts/check_pure_move.py`, given a `--test-move` mode that sets aside only the `cfg`
       rename and `#[test]` → `pub fn`;
     - an equal `--list` count;
     - the suites;
     - the `--timings` of the CI job, which shows no `oxoffice_docx "lib" (test)` unit.
   - Review: light, because the reach is wide (the test harness).
2. The same for `oxoffice-docx-oxml` (39 public, 16 internal).
3. The same for `oxoffice-xlsx`, `oxoffice-xlsx-layout` and `oxoffice-xlsx-oxml` together (optional).

## Links

- #1000 (CI build time, the workspace compile cache)
- [One suite, every commit, under five minutes](2026-12-11-one-suite-under-five-minutes.md)
