# Development

How work lands in oxoffice. Short on purpose.

## The loop

1. **Spec first** for anything non-trivial: open
   `specs/YYYY-MM-DD-name.md` as `draft` (see [specs/README.md](../specs/README.md)),
   agree on it, set it to `accepted`.
2. **Branch** off `main`: `feat/...`, `fix/...`, `perf/...`, `refactor/...`.
3. **Implement** with tests in the same pull request. A feature reaches the
   Rust facade, then the CLI where it makes sense and Python.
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
- **The review is sized by risk**, by whoever asks for it; the reviewer may
  ask for a full one. A **light** review reads the diff and the spec,
  without building: a change of about 150 lines or fewer outside tests and
  away from the core edit path, documentation (links, anchors, text agrees
  with the code and the other docs), CI, and pure code moves anywhere
  (nothing but location changed, shown by `git range-diff`). A **full**
  review may build, run the tests and mutation checks: anything larger,
  tests-only changes (they need mutation checks), and any other change to
  the core edit path (owner inventories and snapshots, splices and in-place
  edits, the redliner, comparison, identifier allocation, readers and
  writers).
- **One review per pull request, then a delta review only when needed.** A
  major is fixed with its proof, stated in the answer: for code, a test that
  fails without the fix (the mutation result), the crate's suite and clippy
  green; for docs or CI, what the fix changes and why it is right; in every
  case the author's own reading of the fix diff. Then it merges without
  another review. A **delta review**, the second and last, runs when the
  fix is a redesign (more than about 150 lines outside tests), or when
  something no finding asked for can change behaviour (new code, a conflict
  resolved by hand in code, tests or workflows). It judges the delta only:
  defects the new commits bring, or majors they fail to fix, no new finding
  on code the delta does not touch. A third review needs the maintainer's
  agreement; beyond that the maintainer decides from the evidence (mutation
  checks, `git range-diff`).
- **Minors never trigger a review.** A minor found in review is fixed in
  the pull request when the fix is cheap, with its proof stated in the
  answer (a test that fails without it, or a mutation check). A follow-up
  issue is opened only for a real defect that the pull request cannot carry
  (a risky change included), and at most one per pull request: it groups
  those findings. Otherwise say why it is not a defect.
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
- **Every issue says how bad it is and who meets it**: a severity label
  (`S1 data loss`, `S2 wrong result`, `S3 rare or workaround`, `S4 polish`),
  an area label (`area: docx`, `area: pptx`, `area: render`,
  `area: python`, `area: ci`) and a "Seen with" line (which producer, which
  kind of file, which system). Search for an existing issue first. A size
  label says how big the fix is, rough figures to pick the next issue by,
  set at triage and changed when the issue is updated with what remains:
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

  The bug report form
  (`.github/ISSUE_TEMPLATE/bug.yml`) asks for what happens, what it was seen
  with, what was expected and, if known, an issue with the same cause;
  labels are set at triage. An issue opened with `gh issue create
  --body-file` skips the form: give it the same `###` headings (What
  happens, Seen with, Expected, Same cause as).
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
cargo test -p <crate> --test <file>       # one integration binary
cargo nextest run --profile smoke ...     # what macOS and Windows run on a pull request (CI uses cargo-nextest)
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --all-targets --all-features --profile scaling -- -D warnings   # without debug assertions, as lint does
cargo fmt --all
cargo build -p oxoffice-cli               # the `oxoffice` binary
maturin develop -m crates/oxoffice-py/Cargo.toml   # the Python package, in a venv
python3 scripts/build_js_package.py       # the JavaScript package: target/js-package/oxoffice-<version>.tgz
python3 scripts/js_package_smoke.py       # install that tarball in an empty project, run it in Node.js
                                          # (--reference-cli target/debug/oxoffice also compares the PDFs with the native build)
