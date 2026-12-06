"""The guide from Python: it agrees with the command line, the Python names its pages cite exist, every trap its
``start`` pages state still fails as they say, and ``oxoffice python`` names the interpreter that runs it."""

import ast
import builtins
import io
import json
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

import oxoffice
import pytest
from oxoffice import docx, pptx, xlsx

FORMATS = {"docx": docx, "pptx": pptx, "xlsx": xlsx}
PACKAGE = Path(oxoffice.__file__).parent
CRATES = Path(__file__).resolve().parents[2]
# The names the pages give the objects they use most: an attribute of one is checked against its class.
RECEIVERS = {"docx": {"doc": "Document", "p": "Paragraph"}, "pptx": {"prs": "Presentation"},
             "xlsx": {"wb": "Workbook", "ws": "Worksheet"}}
# Names the pages cite on purpose that are not oxoffice's: python-docx, python-pptx, openpyxl and the standard
# library, worksheet functions in formulas. A name here skips only the check that the format has it: when the
# format's API has the name too (`write` is a file's and `Worksheet.write`), its keywords are still checked.
FOREIGN = {"load_workbook", "append", "iter_rows", "merge_cells", "Path", "fromstring", "tostring", "xpath",
           "next", "getattr", "SUM", "SUMIFS", "IF", "STDEV", "RANK", "XMATCH", "_element", "_sldIdLst", "_p", "_r",
           "_tc", "_spTree", "_txBody", "unpack", "build_freeform", "add_ole_object", "notes_master",
           "add_column", "add_section", "sections", "to_excel", "add_paragraph", "insert_paragraph_before",
           "Presentation", "Document", "Workbook",
           # the standard library the examples use: json, zipfile, os.path, and str, bytes and file methods
           "load", "loads", "read", "startswith", "endswith", "strip", "rstrip", "splitlines", "encode", "replace",
           "writelines", "writestr", "infolist", "namelist", "ZipFile", "basename",
           # helpers an example block defines for itself
           "at", "tagged", "pred", "by_ref",
           # zipfile.ZipInfo.filename and a file's write
           "filename", "write"}


def cli(*args):
    # The command prints UTF-8 everywhere; Windows would decode it with its ANSI code page.
    run = subprocess.run([sys.executable, "-m", "oxoffice", *args], capture_output=True, text=True, encoding="utf-8",
                         check=True)
    return run.stdout


def page_names(fmt):
    pages = next(u for u in FORMATS[fmt].guide() if u.title == "Pages")
    return ["start", *re.findall(r"^- `([a-z-]+)`:", pages.text, re.M)]


@pytest.mark.parametrize("fmt", FORMATS)
@pytest.mark.parametrize("args", [(), ("python",), ("python", "handles"), ("comment",), ("tasks",), ("zebra", "unicorn")])
def test_python_and_the_command_line_give_the_same_guide(fmt, args):
    found = FORMATS[fmt].guide(*args)
    assert found.text(all=True) == cli(fmt, "guide", *args, "--all")
    record = json.loads(cli(fmt, "guide", *args, "--json", "--all"))
    assert [(u.page, u.title, u.text) for u in found] == [(u["page"], u["title"], u["text"]) for u in record["units"]]
    # The default output differs only in how it says to ask for all of it.
    assert str(found).replace("all=True", "--all") == cli(fmt, "guide", *args)
    assert str(FORMATS[fmt].guide(*args, all=True)) == cli(fmt, "guide", *args, "--all")


def test_a_result_holds_every_section_of_a_long_page():
    found = docx.guide("python")
    assert "Handles" in [u.title for u in found]
    assert "- Handles" in str(found)
    assert found.page == "python" and found.words == ()


def test_the_module_docstrings_point_to_the_guide():
    assert "oxoffice.docx.guide()" in oxoffice.__doc__
    for fmt, module in FORMATS.items():
        assert f"oxoffice.{fmt}.guide()" in module.__doc__
        assert f"oxoffice {fmt} guide" in module.__doc__


def test_the_guide_is_reached_after_a_plain_import_oxoffice():
    code = "import oxoffice; print(oxoffice.pptx.guide().page, oxoffice.xlsx.Workbook.__name__)"
    run = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, encoding="utf-8", check=True)
    assert run.stdout.split() == ["start", "Workbook"]
    with pytest.raises(AttributeError):
        oxoffice.nope


def test_oxoffice_python_prints_the_interpreter_that_runs_it():
    assert cli("python") == sys.executable + "\n"


def spans(text):
    """The inline code spans of a page, then each line of its python blocks."""
    fenced = None
    for line in text.splitlines():
        if line.lstrip().startswith("```"):
            fenced = None if fenced is not None else line.strip()[3:]
            continue
        if fenced == "python":
            yield line.split("  #")[0]
        elif fenced is None:
            yield from re.findall(r"`([^`]+)`", line)


