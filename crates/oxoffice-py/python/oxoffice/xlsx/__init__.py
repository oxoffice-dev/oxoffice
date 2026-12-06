"""Excel workbooks: the Python API of oxoffice-xlsx.

New here, or an agent: ``print(oxoffice.xlsx.guide())``, the same as ``oxoffice xlsx guide``.

Open a workbook saved by Excel, Google Sheets or LibreOffice, read its cells
as Excel displays them and save it without loss::

    from oxoffice.xlsx import Workbook

    wb = Workbook("review.xlsx")
    ws = wb.sheet("Orders")
    total = ws.cell("F38")
    print(total.formula, total.value, total.text)   # SUM(F2:F37) 206459.11 206,459.11
    rows = ws.values("A1:G5")                       # one native call, nested lists
    for comment in ws.comments:
        print(comment.ref, comment.author, comment.text)
    wb.save("copy.xlsx")

Write values, dates and formulas, styles and number formats, a CSV::

    import datetime
    from oxoffice.xlsx import Formula

    ws.set_value("B2", 3)                            # a number; "007" stays a str
    ws.set_value("E2", datetime.date(2026, 1, 5))    # yyyy-mm-dd in a General cell
    ws.set_formula("D2", "B2*C2")                    # checked, stored as Excel stores it
    ws.write("A40", [["Total", Formula("SUM(F2:F37)")]])
    ws.set_style("A1:G1", bold=True, fill="FFFF00")
    ws.set_number_format("F2:F38", "#,##0.00")
    ws.import_csv("north,12\\nsouth,7\\n", at="A50")
    wb.save("edited.xlsx")

In automatic mode (a new workbook, and a file saved automatic) an edit
calculates the formulas it changes and the formulas that read them;
`wb.set_session_calculation("manual")` keeps them for `wb.recalculate()`
without changing the file's mode (`wb.calculation = "manual"` is saved with
the file). A formula the evaluator does not compute yet keeps its old value
and Excel calculates it on open; the save raises an ``XlsxWarning`` that names
the first of them::

    ws.set_value("B2", 4)                            # D2 now holds B2 * C2
    result = wb.recalculate()                        # also the volatile formulas
    print(result.computed, result.skipped)           # 1 [("Sheet1!G2", "INDIRECT is not computed yet")]

Make a workbook, add a sheet, set the widths of columns, the heights of rows
and the frozen panes::

    wb = Workbook()
    data = wb.add_sheet("Data")
    data.set_column_width("A:C", 20)
    data.set_row_height("1", 30)
    data.freeze_panes("A2")
    wb.save("new.xlsx")

Set the document properties, as on a presentation::

    wb.core_properties.title = "Q3 budget"
    wb.core_properties.author = "Ada"
    wb.app_properties.company = "Acme"
    wb.custom_properties.set("Project", "Falcon")      # a str, an int, a float, a bool or a date
    wb.custom_properties.delete("Old")

Cells are snapshots read by address. Positions are 0-based, like every index
of the oxoffice packages; A1 references are the spreadsheet's own, from 1.
"""


class XlsxError(Exception):
    """Base class for errors raised by oxoffice.xlsx."""


class PackageError(XlsxError):
    """A file is not a workbook this package opens, or cannot be written."""


class XmlError(XlsxError, ValueError):
    """A part of the workbook is no well-formed SpreadsheetML.

    Also a ``ValueError``: a value holding a character XML 1.0 cannot carry is
    refused with this error.
    """


class XlsxWarning(UserWarning):
    """A warning of ``oxoffice.xlsx``: something an edit or a save did that the caller may not have meant.

    A ``UserWarning``, so ``warnings.filterwarnings("ignore", category=XlsxWarning)`` silences it and
    ``"error"`` turns it into an exception. Raised for formulas that keep an old cached value at a save, a ``str``
    that starts with ``=`` and reads as a formula (stored as text), a ``spill=True`` formula that is stored on its
    cell alone, comment threads that only one of Excel and Google Sheets shows well (a save), and column widths
    that are an estimate.

    The warning is raised after the edit or the save: what it tells is known only once the edit is made, so the
    edit is already applied when it fires, also under ``"error"``, which raises the exception on the line after
    the work is done.
    """