python3 scripts/js_site.py --python .venv/bin/python   # the demo page (site/) with that tarball and its samples: target/site
python3 -m http.server -d target/site     # preview it at http://localhost:8000
python3 scripts/js_demo_check.py --channel chrome   # open it in a browser and use every button (see below)
```

- **Exclude the Python crates from `cargo test` on the workspace**
  (`--exclude oxoffice-py --exclude oxoffice-docx-py --exclude oxoffice-pptx-py
  --exclude oxoffice-xlsx-py`).
  PyO3's extension-module feature leaves Python symbols to the host
  interpreter, so a test binary fails to link, on Linux with a confusing
  unresolved-symbol error.
- The integration tests of a facade crate are one binary, one module per
  area: `crates/oxoffice-docx/tests/docx/` (`--test docx`),
  `crates/oxoffice-pptx/tests/pptx/` (`--test pptx`) and
  `crates/oxoffice-xlsx/tests/xlsx/` (`--test xlsx`). A new area is a new
  module, not a new file under `tests/`, so each crate links one binary.
  The `libreoffice` module of the xlsx binary opens what the crate makes and
  edits in LibreOffice and runs where `soffice` is installed, the other
  machines say they skipped it.
- Run the tests you touched locally (`cargo test -p <crate>` runs the unit
  tests in `src/` too). CI runs the unit tests (`--lib`), the integration
  tests (`--test '*'`) and the Python tests; the unit tests gated on debug
  assertions run in the full checks.
- The JavaScript package (`oxoffice-{docx,pptx,xlsx}-wasm`, built for
  `wasm32-unknown-unknown`) needs `wasm-bindgen-cli` of the version in
  `Cargo.lock`, `wasm-opt` (binaryen) and `npm` on PATH; the build takes
  several minutes (`--no-opt` skips `wasm-opt`). The bindings only call the
  facades. See [the spec](../specs/2026-12-01-javascript-package-and-demo.md).
- The demo page is `site/`: plain ES modules, no framework and no build step.
  It is a library for programs and AI agents shown in a browser: pick a
  sample (or your own file), see it rendered with what the library knows
  about it, and run the calls of the cards; the code of a card is the text
  that runs (a function made from it), so it cannot drift from what the page
  does. `scripts/js_site.py` assembles it into `target/site`, which is what
  GitHub Pages serves: the page, the package unpacked under `oxoffice-<id>/`, and
  the sample files, which `scripts/js_demo_samples.py` makes with the Python
  package (`--python` names an interpreter that has `oxoffice`:
  `maturin develop` in a virtual environment, or a release wheel; no sample
  is committed). Edit the page, reload, and run `scripts/js_site.py` again only
  when the package or a sample changes. Every build has an id (a hash of what
  it is made of), which is in the name of every file a browser could mix up
  with one of an earlier build: the package folder, the page's modules and
  stylesheet (`?v=<id>`) and the files beside the page; each file's
  modification time is the time of the build (npm pack dates its files 1985,
  and a server that answers "not modified" by date kept an old glue file
  beside a new `.wasm`). Preview: `python3 -m http.server -d
  target/site`.
- `scripts/js_demo_check.py` serves that folder and opens it in Chromium
  through Playwright (`playwright-core`, locked by
  `scripts/js_demo_check/package-lock.json` and installed with `npm ci
  --ignore-scripts`; it needs a Chromium: `--channel chrome` for an installed
  Chrome, `--executable PATH`, or Playwright's own after `npx playwright
  install chromium`). In each tab it loads every sample, runs every card (the
  preview is drawn again, the info follows), downloads the file and the PDF
  and opens the file again. It fails on a console error, a failed request or a
  request that leaves the site (nothing of the page may come from a CDN), and
  it checks the progress of the downloads, the busy state of each action, that
  text from a document is shown as text and never as HTML, that the content
  security policy of the page refuses a connection outside the site, that a
  module that does not load says so, that a site rebuilt under a browser that
  kept the old one never mixes the two builds (the server answers "not
  modified" to everything; the old page says it is out of date), and that a
  390 px screen does not scroll sideways in any tab. `--browser webkit --smoke
  --install-browser` runs a short check in Playwright's WebKit (Safari's
  engine), by hand only (it downloads that browser; Playwright's WebKit runs on
  Ubuntu 24.04, not the newest image): CI and the release dropped it, its
  browser crashed or stalled too often for a check of the page alone. The page
  has a dark theme: the colours are custom properties on `:root`, redefined under
  `prefers-color-scheme: dark` and for `data-theme="dark"`; the switch in the header (System, Light, Dark) is
  remembered in localStorage and applied by `site/theme.js`, a blocking script loaded first (an inline one is
  not allowed by the content security policy), so there is no flash. The check runs the flow under a dark
  system and with Light chosen, and asserts a token switched and the text keeps a contrast of 4.5.
- CI builds the package, runs the smoke test against the CLI and the browser
  checks in four jobs (see the CI section below). A pull request runs them
  when its change touches a crate the bindings are built from (the list is
  `scripts/js_package_inputs.py`: the three `*-wasm` crates and the workspace
  crates they depend on), `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
  `scripts/*js*`, `site/`, the `js-tools` or `pinned-rust` action, or `ci.yml`, `pages.yml` or
  `release.yml`; every push to `main` and every dispatch runs them, and the
  release runs the same checks in one job ([RELEASE.md](RELEASE.md)).
