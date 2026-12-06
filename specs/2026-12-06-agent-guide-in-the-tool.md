---
date: 2026-12-06
status: accepted
scope: cli, python, docs, tests
---

# The agent guide lives in the tool

## Context

An agent works well with oxoffice today only when the companion plugin
(`oxoffice-skills`: three skills, `docx`, `pptx`, `xlsx`) is loaded. The
skills hold 449 kB of Markdown (at their commit `44ef410`): what to call for
a task, the rules that prevent damage, tested examples, and two reference
pages per format that restate the Python API and the command line.

That knowledge lives in another repository, so:

- it is written for one pinned release and checked against that release and
  the latest one, never against the commit that changes the behaviour;
- every oxoffice release means moving the pin and checking every name again;
- an agent that has the tool and no skill (a `pip install`, another agent
  host, a script) gets `--help` and `api`, and none of the rest.

The maintainer decided on 2026-12-06 to move as much as possible into
oxoffice: having the tool is enough, `oxoffice --help` leads to everything,
and a skill shrinks to what triggers it and "start with the guide".

### What the reference pages add to `api` and `--help`

`python-api.md` (154.5 kB over the three formats) and `cli.md` (83.2 kB)
were split into 437 units (a paragraph, a list item, a table row) and each
unit paired with what oxoffice 0.17.0 says about the names it cites: what
`oxoffice <format> api` prints (the signature, the first sentence of the
docstring, one example line), the rest of the docstring in the stub, which
`api` does not print, and the `--help` of every command. Each unit was then
labelled by the share of its content in each class.

| `python-api.md` | kB | Share |
| --- | ---: | ---: |
| Printed by `api` today | 44.7 | 29% |
| In the stub's docstring, not printed by `api` | 49.4 | 32% |
| A fact about one name that no docstring says | 37.5 | 24% |
| Knowledge across names (index spaces, handles, costs, python-docx names) | 20.4 | 13% |
| Dead text (install paths, pointers between pages) | 1.8 | 1% |

| `cli.md` | kB | Share |
| --- | ---: | ---: |
| Said by `--help` | 36.3 | 44% |
| A fact about one command that its help does not say | 19.8 | 24% |
| The shape of an output (JSON keys, text format) | 18.2 | 22% |
| Guidance across commands | 7.1 | 9% |
| Dead text | 1.3 | 2% |

By format, `api` prints 22% of the Word page, 37% of the PowerPoint and
Excel ones; the Excel page is 89% covered once the whole docstring counts.
The facts no docstring says are about 390 (300 for Word, 70 for PowerPoint,
17 for Excel); those no help says about 120. The split between "printed"
and "in the docstring" is exact; the docstring share was judged on the
first 600 characters of each docstring and may be a few points high. The
audit also found twelve places where a page and the tool disagree; each is
checked when its fact moves.

So the two pages are not plain duplicates: 81 kB can go today, 49 kB once
`api` prints the whole docstring, 57 kB are facts that belong in a docstring
or a help text and are in neither, and 46 kB belong on a guide page.

## Decision

The maintainer chose on 2026-12-06: the command per format, the facts moved
to docstrings and help texts, an `oxoffice python` that prints a path, and
pages generated from the code wherever they can be, so that they cannot age.

### The command

    oxoffice <format> guide [PAGE] [WORD]... [--all] [--json]

beside `api`, which answers "what is this name" where `guide` answers "how
do I do this task".

- No argument: the `start` page, whole.
- `PAGE`: the page when it fits the output budget, else its titles, one per
  line, and how to narrow.
- `PAGE WORD...`: the units of the page that match all the words, best
  first, whole, up to the budget, then the titles of the others.
- `WORD...` (a first argument that is not a page name): the same search
  over every page of the format.
- `--all` lifts the budget. `--json` prints a schema-1 record: `format`,
  `page`, `words`, `total`, `shown`, `units[]` (`page`, `title`, `text`).

A unit is a `##` section of a page; in `tasks` it is one top-level command
with its leaves, titled by the command and its one line, so that the titles
are the index when the page is over the budget. Matching
is the one of `api` (every word, case ignored, singular and plural, a hit in
the title before a hit in the text), from shared code.

| Page | Holds | Kept right by |
| --- | --- | --- |
| `start` | traps at first use, the core calls, the rules that prevent damage, what to do when a step is blocked, then the list of pages | written; its blocks run in CI, its names are checked |
| `tasks` | the index of tasks: every command with its one line and the Python call that does the same, then the titles of the examples and recipes | generated from the command tree and the pages |
| `recipes` | tasks that take more than one call, with code | written; run in CI |
| `examples` | tested code, one section per subject | written; run in CI |
| `python` | what no docstring can carry: lengths and colours, errors, index spaces, handles, edit costs, names coming from python-docx, python-pptx, openpyxl | written; its names are checked |
| `output` | the keys of each command's JSON | generated from what the commands print on the fixtures |
| `interop` | what Word, Google Docs, Google Slides, Google Sheets and LibreOffice do with a file | written |