def sources(fmt):
    """The Python files of one format's module, with the package's own top-level ones."""
    return [*(PACKAGE / fmt).rglob("*.py"), *(PACKAGE / fmt).rglob("*.pyi"), *PACKAGE.glob("*.py"),
            *PACKAGE.glob("*.pyi")]


def python_api(fmt):
    """Every function, method, class and attribute of one format's module, with the keywords each accepts."""
    # The module path itself: ``oxoffice.pptx.enum.text``.
    api = {part: [None] for path in (PACKAGE / fmt).rglob("*.py*")
           for part in path.relative_to(PACKAGE).with_suffix("").parts}
    for path in sources(fmt):
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                a = node.args
                names = {x.arg for x in a.posonlyargs + a.args + a.kwonlyargs} - {"self", "cls"}
                api.setdefault(node.name, []).append(names | ({"**"} if a.kwarg else set()))
            elif isinstance(node, ast.ClassDef):
                inits = [f.args for f in node.body
                         if isinstance(f, ast.FunctionDef) and f.name in ("__new__", "__init__")]
                for a in inits:
                    names = {x.arg for x in a.posonlyargs + a.args + a.kwonlyargs} - {"self", "cls"}
                    api.setdefault(node.name, []).append(names | ({"**"} if a.kwarg else set()))
                if not inits:
                    api.setdefault(node.name, []).append(None)
            elif isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
                api.setdefault(node.target.id, []).append(None)
            elif isinstance(node, ast.Assign):
                for target in node.targets:
                    if isinstance(target, ast.Name):
                        api.setdefault(target.id, []).append(None)
    return api


def calls(span):
    """(name, arguments) of each call written in a span."""
    for m in re.finditer(r"(?<!\w)([A-Za-z_]\w*)\(", span):
        depth, args, current = 0, [], ""
        for ch in span[m.end():]:
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                if depth == 0:
                    break
                depth -= 1
            if ch == "," and depth == 0:
                args.append(current.strip())
                current = ""
            else:
                current += ch
        args.append(current.strip())
        yield m.group(1), [a for a in args if a]


def name_problems(fmt, texts):
    """(problems, number of names checked) in the Python the pages `texts` ({page: text}) cite for a format."""
    api = python_api(fmt)
    members = {}
    for entry in json.loads((CRATES / f"oxoffice-{fmt}-cli" / "api-index.json").read_text(encoding="utf-8")):
        members.setdefault(entry["c"], set()).add(entry["n"])
    problems, checked = [], 0
    for page, text in texts.items():
        for span in spans(text):
            if re.match(r"(oxoffice|python3?|pip|uv|mv|cat) |\$|\"\$", span) or "://" in span:
                continue
            code = re.sub(r"\"[^\"]*\"|'[^']*'", "''", span)
            code = re.sub(r"[\w.-]+\.(?:docx|pptx|xlsx|xlsm|xltx|pdf|png|json|md|csv|ttf|py)\b", "''", code)
            for name, args in calls(code):
                if hasattr(builtins, name) or (name in FOREIGN and name not in api):
                    continue
                checked += 1
                if name not in api:
                    problems.append(f"{fmt} {page}: no {name}(): `{span}`")
                    continue
                signatures = [s for s in api[name] if s is not None]
                for arg in args:
                    keyword = re.match(r"([a-z_]\w*)=(?!=)", arg)
                    if signatures and keyword and not any(keyword.group(1) in s or "**" in s for s in signatures):
                        problems.append(f"{fmt} {page}: {name}() takes no {keyword.group(1)}=: `{span}`")
            for attr in re.findall(r"(?<=[\w)\]])\.([A-Za-z_]\w*)", code):
                if attr in FOREIGN or attr.startswith("_") or re.fullmatch(r"[A-Z]|docx|pptx|xlsx|xlsm|xltx|pdf|png|json|md|csv|ttf|py", attr):
                    continue
                checked += 1
                if attr not in api:
                    problems.append(f"{fmt} {page}: no attribute {attr}: `{span}`")
            for receiver, attr in re.findall(r"(?<![\w.])([a-z]+)\.([A-Za-z_]\w*)", code):
                cls = RECEIVERS[fmt].get(receiver)
                if cls and attr not in members[cls]:
                    problems.append(f"{fmt} {page}: {cls} has no {attr}: `{span}`")
    return problems, checked


@pytest.mark.parametrize("fmt", FORMATS)
def test_every_python_name_a_page_cites_exists_in_its_format(fmt):
    # `output` holds the keys of JSON records, which are not Python names.
    texts = {page: FORMATS[fmt].guide(page).text(all=True) for page in page_names(fmt) if page != "output"}
    problems, checked = name_problems(fmt, texts)
    assert checked > 100, f"only {checked} names found: is the scan broken?"
    assert not problems, "\n".join(problems)


