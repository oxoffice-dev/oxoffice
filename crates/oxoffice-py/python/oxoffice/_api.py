"""Search of the Python API and of the guide, behind ``oxoffice.<format>.api`` and ``oxoffice.<format>.guide``.

Both run in Rust, the search on an index built from the stubs and the guide on the pages embedded in the build, so
the command line and Python give the same hits in the same order.
"""

from __future__ import annotations

import json as _json
from dataclasses import dataclass as _dataclass

from . import _oxoffice


@_dataclass(frozen=True)
class ApiEntry:
    """One public name of the API. ``str(entry)`` is what ``oxoffice <format> api`` prints for it: a line, or the
    signature and the whole docstring when ``full``. ``doc`` is the whole docstring in any case."""

    kind: str
    owner: str | None
    name: str
    qualified_name: str
    signature: str
    summary: str
    example: str | None
    settable: bool
    overloads: int
    text: str
    doc: str = ""
    full: bool = False

    def __str__(self) -> str:
        return self.text


class ApiResult(list):
    """The matches of ``api(...)``, best first, a list of ``ApiEntry``.

    ``print(result)`` shows what the command line shows: the first few matches and a "N more" line; a name given
    exactly, a single match and ``doc=True`` print the whole docstring (``entry.full``).
    ``result.text(all=True)`` shows every match. ``suggestions`` holds the closest names when nothing matched.
    """

    words: tuple[str, ...]
    shown: int
    suggestions: tuple[str, ...]
    _message: str | None

    def text(self, all: bool = False) -> str:
        """The lines of the matches: the first few, or every one with ``all=True``."""
        if not self:
            return (self._message or "") + "\n"
        count = len(self) if all else self.shown
        lines = [str(entry) for entry in self[:count]]
        if count < len(self):
            lines.append(f"{len(self) - count} more, use all=True")
        return "\n".join(lines) + "\n"

    def __str__(self) -> str:
        return self.text()

    __repr__ = __str__


def search(format: str, words: tuple[str, ...], doc: bool = False) -> ApiResult:
    record = _json.loads(_oxoffice.api_search_json(format, list(words), bool(doc)))
    result = ApiResult(
        ApiEntry(
            kind=e["kind"],
            owner=e["class"],
            name=e["name"],
            qualified_name=e["qualified_name"],
            signature=e["signature"],
            summary=e["summary"],
            example=e.get("example"),
            settable=e["settable"],
            overloads=e["overloads"],
            text=e["text"],
            doc=e["doc"],
            full=e["full"],
        )
        for e in record["entries"]
    )
    result.words = tuple(record["words"])
    result.shown = record["shown"]
    result.suggestions = tuple(record["suggestions"])
    result._message = record["message"]
    return result


@_dataclass(frozen=True)
class GuideUnit:
    """One section of a page of the guide. ``str(unit)`` is its Markdown, its ``##`` heading first."""

    page: str
    title: str
    text: str

    def __str__(self) -> str:
        return self.text


class GuideResult(list):
    """The sections of ``guide(...)``, a list of ``GuideUnit``: a page in its order, or the matches, best first.

    It holds every section; ``print(result)`` shows what ``oxoffice <format> guide`` prints, with its budget (with
    ``--all`` for ``guide(..., all=True)``), and ``result.text(all=True)`` what ``--all`` prints.
    """

    format: str
    page: str | None
    words: tuple[str, ...]

    def __init__(self, format: str, args: tuple[str, ...], all: bool = False):
        self.format = format
        self._args = [str(a) for a in args]
        self._all = bool(all)
        record = _json.loads(_oxoffice.guide_json(format, self._args, True))
        super().__init__(GuideUnit(page=u["page"], title=u["title"], text=u["text"]) for u in record["units"])
        self.page = record["page"]
        self.words = tuple(record["words"])

    def text(self, all: bool = False) -> str:
        """What ``oxoffice <format> guide`` prints for the same arguments, or with ``--all`` when ``all``."""
        return _oxoffice.guide_text(self.format, self._args, all)

    def __str__(self) -> str:
        return self.text(self._all)

    __repr__ = __str__


def guide(format: str, args: tuple[str, ...], all: bool = False) -> GuideResult:
    return GuideResult(format, args, all)
