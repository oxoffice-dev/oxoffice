"""One source for the Python docstrings: the Rust `///` comments of the binding crates.

    python3 scripts/py_docstrings.py check xlsx       # what the guard test checks, with the fix in its message
    python3 scripts/py_docstrings.py sync xlsx        # rewrite the docstrings of the stub from the running package
    python3 scripts/py_docstrings.py import xlsx      # one time: copy the docstrings of the stub into the Rust

`help()` reads the runtime `__doc__`, which PyO3 builds from the `///` comments of the `#[pymethods]` functions, of
the `#[pyclass]` and of the fields it exposes. Editors and `oxoffice <format> api` read the stub
(`crates/oxoffice-py/python/oxoffice/<format>/_native.pyi`). The `///` comment is the source and the stub docstring a
copy `sync` writes from the installed package (`maturin develop` first), so the two cannot differ: the guard test
fails with this command when they do, or when a public member has no docstring. Write a docstring in the Rust, run
`maturin develop`, `sync`, then `python3 scripts/gen_api_index.py`.

The text is reStructuredText as the stubs always had it (double backticks, `>>>` examples). The same holds for the
docstring of a class defined in Rust (the `///` on its `#[pyclass]`); a class written in Python is not touched.

`import` is the migration of a format whose stub was written by hand: for each member with a stub docstring, it
writes that text over the Rust comment (the stub text is the better one there). Run it once, then `sync`.
"""

import ast
import inspect
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "crates/oxoffice-py/python/oxoffice"
RUST = {
    "docx": ["crates/oxoffice-docx-py/src", "crates/oxoffice-py-support/src"],
    "pptx": ["crates/oxoffice-pptx-py/src", "crates/oxoffice-py-support/src"],
    "xlsx": ["crates/oxoffice-xlsx-py/src", "crates/oxoffice-py-support/src"],
}
WIDTH = 120


def clean(doc: str | None) -> str:
    return inspect.cleandoc(doc or "").strip()


# ---------------------------------------------------------------------------------------------------- the runtime


def member_doc(static: object) -> str | None:
    """The docstring of a class member as `getattr_static` returns it. A `staticmethod` or `classmethod` object
    reports its own class's docstring on some Python versions (3.12) when it wraps a builtin, so read the function."""
    if isinstance(static, (staticmethod, classmethod)):
        static = static.__func__
    return getattr(static, "__doc__", None)


def runtime_namespace(fmt: str) -> dict[str, type]:
    """Every public class of `oxoffice.<fmt>` and of its `_native` module, what the stub declares included."""
    import importlib

    module = importlib.import_module(f"oxoffice.{fmt}")
    native = importlib.import_module(f"oxoffice.{fmt}._native")
    found: dict[str, type] = {}
    for source in (native, module):
        for name in dir(source):
            cls = getattr(source, name)
            if not name.startswith("_") and inspect.isclass(cls):
                found.setdefault(name, cls)
    for name in native_classes(fmt):
        if not name.startswith("_") and inspect.isclass(cls := getattr(native, name, None)):
            found.setdefault(name, cls)
    return found


def runtime_members(fmt: str) -> dict[tuple[str, str], str]:
    """(class, member) -> cleaned docstring, for the members the issue's coverage script counts."""
    out: dict[tuple[str, str], str] = {}
    for name, cls in runtime_namespace(fmt).items():
        for member in dir(cls):
            if member.startswith("_"):
                continue
            static = inspect.getattr_static(cls, member)
            if isinstance(static, (int, str, float, bytes, tuple)):
                continue
            out[(name, member)] = clean(member_doc(static))
    return out


def runtime_classes(fmt: str) -> dict[str, str]:
    declared = native_classes(fmt)
    return {name: clean(cls.__doc__) for name, cls in runtime_namespace(fmt).items() if name in declared}


def native_classes(fmt: str) -> set[str]:
    tree = ast.parse((PACKAGE / fmt / "_native.pyi").read_text(encoding="utf-8"))
    return {node.name for node in tree.body if isinstance(node, ast.ClassDef)}


# ------------------------------------------------------------------------------------------------------- the stub


class StubMember:
    def __init__(self, cls: str, name: str):
        self.cls = cls
        self.name = name
        self.defs: list[ast.FunctionDef] = []  # every def of the name, setters included

    @property
    def main(self) -> ast.FunctionDef:
        """The def whose docstring `sync` owns: the property getter, the only def, never a setter."""
        for d in self.defs:
            if not has_decorator(d, "setter"):
                return d
        return self.defs[0]


