# Testing

The test switches and the suites that need more than `cargo test`. The everyday
loop is in [DEVELOPMENT.md](DEVELOPMENT.md#inner-loop), what runs where in
[CI.md](CI.md).

A test of the commit CI does not measure a cost with a clock: its runners are
shared, and a macOS run can take several times a Linux one. It counts the
work instead: the bytes a call allocates, or the parts it scans
(`story_owner_scan_count`). A clock bound there only guards against a hang
or a blow-up, set far above any runner's time (seconds for a call of
milliseconds). The clock as a measure is the timed mode of the scaling
tests, run sequentially in the full checks.

## Test switches

Environment variables the tests read. CI: `commit` is a pull request, a push
to main or a dispatch (all run the same jobs), `full` the full checks
(`full-checks.yml`); `-` is never set in CI.

| Variable | What it does | Values | CI |
|---|---|---|---|
| `OXOFFICE_RENDER` | Which corpus files the render tests check against the baselines | `off`, `subset` (no `long-*` files), `full`; unset skips locally and fails under CI | commit: `subset` on Linux, `off` elsewhere; full: `full` |
| `OXOFFICE_RENDER_UPDATE` | Rewrites the render baselines that moved, over the whole corpus | the reason of the update (required) | - |
| `OXOFFICE_WORKFLOWS` | Workflow, writings and snapshot tests read every producer's copy, not one each | `full` | full only (a commit runs the sample) |
| `OXOFFICE_SHARD` | Runs one shard of the Python tests (`conftest.py`) | `I/N` | commit: `N/5` per Python shard job |
| `OXOFFICE_SNAPSHOTS_UPDATE` | Rewrites the CLI and deck snapshots a run reads; refused under CI; add `OXOFFICE_WORKFLOWS=full` to read them all | `1` | - |
| `OXOFFICE_EXCEL_ANSWERS` | xlsx `rows_columns` test: reads the folder of Excel's answers | a folder | - |
| `OXOFFICE_WRITE_TABLE` | xlsx `rows_columns` and `sheet_ops` tests: rewrite their table (with the answers) | any value | - |
| `OXOFFICE_SHOW_TABLE` | xlsx `autofit` test: prints what each case gives | any value | - |
| `OXOFFICE_GRID_CELL` | docx `block_locations` grid: lists the cells or runs one (`scripts/test_cover/`) | `list`, a cell index | - |

## System tests

The tests that reach the operating system (files and paths, the command
line as a process, fonts, the stack of a thread, error mapping) are the
system tests, the only ones macOS and Windows run on every commit; Linux
runs every test, and macOS and Windows the rest at the release
([CI.md](CI.md)).

In Rust, a test is one because it sits in a module named `system`, at the end
of the file it lives in (inside `mod tests` for a unit test in `src/`):

```rust
mod system {
    use super::*;

    #[test]
    fn a_save_replaces_the_source() { /* ... */ }
}
```

The stack tests (`stack::`, `stack_size::` at the root of the docx, pptx and
xlsx test binaries) are in the group too. No list names the tests: a new
test of that kind goes into the `system` module of its file. They run with
`cargo nextest run --profile system` (`.config/nextest.toml`); CI builds only
the crates that hold a `mod system` block (`scripts/system_crates.sh`) and
fails under a floor of 57 tests (59 on macOS, 57 on Windows).

In Python, a test file that reaches the system is named in the `SYSTEM`
list of `conftest.py`, which marks its tests `system`; macOS and Windows run
them with `pytest -m system`. A name that is no file is refused, so a rename
cannot drop one unseen. A test that reaches the system in a new way goes in
a file of the list; every other test runs on Linux on every commit and on
macOS and Windows at the release.

## Scaling tests

