# Development

How work lands in oxoffice. Short on purpose.

## The loop

1. **Spec first** for anything non-trivial: open
   `specs/YYYY-MM-DD-name.md` as `draft` (see [specs/README.md](../specs/README.md)),
   agree on it, set it to `accepted`.
2. **Branch** off `main`: `feat/...`, `fix/...`, `perf/...`, `refactor/...`.
3. **Implement** with tests in the same pull request. A feature reaches the
   Rust facade, then the CLI where it makes sense and Python, and the
   [agent guide](#the-agent-guide) says how to use it.
4. **Pull request** with a conventional title (checked by CI). Its body
   follows `.github/pull_request_template.md`: why, what changes, impact,
   tests, next, a few short bullets each, readable at a glance. Long notes,
   tables and measurements go in a `<details>` block. Issues follow the same
   shape.
5. **Independent review**, posted on the pull request, then answer every
   finding (see [Independent review](#independent-review)).
6. **CI all green**, squash merge: `gh pr checks` shows every check
   passed, the `Rust tests` and `Python tests` of every platform among
   them. A pull request whose base was changed to `main` may have no
   run on that base: push a new commit, or close and reopen it, first. A
   documentation-only pull request runs no build, only the title check.
   The squash commit takes the title, so
   `main` reads as a list of conventional commits, one per pull request, and
   the changelog is generated from it. Keep a pull request to one topic, so
   that its title can say all of it. Commits on a branch are conventional too.
7. **Update** `docs/` when a structural fact changes, and the spec's status
   and Learnings when it ships.

## Independent review

Every pull request is reviewed before it is merged by someone who did not
write it: a fresh agent given only the pull request, its branch and its spec,
never the author's reasoning, or a person. Whoever works on the pull request
or wants to merge it runs that review or asks for one.

- **Posted, unedited.** One comment on the pull request headed
  `🔍 Independent review`, with the head it read. The reviewer posts it; an
  agent that cannot write to GitHub hands its report to whoever launched it,
  who posts it as is. Each finding has `file:line`, the defect and a failure
  scenario, or the review says it found nothing.
- **Major** when it would ship a defect: wrong behaviour or a missed case, a
  test that passes with the feature broken, Rust, CLI and Python disagreeing,
  an unsafe CI change, a document that misstates how things work. Everything
  else is **minor**. The reviewer classifies, the author may contest, the
  maintainer decides.
- **The author answers every finding** in the thread: fixed, with the commit
  (and its proof for a minor), in the pull request's follow-up issue, or
  why it is not a defect. A major finding is fixed unless the maintainer
  waives it.
- **Sized by reach, not only by lines.** Bench run of 2026-12-11: of 29
  first reviews, 10 found a major that CI and the author missed (17 majors:
  a regression on an existing listing, content rewritten too wide, a
  package-wide budget bypass, render and compare defects). Every one came
  from a full review of a change over about 250 product lines, or from a
  small change with a wide reach (a byte rewrite applied to every opened
  package). Four delta reviews and five light reviews of small local fixes
  found no major. So three sizes:
  - **Read by a non-author** (the maintainer or the orchestrating agent, no
    separate reviewer): about 100 product lines or fewer, local reach (one
    feature or function), with a test that fails without the fix;
    documentation; tests-only changes that add rows; pure moves (shown by
    `git range-diff`).
  - **Light** (a fresh agent, read only): about 250 product lines or fewer
    away from the core edit path, CI changes, and any small change with a
    wide reach (package readers and writers, open and save of every file,
    limits and refusals, identifier allocation).
  - **Full** (a fresh agent; builds only the pull request's own tests and
    at most three mutation checks, never reruns the suites CI runs):
    anything larger, and the core edit path (compare, redline, splices and
    in-place edits, the layout pager).
- **The author runs the loop**: opens the pull request, launches the fresh
  reviewer with the review brief and the pull request's number only, answers
  every finding in one follow-up push.
- **No delta review**, except when a major's fix is a redesign (more than
  about 150 product lines): then one delta review of the fix only. Otherwise
  the fix merges on its proof: for code, a test that fails without it (the
  mutation result), the crate's suite and clippy green; for docs or CI, what
  the fix changes and why it is right; in every case the fix diff read by
  the author and by whoever merges. New code no finding asked for is read by
  whoever merges. A delta review judges the delta only; a third review needs
  the maintainer's agreement.
- **Minors never trigger a review.** A minor found in review is fixed in
  the pull request when the fix is cheap, with its proof stated in the
  answer (a test that fails without it, or a mutation check). A follow-up
  issue is opened only for a real defect that the pull request cannot carry
  (a risky change included), and at most one per pull request: it groups
  those findings. Otherwise say why it is not a defect.
- **A new warning gets one question.** For each new warning in a
  docstring, a doc, a skill or a limitation file, the review asks whether
  the code could remove the trap instead
  ([Design before labels](#design-before-labels)). A trap the pull request
  could remove cheaply is a minor.
- **A rebase or merge that only resolves a conflict in data**
  (a limitations file, a generated page, the `GROWING` or test-module lists,
  a moved context line) needs no review: `git range-diff` and the tests, and
  one line in the thread saying so. A rebase without conflict needs nothing.

See [the spec](../specs/2026-11-21-independent-review-before-merge.md).

## Issues and fixes

Finish what you start.

- **A bug or a regression that comes back gets its test then, one at a
  time.** The suite was cut to the tests that run what the code needs
  ([a smaller suite](../specs/2026-11-22-a-smaller-test-suite.md)): a test
  is added for a defect seen, not ahead of one.
- **Fix the class, not the instance.** Before the review, look for the same
  defect in sibling places (the other attributes the same helper reads, the
  other setters with the same gap, the same escape in another reader, the
  other package) and fix them in the same pull request, each with its test.
- **A pull request closes its issue.** It says `Closes #N` when it fixes
  all of it. What a fix still leaves stays in the same issue: the pull
  request says `Refs #N`, the issue is updated with what remains, and
  closed when all of it is done. An issue kept open for leftovers carries
  the leftover's severity and size: change its labels (often to S3 or S4)
  and put the remaining list at the top of its body, so the count of open
  S2 issues says what is really open. A minor review finding is fixed in the
  pull request when the fix is cheap, answered when it is not a defect, and
  becomes a new issue only when it is a different defect the pull request
  cannot carry: at most one per pull request. A major is fixed unless the
  maintainer waives it (see [Independent review](#independent-review)).
- **Fixed, not documented.** A case a real file or a known producer can hit
  is fixed; one no real file and no producer shows is refused with a plain
  message, and its issue is closed. A limitation is the exception (see
  [Known limitations](#known-limitations)).
- **One root cause, one issue.** When several issues share a cause (an
  escape, a measurement parser, a text decoder), open one issue for the
  cause, link the others to it, and fix the cause.
- **Every issue says how bad it is, who meets it and how big its fix is**:
  a severity label (`S1 data loss`, `S2 wrong result`,
  `S3 rare or workaround`, `S4 polish`), an area label (`area: docx`,
  `area: pptx`, `area: render`, `area: python`, `area: ci`), a size label
  and a "Seen with" line (which producer, which kind of file, which
  system). Search for an existing issue first. The bug report form
  (`.github/ISSUE_TEMPLATE/bug.yml`) asks for what happens, what it was seen
  with, what was expected and, if known, an issue with the same cause;
  labels are set at triage. An issue opened with `gh issue create
  --body-file` skips the form: give it the same `###` headings (What
  happens, Seen with, Expected, Same cause as). The size gives rough
  figures to pick the next issue by, and changes when the issue is updated
  with what remains:
  - `size: XS`: under 100 lines with tests, under an hour of agent work,
    about 0.5M tokens;
  - `size: S`: 100 to 400 lines, one to three hours, about 1 to 3M tokens,
    one pull request;
  - `size: M`: 400 to 1000 lines, half a day to a day, about 3 to 8M
    tokens, a spec and one pull request;
  - `size: L`: 1000 to 2500 lines, several days, about 8 to 20M tokens, a
    spec and possibly several pull requests;
  - `size: XL`: over 2500 lines, or open research (an oracle to build): a
    workstream of weeks, over 20M tokens.
- **Order of work**: S1 at once, S2 next, S3 and S4 in batches by module,
  one pull request per batch, never one pull request per trivial issue.
- **Test rounds are scheduled, not continuous.** A round that finds bugs
  faster than they are fixed waits for the fix queue; the workflows of real
  consumers decide what is tested first.
- **Measure**: issues opened and closed per hour, open issues by severity,
  follow-up issues per pull request (target: fewer than one in three).

## Conventional commits

```
<type>(<optional scope>): <lowercase subject>
```

Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`,
`chore`, `style`, `revert`. Scopes are free but usually one of `docx`, `pptx`,
`xlsx`, `cli`, `python`, `pdf`, `layout`, `opc`. A breaking change adds `!`
after the type and a `BREAKING CHANGE:` footer. The changelog groups commits
by type.

## Inner loop

```bash
cargo check -p <crate> --all-targets
cargo test -p <crate>                     # one crate
cargo test -p <crate> --test <binary>     # one integration binary, `<module>::` after it for one module
cargo nextest run --profile system ...    # the system tests, what macOS and Windows run on every commit (CI uses cargo-nextest)
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --all-targets --all-features --profile scaling -- -D warnings   # without debug assertions, as lint does
cargo fmt --all
cargo build -p oxoffice-cli               # the `oxoffice` binary
maturin develop -m crates/oxoffice-py/Cargo.toml   # the Python package, in a venv
python3 scripts/py_docstrings.py sync xlsx   # after a /// comment of the Python bindings changed (maturin develop first)
python3 scripts/gen_api_index.py          # after a change to a _native.pyi, a docstring or a public Python module
```

**Docstrings.** The source of a Python docstring is the `///` comment on the
Rust item of `crates/oxoffice-*-py` (what `help()` reads); the docstring in
`_native.pyi` is a copy that `python3 scripts/py_docstrings.py sync <format>`
writes from the installed package, and `test_python_docstrings.py` fails
(with that command) when a public member has none or the two differ. xlsx is
checked, and so are pptx and docx (all three formats are in its `CHECKED` list).
Design: [specs/2026-12-06-python-docstrings.md](../specs/2026-12-06-python-docstrings.md).

**Generated files.** `crates/oxoffice-<docx|pptx|xlsx>-cli/api-index.json` is
the index that `oxoffice <format> api WORD...` and `oxoffice.<format>.api()`
search. It is built from the Python stubs (`_native.pyi`, signatures and
docstrings) and the Python modules next to them, committed inside each CLI
crate so that `cargo package` carries it, and checked by
`crates/oxoffice-py/tests/test_api_search.py`, which fails with the command
above when it is stale. The first sentence of a docstring is what the search
prints on a line, and the whole docstring (the `f` field, as cleaned by
`inspect.cleandoc`) for a name typed exactly, for a single hit and with
`--doc`; the search itself ranks on the summary and the first 300 characters of
the rest (`t`). A member with a docstring ranks above one without, and a member
of `Document`, `Presentation`, `Workbook`, `Worksheet`, `Slide`, `Paragraph` or
`Table` above a namesake on another class. An example is the last `>>>` line of
the first `>>>` block (the call, not a setup line), or the last line of the
first indented block after a paragraph ending in `::`. The search
itself is `oxoffice_cli_support::api`.

- **Exclude the Python crates from `cargo test` on the workspace**
  (`--exclude oxoffice-py --exclude oxoffice-docx-py --exclude oxoffice-pptx-py
  --exclude oxoffice-xlsx-py`).
  PyO3's extension-module feature leaves Python symbols to the host
  interpreter, so a test binary fails to link, on Linux with a confusing
  unresolved-symbol error.
- The integration tests of a facade crate are one binary, one module per
  area: `crates/oxoffice-docx/tests/docx/` (`--test docx`),
  `crates/oxoffice-pptx/tests/pptx/` (`--test pptx`) and
  `crates/oxoffice-xlsx/tests/xlsx/` (`--test xlsx`); so are those of the
  command line, `crates/oxoffice-cli/tests/cli/` (`--test cli`, one module
  per file, `--test cli docx_fill::` for one). A new area is a new
  module, not a new file under `tests/`, so each crate links one binary.
  The `libreoffice` module of the xlsx binary opens what the crate makes and
  edits in LibreOffice and runs where `soffice` is installed, the other
  machines say they skipped it.
- Run the tests you touched locally (`cargo test -p <crate>` runs the unit
  tests in `src/` too). CI runs the unit tests (`--lib`), the integration
  tests (`--test '*'`) and the Python tests; the unit tests gated on debug
  assertions run in the full checks. A Rust test that reaches the operating
  system (files and paths, the command line as a process, fonts, the stack of
  a thread, error mapping) goes in a `mod system { use super::*; ... }` block
  of its test file, a Python test file that does in `SYSTEM` of `conftest.py`:
  macOS and Windows run those on every commit, the rest at the release
  ([TESTING.md](TESTING.md#system-tests)).
- The JavaScript package and the demo page (`site/`): [JAVASCRIPT.md](JAVASCRIPT.md).
- Never `cargo clean` the shared target directory. Use one target
  directory per worktree.
- Rendering checks use the bundled fonts only (the `*_deterministic`
  helpers, `RenderOptions::with_bundled_fonts_only`, CLI
  `--bundled-fonts-only`, Python `bundled_fonts_only=True`). System fonts
  differ between machines: a test of the default render asserts what holds
  on any machine, and the system-font fallback is tested with fixed fonts
  (`crates/oxoffice-layout/tests/system_fallback.rs`).
- The test switches (`OXOFFICE_*`), the scaling, render and writings tests and
  their baselines: [TESTING.md](TESTING.md). Read it before a change to the
  render, to the cost of an edit or to the corpus walks.

## Design before labels

Documenting a trap is mitigation by labelling: it helps only the reader who
finds the note in time. Mitigation by design helps every caller, so it comes
first (maintainer decision, 2026-12-06). When a change, a review or a report
from the field meets a trap, try these in order:

1. **Make the wrong call impossible**: a required argument, a type that
   cannot hold the bad value, one entry point instead of two that must be
   called in order.
2. **Make the right thing the default**, and the surprising behaviour an
   opt-in with a name that says what it does.
3. **Refuse loudly**: a plain error that says what to do instead, rather
   than a value accepted and ignored or a silently wrong result.
4. **Report what was left out** when doing less is the useful answer: for
   example a list of what was skipped or a warning, with a strict mode that
   turns it into an error.
5. **Only then label it**: a docstring note, a docs line or a skill trap.
   The pull request says why the design cannot change now: a breaking
   change not worth it yet, a cost out of proportion, or behaviour that
   belongs to Word, PowerPoint, Excel or the file format itself. A
   limitation file follows its own rules (see
   [Known limitations](#known-limitations)).

Some traps only a breaking change removes. The pull request makes that
change (a `!` commit) when it is worth it. Otherwise it labels the trap and
links the issue that asks for the redesign, or opens one if none exists.

## The agent guide

`oxoffice docx guide` (and `pptx`, `xlsx`; `oxoffice.docx.guide()` in
Python) is how an agent learns to use this version, with nothing else
installed ([spec](../specs/2026-12-06-agent-guide-in-the-tool.md)).

- **Where**: one Markdown file a page in `crates/oxoffice-<fmt>-cli/guide/`,
  listed in that crate's `GUIDE` and embedded with `include_str!`. The
  sections every `start` page ends with (Python, reporting a bug) are
  `crates/oxoffice-cli-support/guide/shared.md`.
- **Shape**: `# Title`, an intro, then `## ` sections. A section is what a
  search returns, so it stands alone. `start` is printed whole; any other
  page prints its section titles when it is too long to show.
- **What goes there**: what neither `--help` nor a docstring can hold:
  the traps, the rules that prevent damage, the calls a task chains, how
  the file behaves in Word, PowerPoint, Excel, LibreOffice and Google. One
  command's flags stay in its `--help`, one call's arguments in its
  docstring (`oxoffice <fmt> api`).
- **Budget**: `start` with its shared sections at most 10 KiB, a section
  at most 4,500 bytes, `python` 20,000, `interop` 10,000, `recipes` 8,000,
  `examples` 50,000 and `output` 21,000 bytes.
- **`recipes` and `examples`** are code that runs: tasks that take more than
  one call, and tested code one section per subject. Write a block as a
  `python` or `bash` fence and nothing else; a block may read what an
  earlier one of its page wrote, so keep the order when a long section is
  split. A new input goes into `tests/guide/` (its README says how).
- **`tasks` is generated** when it is asked for, from the command tree and
  the titles of `examples` and `recipes`. A new command declares the Python
  call that does the same as the last paragraph of its doc comment, which
  `--help` shows: ``Python: `Document.replace_all`.`` (several calls
  separated by commas), or `Python: none.` with a few words why; a name is
  `Class.member` or a module-level function, as `api-index.json` lists it.
  `guide.rs` fails until it does. A task that takes more than one call gets
  an `examples` section.
- **`output` is generated** by `python3 scripts/gen_guide_output.py` into
  `crates/oxoffice-<fmt>-cli/guide/output.md`, from the JSON each command
  prints on the fixtures. A new command with `--json` goes in its `TABLE`
  (or in `SKIP`, with the reason), with a setup step when its lists would
  be empty and a `VARIANTS` run for a flag that changes the record; run the
  script, with the Python of an environment built from this checkout
  (`maturin develop`), after a change to a command's JSON.
  `test_guide_output.py` fails until it is run (`--check` says the first
  difference).
- **Kept right by tests**: `crates/oxoffice-cli/tests/cli/guide.rs` checks the
  budgets, that every `oxoffice ...` command and flag a page cites exists,
  that every `oxoffice <fmt> guide WORDS` it cites finds a section, and that
  `oxoffice --help` leads to the guide.
  `crates/oxoffice-py/tests/test_guide.py` checks that Python and the
  command give the same text, that every Python name and keyword a page
  cites exists (an attribute of `doc`, `p`, `prs`, `wb` or `ws` in its
  class), and that each trap of its `TRAPS` table, a call a `start` page says
  fails, still fails as the page says: a trap designed away is dropped from
  the page and from `TRAPS`, a new trap a page states is added to both.
  `crates/oxoffice-py/tests/test_guide_examples.py` runs every block of
  `examples`, `recipes` and the core calls of `start` on the fixtures of
  `tests/guide/` and checks what they wrote
  ([TESTING.md](TESTING.md#the-guides-examples)).
- **A new Python call or docstring** changes the index `oxoffice <fmt> api`
  searches: `python3 scripts/gen_api_index.py` (a test fails until it is
  run).

## Known limitations

Avoid them (maintainer decision, 2026-11-27):

- **A case a real file or a known producer can hit is fixed**, not
  documented (Word, LibreOffice, Google Docs and the other producers of
  `tests/corpus/README.md`).
- **A case never seen in a real file and written by no known producer is
  not documented.** The code may keep refusing it, with a plain error
  message that names no limitation id.
- **A limitation file stays only for a case that can happen and cannot be
  fixed now**; the pull request that adds or keeps one says why.

Such a case gets its own file, `crates/oxoffice-cli/limitations/<id>.json`
(one JSON object: `id`, the file name; `format`, `area`, `title`,
`symptom`, `workaround`, and `issue`, an issue labelled `limitation`). The
pull request that fixes it deletes the file and closes the issue. The build
joins the files in name order (it fails on a file whose `id` is not its
name, or not lower-case letters, digits and dashes); `oxoffice limitations`
lists them, and
the release attaches the page built from the same files
(`scripts/limitations_doc.py`, which lint runs too). Nothing to regenerate:
`docs/LIMITATIONS.md` is not committed (`-o docs/LIMITATIONS.md` writes it
for a local look).

A branch that still edits the old `limitations.json` gets a modify/delete
conflict when it rebases: `python3 scripts/limitations_move.py REBASE_HEAD~1
REBASE_HEAD` replays that commit's entries as files (its docstring has the
merge variant).

## CI

- Every pull request, every push to `main` and every dispatch run the same
  jobs, each meant to end in under five minutes: lint, the whole Rust and
  Python suites on Linux, the system tests on macOS and Windows. The full
  sets (about 25 minutes) run as a gate of the release, and on dispatch on a
  pull request that moves the corpus walks, a snapshot or the render
  (`gh workflow run full-checks.yml --ref BRANCH`). A change to platform code
  runs the whole suites on macOS and Windows with
  `gh workflow run ci.yml --ref BRANCH -f whole=true`.
- Nothing on `main` stops a merge while a check is red or queued: whoever merges
  waits for `gh pr checks` to be all green, then watches the run on `main`
  (`gh run list --branch main`) and fixes a red one the same day.
- Workflows, shards, caches, pinning and timeouts: [CI.md](CI.md). Read it before
  changing a workflow.

## Documents and Office apps

- Never leave a document open in Word, PowerPoint or any GUI app. Use
  LibreOffice headless for checks. When a script drives Word or PowerPoint
  (to build the test corpus or check validity), it closes every document and
  quits the app at the end.
- Test files we commit are ours or carry a licence that allows it, and are
  listed in the corpus manifest.

## Structure

The code should stay easy to reason about from one file.

- Prefer a type that removes cases (a newtype for a unit, a type that makes an
  invalid state unrepresentable) over one that adds places to look.
- No new trait, generic parameter or feature flag without two users today.
- No wrapper that only forwards. Smallest diff that solves the problem.
- Match the conventions of the file you edit.
- A Rust file has at most 6,000 lines (a test of `oxoffice-core` checks it):
  past that, it is split into modules by pure moves
  ([how](../specs/2026-11-21-code-inspection-and-refactoring.md#how-a-split-is-done)).
- Excel for Mac oracle kits (what each answers, how to run, why actions fail): [tools/excel-oracle/README.md](../tools/excel-oracle/README.md).