def has_decorator(node: ast.FunctionDef, name: str) -> bool:
    for d in node.decorator_list:
        target = d.func if isinstance(d, ast.Call) else d
        if isinstance(target, ast.Attribute) and target.attr == name:
            return True
        if isinstance(target, ast.Name) and target.id == name:
            return True
    return False


def stub_path(fmt: str) -> Path:
    return PACKAGE / fmt / "_native.pyi"


def stub_members(tree: ast.Module) -> tuple[dict[tuple[str, str], StubMember], dict[str, ast.ClassDef]]:
    members: dict[tuple[str, str], StubMember] = {}
    classes: dict[str, ast.ClassDef] = {}
    for cls in tree.body:
        if not isinstance(cls, ast.ClassDef):
            continue
        classes[cls.name] = cls
        for node in cls.body:
            if isinstance(node, ast.FunctionDef) and not node.name.startswith("_"):
                members.setdefault((cls.name, node.name), StubMember(cls.name, node.name)).defs.append(node)
    return members, classes


def stub_doc(node: ast.FunctionDef | ast.ClassDef) -> str:
    return clean(ast.get_docstring(node, clean=False))


def docstring_source(doc: str, indent: str) -> str:
    """The literal of a docstring: one line when it fits, else the text lines and the closing quotes on a line."""
    text = doc.replace("\\", "\\\\").replace('"""', '\\"\\"\\"')
    if text.endswith('"'):
        text = text[:-1] + '\\"'
    lines = text.splitlines()
    if len(lines) == 1 and len(indent) + len(lines[0]) + 6 <= WIDTH:
        return f'{indent}"""{lines[0]}"""'
    body = [lines[0]] + [(indent + line) if line else "" for line in lines[1:]]
    if len(lines) == 1:
        return indent + '"""' + lines[0] + '"""'
    return indent + '"""' + "\n".join(body) + "\n" + indent + '"""'


def rewrite_stub(fmt: str, docs: dict[tuple[str, str], str], classes: dict[str, str] | None = None) -> int:
    """Write `docs` (members) and `classes` as docstrings of the stub, in the canonical layout. Returns how many
    changed."""
    path = stub_path(fmt)
    source = path.read_text(encoding="utf-8")
    lines = source.split("\n")
    members, class_nodes = stub_members(ast.parse(source))
    targets: list[tuple[ast.FunctionDef | ast.ClassDef, str, int]] = []  # node, doc, indent of its body
    for key, doc in docs.items():
        member = members.get(key)
        if member is not None and doc:
            targets.append((member.main, doc, member.main.col_offset + 4))
    for name, doc in (classes or {}).items():
        if name in class_nodes and doc:
            targets.append((class_nodes[name], doc, 4))
    edits = []  # (first line index, last line index inclusive, replacement lines)
    for node, doc, width in targets:
        indent = " " * width
        literal = docstring_source(doc, indent).split("\n")
        first = node.body[0]
        is_str = isinstance(first, ast.Expr) and isinstance(first.value, ast.Constant) and isinstance(first.value.value, str)
        is_dots = (
            isinstance(first, ast.Expr)
            and isinstance(first.value, ast.Constant)
            and first.value.value is Ellipsis
        )
        if is_str:
            if lines[first.lineno - 1 : first.end_lineno] != literal:
                edits.append((first.lineno - 1, first.end_lineno - 1, literal))
        elif is_dots and len(node.body) == 1:
            row = first.lineno - 1
            head = lines[row][: first.col_offset].rstrip()
            edits.append((row, row, ([head] if head.strip() else []) + literal))
        elif isinstance(node, ast.ClassDef):
            row = first.lineno - 1
            if isinstance(first, (ast.FunctionDef, ast.AsyncFunctionDef)) and first.decorator_list:
                row = min(d.lineno for d in first.decorator_list) - 1
            edits.append((row, row - 1, [*literal, ""]))
    for start, end, replacement in sorted(edits, reverse=True):
        lines[start : end + 1] = replacement
    path.write_text("\n".join(lines), encoding="utf-8")
    return len(edits)


# ------------------------------------------------------------------------------------------------------- the Rust