`crates/oxoffice-py/tests/test_{docx,pptx}_scaling.py` count the bytes every
public mutating call allocates in a document of N paragraphs and in one of 4N
(a deck of N slides and one of 4N, or 16N for the calls that insert or move a
slide before the others). `test_xlsx_scaling.py` counts the reads of a
workbook (bulk reads, the first read, single cells) and single-cell writes and
style edits at N and 4N rows and cell styles: a read costs its cells, an edit
its rows. The bodies of the Word documents carry the identifiers Word writes
on every paragraph, run and row, so that each call takes the route a saved
body takes.

The measure is the extension's own allocations (`scaling_bytes.py`), not a
clock: exact, the same from one run to the next on one platform, whatever the
load of the machine, so every call is checked on every commit (the Python
shards of `ci.yml` run these files like the others, in parallel). The least of
three calls on fresh targets counts, which removes the one-time read the first
call of a freshly opened document pays. The bytes are the signal; the number of
allocations is weaker (a copy of large buffers adds bytes, few allocations).

The bound is a growth per unit added: `(large - small) / (units_large -
units_small) <= SLOPE`, with `SLOPE = 256` bytes per added paragraph for the
per-call docx tests (a call that edits its element allocates a few kilobytes
whatever the body; one that copies the document allocates the document), a
slope per row for the table setters, owner reads and long cells, per header
paragraph for the calls that write a header (`HEADER_SLOPE`, the part rewritten;
the adds keep a band of 200 KB, the owners of the part read again), per slide for
pptx, and per row for the single-cell calls of xlsx. A read that is expected to
grow with the document (a whole-document read, a bulk read of cells) keeps a
linear bound: its bytes at the large size stay under a few times those at the
small one, which a quadratic cost exceeds. Opening a document costs about 2
seconds at 16N paragraphs and the counts are exact, so 4N is enough: at 4N and
at 16N the same calls grow (the timed mode below uses 16N).

The tests need a wheel with the counter and without debug assertions (debug
builds check every edit against a copy of the whole document, so every call
grows with it):

```bash
maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml --features alloc-counter -o dist
pip install --force-reinstall dist/*.whl
pytest crates/oxoffice-py/tests/test_docx_scaling.py -n 4
```

`alloc-counter` is a cargo feature of `oxoffice-py` (a counting global
allocator and `oxoffice._oxoffice.allocated() -> (bytes, allocations)`): never
a default feature, never in a release build, not in the `.pyi` stubs. A wheel
built without it makes the scaling tests fail under `CI` and skip elsewhere,
with the command above in the message; so does a debug build.

A call known to grow (`GROWING` in the docx test, `GROWING_BANDS` in the pptx
one) sits in a route (docx) or a band (pptx) of calls of nearly the same slope,
each with a ceiling, about 1.5 times its largest slope. A pptx band also names
its reason (the slide list or the presentation part a call writes again is
inherent; the others are recorded costs). The pptx slope pairs the calls of the same rank at both sizes and
takes their median (`paired_slope`): the k-th target of a probe slide costs
more than the first, and a one-time cost that lands on one call is not a
slope. Its test ends in one of
three ways: at most `SLOPE` (it has become flat: fail, remove it from the set),
over the ceiling (it got worse: fail), in between (an expected failure). They
are `pytest.fail` and `pytest.xfail`, not a marker, so that the ceiling is not
swallowed. A call that grows faster than the body (over `LINEAR` times its bytes
at the small size) fails. The four splice calls (a paragraph or a table put in
the body) are held to `SPLICE_SLOPE = 64`. The first of the three calls, which
the least hides, must stay under `LINEAR` times the first call at the small size
(a first call that grows faster than the document fails). After the count, each
docx call's small document is saved and opened again, so that a call that leaves
a document that does not save fails here (the class matrix of
`test_docx_tracked_changes.py` runs the calls in a session too).

**What the count does not see.** A cost that grows in time and allocates nothing
(a loop over every paragraph) passes the bytes. The timed mode covers it, for
the release gate (`full-checks.yml`):