class CellError(str):
    """An error value of a cell (``#N/A``, ``#DIV/0!``...): a ``str`` holding its code.

    ``cell.value == "#N/A"`` works, and ``isinstance(cell.value, CellError)`` tells an error from a text.
    """

    __slots__ = ()

    def __repr__(self) -> str:
        return f"CellError({str.__repr__(self)})"


import dataclasses as _dataclasses  # noqa: E402
import json as _json  # noqa: E402
import os as _os  # noqa: E402
from typing import Any as _Any  # noqa: E402

from .._api import ApiResult as _ApiResult, GuideResult as _GuideResult, guide as _guide, search as _search_api  # noqa: E402
from ._native import (  # noqa: E402
    Alignment,
    AppProperties,
    AutoFilter,
    Border,
    BorderSide,
    Cell,
    Color,
    ColumnDimension,
    ColumnFilter,
    Comment,
    ConditionalFormat,
    CoreProperties,
    CustomFileTime,
    CustomProperties,
    CustomProperty,
    DefinedName,
    Fill,
    FilterOutcome,
    Font,
    Formula,
    GradientStop,
    HeaderFooter,
    HiddenRow,
    Hyperlink,
    PageBreak,
    PageMargins,
    PageSetup,
    Panes,
    Protection,
    Recalculation,
    Reply,
    RichRun,
    RowDimension,
    SheetFormat,
    SortCondition,
    SortOutcome,
    SortState,
    Style,
    Table,
    TableColumn,
    Validation,
    Workbook,
    Worksheet,
)
from ._native import diff_json as _diff_json  # noqa: E402

def api(*words: str, doc: bool = False) -> "_ApiResult":
    """Search the public API of ``oxoffice.xlsx``: the names that match all the words.

    A word matches in the name of a class, method, property or function first, then in its docstring, in any
    order (``api("comment")``, ``api("bookmark", "range")``). A class name written as it is lists the class and its
    members (``api("Paragraph")``). Each match is an ``ApiEntry`` that prints as a line with its signature and the
    first sentence of its docstring; a name given exactly (``api("Paragraph.text")``) and a single match print the
    whole docstring instead, and ``doc=True`` does so for every match shown. ``print(api(...))`` is what
    ``oxoffice xlsx api`` prints (with ``--doc`` for ``doc=True``), ``.text(all=True)`` every match.
    """
    return _search_api("xlsx", words, doc)


def guide(*args: str, all: bool = False) -> "_GuideResult":
    """How to do a task with this version of ``oxoffice.xlsx``: the guide of ``oxoffice xlsx guide``.

    No argument is the ``start`` page (the rules, the core calls, the list of pages); a page name alone is that page
    (``guide("python")``); a page name and words, the sections of the page that match every word
    (``guide("python", "errors")``); words alone, those of every page. The result is a list of ``GuideUnit``
    (``page``, ``title``, ``text``) that holds every section; ``print(guide(...))`` prints what the command prints,
    and ``print(guide(..., all=True))`` what it prints with ``--all``.
    """
    return _guide("xlsx", args, all)


__all__ = [
    "api",
    "guide",
    "Alignment",
    "AppProperties",
    "AutoFilter",
    "Blanks",
    "Border",
    "BorderSide",
    "Cell",
    "CellChange",
    "CellError",
    "Color",
    "ColumnDimension",
    "ColumnFilter",
    "Compare",
    "Comment",
    "CommentChange",
    "ConditionalFormat",
    "CoreProperties",
    "CustomFileTime",
    "CustomProperties",
    "CustomProperty",
    "DefinedName",
    "Diff",
    "DiffSummary",
    "Fill",
    "FilterOutcome",
    "Font",
    "FormChange",
    "Formula",
    "GradientStop",
    "HeaderFooter",
    "HiddenRow",
    "Hyperlink",
    "MergeChange",
    "NonBlanks",
    "Other",
    "PackageError",
    "PageBreak",
    "PageMargins",
    "PageSetup",
    "Panes",
    "Protection",
    "Recalculation",
    "Reply",
    "RichRun",
    "RowDimension",
    "RowChange",
    "SheetChange",
    "SheetFormat",
    "SortCondition",
    "SortOutcome",
    "SortState",
    "Style",
    "Table",
    "TableColumn",
    "Validation",
    "Values",
    "Workbook",
    "Worksheet",
    "XlsxError",
    "XlsxWarning",
    "XmlError",
    "diff",
]


