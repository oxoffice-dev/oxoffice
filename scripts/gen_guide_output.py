#!/usr/bin/env python3
"""Write `crates/oxoffice-<fmt>-cli/guide/output.md`, the `output` page of
`oxoffice <fmt> guide`: the keys and types each command's `--json` prints.

Each leaf command whose help lists `--json` is run, with the `oxoffice` on
PATH, on copies of the guide's fixtures (`tests/guide/`) in a temporary
folder; a writing command gets an output path there. The keys of the record
are written as flat paths with their types, in the order they appear. A
command that cannot run on the fixtures is in `SKIP` with the reason.

    python3 scripts/gen_guide_output.py            # write the three pages
    python3 scripts/gen_guide_output.py --check    # exit 1 naming the first difference

`crates/oxoffice-py/tests/test_guide_output.py` builds the pages with
`build()` and fails when a committed page differs.
"""

from __future__ import annotations

import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "tests" / "guide"
FORMATS = ("docx", "pptx", "xlsx")
EXT = {"docx": "docx", "pptx": "pptx", "xlsx": "xlsx"}
SELF_DESCRIBING = ("guide", "api")

# A section is printed whole by `oxoffice <fmt> guide output WORD`: at most this.
SECTION_BYTES = 4500

# Files every run finds beside the fixtures.
EXTRA_FILES = {
    "source.json": json.dumps(
        {
            "kind": "book",
            "tag": "Curie1903",
            "contributors": [
                {
                    "role": "author",
                    "people": [{"first": ["Marie"], "last": ["Curie"], "middle": []}],
                }
            ],
            "fields": [
                ["title", "Radioactive Substances"],
                ["year", "1903"],
                ["city", "Paris"],
                ["publisher", "Gauthier-Villars"],
            ],
        }
    ),
    "values.json": json.dumps({}),
    "edits.json": json.dumps([{"cell": "H4", "value": "Invoiced"}]),
    "data.csv": "Item,Cost\nPaint,120\nBolts,45\n",
    "names.json": json.dumps(
        [
            {"define_name": "Lines", "refers_to": "Budget!$A$4:$H$11"},
            {"sheet": "Budget", "add_table": "Costs", "range": "A3:H11"},
        ]
    ),
}