```bash
OXOFFICE_SCALING=timed pytest -n 0 crates/oxoffice-py/tests/test_{docx,pptx,xlsx}_scaling.py
```

It runs the same tests, which then also assert the clock criterion of the former
timed tests (the least time at the large size under a ratio times the small one
plus a floor: 2.5 and 5 ms, 1.25 and 0.5 ms for the splice calls, 2.5 and 0.3 ms
for the table setters, 24 and 5 ms for the reads that follow the document), and
the large docx document is 16N, not 4N. A clock needs a sequential run (`-n 0`)
on a quiet runner: under load or xdist it fails calls that are fine. A call that
fails on time and passes on bytes goes to `SLOW` of its file, with its measured
ratio, an expected failure in the timed mode only.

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

**Content left out.** A render that cannot draw a picture says so, in a
note that carries the marker `Diagnostic::LEFT_OUT` ("left out of the
render"), the slide or page and the picture: `slide 2: picture `Logo`
(rId4) left out of the render: ...`. The CLI's `--json` record of `render`
and `convert` lists every note under `diagnostics`, and `--strict` exits
with code 3 when one carries the marker, after writing the output. Font
substitutions and the like are notes without the marker and never trip it.
A note that is not drawn-content loss is a plain `Diagnostic`; one that is
goes through `Diagnostic::left_out`, so the harness, `--strict` and the
Python `to_pdf_with_diagnostics` agree on what counts. The tests of the
behaviour are `crates/oxoffice-cli/tests/cli/render_left_out.rs` and the
`pictures` modules of the docx and pptx test binaries.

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
[the spec](../specs/2026-11-25-equivalent-xml-writings.md)). A commit
runs a sample, `OXOFFICE_WORKFLOWS=full` every corpus copy but the long Word
ones and the thesis copies. There, each Word document outside a
commit's sample is tried in three writings (`writings_of`): other prefixes,
and two of the eight others in turn, so that the copies of each producer
still meet all nine.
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

## The guide's examples

`crates/oxoffice-py/tests/test_guide_examples.py` runs the code of the agent
guide (`oxoffice <fmt> guide`, see
[DEVELOPMENT.md](DEVELOPMENT.md#the-agent-guide)). Per format, two tests, each
in a fresh folder under `tmp_path` that starts with the six files of
`tests/guide/`: every block of the `examples` page, in order; then every
block of `start` followed by `recipes`, in order. The `examples` blocks run several at once (a block starts
once the earlier blocks that name one of its files are done); when any block
fails, or one changes a fixture, the whole page runs again in order in a
fresh folder and only that verdict counts. `start` and `recipes` always run
in order: a recipe replaces its input by design.
The blocks are read from the build (`oxoffice.<fmt>.guide("examples")`), never
from the Markdown. A block is a `python` or a `bash` fence; any other fence,
or a page with no block, fails the test. A Python block runs as
`python -c`, a bash block as `bash -euo pipefail -c` with this Python's
folder first on `PATH`, so that `oxoffice` is the build under test (on
Windows, Git Bash; the test is skipped without it). A failure names the page,
the section, the block's number and code, and the tail of its output. After
the blocks, the test reads what they wrote with python-docx, python-pptx and
openpyxl as second readers and checks the content each example promises.

The fixtures (`report.docx`, `deck.pptx`, `budget.xlsx`, `ledger.xlsx`,
`Aileron-Regular.ttf`, `photo.png`) are committed in `tests/guide/` with the
scripts that make them; `tests/guide/README.md` says how to remake them. A
new example that needs another input extends the scripts and the fixtures,
never builds an input at test time.

```bash
maturin develop --profile scaling -m crates/oxoffice-py/Cargo.toml
python -m pytest crates/oxoffice-py/tests/test_guide.py \
  crates/oxoffice-py/tests/test_guide_examples.py -q -n 4
```

A debug build (`maturin develop` without the profile) runs the same tests,
slower: every edit then checks the whole document.
