"""Search of the Python API, behind ``oxoffice.docx.api``, ``oxoffice.pptx.api`` and ``oxoffice.xlsx.api``.

The search is the one of ``oxoffice <format> api``, run in Rust on an index built from the stubs, so the command line
and Python give the same hits in the same order.
"""

from __future__ import annotations

import json as _json
from dataclasses import dataclass as _dataclass

from . import _oxoffice


@_dataclass(frozen=True)
class ApiEntry:
    """One public name of the API. ``str(entry)`` is the line ``oxoffice <format> api`` prints for it."""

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

    def __str__(self) -> str:
        return self.text


class ApiResult(list):
    """The matches of ``api(...)``, best first, a list of ``ApiEntry``.

    ``print(result)`` shows what the command line shows: the first few matches and a "N more" line.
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


def search(format: str, words: tuple[str, ...]) -> ApiResult:
    record = _json.loads(_oxoffice.api_search_json(format, list(words)))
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
        )
        for e in record["entries"]
    )
    result.words = tuple(record["words"])
    result.shown = record["shown"]
    result.suggestions = tuple(record["suggestions"])
    result._message = record["message"]
    return result