# `{out}` and `{mid}` are files of the format's extension, `{dir}` a folder,
# all in the run's folder. A list is the steps of a run: the last one prints
# the record, those before it make its input.
TABLE: dict[str, dict[str, str | list[str]]] = {'docx': {'verify-signatures': 'verify-signatures report.docx --json',
          'font list': 'font list report.docx --json',
          'font embed': 'font embed report.docx --name Calibri --font Aileron-Regular.ttf '
                        '--license-authorized --license-identity CC0-1.0 -o {out} --json',
          'font remove': ['font embed report.docx --name Calibri --font Aileron-Regular.ttf '
                          '--license-authorized --license-identity CC0-1.0 -o {mid}',
                          'font remove {mid} --name Calibri -o {out} --json'],
          'font settings': 'font settings report.docx --json',
          'inspect': 'inspect report.docx --json',
          'text': 'text report.docx --json',
          'count': 'count report.docx bridge --json',
          'layout': 'layout report.docx --json',
          'convert': 'convert report.docx --to md -o out.md --json',
          'diff': ["replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o {mid}",
                   'diff report.docx {mid} --json'],
          'replace': "replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o {out} --json",
          'validate': 'validate report.docx --json',
          'render': 'render report.docx -o {dir} --pages 1 --json',
          'comment list': ['comment add report.docx --anchor Riverton --author Ada --text '
                           "'Check the name.' -o {mid}",
                           'comment list {mid} --json'],
          'comment add': "comment add report.docx --anchor Riverton --author Ada --text 'Check "
                         "the name.' -o {out} --json",
          'comment move': ['comment add report.docx --anchor Riverton --author Ada --text '
                           "'Check the name.' -o {mid}",
                           'comment move {mid} 0 --text Summary -o {out} --json'],
          'comment reply': ['comment add report.docx --anchor Riverton --author Ada --text '
                            "'Check the name.' -o {mid}",
                            "comment reply {mid} --id 0 --author Grace --text 'Done.' -o {out} "
                            '--json'],
          'comment resolve': ['comment add report.docx --anchor Riverton --author Ada --text '
                              "'Check the name.' -o {mid}",
                              'comment resolve {mid} --id 0 -o {out} --json'],
          'comment remove': ['comment add report.docx --anchor Riverton --author Ada --text '
                             "'Check the name.' -o {mid}",
                             'comment remove {mid} --id 0 -o {out} --json'],
          'revision list': ["replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 "
                            '--track-author Ada -o {mid}',
                            'revision list {mid} --json'],
          'revision accept': ["replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 "
                              '--track-author Ada -o {mid}',
                              'revision accept {mid} -o {out} --json'],
          'revision reject': ["replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 "
                              '--track-author Ada -o {mid}',
                              'revision reject {mid} -o {out} --json'],
          'compare': ["replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o {mid}",
                      'compare report.docx {mid} --author Ada --timestamp 2026-01-01T00:00:00Z '
                      '-o {out} --json'],
          'toc rebuild': 'toc rebuild report.docx -o {out} --json',
          'bibliography sources': ['bibliography add-source report.docx --source source.json '
                                   '-o {mid}',
                                   'bibliography sources {mid} --json'],
          'bibliography add-source': 'bibliography add-source report.docx --source source.json '
                                     '-o {out} --json',
          'bibliography replace-source': ['bibliography add-source report.docx --source '
                                          'source.json -o {mid}',
                                          'bibliography replace-source {mid} --source '
                                          'source.json -o {out} --json'],
          'bibliography remove-source': ['bibliography add-source report.docx --source '
                                         'source.json -o {mid}',
                                         'bibliography remove-source {mid} Curie1903 -o {out} '
                                         '--json'],
          'bibliography style': 'bibliography style report.docx --json',
          'bibliography set-style': 'bibliography set-style report.docx --style apa6 -o {out} '
                                    '--json',
          'bibliography cite': ['bibliography add-source report.docx --source source.json -o '
                                '{mid}',
                                "bibliography cite {mid} --after 'Report reference' --source "
                                'Curie1903 -o {out} --json'],
          'bibliography insert': ['bibliography add-source report.docx --source source.json -o '
                                  '{mid}',
                                  'bibliography insert {mid} --index 5 --style apa6 -o {out} '
                                  '--json'],
          'bibliography update': ['bibliography add-source report.docx --source source.json -o '
                                  '{mid}',
                                  'bibliography update {mid} --default-locale 1033 -o {out} '
                                  '--json'],
          'fields list': 'fields list report.docx --json',
          'fields update': 'fields update report.docx --now 2026-01-01T09:00:00 -o {out} '
                           '--json',
          'images extract': 'images extract report.docx {dir} --json',
          'meta get': 'meta get report.docx --json',
          'meta set': 'meta set report.docx --title Survey --custom Team=str:Bridges -o {out} '
                      '--json',
          'fill': 'fill report.docx --tag goog_rdk_0=Hello -o {out} --json'},
 'pptx': {'verify-signatures': 'verify-signatures deck.pptx --json',
          'font list': 'font list deck.pptx --json',
          'font embed': 'font embed deck.pptx --name Calibri --font Aileron-Regular.ttf '
                        '--license-authorized --license-identity CC0-1.0 -o {out} --json',
          'font remove': ['font embed deck.pptx --name Calibri --font Aileron-Regular.ttf '
                          '--license-authorized --license-identity CC0-1.0 -o {mid}',
                          'font remove {mid} --name Calibri -o {out} --json'],
          'font settings': 'font settings deck.pptx --json',
          'inspect': 'inspect deck.pptx --json',
          'text': 'text deck.pptx --json',
          'convert': 'convert deck.pptx --to md -o out.md --json',
          'diff': ['replace deck.pptx -p Riverton -v Rivertown --expect 1 -o {mid}',
                   'diff deck.pptx {mid} --json'],
          'replace': 'replace deck.pptx -p Riverton -v Rivertown --expect 1 -o {out} --json',
          'validate': 'validate deck.pptx --json',
          'render': 'render deck.pptx -o {dir} --slide 1 --json',
          'thumbnail': 'thumbnail deck.pptx -o thumb.png --json',
          'shapes': 'shapes deck.pptx --json',
          'outline': 'outline deck.pptx --json',
          'footer': 'footer deck.pptx --slide-number -o {out} --json',
          'check': 'check deck.pptx --target google-slides --json',
          'comment list': ["comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                           "title.' --date 2026-01-01T09:00:00Z -o {mid}",
                           'comment list {mid} --json'],
          'comment add': "comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                         "title.' --date 2026-01-01T09:00:00Z -o {out} --json",
          'comment reply': ["comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                            "title.' --date 2026-01-01T09:00:00Z -o {mid}",
                            "comment reply {mid} --id '{00000000-0000-4000-8000-000000000002}' "
                            "--author Grace --text 'Done.' --date 2026-01-02T09:00:00Z -o "
                            '{out} --json'],
          'comment resolve': ["comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                              "title.' --date 2026-01-01T09:00:00Z -o {mid}",
                              'comment resolve {mid} --id '
                              "'{00000000-0000-4000-8000-000000000002}' -o {out} --json"],
          'comment convert': ["comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                              "title.' --date 2026-01-01T09:00:00Z -o {mid}",
                              'comment convert {mid} --classic -o {out} --json'],
          'comment remove': ["comment add deck.pptx --slide 1 --author Ada --text 'Check the "
                             "title.' --date 2026-01-01T09:00:00Z -o {mid}",
                             'comment remove {mid} --id '
                             "'{00000000-0000-4000-8000-000000000002}' -o {out} --json"],
          'slide import': 'slide import deck.pptx deck.pptx --slides 1 -o {out} --json',
          'slide add': 'slide add deck.pptx --layout 2 -o {out} --json',
          'slide duplicate': 'slide duplicate deck.pptx 1 -o {out} --json',
          'slide remove': 'slide remove deck.pptx 2 -o {out} --json',
          'slide move': 'slide move deck.pptx 1 --to 2 -o {out} --json',
          'slide hide': 'slide hide deck.pptx 2 -o {out} --json',
          'slide show': ['slide hide deck.pptx 2 -o {mid}',
                         'slide show {mid} 2 -o {out} --json'],
          'notes set': "notes set deck.pptx 1 --text 'Say hello.' -o {out} --json",
          'fit': 'fit deck.pptx --json',
          'meta get': 'meta get deck.pptx --json',
          'meta set': 'meta set deck.pptx --title Options -o {out} --json'},
 'xlsx': {'inspect': 'inspect budget.xlsx --json',
          'names': 'names budget.xlsx --json',
          'tables': 'tables budget.xlsx --json',
          'text': 'text budget.xlsx --json',
          'cells': 'cells budget.xlsx A1:C5 --json',
          'comments': 'comments budget.xlsx --json',
          'comment': "comment budget.xlsx add A1 'Check this.' --author Ada -o {out} --json",
          'repair-threads': 'repair-threads budget.xlsx -o {out} --json',
          'grid': 'grid budget.xlsx --json',
          'diff': ['set budget.xlsx C4 3 --sheet Budget -o {mid}',
                   'diff budget.xlsx {mid} --json'],
          'convert': 'convert budget.xlsx --to pdf -o out.pdf --json',
          'render': 'render budget.xlsx -o {dir} --pages 1 --json',
          'new': 'new --sheet Data -o {out} --json',
          'edit': 'edit budget.xlsx --map edits.json -o {out} --json',
          'merge': 'merge budget.xlsx A20:B20 --sheet Budget -o {out} --json',
          'unmerge': ['merge budget.xlsx A20:B20 --sheet Budget -o {mid}',
                      'unmerge {mid} A20:B20 --sheet Budget -o {out} --json'],
          'rows': 'rows budget.xlsx 4:5 hide --sheet Budget -o {out} --json',
          'columns': 'columns budget.xlsx B:C hide --sheet Budget -o {out} --json',
          'outline': 'outline budget.xlsx --summary-below false --sheet Budget -o {out} --json',
          'panes': 'panes budget.xlsx freeze B2 --sheet Budget -o {out} --json',
          'filter set': 'filter budget.xlsx set A3:I12 --sheet Budget -o {out} --json',
          'filter show': ['filter budget.xlsx set A3:I12 --sheet Budget -o {mid}',
                          'filter {mid} show --sheet Budget --json'],
          'filter remove': ['filter budget.xlsx set A3:I12 --sheet Budget -o {mid}',
                            'filter {mid} remove --sheet Budget -o {out} --json'],
          'filter where': ['filter budget.xlsx set A3:I12 --sheet Budget -o {mid}',
                           'filter {mid} where D --gt 100 --sheet Budget -o {out} --json'],
          'filter clear': ['filter budget.xlsx set A3:I12 --sheet Budget -o {mid}',
                           'filter {mid} clear --sheet Budget -o {out} --json'],
          'filter reapply': ['filter budget.xlsx set A3:I12 --sheet Budget -o {mid}',
                             'filter {mid} reapply --sheet Budget -o {out} --json'],
          'sort': 'sort budget.xlsx A4:I12 --by D:desc --sheet Budget -o {out} --json',
          'sheet add': 'sheet budget.xlsx add Summary -o {out} --json',
          'sheet rename': "sheet budget.xlsx rename 'Q1 notes' Notes -o {out} --json",
          'sheet remove': "sheet budget.xlsx remove 'Q1 notes' -o {out} --json",
          'sheet move': "sheet budget.xlsx move 'Q1 notes' --to 1 -o {out} --json",
          'sheet hide': "sheet budget.xlsx hide 'Q1 notes' -o {out} --json",
          'sheet show': ["sheet budget.xlsx hide 'Q1 notes' -o {mid}",
                         "sheet {mid} show 'Q1 notes' -o {out} --json"],
          'insert-rows': 'insert-rows budget.xlsx 5:6 --sheet Budget -o {out} --json',
          'copy-rows': 'copy-rows budget.xlsx 4:5 --to 20 --sheet Budget -o {out} --json',
          'delete-rows': 'delete-rows budget.xlsx 5:6 --sheet Budget -o {out} --json',
          'insert-columns': 'insert-columns budget.xlsx C:D --sheet Budget -o {out} --json',
          'delete-columns': 'delete-columns budget.xlsx C:D --sheet Budget -o {out} --json',
          'set': 'set budget.xlsx C4 3 --sheet Budget -o {out} --json',
          'calc': 'calc budget.xlsx --json',
          'import-csv': 'import-csv budget.xlsx data.csv --sheet Budget --at K1 -o {out} '
                        '--json'}}

