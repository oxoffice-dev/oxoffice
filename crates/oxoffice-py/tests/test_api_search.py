"""The API search: the index matches the stubs, a few searches rank as expected, Python and the command line agree."""

import importlib.util
import json
import subprocess
import sys
from pathlib import Path

import oxoffice
import pytest
from oxoffice import docx, pptx, xlsx

ROOT = Path(__file__).resolve().parents[3]
FORMATS = {"docx": docx, "pptx": pptx, "xlsx": xlsx}


def generator():
    spec = importlib.util.spec_from_file_location("gen_api_index", ROOT / "scripts/gen_api_index.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def cli(*args):
    run = subprocess.run([sys.executable, "-m", "oxoffice", *args], capture_output=True, text=True, check=True)
    return run.stdout


@pytest.mark.parametrize("fmt", FORMATS)
def test_api_index_is_built_from_the_stubs(fmt):
    gen = generator()
    committed = gen.index_path(fmt).read_text(encoding="utf-8")
    assert committed == gen.build(fmt), (
        f"{gen.index_path(fmt).relative_to(ROOT)} is out of date with the Python stubs and modules it is built "
        "from; regenerate every index with: python3 scripts/gen_api_index.py"
    )


@pytest.mark.parametrize(
    ("fmt", "words", "first"),
    [
        ("docx", ("bookmark", "range"), "Bookmark.range"),
        ("docx", ("comment",), "Comment"),
        ("docx", ("Paragraph",), "Paragraph"),
        ("docx", ("Paragraph.text",), "Paragraph.text"),
        ("docx", ("add comment",), "Document.add_comment"),
        ("xlsx", ("used_range",), "Worksheet.used_range"),
        ("xlsx", ("used", "range"), "Worksheet.used_range"),
        ("pptx", ("slides",), "Presentation.slides"),
    ],
)
def test_search_ranks_the_name_first(fmt, words, first):
    hits = FORMATS[fmt].api(*words)
    assert hits[0].qualified_name == first, hits.text(all=True)
    if words == ("Paragraph",):
        assert all(h.qualified_name.split(".")[0] == "Paragraph" for h in hits)


def test_search_without_a_hit_suggests_close_names():
    hits = docx.api("commnet")
    assert not hits and "Comment" in hits.suggestions
    assert str(hits).startswith('No docx API name matches "commnet". Closest names: Comment')
    assert "Try fewer" in str(docx.api("qqqzzz"))


def test_default_output_is_capped_and_all_lists_every_match():
    hits = docx.api("text")
    assert len(hits) > hits.shown >= 3
    text = str(hits)
    assert len(text) < 2400 and f"{len(hits) - hits.shown} more, use all=True" in text
    assert len(hits.text(all=True).splitlines()) >= len(hits)


@pytest.mark.parametrize("fmt", FORMATS)
@pytest.mark.parametrize("words", [("comment",), ("range",), ("Document",)])
def test_python_and_command_line_agree(fmt, words):
    hits = FORMATS[fmt].api(*words)
    assert cli(fmt, "api", *words, "--all") == hits.text(all=True)
    record = json.loads(cli(fmt, "api", *words, "--json"))
    assert record["schema"] == 1 and record["total"] == len(hits)
    assert [e["qualified_name"] for e in record["entries"]] == [h.qualified_name for h in hits[: hits.shown]]
    assert cli(fmt, "api", *words) == str(hits).replace(", use all=True", ", use --all")


def test_example_is_the_call_line_of_the_first_example_block():
    gen = generator()
    source = '''
class Thing:
    def __new__(cls) -> _Never: ...
    def a(self) -> None:
        """Do a.

        >>> doc = Document()
        >>> doc.a(
        ...     1)
        >>> doc.other()
        """
    def b(self) -> None:
        """Do b.

        Example::

            thing = doc.thing
            thing.b(2)

        More text.
        """
    def c(self) -> None:
        """Do c."""
'''
    entries = {e["n"]: e for e in gen.scan(__import__("ast").parse(source))}
    assert entries["a"]["e"] == "doc.other()"
    assert entries["b"]["e"] == "thing.b(2)"
    assert "e" not in entries["c"]
    assert "a" not in entries["Thing"]  # `__new__` returns _Never: not constructible


def test_api_help_lists_no_flag_that_does_nothing_there():
    help_text = cli("docx", "api", "--help")
    assert "--all" in help_text and "--json" in help_text and "--encrypt" not in help_text
    assert docx.api("AppProperties")[0].signature == "class AppProperties"  # not constructible: no constructor


@pytest.mark.parametrize(
    ("fmt", "words"),
    [
        ("docx", ("Document.pop_content",)),
        ("docx", ("comment",)),
        ("docx", ("Paragraph",)),
        ("pptx", ("Slide",)),
        ("pptx", ("slides",)),
        ("xlsx", ("used_range",)),
        ("xlsx", ("Worksheet.used_range",)),
    ],
)
def test_doc_prints_what_the_command_prints_with_doc(fmt, words):
    hits = FORMATS[fmt].api(*words, doc=True)
    expected = cli(fmt, "api", *words, "--doc").replace(", use --all", ", use all=True")
    assert str(hits) == expected
    assert all(h.full for h in hits[: hits.shown])


def test_an_exact_name_prints_its_whole_docstring_and_a_search_prints_lines():
    exact = docx.api("Document.pop_content")
    assert exact[0].full and "Under a tracked changes session" in str(exact)
    assert exact[0].doc.splitlines()[-1] in str(exact)
    lines = docx.api("pop content")
    assert not lines[0].full and "Under a tracked changes session" not in str(lines)
    assert lines[0].doc.startswith("Remove the block")


@pytest.mark.parametrize("name", ["Document.pop_content", "Document.add_bookmark", "Paragraph"])
def test_full_and_doc_of_an_entry_are_what_the_command_prints_in_json(name):
    entry = docx.api(name)[0]
    record = json.loads(cli("docx", "api", name, "--json"))["entries"][0]
    assert entry.full is True and record["full"] is True
    assert entry.doc == record["doc"]
    if name == "Document.add_bookmark":
        assert entry.doc == ""
    else:
        assert entry.doc
