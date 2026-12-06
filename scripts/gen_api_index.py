"""Generate the Python API search index of each CLI crate from the Python stubs.

    python3 scripts/gen_api_index.py

writes crates/oxoffice-<format>-cli/api-index.json for docx, pptx and xlsx. `oxoffice <format> api WORD...` and
`oxoffice.<format>.api(...)` search that file; a test fails when it differs from what this script builds, so run it
after any change to a `_native.pyi`, to the Python modules next to it, or to a docstring in them.

Each entry is one public class, method, property, function or attribute:

    k  kind: class, method, static, property, function, attribute
    c  the class it belongs to ("" for a class or a module function)
    n  name
    a  arguments without self (methods, functions, classes: the constructor); absent for a property
    r  return annotation, or the annotation of a property or attribute
    w  true for a settable property
    o  number of further overloads
    d  summary: the first sentence of the docstring
    e  example: the first `>>>` line, or the first line of a block after a paragraph ending in `::`
    t  the rest of the docstring, up to a limit: searched, never printed
    f  the whole docstring after `inspect.cleandoc`, paragraphs and indentation as written; absent when there is
       no docstring or when it is only the summary. `api` prints it for a name given exactly, for a single hit
       and with `--doc`
"""

import ast
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "crates/oxoffice-py/python/oxoffice"
SOURCES = {
    "docx": ["_native.pyi", "__init__.py", "shared.py"],
    "pptx": ["_native.pyi", "__init__.py", "util.py"],
    "xlsx": ["_native.pyi", "__init__.py"],
}
TEXT_LIMIT = 300
SUMMARY_LIMIT = 160


def index_path(fmt: str) -> Path:
    return ROOT / f"crates/oxoffice-{fmt}-cli/api-index.json"


def flat(text: str) -> str:
    return " ".join(text.split())


def split_doc(doc: str | None) -> tuple[str, str, str, str]:
    """(summary, rest of the docstring, example, whole docstring) of a docstring."""
    if not doc or not doc.strip():
        return "", "", "", ""
    doc = inspect_cleandoc(doc)
    paragraphs = re.split(r"\n\s*\n", doc)
    first = flat(paragraphs[0])
    match = re.search(r"(?<=[.!?])\s", first)
    summary = first[: match.start()] if match else first
    rest = first[len(summary) :].strip()
    if len(summary) > SUMMARY_LIMIT:
        summary = summary[: SUMMARY_LIMIT - 3].rstrip() + "..."
    example = extract_example(doc)
    # The rest of the docstring is searched too, up to a limit.
    others = " ".join(flat(p) for p in paragraphs[1:])
    return summary, (rest + " " + others).strip()[:TEXT_LIMIT], example, doc


def extract_example(doc: str) -> str:
    """The call line of the first example of a cleaned docstring, '' for none.

    An example is the first block of `>>>` lines (with their `...` continuations), or the first indented block
    after a paragraph ending in `::`. Its call line is the last statement of the block, not a setup line such as
    `>>> doc = Document()`; for `>>>` that is the last line that starts with `>>>`.
    """
    lines = doc.splitlines()
    for i, line in enumerate(lines):
        if line.lstrip().startswith(">>> "):
            last = line
            for follow in lines[i + 1 :]:
                if follow.lstrip().startswith(">>> "):
                    last = follow
                elif not follow.lstrip().startswith("..."):
                    break
            return last.lstrip()[4:].strip()[:120]
        if line.rstrip().endswith("::"):
            block = []
            for follow in lines[i + 1 :]:
                if follow.strip():
                    block.append(follow.strip())
                elif block:
                    break
            return block[-1][:120] if block else ""
    return ""


def inspect_cleandoc(doc: str) -> str:
    import inspect

    return inspect.cleandoc(doc)


def unparse(node: ast.AST | None) -> str | None:
    return None if node is None else ast.unparse(node)


def arguments(args: ast.arguments, drop_first: bool) -> str:
    args = ast.parse(f"def f({ast.unparse(args)}): ...").body[0].args  # a copy to edit
    if drop_first:
        if args.posonlyargs:
            args.posonlyargs = args.posonlyargs[1:]
        elif args.args:
            args.args = args.args[1:]
    return ast.unparse(args)