# Runs that start from a file oxoffice has changed first, so that a list holds items.
TABLE["xlsx"]["names"] = ["edit budget.xlsx --map names.json -o {mid}", "names {mid} --json"]
TABLE["xlsx"]["tables"] = ["edit budget.xlsx --map names.json -o {mid}", "tables {mid} --json"]
TABLE["xlsx"]["calc"] = ["set budget.xlsx C4 3 --sheet Budget --no-calc -o {mid}", "calc {mid} --json"]
TABLE["xlsx"]["diff"] = ["set budget.xlsx C4 3 --sheet Budget -o {mid}", "diff budget.xlsx {mid} --json"]

# A command that cannot run on the fixtures, and why.
SKIP: dict[str, dict[str, str]] = {
    "docx": {
        "sign": "needs the user's private key and certificate",
    },
    "pptx": {
        "sign": "needs the user's private key and certificate",
    },
    "xlsx": {},
}

# Commands whose exit status carries a verdict, for which 1 is not a failure.
EXIT_ONE: set[tuple[str, str]] = {("docx", "verify-signatures"), ("pptx", "verify-signatures"), ("pptx", "fit")}

# More runs of a command, whose records merge into its section: a flag that
# changes the record, or an input that gives a list its items.
VARIANTS: dict[tuple[str, str], list[str | list[str]]] = {
    ("docx", "text"): ["text report.docx --outline --json", "text report.docx --grep Riverton --json"],
    ("docx", "layout"): ["layout report.docx --find Riverton --json"],
    ("xlsx", "diff"): [
        ["merge budget.xlsx A20:B20 --sheet Budget -o {mid}", "diff budget.xlsx {mid} --json"],
        ["comment budget.xlsx add A1 'Check this.' --author Ada -o {mid}", "diff budget.xlsx {mid} --json"],
        ["sheet budget.xlsx add Summary -o {mid}", "diff budget.xlsx {mid} --json"],
        ["insert-rows budget.xlsx 5:6 --sheet Budget -o {mid}", "diff budget.xlsx {mid} --json"],
    ],
    ("xlsx", "rows"): [
        "rows budget.xlsx 4:5 autofit --sheet Budget -o {out} --json",
        "rows budget.xlsx 4:5 height 30 --sheet Budget -o {out} --json",
        "rows budget.xlsx 4:5 group --sheet Budget -o {out} --json",
    ],
    ("xlsx", "columns"): [
        "columns budget.xlsx B:C autofit --sheet Budget -o {out} --json",
        "columns budget.xlsx B:C width 20 --sheet Budget -o {out} --json",
        "columns budget.xlsx B:C group --sheet Budget -o {out} --json",
    ],
    ("xlsx", "cells"): ["cells budget.xlsx A3:I6 --styled --json"],
}