Criterion = "Values | Compare | Blanks | NonBlanks | Other"


@_dataclasses.dataclass(frozen=True, init=False)
class Values:
    """A filter that keeps the cells whose displayed text (ignoring case) is one of ``values``.

    A number matches a numeric cell of that value (a date column by its day), ``blanks`` keeps the empty cells too.
    """

    values: tuple[_Any, ...]
    blanks: bool

    def __init__(self, values: "_Any", blanks: bool = False) -> None:
        object.__setattr__(self, "values", tuple(values))
        object.__setattr__(self, "blanks", blanks)


@_dataclasses.dataclass(frozen=True)
class Compare:
    """A filter of one or two comparisons: ``Compare(">", 100)``, joined with ``.and_("<", 500)`` or ``.or_(...)``.

    Operators: ``=``, ``!=``, ``<``, ``<=``, ``>``, ``>=``, ``begins``, ``ends``, ``contains``, ``not contains``.
    """

    operator: str
    operand: _Any
    join: str | None = None
    second_operator: str | None = None
    second_operand: _Any = None

    def _joined(self, join: str, operator: str, operand: _Any) -> "Compare":
        if self.join is not None:
            raise ValueError("a custom filter has at most two comparisons")
        return Compare(self.operator, self.operand, join, operator, operand)

    def and_(self, operator: str, operand: _Any) -> "Compare":
        """A second comparison that must pass too."""
        return self._joined("and", operator, operand)

    def or_(self, operator: str, operand: _Any) -> "Compare":
        """A second comparison that may pass instead."""
        return self._joined("or", operator, operand)


@_dataclasses.dataclass(frozen=True)
class Blanks:
    """A filter that keeps the empty cells only."""


@_dataclasses.dataclass(frozen=True)
class NonBlanks:
    """A filter that keeps every cell but the empty ones."""


@_dataclasses.dataclass(frozen=True)
class Other:
    """A filter of another kind (``top10``, ``dynamicFilter``, ``colorFilter``, ``iconFilter``, ``dateGroupItem``):
    read and kept, never written or applied."""

    kind: str


def _value(value: _Any) -> _Any:
    return CellError(value["error"]) if isinstance(value, dict) else value


@_dataclasses.dataclass(frozen=True)
class SheetChange:
    """A sheet added, removed, ``renamed``, ``moved`` (positions from 1) or whose ``state`` changed."""

    sheet: str
    kind: str
    old: str | None
    new: str | None


@_dataclasses.dataclass(frozen=True)
class CellChange:
    """A cell ``added``, ``removed``, whose ``value`` or whose ``formula`` changed.

    ``old`` and ``new`` are the cached values (the formulas for a ``formula`` change); ``recalculated`` marks a
    value that differs under an equal formula. For an ``added`` or ``removed`` cell that holds a formula,
    ``old_formula`` or ``new_formula`` is the formula.
    """

    sheet: str
    ref: str
    kind: str
    old: _Any
    new: _Any
    recalculated: bool
    old_formula: str | None = None
    new_formula: str | None = None


@_dataclasses.dataclass(frozen=True)
class CommentChange:
    """A note or thread ``added``, ``removed``, with its ``text`` changed, a ``reply_added``, ``reply_removed``,
    ``resolved`` or ``reopened``."""

    sheet: str
    ref: str
    kind: str
    old: str | None
    new: str | None
    author: str | None
    date: str | None


@_dataclasses.dataclass(frozen=True)
class MergeChange:
    """A merged range ``added`` or ``removed``."""

    sheet: str
    range: str
    kind: str


@_dataclasses.dataclass(frozen=True)
class RowChange:
    """A run of rows ``rows_inserted`` (in the new sheet) or ``rows_removed`` (in the old one): ``first`` is the
    first row, from 1, and ``count`` how many."""

    sheet: str
    kind: str
    first: int
    count: int