def decorators(node: ast.FunctionDef) -> set[str]:
    names = set()
    for d in node.decorator_list:
        target = d.func if isinstance(d, ast.Call) else d
        if isinstance(target, ast.Attribute):
            names.add(target.attr)
        elif isinstance(target, ast.Name):
            names.add(target.id)
    return names


def entry(kind: str, cls: str, name: str, doc: str | None, a: str | None, r: str | None) -> dict:
    summary, text, example, whole = split_doc(doc)
    out: dict = {"k": kind, "c": cls, "n": name}
    if a is not None:
        out["a"] = a
    if r:
        out["r"] = r
    if summary:
        out["d"] = summary
    if example:
        out["e"] = example
    if text:
        out["t"] = text
    if whole and flat(whole) != summary:
        out["f"] = whole
    return out


def function_entry(node: ast.FunctionDef, cls: str) -> dict | None:
    marks = decorators(node)
    if "setter" in marks:
        return {"setter": node.name, "cls": cls}
    doc = ast.get_docstring(node, clean=False)
    if "property" in marks or "cached_property" in marks:
        return entry("property", cls, node.name, doc, None, unparse(node.returns))
    if "staticmethod" in marks:
        return entry("static", cls, node.name, doc, arguments(node.args, False), unparse(node.returns))
    kind = "method" if cls else "function"
    return entry(kind, cls, node.name, doc, arguments(node.args, bool(cls)), unparse(node.returns))


def merge(entries: list[dict]) -> list[dict]:
    """Fold overloads and setters into one entry each, keeping the file order."""
    merged: dict[tuple[str, str], dict] = {}
    for item in entries:
        if "setter" in item:
            hit = merged.get((item["cls"], item["setter"]))
            if hit:
                hit["w"] = True
            continue
        key = (item["c"], item["n"])
        if key in merged:
            first = merged[key]
            first["o"] = first.get("o", 0) + 1
            borrows_summary = "d" not in first
            for field in ("d", "e", "t"):
                if field not in first and field in item:
                    first[field] = item[field]
            if borrows_summary and "f" in item:  # the whole text goes with the summary it explains
                first["f"] = item["f"]
        else:
            merged[key] = item
    return list(merged.values())


def scan(tree: ast.Module) -> list[dict]:
    out: list[dict] = []
    for node in tree.body:
        if isinstance(node, ast.ClassDef) and not node.name.startswith("_"):
            ctor = None
            members: list[dict] = []
            for item in node.body:
                if isinstance(item, ast.FunctionDef):
                    if item.name in ("__new__", "__init__"):
                        ctor = ctor or item
                        continue
                    if item.name.startswith("_"):
                        continue
                    got = function_entry(item, node.name)
                    members.append(got)
                elif (
                    isinstance(item, ast.AnnAssign)
                    and isinstance(item.target, ast.Name)
                    and not item.target.id.startswith("_")
                ):
                    members.append(entry("attribute", node.name, item.target.id, None, None, unparse(item.annotation)))
            args = arguments(ctor.args, True) if ctor else None
            if ctor is not None and (
                "_Never" in (args or "") or unparse(ctor.returns) == "_Never"
            ):  # built by the library, not by the caller
                args = None
            out.append(entry("class", "", node.name, ast.get_docstring(node, clean=False), args, None))
            out.extend(members)
        elif isinstance(node, ast.FunctionDef) and not node.name.startswith("_"):
            out.append(function_entry(node, ""))
    return out


def build(fmt: str) -> str:
    entries: list[dict] = []
    for name in SOURCES[fmt]:
        entries.extend(scan(ast.parse((PACKAGE / fmt / name).read_text(encoding="utf-8"))))
    merged = merge(entries)
    return json.dumps(merged, ensure_ascii=True, separators=(",", ":")) + "\n"


def main() -> None:
    for fmt in SOURCES:
        text = build(fmt)
        index_path(fmt).write_text(text, encoding="utf-8")
        print(f"{index_path(fmt).relative_to(ROOT)}: {len(text)} bytes")


if __name__ == "__main__":
    sys.exit(main())