- Never `cargo clean` the shared target directory. Use one target
  directory per worktree.
- Rendering checks use the bundled fonts only (the `*_deterministic`
  helpers, `RenderOptions::with_bundled_fonts_only`, CLI
  `--bundled-fonts-only`, Python `bundled_fonts_only=True`). System fonts
  differ between machines: a test of the default render asserts what holds
  on any machine, and the system-font fallback is tested with fixed fonts
  (`crates/oxoffice-layout/tests/system_fallback.rs`).

## Test switches

Environment variables the tests read. CI: `PR` is a pull request, `main` a
push to main or a dispatch (both run the same jobs), `full` the full checks
(`full-checks.yml`); `-` is never set in CI.

| Variable | What it does | Values | CI |
|---|---|---|---|
| `OXOFFICE_RENDER` | Which corpus files the render tests check against the baselines | `off`, `subset` (no `long-*` files), `full`; unset skips locally and fails under CI | PR, main: `subset` on Linux, `off` elsewhere; full: `full` |
| `OXOFFICE_RENDER_UPDATE` | Rewrites the render baselines that moved, over the whole corpus | the reason of the update (required) | - |
| `OXOFFICE_WORKFLOWS` | Workflow, writings and snapshot tests read every producer's copy, not one each | `full` | full only (PR and main run the sample) |
| `OXOFFICE_SCALING` | Which timed calls the scaling tests run (needs a wheel without debug assertions) | `quick` (one set per area), `full` (every call); unset checks only that every call is timed | PR, main: `quick`; full: `full` |
| `OXOFFICE_SHARD` | Runs one shard of the Python tests (`conftest.py`) | `I/N` | PR, main: `N/4` per shard job |
| `OXOFFICE_SNAPSHOTS_UPDATE` | Rewrites the CLI and deck snapshots a run reads; refused under CI; add `OXOFFICE_WORKFLOWS=full` to read them all | `1` | - |
| `OXOFFICE_EXCEL_ANSWERS` | xlsx `rows_columns` test: reads the folder of Excel's answers | a folder | - |
| `OXOFFICE_WRITE_TABLE` | xlsx `rows_columns` and `sheet_ops` tests: rewrite their table (with the answers) | any value | - |
| `OXOFFICE_SHOW_TABLE` | xlsx `autofit` test: prints what each case gives | any value | - |
| `OXOFFICE_GRID_CELL` | docx `block_locations` grid: lists the cells or runs one (`scripts/test_cover/`) | `list`, a cell index | - |

## Scaling tests

`crates/oxoffice-py/tests/test_{docx,pptx}_scaling.py` time every public
mutating call in a document of N paragraphs and in one of 16N (a deck of N
slides and one of 4N, or 16N for the calls that insert or move a slide
before the others). `test_xlsx_scaling.py` times the reads of a workbook
(bulk reads, the first read, single cells) and single-cell writes and style
edits at N and 4N rows and cell styles: a read costs its cells, an edit its
rows. The bodies of the Word documents carry the
identifiers Word writes on every paragraph, run and row, so that each call
takes the route a saved body takes. They need a build without debug assertions: debug builds
check every edit against a copy of the whole document, so every call grows
with it.