**Generated pages.** The task tables of the skills (36 kB, written by hand)
are not moved. `tasks` is built when it is asked for: each command of the
format with the first line of its help and the Python call that does the
same, which the command declares in its help (`Python:
Document.replace_all`, checked against the API index, so `--help` shows it
too), then the titles of `examples` and `recipes`, which stand for the tasks
that have no command (17 of the 45 rows for Word, 22 of 45 for PowerPoint,
none for Excel). The notes of those tables are facts about one command or
one name: they go where the other such facts go. `output` is a file that
`scripts/gen_guide_output.py` writes from the JSON each command prints on
the fixtures; a test fails when it differs from what the script builds, as
for the API index. The list of pages at the end of `start` is generated too.

**How an agent finds it.** The first line of `oxoffice --help` after the
description says: new here, or an agent, start with `oxoffice docx guide`
(`pptx`, `xlsx`). `guide` is the first command of each format's help. The
docstrings of `oxoffice`, `oxoffice.docx`, `oxoffice.pptx` and
`oxoffice.xlsx` say the same for a caller who starts from Python. A test
fails when one of these pointers goes. The top-level description is also
brought up to date (it still says Excel workbooks are only inspected).

**Budget.** An agent pays for every token it reads.

- `start` is at most 10 kB (about 2,500 tokens), the size of the body of a
  `SKILL.md` today (7.4 to 11.5 kB).
- Any other output stops at 6,000 characters (about 1,500 tokens) unless
  `--all`; at least one unit is always shown whole.
- A unit is at most 4.5 kB, so one example always fits.
- Each written page has a size cap in one table of the test (`examples`
  50 kB, `python` 20 kB, `recipes` 8 kB, `interop` 10 kB). A page that needs more raises its number in the same
  diff, where the review sees it.

In a guide page a command is written `oxoffice ...` and Python is plain
Python: the `ox` and `oxpy` shell functions of the skills go.

### Where the pages live

`crates/oxoffice-<format>-cli/guide/<page>.md`, embedded with
`include_str!` as `api-index.json` is. The engine (units, search, output) is
`oxoffice_cli_support::guide`. The paragraphs the three formats share (a
blocked step, reporting a gap, the Python interpreter) are one file in
`oxoffice-cli-support`, added to each `start`.

There is no documentation site to feed: `site/` is the JavaScript demo, and
the documentation is the Markdown of this repository. The pages are plain
Markdown, readable on GitHub where they are; the README gains a "For agents"
paragraph that links them. No generator and no second copy. A documentation
site, if one comes, renders the same files.

### What moves, what is dropped

kB of the skills at `44ef410`, 448.9 in all:

| Source | kB | Written page | Replaced by a generated page | Docstrings, help | Dropped | Stays in the skills |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `SKILL.md` | 35.0 | 25.3 | | | | 9.6 |
| `operations.md` | 43.3 | 5.2 | 25.5 | 12.6 | | |
| `examples.md` | 103.4 | 103.4 | | | | |
| `recipes.md` | 10.2 | 10.2 | | | | |
| `interop.md` | 10.2 | 10.2 | | | | |
| `python-api.md` | 154.5 | 20.4 | | 37.5 | 96.6 | |
| `cli.md` | 83.2 | 7.1 | 18.2 | 19.8 | 38.1 | |
| `install.md` | 9.2 | | | | | 9.2 |
| Total | 448.9 | 181.8 | 43.7 | 69.9 | 134.7 | 18.8 |

- **Written pages, 182 kB**, of which 120 kB are code that CI runs
  (`examples`, `recipes`, the core calls) and about 60 kB prose whose names
  are checked: the rules and traps of `start`, `python`, `interop`. That
  prose is what can still age; it was 449 kB.
- **Replaced by generated pages, 44 kB**: the task tables without their
  notes, and the output shapes.
- **Docstrings and help texts, 70 kB**: each fact goes to the `///` comment
  of its Rust binding (the stub and the API index follow, `py_docstrings.py
  sync` and `gen_api_index.py`) or to the help of its command. The 57 kB of
  the audit, and the notes of the task tables (12.6 kB, not audited: each
  is checked against its docstring or help when it moves). Each fact passes
  rule 11 first: a trap that the design can remove becomes an issue, not a
  sentence.
- **Dropped, 135 kB**: 81 kB that `api` and `--help` already say, 49 kB
  that the docstrings say once `api` prints them (below), 4.5 kB of dead
  text.
- **Stays, 19 kB**: the front matter, the Setup and the closing section of
  each `SKILL.md`, rewritten to about 2 kB each, and `install.md`.

**`api` prints the whole docstring** of a name given exactly
(`Document.add_comment_on_text`) or of a single hit, and of every hit with
`--doc`. The index carries the whole text instead of the first paragraph
cut at 300 characters. Without it the 49 kB above would be lost to a caller who has
only the command.

### Tests

At each commit, against the build of that commit; the cross-repository run
of the skills goes.