@_dataclasses.dataclass(frozen=True)
class FormChange:
    """A change to the form of a sheet, with ``diff(..., form=True)``.

    ``part`` is ``format`` (the default column width and row height, ``ref`` ``None``), ``column``, ``row``,
    ``style`` (cells ``B2:D6``, whole columns ``C:E`` or rows ``5:7``), ``validation``, ``conditional_format`` or
    ``note`` (its box); ``kind`` is ``changed``, or ``added`` / ``removed`` for a rule. ``changes`` maps each key
    that differs to ``(old, new)``: a style's keys are those of ``Style.to_dict(compact=True)``, a key a side does
    not set at its default; a rule added or removed lists the keys it sets, ``None`` on the other side.
    """

    sheet: str
    part: str
    kind: str
    ref: str | None
    changes: dict[str, tuple[_Any, _Any]]


@_dataclasses.dataclass(frozen=True)
class DiffSummary:
    """How many changes there are, those beyond the 100,000 listed included; ``form`` is ``None`` when the form
    was not compared."""

    sheets: int
    cells: int
    comments: int
    merges: int
    rows: int
    recalculated: int
    truncated: bool
    form: int | None = None


@_dataclasses.dataclass(frozen=True)
class Diff:
    """What changed between two workbooks: see :func:`diff`."""

    sheets: tuple[SheetChange, ...]
    cells: tuple[CellChange, ...]
    comments: tuple[CommentChange, ...]
    merges: tuple[MergeChange, ...]
    rows: tuple[RowChange, ...]
    summary: DiffSummary
    _json: str = _dataclasses.field(repr=False, compare=False)
    form: tuple[FormChange, ...] = ()

    def to_json(self) -> str:
        """The diff as schema-1 JSON, as ``oxoffice xlsx diff --json`` prints it."""
        return self._json

    def __bool__(self) -> bool:
        s = self.summary
        return bool(s.sheets or s.cells or s.comments or s.merges or s.rows or s.form)


def diff(
    old: "Workbook | str | _os.PathLike[str]",
    new: "Workbook | str | _os.PathLike[str]",
    *,
    sheets: "list[str] | None" = None,
    align: str = "auto",
    form: bool = False,
) -> Diff:
    """What changed between two versions of a workbook: sheets, cells, formulas, comments, merged ranges and rows.

    ``old`` and ``new`` are a ``Workbook`` or a path. Cells match by address, formulas by what they mean there, values
    as cached; ``sheets`` limits the comparison to the sheets of these names (none or an empty list: every sheet).
    ``align="auto"`` aligns the rows when some were inserted or deleted between the versions: they are listed in
    ``rows``, the cells below them are not all changed and the old formulas are read with the rows moved;
    ``align="none"`` compares each cell with the cell at its address; any other value raises ``ValueError``.
    ``form=True`` also compares the form of the sheets into ``form`` (:class:`FormChange`): cell, column and row
    styles resolved (the same look under other style indices is no change, a restyled block is one range), column
    widths, row heights, hidden and outlined columns and rows, the default sizes, validations, conditional formats
    and note boxes, rows aligned as the values are; columns are compared at their address, so a column inserted
    or deleted shows the columns after it as changed.
    """
    text = _diff_json(old, new, sheets, align, form)
    data = _json.loads(text)
    return Diff(
        sheets=tuple(SheetChange(c["sheet"], c["kind"], c["old"], c["new"]) for c in data["sheets"]),
        cells=tuple(
            CellChange(
                c["sheet"],
                c["ref"],
                c["kind"],
                _value(c["old"]),
                _value(c["new"]),
                c["recalculated"],
                c.get("old_formula"),
                c.get("new_formula"),
            )
            for c in data["cells"]
        ),
        comments=tuple(
            CommentChange(c["sheet"], c["ref"], c["kind"], c["old"], c["new"], c["author"], c["date"])
            for c in data["comments"]
        ),
        merges=tuple(MergeChange(c["sheet"], c["range"], c["kind"]) for c in data["merges"]),
        rows=tuple(RowChange(c["sheet"], c["kind"], c["first"], c["count"]) for c in data["rows"]),
        summary=DiffSummary(**data["summary"]),
        _json=text,
        form=tuple(
            FormChange(
                c["sheet"], c["part"], c["kind"], c["ref"], {k: tuple(v) for k, v in c["changes"].items()}
            )
            for c in data.get("form", ())
        ),
    )