def test_a_foreign_name_the_format_has_keeps_its_keyword_check():
    # `write` is a file's in the examples and `Worksheet.write` in Excel: Excel's takes no `values=`, a file's is not checked
    planted = {"examples": "```python\nws.write(\"A1\", [[1]], values=1)\n```"}
    problems, _ = name_problems("xlsx", planted)
    assert any("write() takes no values=" in p for p in problems), problems
    assert not name_problems("docx", {"examples": "```python\nopen(\"a.txt\", \"w\").write(\"x\", values=1)\n```"})[0]


def _png():
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    header = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00"))
            + chunk(b"IEND", b""))


def _document():
    doc = docx.Document()
    doc.add_table(2, 2)
    doc.add_paragraph("text")
    return doc


def _slide():
    prs = pptx.Presentation()
    slide = prs.slides.add_slide(next(lay for lay in prs.slide_layouts if lay.name == "Blank"))
    return prs, slide.shapes.add_textbox(0, 0, pptx.Inches(1), pptx.Inches(1))


def _sheet():
    wb = xlsx.Workbook()
    return wb, wb.sheets[0]


def _set(target, name, value):
    setattr(target, name, value)


# Each trap a start page states, as the page writes it, and the error it says the call raises. A trap that no longer
# raises was designed away: drop it from the page and from here.
TRAPS = {
    "docx": [
        ("`doc.comments()` raises `TypeError`", TypeError, lambda: _document().comments()),
        ("`table.columns` raises `NotImplementedError`", NotImplementedError, lambda: _document().tables[0].columns),
        ("`width` and `height` both, or neither: one alone raises `DocxError`", docx.DocxError,
         lambda: _document().add_picture(io.BytesIO(_png()), width=docx.Pt(10))),
        ("raises `ValueError` for a paragraph in a table", ValueError,
         lambda: (lambda d: d.find_content_index(d.tables[0].cell(0, 0).paragraphs[0]))(_document())),
        ("`font.size = 12` raises `ValueError`", ValueError,
         lambda: _set(_document().paragraphs[0].add_run("a").font, "size", 12)),
        ("`space_after = 6` raise", ValueError,
         lambda: _set(_document().paragraphs[0].paragraph_format, "space_after", 6)),
    ],
    "pptx": [
        ("the module has no `open`", AttributeError, lambda: pptx.open),
        ("`prs.slides()` raises `TypeError`", TypeError, lambda: pptx.Presentation().slides()),
        ("raises `ShapeKindError` on another kind", pptx.ShapeKindError, lambda: _slide()[1].image),
        ("(an `AttributeError` and a `ValueError`)", (AttributeError, ValueError), lambda: _slide()[1].image),
        ("`font.size = 12` and `space_before = 6` raise `ValueError`", ValueError,
         lambda: _set(_slide()[1].text_frame.paragraphs[0].add_run().font, "size", 12)),
        ("`font.size = 12` and `space_before = 6` raise `ValueError`", ValueError,
         lambda: _set(_slide()[1].text_frame.paragraphs[0], "space_before", 6)),
        ('`prs.save("x.pdf")` raises', ValueError, lambda: _slide()[0].save("x.pdf")),
    ],
    "xlsx": [
        ("`ws.used_range()` raises\n  `TypeError`", TypeError, lambda: _sheet()[1].used_range()),
        ("`wb.sheet(0)` raises", TypeError, lambda: _sheet()[0].sheet(0)),
        ('`wb["Budget"]` and iterating a\n  `Workbook` raise', TypeError, lambda: _sheet()[0]["Sheet1"]),
        ('`wb["Budget"]` and iterating a\n  `Workbook` raise', TypeError, lambda: list(_sheet()[0])),
        ("(an `int` raises `TypeError`)", TypeError, lambda: _sheet()[1].insert_rows(12)),
        ("not `ws.cell(1, 1)`", TypeError, lambda: _sheet()[1].cell(1, 1)),
        ("No `max_row`, `rows`, `dimensions` or `title`", AttributeError, lambda: _sheet()[1].max_row),
        ("No `max_row`, `rows`, `dimensions` or `title`", AttributeError, lambda: _sheet()[1].title),
    ],
}


@pytest.mark.parametrize("fmt, words, error, call",
                         [(fmt, *trap) for fmt, traps in TRAPS.items() for trap in traps],
                         ids=lambda v: v if isinstance(v, str) and len(v) < 12 else None)
def test_every_trap_a_start_page_states_still_fails_as_it_says(fmt, words, error, call):
    start = FORMATS[fmt].guide().text(all=True)
    assert words in start, f"the {fmt} start page no longer says {words!r}: drop the trap from TRAPS"
    with pytest.raises(error):
        call()