```bash
maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml -o dist
pip install --force-reinstall dist/*.whl
OXOFFICE_SCALING=quick pytest crates/oxoffice-py/tests   # the QUICK sets (ci.yml)
OXOFFICE_SCALING=full pytest crates/oxoffice-py/tests    # every call (full-checks.yml)
```

Without `OXOFFICE_SCALING`, only the check that every mutating call is timed
runs, and every timed docx call is made once, untimed, on a small document,
which is then saved and opened again (by the class matrix of
`test_docx_tracked_changes.py` for the calls it names, by
`test_every_timed_call_runs_once` for the others): on a debug build that puts
each of them under the whole-document cross-checks.
A docx call of `GROWING` is a strict xfail tied to its issue: when a fix
makes it flat, the XPASS fails the run until the call leaves the set. A call
outside the band it is expected in (under 2.5 times, or 1.5 to 24 times for a
docx call of `GROWING`) is measured again, so that a load spike on a runner
neither fails a flat call nor reads as a fix.

The formula evaluator has its own scaling check, chains of a million formulas
calculated in both directions (`#[ignore]`d in the unit tests, which run a chain
of 100,000 read from its far end): `cargo test --release -p oxoffice-xlsx-calc
-- --ignored`.

## Render tests

The `render` modules of the docx and pptx test binaries render every file
of the corpus as `convert` and `render` do, with the bundled fonts, and
check two things (see [the spec](../specs/2026-11-21-render-fidelity.md)).
What they share (the PDF reader, the hashes, the baseline files and the
checks) lives in the dev-only crate `oxoffice-render-test`.