# Objects keyed by data (style names, sheet names), not by a schema: the flat
# path of the object, whose keys are written `{key}`.
DATA_KEYS: dict[tuple[str, str], list[str]] = {("docx", "count"): ["counts"]}

# Paths deeper than this many segments are written as one object, per command.
MAX_DEPTH: dict[tuple[str, str], int] = {("pptx", "inspect"): 2}


def oxoffice_command() -> list[str]:
    """This Python's own `oxoffice`: the build the page describes, never one
    that happens to be on PATH."""
    return [sys.executable, "-m", "oxoffice"]


def workspace_version() -> str:
    found = re.search(r'(?m)^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return found.group(1) if found else ""


def check_build() -> None:
    """Refuse a build that is not this checkout's: the pages would describe
    another release."""
    done = subprocess.run(
        [*oxoffice_command(), "--version"], capture_output=True, text=True, encoding="utf-8", check=False
    )
    have = done.stdout.strip().removeprefix("oxoffice ")
    want = workspace_version()
    if done.returncode != 0 or have != want:
        sys.exit(
            f"gen_guide_output.py: `{' '.join(oxoffice_command())}` is oxoffice {have or '(none)'}, "
            f"this checkout is {want}. Run it with the Python of an environment built from this checkout "
            "(maturin develop -m crates/oxoffice-py/Cargo.toml)."
        )


def _run(args: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(
        [*oxoffice_command(), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        cwd=cwd,
        env={k: v for k, v in os.environ.items() if not k.startswith("OXOFFICE_")},
        check=False,
    )


def _subcommands(path: list[str]) -> list[str]:
    text = _run([*path, "--help"]).stdout
    if "Commands:\n" not in text:
        return []
    block = text.split("Commands:\n", 1)[1].split("\n\n", 1)[0]
    names = []
    for line in block.splitlines():
        found = re.match(r"^  (\S+)", line)
        if found and found.group(1) != "help":
            names.append(found.group(1))
    return names


def json_leaves(fmt: str) -> list[str]:
    """Every leaf command of `fmt` whose help lists `--json`, as `comment list`."""
    found: list[str] = []

    def walk(path: list[str]) -> None:
        for name in _subcommands(path):
            if len(path) == 1 and name in SELF_DESCRIBING:
                continue
            below = [*path, name]
            if _subcommands(below):
                walk(below)
            elif "--json" in _run([*below, "--help"]).stdout:
                found.append(" ".join(below[1:]))

    walk([fmt])
    return found


def _prepare(folder: Path) -> None:
    for item in FIXTURES.iterdir():
        if item.suffix in (".docx", ".pptx", ".xlsx", ".png", ".ttf"):
            shutil.copy(item, folder / item.name)
    for name, text in EXTRA_FILES.items():
        (folder / name).write_text(text, encoding="utf-8")


def _argv(fmt: str, step: str) -> list[str]:
    ext = EXT[fmt]
    step = step.replace("{out}", f"out.{ext}").replace("{mid}", f"mid.{ext}")
    step = step.replace("{dir}", "outdir")
    return [fmt, *shlex.split(step)]


def _run_steps(fmt: str, command: str, steps: str | list[str]) -> tuple[str, object]:
    steps = [steps] if isinstance(steps, str) else steps
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        _prepare(folder)
        for step in steps[:-1]:
            done = _run(_argv(fmt, step), folder)
            if done.returncode != 0:
                raise RuntimeError(f"{fmt} {command}: setup `{step}` failed: {done.stderr.strip()}")
        argv = _argv(fmt, steps[-1])
        done = _run(argv, folder)
        allowed = (0, 1) if (fmt, command) in EXIT_ONE else (0,)
        if done.returncode not in allowed:
            raise RuntimeError(f"{fmt} {command}: `{' '.join(argv)}` failed: {done.stderr.strip()}")
        try:
            record = json.loads(done.stdout)
        except ValueError:
            raise RuntimeError(f"{fmt} {command}: `{' '.join(argv)}` printed no JSON: {done.stdout[:200]!r}")
    shown = " && ".join(f"oxoffice {fmt} {step}" for step in steps)
    shown = shown.replace("{out}", f"out.{EXT[fmt]}").replace("{mid}", f"mid.{EXT[fmt]}")
    return shown.replace("{dir}", "outdir"), record


def run_command(fmt: str, command: str) -> tuple[list[str], list[object]]:
    """The invocations (as written) of `command`, the first then its
    variants, and the record each prints."""
    runs = [TABLE[fmt][command], *VARIANTS.get((fmt, command), [])]
    done = [_run_steps(fmt, command, steps) for steps in runs]
    return [d[0] for d in done], [d[1] for d in done]


def _scalar(value: object) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, int):
        return "integer"
    if isinstance(value, float):
        return "number"
    return "string"


def _order(names: list[str]) -> list[str]:
    rank = {"string": 0, "integer": 1, "number": 2, "boolean": 3, "null": 9}
    return sorted(dict.fromkeys(names), key=lambda n: (rank.get(n, 5), n))  # null last


class _Node:
    """One path of a record: the types seen there and the paths below it."""

    def __init__(self) -> None:
        self.kinds: list[str] = []
        self.children: dict[str, _Node] = {}

    def child(self, segment: str) -> "_Node":
        return self.children.setdefault(segment, _Node())


def flatten(
    records: list[object], data_keys: list[str], max_depth: int | None
) -> list[tuple[str, list[str]]]:
    """The flat paths of a record with the types seen at each, parents before
    the paths below them, each in the order it first appears."""
    root = _Node()

    def walk(value: object, node: _Node, path: str, depth: int) -> None:
        if max_depth is not None and depth > max_depth and isinstance(value, (dict, list)):
            node.kinds.append(
                "object"
                if isinstance(value, dict)
                else ("list of object" if any(isinstance(i, dict) for i in value) else "list")
            )
        elif isinstance(value, dict):
            if not value:
                node.kinds.append("object")
            for key, item in value.items():
                name = "{key}" if path in data_keys else key
                segment = f".{name}" if path else name
                walk(item, node.child(segment), path + segment, depth + 1)
        elif isinstance(value, list):
            if not value:
                node.kinds.append("list")
            elif all(not isinstance(i, (dict, list)) for i in value):
                node.kinds.append("list of " + " | ".join(_order([_scalar(i) for i in value])))
            else:
                for item in value:
                    walk(item, node.child("[]"), path + "[]", depth)
        else:
            node.kinds.append(_scalar(value))

    for record in records:
        walk(record, root, "", 0)
    found: list[tuple[str, list[str]]] = []

    def emit(node: _Node, path: str) -> None:
        kinds = list(dict.fromkeys(node.kinds))
        # An empty list or object seen beside a full one says nothing more.
        if node.children or any(k.startswith("list of") for k in kinds):
            kinds = [k for k in kinds if k not in ("list", "object")]
        if node.children and kinds == ["null"]:
            kinds = ["list | null" if "[]" in node.children else "object | null"]
        else:
            kinds = _order(kinds)
        kinds = [f"{k} (empty on the sample files)" if k == "list" else k for k in kinds]
        if kinds and path:
            found.append((path, kinds))
        for segment, child in node.children.items():
            emit(child, path + segment)

    emit(root, "")
    return found


def section(fmt: str, command: str) -> str:
    invocations, records = run_command(fmt, command)
    paths = flatten(records, DATA_KEYS.get((fmt, command), []), MAX_DEPTH.get((fmt, command)))
    lines = [f"## {command}", "", *[f"`{i}`" for i in invocations], ""]
    for path, kinds in paths:
        lines.append(f"- `{path}`: {' | '.join(kinds)}")
    text = "\n".join(lines) + "\n"
    if len(text.encode()) > SECTION_BYTES:
        raise RuntimeError(f"{fmt} {command}: {len(text.encode())} bytes, over {SECTION_BYTES}: set MAX_DEPTH")
    return text


def build(fmt: str) -> str:
    """The text of `crates/oxoffice-<fmt>-cli/guide/output.md`."""
    check_build()
    names = {"docx": "Word", "pptx": "PowerPoint", "xlsx": "Excel"}[fmt]
    example = "cells" if fmt == "xlsx" else "text"
    head = (
        f"# JSON output of oxoffice {fmt}\n\n"
        f"The keys and types each {names} command's `--json` prints, from a run on the sample files of "
        f"this guide: a flat path (`items[].text`; `[]` is each element of a list), then its type. "
        f"`{{key}}` stands for a key that is data (a story kind, a style), not a name of the record. "
        f"`null` alone is a key that had no value in the run, and `list (empty on the sample files)` a list "
        f"whose items the run did not show. `schema` is the version of the record. "
        f"`oxoffice {fmt} guide output {example}` prints one command.\n"
    )
    parts = [head]
    for command in TABLE[fmt]:
        parts.append(section(fmt, command))
    return "\n".join(parts)


def committed(fmt: str) -> Path:
    return ROOT / "crates" / f"oxoffice-{fmt}-cli" / "guide" / "output.md"


def main(argv: list[str]) -> int:
    check = "--check" in argv
    status = 0
    for fmt in FORMATS:
        text = build(fmt)
        path = committed(fmt)
        if check:
            have = path.read_text(encoding="utf-8") if path.exists() else ""
            if have != text:
                old, new = have.splitlines(), text.splitlines()
                for number, (a, b) in enumerate(zip(old + [""], new + [""]), 1):
                    if a != b:
                        print(f"{path}: line {number} differs\n  committed: {a}\n  built:     {b}")
                        break
                status = 1
                break
        else:
            path.write_text(text, encoding="utf-8")
            print(f"wrote {path.relative_to(ROOT)} ({len(text)} bytes)")
    if check and status:
        print("run `python3 scripts/gen_guide_output.py`")
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