class RustItem:
    def __init__(self, path: Path, indent: str, start: int, docs: tuple[int, int] | None):
        self.path = path
        self.indent = indent
        self.start = start  # first line of the attribute group, where a new comment goes
        self.docs = docs  # (first, last) line indexes of the existing `///` lines, or None


def attribute_groups(lines: list[str]):
    """Yield (group line indexes, item line index) for each item with the attributes and comments above it."""
    group: list[int] = []
    depth = 0
    for i, line in enumerate(lines):
        stripped = line.strip()
        if depth > 0:
            group.append(i)
            depth += stripped.count("[") - stripped.count("]")
            continue
        if stripped.startswith("///") or stripped.startswith("#[") or stripped.startswith("#!["):
            group.append(i)
            if stripped.startswith("#["):
                depth = stripped.count("[") - stripped.count("]")
            continue
        if not stripped or stripped.startswith("//"):
            group = []
            continue
        yield group, i
        group = []


def group_text(lines: list[str], group: list[int]) -> str:
    return "\n".join(lines[i] for i in group if not lines[i].strip().startswith("///"))


def doc_span(lines: list[str], group: list[int]) -> tuple[int, int] | None:
    docs = [i for i in group if lines[i].strip().startswith("///")]
    return (docs[0], docs[-1]) if docs else None


def rust_items(fmt: str) -> tuple[dict[tuple[str, str], RustItem], dict[str, RustItem]]:
    """Every Python member the Rust of `fmt` defines at a place a comment can go, and the classes."""
    members: dict[tuple[str, str], RustItem] = {}
    classes: dict[str, RustItem] = {}
    python_name: dict[str, str] = {}  # Rust struct -> Python class, across every file of the crate
    exposed: dict[str, bool] = {}  # Rust struct -> get_all
    paths = [path for directory in RUST[fmt] for path in sorted((ROOT / directory).rglob("*.rs"))]
    for path in paths:  # a #[pyclass] and its #[pymethods] can sit in different files, in either order
        lines = path.read_text(encoding="utf-8").split("\n")
        for group, i in attribute_groups(lines):
            attrs = group_text(lines, group)
            found = re.match(r"(pub(\([a-z]+\))? )?(?:struct|enum) (\w+)", lines[i])
            if found and not lines[i].startswith(" ") and "#[pyclass" in attrs:
                name = re.search(r'name\s*=\s*"(\w+)"', attrs)
                python_name[found.group(3)] = name.group(1) if name else found.group(3)
                exposed[found.group(3)] = bool(re.search(r"\bget_all\b", attrs))
    for path in paths:
        lines = path.read_text(encoding="utf-8").split("\n")
        impl_of: str | None = None
        struct: str | None = None
        for group, i in attribute_groups(lines):
            line = lines[i]
            attrs = group_text(lines, group)
            indent = line[: len(line) - len(line.lstrip())]
            if indent == "" and re.match(r"(pub(\([a-z]+\))? )?(struct|enum) \w+", line) and "#[pyclass" in attrs:
                rust = re.search(r"(?:struct|enum) (\w+)", line).group(1)
                name = re.search(r'name\s*=\s*"(\w+)"', attrs)
                python_name[rust] = name.group(1) if name else rust
                exposed[rust] = bool(re.search(r"\bget_all\b", attrs))
                classes[python_name[rust]] = RustItem(path, "", group[0] if group else i, doc_span(lines, group))
                struct = rust if line.rstrip().endswith("{") else None
                impl_of = None
                continue
            if indent == "" and line.startswith("impl"):
                struct = None
                match = re.match(r"impl(?:<[^>]*>)? (\w+)\s*\{?", line)
                impl_of = match.group(1) if match and "#[pymethods]" in attrs else None
                continue
            if indent == "" and line.startswith("}"):
                struct = impl_of = None
                continue
            if struct and indent == "    ":
                field = re.match(r"\s+(?:pub(?:\([a-z]+\))? )?(?:r#)?(\w+)\s*:", line)
                if field and (exposed[struct] or re.search(r"#\[pyo3\([^)]*\bget\b", attrs)):
                    explicit = re.search(r'name\s*=\s*"(\w+)"', attrs)
                    name = explicit.group(1) if explicit else field.group(1)
                    cls = python_name[struct]
                    members[(cls, name)] = RustItem(path, indent, group[0] if group else i, doc_span(lines, group))
                continue
            if impl_of and impl_of in python_name and indent == "    ":
                fn = re.match(r"\s+(?:pub(?:\([a-z]+\))? )?(?:async )?fn (?:r#)?(\w+)", line)
                if not fn:
                    continue
                name = fn.group(1)
                explicit = re.search(r'#\[pyo3\([^\]]*?\bname\s*=\s*"(\w+)"', attrs, re.S)
                if "#[new]" in attrs or "#[setter" in attrs or "#[classattr]" in attrs:
                    continue
                getter = re.search(r"#\[getter(?:\((?:r#)?(\w+)\))?\]", attrs)
                if getter:
                    name = getter.group(1) or (name[4:] if name.startswith("get_") else name)
                if explicit:
                    name = explicit.group(1)
                cls = python_name[impl_of]
                members[(cls, name)] = RustItem(path, indent, group[0] if group else i, doc_span(lines, group))
    return members, classes