- **Invariants**, read from the PDF and the page images: page sizes in the
  order of the sections (one page of the slide size per slide), no page
  with only its header and footer, every word drawn and inside its page (a
  slide's words on its own page), no empty-box glyph, no text over text,
  every picture and table border drawn, no diagnostic but those known to
  change nothing drawn. What fails today is listed in
  `tests/render/known.toml` with its issue, and an entry fails the test once
  its file passes, or, for a whole-document entry, once its finding
  changes.
- **The baseline**: one file per corpus file under `tests/render/baseline/`
  with a hash per page of the pixels and of the PDF. The render is the same
  bytes on Linux, macOS and Windows, so any change fails the test. A pull
  request that changes the render on purpose rewrites the baselines, in a
  commit of its own that says what changed:

```bash
OXOFFICE_RENDER=subset cargo test --profile ci -p oxoffice-docx --test docx render   # check
OXOFFICE_RENDER_UPDATE="<reason>" cargo test --profile ci -p oxoffice-docx --test docx render
# the same with -p oxoffice-pptx --test pptx for the decks
```

`OXOFFICE_RENDER` (values in [Test switches](#test-switches)): unset, the
tests over the corpus skip, except under CI, where they fail: CI says which
set it runs. The tests of the checks
themselves, on a few built documents and corpus files, always run. The
update always renders the whole corpus and only rewrites the files that
moved.

**Workbook render.** The `render` module of the xlsx test binary
(`crates/oxoffice-xlsx/tests/xlsx/render.rs`) renders the corpus the same way
and also compares each file with the PDF Excel for Mac exported from it
(`tests/render/references/excel/`, listed by `tests/render/references.toml`):
the pages and their sizes, then the grid (the distinct x and y of every rule and
fill) of each page. Known failures are in `tests/render/known-xlsx.toml`, a
block for each piece of the series; the baselines are
`tests/render/baseline/<producer>/<name>.xlsx.json`. The header and footer
codes `&D` and `&T` print the workbook's modified date, so the render is the
same bytes on any day.

**Deck text layout.** Tools check whether text fits its frame from
`Presentation::text_layout_deterministic`, at the frame's width and at 95 %
of it. Every frame of the training and pitch decks is pinned in
`crates/oxoffice-pptx/tests/snapshots/text-layout/` (lines, text height,
overflow, at both widths). A change that moves them rewrites those files
(`OXOFFICE_SNAPSHOTS_UPDATE=1 cargo test --profile ci -p oxoffice-pptx
--test pptx text_layout`) and its title says so, ending in `, deck text
layout moves`: the changelog prints the squash titles only, and it tells
the tools whose fit checks may change.

## Writings tests

The `equivalent_writings` modules of the docx, pptx and xlsx test binaries write
each input again the way another producer may write the same XML (an empty
element with an end tag or self-closed, other prefixes, the default
namespace, indentation, attribute order, quotes and spacing, character
references), prove each rewrite says the same through a canonical form, and
check that open, validate, the text read, a save, an edit and (Word) a
comparison with accept and reject give what they give on the original (see
[the spec](../specs/2026-11-25-equivalent-xml-writings.md)). Pull requests
run a sample, `OXOFFICE_WORKFLOWS=full` every corpus copy but the long Word
ones and the thesis copies.
A difference known today is listed in `tests/corpus/writings-known.toml`,
strict like every known failure. Code that needs where an element's content
or end tag is reads it with `oxoffice_core::xml_element`, never by searching
for `</name>`, and where a tag or its attributes end with
`xml_element::start_tag`, never by taking `/>` as its close:
`crates/oxoffice-core/tests/xml_element.rs` refuses both in `crates/*/src`
(an element written `<x></x>` has no `/>`). A reader of a document part goes
through `oxoffice_core::xml_reader`, which reads `<x></x>` as `<x/>`; the
same file refuses a quick-xml reader in the crates that read them.
`--nocapture` prints every finding.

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
  tests and, on Linux, `Timings` (the QUICK scaling sets). Tests build
  without debug assertions (`--profile scaling`). Debug assertions run in
  every local debug build and `cargo test`, in lint's pptx tests without
  `render`, and in the full checks (the writings walk apart).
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
    smoke** each: the Rust tests of the code that touches
    the operating system (`cargo nextest run --profile smoke`, the profile
    is in `.config/nextest.toml`: files written in place, paths, the
    command line, system fonts, the save and stack tests of the facades)
    and a few Python test files, on a wheel built there. A pull request
    took 6.9 minutes on the run that measured it (17 to 20 before),
    bounded by the Linux Rust shards, then lint (5.5 minutes).
  - **On every push to `main`, the whole suites run on Linux, macOS and
    Windows**, sharded the same way (macOS in at most 5 jobs, the org's
    cap on concurrent macOS jobs): a failure that only one platform shows
    outside the smoke shows there, after the merge. No test run is
    scheduled.
  - **The JavaScript package and the demo page** run when the `plan` job's
    `js` output says so (the paths above, every push to `main`): two builds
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
  an hour, no schedule): on Linux, the Rust tests (four shards side by
  side; the writings walk without debug assertions), with the whole render
  corpus and every producer's copy in the workflow walks, and the stack of
  a release-profile wheel; every scaling call on Linux and Windows. The
  Python suite already runs on a wheel without debug assertions in `ci.yml`
  (the smoke on a pull request, the whole suites on main), and the render
  is the same bytes on every platform and the walks are platform-free, so
  macOS and Windows run the tests in `ci.yml` only.
- **The full checks do not grow.** Their budget is about an hour, the
  longest job; a set added to them takes the place of another or runs a
  sample, and the pull request that adds one says which, with the timings
  of a run on its branch.
- **When to run them**: before a release ([RELEASE.md](RELEASE.md)), and
  on a pull request whose change the CI of pull requests does not cover: a
  call that leaves or joins `GROWING`, a change to the corpus walks, a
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
  `tmp_path_factory`). The scaling tests stay sequential: their timings need
  a quiet runner.
- On macOS the test jobs set `MACOSX_DEPLOYMENT_TARGET=11.0`, the value
  maturin builds the wheel with, meant to let `cargo test` share the units
  both builds have in common. On a warm run it did not: the workspace
  crates still compile twice (their features differ, and on macOS
  something not found yet), see
  [the spec's outcome](../specs/2026-11-21-faster-build-job.md#outcome).
- Dependabot opens the monthly updates. Review them like any change: the
  maintainer, or the agent that merges them, answers the review's findings.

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
- Excel for Mac oracle kits (what each answers, how to run, why actions fail): [tools/excel-oracle/README.md](../tools/excel-oracle/README.md).
