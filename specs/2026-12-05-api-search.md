---
date: 2026-12-05
status: accepted
scope: cli, python, docx, pptx, xlsx
---

# A search of the Python API

## Context

An agent keeps nothing from one session to the next, so it looks the Python API up again each time. In 21 recorded
sessions, 164 of about 1,040 oxoffice calls only looked for a call (109 searched `_native.pyi` or used `dir()`), and
what they read was 21 % of everything the calls returned. `_native.pyi` is 123 kB for docx, `help()` says little, and
the stubs are written by hand: the runtime has no docstrings of its own and no test ties the stubs to it (issue #910,
item 1; the docstrings are item 2, another change).

## Decision

- `oxoffice docx|pptx|xlsx api WORD...` and `oxoffice.docx|pptx|xlsx.api(*words)` search the public names: classes,
  methods, static methods, properties, attributes and module functions.
  - Every word must match. A word matches in the name first (exact, then prefix, then inside), then in the class name,
    then in the first sentence of the docstring, then in the rest of it, then in the types of the signature. A plural
    matches its singular. Among equal hits the one with a docstring comes first, so the search improves as docstrings
    are added. A word with a dot (`Paragraph.text`) is the qualified name.
  - A class name written as it is (`Paragraph`) lists the class and its members, in stub order. In lower case it is a
    word like any other.
  - A line is the qualified name, the signature without `self` (arguments cut at 100 characters), `[rw]` for a settable
    property, `(+N overloads)`, and the first sentence of the docstring. An example, when the docstring has one (a
    `>>>` line, or the first line after a paragraph ending in `::`), is a second line, `    e.g. ...`.
  - Default output stops before 2,000 characters (at least three hits) with `N more, use --all`. `--json` is the
    schema-1 record: `total`, `shown`, `entries` (`kind`, `class`, `name`, `qualified_name`, `signature`, `summary`,
    `example`, `settable`, `overloads`, `text`) and `suggestions`. `--json` keeps the same cut, `--all` lifts it.
  - No hit: a sentence with the closest names (edit distance, or a name that starts with the word).
- One source, one search. `scripts/gen_api_index.py` reads each `_native.pyi` and the Python modules next to it
  (`__init__.py`, `shared.py` or `util.py`) and writes `crates/oxoffice-<format>-cli/api-index.json`, committed inside
  the CLI crate so that `cargo package` carries it (a CLI crate must not `include_str!` a file outside its directory).
  `oxoffice_cli_support::api` does the search; the family CLI crates embed their index; Python calls the same function
  through `oxoffice._oxoffice.api_search_json`, so the two cannot disagree. `ApiResult` is a list of `ApiEntry` that
  prints the same lines.
- A test (`crates/oxoffice-py/tests/test_api_search.py`) fails when an index differs from what the script builds, with
  the regenerating command in the message, checks a few searches by their first hit, and compares Python with the
  command line. `docs/DEVELOPMENT.md` lists the file and the command.
- Not here: the missing docstrings (item 2), the skills (items 3 and 4), enum members (`WD_ALIGN_PARAGRAPH.CENTER`),
  a search of the Rust API.

## Plan

One pull request: index script and files, search in `oxoffice-cli-support`, `api` in the three CLI crates, Python
`api`, test, docs. Checked by the test above, clippy and the CLI tests.

## Links

Issue #910 (item 1).