def doc_lines(doc: str, indent: str) -> list[str]:
    return [f"{indent}/// {line}".rstrip() for line in doc.split("\n")]


def write_rust(items: list[tuple[RustItem, str]]) -> int:
    """Put each doc over the comment of its item, a file at a time from the bottom up. Returns how many changed."""
    by_file: dict[Path, list[tuple[RustItem, str]]] = {}
    for item, doc in items:
        by_file.setdefault(item.path, []).append((item, doc))
    changed = 0
    for path, entries in by_file.items():
        lines = path.read_text(encoding="utf-8").split("\n")
        for item, doc in sorted(entries, key=lambda e: -e[0].start):
            new = doc_lines(doc, item.indent)
            if item.docs:
                # comments can be interleaved with attributes; drop them all, put the new ones first
                span = [i for i in range(item.start, item.docs[1] + 1) if lines[i].strip().startswith("///")]
                if [lines[i] for i in span] == new:
                    continue
                for i in reversed(span):
                    del lines[i]
            lines[item.start : item.start] = new
            changed += 1
        path.write_text("\n".join(lines), encoding="utf-8")
    return changed


# ---------------------------------------------------------------------------------------------------- the commands


def problems(fmt: str) -> list[str]:
    """What is wrong with the docstrings of `fmt`, one line each; empty when the Rust and the stub agree."""
    out: list[str] = []
    stub, _ = stub_members(ast.parse(stub_path(fmt).read_text(encoding="utf-8")))
    native = native_classes(fmt)
    for (cls, name), doc in sorted(runtime_members(fmt).items()):
        if cls not in native:
            continue  # a class written in Python carries its docstring in the module
        if not doc:
            out.append(f"{cls}.{name}: no docstring (write a /// comment on it in the Rust)")
            continue
        member = stub.get((cls, name))
        if member is None:
            continue
        if stub_doc(member.main) != doc:
            out.append(f"{cls}.{name}: the stub docstring differs from the Rust comment")
    classes = runtime_classes(fmt)
    stub_classes = stub_members(ast.parse(stub_path(fmt).read_text(encoding="utf-8")))[1]
    for name, doc in sorted(classes.items()):
        if not doc:
            out.append(f"{name}: no class docstring (write a /// comment on its #[pyclass] in the Rust)")
        elif stub_doc(stub_classes[name]) != doc:
            out.append(f"{name}: the stub class docstring differs from the Rust comment")
    return out


def main() -> int:
    if len(sys.argv) != 3 or sys.argv[1] not in ("check", "sync", "import") or sys.argv[2] not in RUST:
        print(__doc__)
        return 2
    command, fmt = sys.argv[1:]
    if command == "check":
        found = problems(fmt)
        print("\n".join(found) or "ok")
        return 1 if found else 0
    if command == "sync":
        docs = runtime_members(fmt)
        print(f"{rewrite_stub(fmt, docs, runtime_classes(fmt))} stub docstrings written")
        return 0
    # import
    stub, classes = stub_members(ast.parse(stub_path(fmt).read_text(encoding="utf-8")))
    rust, rust_classes = rust_items(fmt)
    items = []
    missing = []
    for key, member in stub.items():
        doc = stub_doc(member.main)
        if not doc:
            continue
        if key in rust:
            items.append((rust[key], doc))
        else:
            missing.append(key)
    for name, node in classes.items():
        doc = stub_doc(node)
        if doc and name in rust_classes:
            items.append((rust_classes[name], doc))
    print(f"{write_rust(items)} Rust comments written; no place found for {len(missing)}: {missing[:40]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