- **Rust**, `crates/oxoffice-cli/tests/guide.rs`: every page parses into
  units; the budgets above hold; every command and flag a page cites exists
  (read from the clap tree), and every Python name exists in the API index;
  the pointers of `--help` are there; a few searches rank as expected; the
  `--json` record. This replaces `check_names.py`.
- **Python**, `crates/oxoffice-py/tests/test_guide_examples.py`: for each
  format, every `python` and `bash` block of `start`, `recipes` and
  `examples`, in order, in a fresh folder that starts with the fixtures;
  then what each example promises to have written is checked (the port of
  `check_outputs.py`, with python-docx, python-pptx and openpyxl as second
  readers; openpyxl joins `.github/requirements/ci.in`). The blocks are read
  from the build (`oxoffice.<format>.guide(...)`), not from the source tree,
  so the embedded pages are what is tested. Any other fence fails.
- **Generated pages**: `output` is what `gen_guide_output.py` builds from
  the commands run on the fixtures, or the test fails; every command
  declares its Python call or that it has none, and the call exists in the
  API index.
- **Fixtures**: `report.docx`, `deck.pptx`, `budget.xlsx`, `ledger.xlsx`,
  the CC0 font and `photo.png` are committed under `tests/guide/`, with the
  scripts that made them (run by hand: they need XlsxWriter). No library
  builds an input at test time.

The Python job runs it: on Linux for every pull request, on the three
platforms on `main` (`bash` blocks where `bash` exists). The skills measure
about 20 seconds for the examples of the three formats.

### From Python

`python -m oxoffice <format> guide ...` is the same entry point as the
command and needs nothing. A function is worth its 60 lines because `api`
has one and a sandbox may have the package without the command on `PATH`:
`oxoffice.<format>.guide(*args, all=False)` returns the units, a list whose
`str()` is what the command prints, built on one `guide_json` of
`oxoffice-cli`, as `api()` is.

### The interpreter that imports oxoffice

`oxoffice python` prints the path of the Python that runs this oxoffice,
and nothing else, so that `"$(oxoffice python)" script.py` works where only
the command is on `PATH` (`uv tool install`, `pixi global install`). The
console script and `python -m oxoffice` pass `sys.executable` to the command
line; the standalone binary (the installer, a release archive) has no Python
and says so, with the `pip install oxoffice==<its version>` that gives one,
and exits 1. It guesses nothing and searches no `PATH`.

### Rule

`CLAUDE.md` rule 3 gains its last step: a feature is done when it reaches
Rust, the CLI and Python, and the guide says how to use it (its row in
`tasks`; an example when it takes more than one call). `docs/DEVELOPMENT.md`
gains "The agent guide": where the pages are, the budget, how an example is
tested.

### Not done here

- The skills themselves: `oxoffice-skills` shrinks in a task of its own,
  once a release carries the guide. Each `SKILL.md` becomes the description
  that triggers it, why oxoffice can be trusted, the prerequisite (oxoffice
  0.18.0 or later, installed; the private overlay installs it) and "run
  `oxoffice docx guide` first". Its tests keep the install ways and a check
  that the few commands it names exist. One skill against three is tested
  there too.
- No command writes the fixtures for an agent to replay the examples.
- No `guide` at the top level: the format is always known, and `api` is
  per format.

### The release the skills wait for

0.18.0, the first with `guide`, the whole docstring in `api`, `oxoffice
python` and the moved facts. The skills then name 0.18.0 as their floor and
stop following each release: the guide an agent reads is the one of the
version it runs.

## Plan

Six pull requests, each with its tests, each reviewed (rule 9). The
maintainer asked for few and large ones; the second is large in bytes and
is mostly text moved, which CI runs.

Stage 1, the guide:

1. **The command**: this spec, the engine, `guide` in the three formats, the
   written pages `start`, `python` and `interop`, the pointers of `--help`,
   `guide()` in Python and the module docstrings, `oxoffice python`, the
   Rust and Python tests, `docs/DEVELOPMENT.md` and rule 3.
2. **The code that runs**: the fixtures, the block runner, `recipes` and
   `examples` of the three formats with their checks, the blocks of `start`;
   `docs/TESTING.md`.
3. **The generated pages**: `tasks` (the Python call on every command) and
   `output` with its script.

Stage 2, after a word with the maintainer, so that `python-api.md` and
`cli.md` can go:

4. Word: `api` prints the whole docstring; the docstring and help facts.
5. PowerPoint: the docstring and help facts.
6. Excel: the docstring and help facts.

Then release 0.18.0 (the maintainer's call) and the skills' own task.

## Links

- [Skill helpers move into the library](2026-11-20-skill-helpers-in-the-library.md),
  the first move of this kind.
- [A search of the Python API](2026-12-05-api-search.md), whose matching and
  budget `guide` shares.
- [Known limitations, readable from the CLI and Python](2026-11-20-known-limitations-in-the-cli.md),
  the embedding precedent.
- `oxoffice-skills` at `44ef410`: the source material.
