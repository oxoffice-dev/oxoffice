"""Word documents: the Python API of oxoffice-docx.

New here, or an agent: ``print(oxoffice.docx.guide())``, the same as ``oxoffice docx guide``.
"""

from __future__ import annotations

from typing import NoReturn as _Never, SupportsIndex as _SupportsIndex, overload as _overload

from .enum import MSO_THEME_COLOR
from .enum.table import WD_CELL_VERTICAL_ALIGNMENT, WD_ROW_HEIGHT_RULE, WD_TABLE_ALIGNMENT
from .enum.text import WD_ALIGN_PARAGRAPH, WD_TAB_ALIGNMENT, WD_TAB_LEADER, WD_UNDERLINE
from .shared import Cm, Emu, Inches, Length, Mm, Pt, RGBColor, Twips


class DocxError(Exception):
    """Base class for errors raised by oxoffice.docx.

    Its subclasses are ``PackageError`` (file and package), ``XmlError``, ``LayoutError``, ``StaleElementError``,
    ``ReplacementCountError`` and ``UnreachedTextError``; one ``except DocxError`` catches them all. A bad argument
    value is usually a plain ``ValueError`` and a missing style or tag a ``KeyError``, not a ``DocxError``.
    """


class PackageError(DocxError):
    """An OPC package, file, or document-part operation failed."""


class XmlError(DocxError, ValueError):
    """WordprocessingML could not be parsed or serialized.

    Also a ``ValueError``: a value holding a character XML 1.0 cannot carry is
    refused with this error, where python-docx and python-pptx raise
    ``ValueError``. Those characters are U+0000 to U+0008, U+000B, U+000C, U+000E to U+001F, U+FFFE and U+FFFF
    (tab, line feed and carriage return are fine). The error is raised where the text is set, and when a file
    holding one of them is opened.
    """


class StaleElementError(DocxError):
    """A held content handle was invalidated by structural mutation.

    The message names the call that retired the handle, as in "First invalidated by Document.<call> at
    committed revision <n>"; fetch the element again from its document.
    """


class LayoutError(DocxError):
    """Document layout or rendering failed."""


class ReplacementCountError(DocxError):
    """A counted replacement matched a different number of times than expected.

    ``index`` is the position of the failing pair in a ``Document.replace_all``
    batch, and ``None`` for ``Document.try_replace_text``.
    """

    def __init__(
        self, message: str, expected: int, found: int, index: "int | None" = None
    ) -> None:
        super().__init__(message, expected, found, index)
        self.expected = expected
        self.found = found
        self.index = index

    def __str__(self) -> str:
        return str(self.args[0])


class UnreachedTextError(DocxError):
    """A ``Document.replace_all`` pair left its text in the document, out of its replacement's reach.

    A match across the edge of a content control, a tracked change or a field, or in the result of a complex field
    (such as PAGE), is not replaced. ``index`` is the position of the pair, ``placeholder`` its text, ``left`` the occurrences left, and ``paragraphs`` the
    ``StoryParagraph`` objects that hold them. ``left`` is ``None`` when the check could not read the document's
    stories, such as a header whose part is missing. Nothing was changed; ``allow_unreached=True`` skips the check
    and replaces what can be reached.
    """

    def __init__(
        self, message: str, index: int, placeholder: str, left: "int | None", paragraphs: tuple = ()
    ) -> None:
        super().__init__(message, index, placeholder, left, paragraphs)
        self.index = index
        self.placeholder = placeholder
        self.left = left
        self.paragraphs = paragraphs

    def __str__(self) -> str:
        return str(self.args[0])


class UnreachedTextWarning(UserWarning):
    """A replacement under ``allow_unreached=True`` left matches as they are, out of its reach.

    ``replace_all``, ``replace_all_regex`` and ``replace_all_regex_expected`` warn with it, before the document
    changes, when a match they found cannot be edited: across the edge of a content control, a tracked change, a
    smart tag, a custom XML element or a field, or in the result of a complex field such as PAGE. The other matches
    were replaced and the counts leave these out. ``left`` holds one ``(index, text, paragraph, place)`` tuple per
    match: the position of its pair, the match, the text of its paragraph, and where it lies, such as ``"is the
    result of a field"``. A filter that turns the warning into an error leaves the document unchanged.
    """

    def __init__(self, message: str, left: tuple = ()) -> None:
        super().__init__(message, left)
        self.left = left

    def __str__(self) -> str:
        return str(self.args[0])


from .._api import ApiResult as _ApiResult, GuideResult as _GuideResult, guide as _guide, search as _search_api  # noqa: E402
from ._native import (
    HtmlDiagnostic,
    FontEmbeddingLicense,
    EmbeddedFont,
    FontDefinition,

    OdtDiagnostic,
    RtfDiagnostic,
    EpubDiagnostic,
    TextDiagnostic,
    ValidationFinding,
    OdtExportResult,
    RtfExportResult,
    EpubExportResult,
    TextReport,
    BodyLine,
    OutlineEntry,
    TextSelection,
    MathConversionDiagnostic,
    MathConversionResult,
    EquationConversionResult,
    Equation,
    EquationInsertResult,
    FragmentConflictPolicy,
    ContentLocation,
    DocumentFragment,
    Picture,
    PictureOptions,
    ContentControl,
    ContentControlTypePayload,
    MailMergePackageSource,
    MailMergeSettings,
    MailMergeFieldMapping,
    MailMergeRecipient,
    MailMergePackageOptions,
    MailMergePackageDiagnostic,
    MailMergePreparedData,
    LegacyFormField,
    LegacyFormFieldDefinition,
    BibliographyPerson,
    BibliographyContributor,
    BibliographySource,
    CitationSource,
    BibliographySourceInfo,
    BibliographyStyleInfo,
    BibliographyUpdateReport,
    FormFieldTarget,
    FormFieldValue,
    FormResetValue,
    FormFieldRule,
    FormFieldAssignment,
    FormValidationIssue,
    DocumentProtection,
    CustomFileTime,
    CustomProperty,
    CustomProperties,
    AppProperties,
    ValidationReport,
    validate_bytes,
    validate_file,
    fix_file,
    FixReport,
    FixedIssue,
    LeftIssue,
    diff_json as _diff_json,
    Bookmark,
    BoundingBox,
    Cell,
    CellCollection,
    CellParagraphCollection,
    Comment,
    ComparisonDiagnostic,
    ContentFragment,
    CoreProperties,
    DefaultParagraphFormat,
    Document,
    Font,
    ColorFormat,
    HeaderFooterVariant,
    HeaderFooter,
    SectionHandle,
    Settings,
    FootnoteEndnote,
    Hyperlink,
    LayoutFragment,
    Field,
    FieldEvaluation,
    FieldsUpdateReport,
    LayoutBackedFieldUpdateReport,
    LayoutPage,
    ListLevel,
    Chart,
    Paragraph,
    TextSpan,
    TrackedChanges,
    ParagraphCollection,
    ParagraphFormat,
    Revision,
    Row,
    RowCollection,
    Run,
    RunCollection,
    RunPosition,
    RunRange,
    Section,
    Story,
    StoryItem,
    StoryParagraph,
    StoryRunPosition,
    StoryRunRange,
    Style,
    SvgDiagnostic,
    SvgRenderResult,
    Table,
    TableCollection,
    TocRebuildReport,
)

def api(*words: str, doc: bool = False) -> "_ApiResult":
    """Search the public API of ``oxoffice.docx``: the names that match all the words.

    A word matches in the name of a class, method, property or function first, then in its docstring, in any
    order (``api("comment")``, ``api("bookmark", "range")``). A class name written as it is lists the class and its
    members (``api("Paragraph")``). Each match is an ``ApiEntry`` that prints as a line with its signature and the
    first sentence of its docstring; a name given exactly (``api("Paragraph.text")``) and a single match print the
    whole docstring instead, and ``doc=True`` does so for every match shown. ``print(api(...))`` is what
    ``oxoffice docx api`` prints (with ``--doc`` for ``doc=True``), ``.text(all=True)`` every match.
    """
    return _search_api("docx", words, doc)


def guide(*args: str, all: bool = False) -> "_GuideResult":
    """How to do a task with this version of ``oxoffice.docx``: the guide of ``oxoffice docx guide``.

    No argument is the ``start`` page (the rules, the core calls, the list of pages); a page name alone is that page
    (``guide("python")``); a page name and words, the sections of the page that match every word
    (``guide("python", "errors")``); words alone, those of every page. The result is a list of ``GuideUnit``
    (``page``, ``title``, ``text``) that holds every section; ``print(guide(...))`` prints what the command prints,
    and ``print(guide(..., all=True))`` what it prints with ``--all``.
    """
    return _guide("docx", args, all)


__all__ = [
    "api",
    "guide",
    "HtmlDiagnostic",
    "FontEmbeddingLicense",
    "EmbeddedFont",
    "FontDefinition",

    "OdtDiagnostic",
    "RtfDiagnostic",
    "EpubDiagnostic",
    "TextDiagnostic",
    "ValidationFinding",
    "OdtExportResult",
    "RtfExportResult",
    "EpubExportResult",
    "TextReport",
    "BodyLine",
    "OutlineEntry",
    "TextSelection",
    "MathConversionDiagnostic",
    "MathConversionResult",
    "EquationConversionResult",
    "Equation",
    "EquationInsertResult",
    "FragmentConflictPolicy",
    "ContentLocation",
    "DocumentFragment",
    "Picture",
    "PictureOptions",
    "ContentControl",
    "ContentControlTypePayload",
    "MailMergePackageSource",
    "MailMergeSettings",
    "MailMergeFieldMapping",
    "MailMergeRecipient",
    "MailMergePackageOptions",
    "MailMergePackageDiagnostic",
    "MailMergePreparedData",
    "LegacyFormField",
    "LegacyFormFieldDefinition",
    "BibliographyPerson",
    "BibliographyContributor",
    "BibliographySource",
    "CitationSource",
    "BibliographySourceInfo",
    "BibliographyStyleInfo",
    "BibliographyUpdateReport",
    "FormFieldTarget",
    "FormFieldValue",
    "FormResetValue",
    "FormFieldRule",
    "FormFieldAssignment",
    "FormValidationIssue",
    "DocumentProtection",
    "CustomFileTime",
    "CustomProperty",
    "CustomProperties",
    "AppProperties",
    "ValidationReport",
    "validate_bytes",
    "validate_file",
    "fix_file",
    "FixReport",
    "FixedIssue",
    "LeftIssue",
    "diff",
    "Diff",
    "DiffItem",
    "DiffSummary",
    "FormChange",
    "TextChange",

    "MSO_THEME_COLOR",
    "Bookmark",
    "BoundingBox",
    "Cm",
    "Cell",
    "CellCollection",
    "CellParagraphCollection",
    "Comment",
    "ComparisonDiagnostic",
    "ContentFragment",
    "CoreProperties",
    "DefaultParagraphFormat",
    "Document",
    "Emu",
    "Font",
    "ColorFormat",
    "HeaderFooterVariant",
    "HeaderFooter",
    "SectionHandle",
    "Settings",
    "FootnoteEndnote",
    "Hyperlink",
    "Inches",
    "LayoutError",
    "Length",
    "LayoutFragment",
    "Field",
    "FieldEvaluation",
    "FieldsUpdateReport",
    "LayoutBackedFieldUpdateReport",
    "LayoutPage",
    "ListLevel",
    "Chart",
    "Mm",
    "PackageError",
    "Paragraph",
    "TextSpan",
    "ParagraphCollection",
    "ParagraphFormat",
    "Pt",
    "RGBColor",
    "DocxError",
    "ReplacementCountError",
    "UnreachedTextError",
    "UnreachedTextWarning",
    "Revision",
    "TrackedChanges",
    "Row",
    "RowCollection",
    "Run",
    "RunCollection",
    "RunPosition",
    "RunRange",
    "Section",
    "StaleElementError",
    "Story",
    "StoryItem",
    "StoryParagraph",
    "StoryRunPosition",
    "StoryRunRange",
    "Style",
    "SvgDiagnostic",
    "SvgRenderResult",
    "Twips",
    "Table",
    "TableCollection",
    "TocRebuildReport",
    "WD_ALIGN_PARAGRAPH",
    "WD_CELL_VERTICAL_ALIGNMENT",
    "WD_ROW_HEIGHT_RULE",
    "WD_TAB_ALIGNMENT",
    "WD_TAB_LEADER",
    "WD_TABLE_ALIGNMENT",
    "WD_UNDERLINE",
    "XmlError",
]


import dataclasses as _dataclasses
import json as _json
import os as _os
from typing import Any as _Any


@_dataclasses.dataclass(frozen=True)
class DiffItem:
    """A paragraph in a diff: its ``story`` (``body``, ``table_cell``, ``header``, ``footer``, ``footnote``,
    ``endnote``, ``comment`` or ``text_box``), its ``location`` (``12`` for the twelfth body paragraph, else a story
    location) and its accepted-view ``text``."""

    story: str
    location: str
    text: str


@_dataclasses.dataclass(frozen=True)
class TextChange:
    """A paragraph whose text changed (both sides), was added (``old`` is ``None``) or removed (``new`` is ``None``)."""

    old: DiffItem | None
    new: DiffItem | None


@_dataclasses.dataclass(frozen=True)
class FormChange:
    """A change of form of a paragraph whose text did not change, with ``diff(..., form=True)``.

    ``part`` is ``run``: the characters ``text[start:end]`` of the paragraph (counted from zero, ``end`` excluded),
    or ``paragraph`` (``start`` and ``end`` are ``None``). ``changes`` maps each key that differs to ``(old, new)``.
    Run keys: ``bold``, ``italic``, ``underline``, ``strike``, ``double_strike``, ``highlight``, ``color``, ``size``
    (points), ``font``, ``vertical_align`` (``superscript``, ``subscript`` or ``None``), ``all_caps``,
    ``small_caps``, ``hidden``, ``outline``, ``shadow``, ``emboss``, ``imprint``, ``shading``, ``spacing`` and
    ``language``. Paragraph keys: ``style`` (its name), ``list_format``, ``list_text``, ``list_level``,
    ``alignment``, ``indent_left``, ``indent_right``, ``indent_first_line``, ``space_before`` and ``space_after``
    (points). Formatting is resolved, style and direct, never compared by the ids a file uses.
    """

    story: str
    old_location: str
    new_location: str
    part: str
    start: int | None
    end: int | None
    changes: dict[str, tuple[_Any, _Any]]


@_dataclasses.dataclass(frozen=True)
class DiffSummary:
    """How many changes there are; ``form`` is ``None`` when the form was not compared."""

    changed: int
    added: int
    removed: int
    form: int | None = None
    """The number of form changes, or ``None`` when the form was not compared."""


@_dataclasses.dataclass(frozen=True)
class Diff:
    """What changed between two documents: see :func:`diff`."""

    changes: tuple[TextChange, ...]
    not_compared: tuple[str, ...]
    summary: DiffSummary
    _json: str = _dataclasses.field(repr=False, compare=False)
    form: tuple[FormChange, ...] = ()

    def to_json(self) -> str:
        """The diff as schema-1 JSON, as ``oxoffice docx diff --json`` prints it (without the file names)."""
        return self._json

    def __bool__(self) -> bool:
        s = self.summary
        return bool(s.changed or s.added or s.removed or s.form or self.not_compared)


def diff(
    old: "Document | str | _os.PathLike[str]",
    new: "Document | str | _os.PathLike[str]",
    *,
    form: bool = False,
) -> Diff:
    """What changed between two versions of a document, as ``oxoffice docx diff``: the paragraph text of the
    body, table cells, text boxes, headers, footers, footnotes, endnotes and comments, as accepted.

    ``old`` and ``new`` are a ``Document`` or a path. ``form=True`` also compares, where the text did not change, the
    resolved run formatting (a change on a range of characters), the paragraph style, numbering, alignment,
    indentation and spacing, into ``form`` (:class:`FormChange`).
    """
    text = _diff_json(old, new, form)
    data = _json.loads(text)

    def item(side: str, record: dict) -> DiffItem | None:
        location = record[f"location_{side}"]
        if location is None:
            return None
        return DiffItem(record["story"], location, record[f"text_{side}"])

    return Diff(
        changes=tuple(TextChange(item("a", c), item("b", c)) for c in data["differences"]),
        not_compared=tuple(data["not_compared"]),
        summary=DiffSummary(
            data["changed"], data["added"], data["removed"], data.get("form_changes")
        ),
        _json=text,
        form=tuple(
            FormChange(
                c["story"],
                c["location_a"],
                c["location_b"],
                c["part"],
                c["start"],
                c["end"],
                {k: tuple(v) for k, v in c["changes"].items()},
            )
            for c in data.get("form", ())
        ),
    )


"""Chart data for `Document.add_chart`, the same objects as python-pptx `pptx.chart.data`."""

from typing import Iterable, List, Optional, Tuple
from enum import IntEnum

_ChartParts = Tuple[List[str], List[Tuple[str, List[float]]], Optional[str]]


def _shared_number_format(
    chart_format: str, series_formats: Iterable[Optional[str]]
) -> Optional[str]:
    """Return the one number format every series uses, `None` for `General`."""

    formats = {chart_format if item is None else item for item in series_formats}
    if len(formats) > 1:
        raise ValueError("every series of a chart must use the same number format")
    shared = formats.pop() if formats else chart_format
    return None if shared == "General" else shared


class CategorySeriesData:
    """One series of a category chart, its name and one value per category."""

    def __init__(self, name: str, values: Iterable[float], number_format: Optional[str]) -> None:
        self._name = name
        self._values = tuple(float(value) for value in values)
        self._number_format = number_format

    @property
    def name(self) -> str:
        """The name of the series."""

        return self._name

    @property
    def values(self) -> Tuple[float, ...]:
        """The values of the series as floats, one per category."""

        return self._values

    @property
    def number_format(self) -> Optional[str]:
        """The series number format, or `None` to use the chart's."""

        return self._number_format


class CategoryChartData:
    """Categories and series of a column, line, area, pie, doughnut or radar chart.

    Categories are text labels. Every series uses one number format, so a
    series format that differs from another raises when the chart is added.
    """

    def __init__(self, number_format: str = "General") -> None:
        self._number_format = number_format
        self._categories: List[str] = []
        self._series: List[CategorySeriesData] = []

    @property
    def number_format(self) -> str:
        """The Excel number format of the values (``"General"`` by default)."""

        return self._number_format

    @property
    def categories(self) -> Tuple[str, ...]:
        """The category labels, a tuple of ``str``. Assign any iterable of ``str``, else ``TypeError``."""

        return tuple(self._categories)

    @categories.setter
    def categories(self, labels: Iterable[str]) -> None:
        labels = list(labels)
        if not all(isinstance(label, str) for label in labels):
            raise TypeError("category labels must be strings")
        self._categories = labels

    def add_series(
        self, name: str, values: Iterable[float] = (), number_format: Optional[str] = None
    ) -> CategorySeriesData:
        """Append a series with one value per category and return it."""

        series = CategorySeriesData(name, values, number_format)
        self._series.append(series)
        return series

    def _data(self) -> _ChartParts:
        number_format = _shared_number_format(
            self._number_format, (series.number_format for series in self._series)
        )
        series = [(item.name, list(item.values)) for item in self._series]
        return list(self._categories), series, number_format


class XySeriesData:
    """One series of an XY scatter chart, its name and its (x, y) points."""

    def __init__(self, name: str, number_format: Optional[str]) -> None:
        self._name = name
        self._number_format = number_format
        self._points: List[Tuple[float, float]] = []

    @property
    def name(self) -> str:
        """The name of the series."""

        return self._name

    @property
    def number_format(self) -> Optional[str]:
        """The series number format, or `None` to use the chart's."""

        return self._number_format

    @property
    def x_values(self) -> Tuple[float, ...]:
        """The x values of the points, in the order they were added."""

        return tuple(x for x, _ in self._points)

    @property
    def y_values(self) -> Tuple[float, ...]:
        """The y values of the points, in the order they were added."""

        return tuple(y for _, y in self._points)

    def add_data_point(self, x: float, y: float) -> None:
        """Append one point."""

        self._points.append((float(x), float(y)))


class XyChartData:
    """Series of an XY scatter chart.

    The chart stores one set of x values for all its series, so every series
    must have the same x values, in the same order, when the chart is added.
    """

    def __init__(self, number_format: str = "General") -> None:
        self._number_format = number_format
        self._series: List[XySeriesData] = []

    @property
    def number_format(self) -> str:
        """The Excel number format of the values (``"General"`` by default)."""

        return self._number_format

    def add_series(self, name: str, number_format: Optional[str] = None) -> XySeriesData:
        """Append an empty series and return it for `add_data_point`."""

        series = XySeriesData(name, number_format)
        self._series.append(series)
        return series

    def _data(self) -> _ChartParts:
        number_format = _shared_number_format(
            self._number_format, (series.number_format for series in self._series)
        )
        x_values = self._series[0].x_values if self._series else ()
        if any(series.x_values != x_values for series in self._series):
            raise ValueError("every series of an XY chart must have the same x values")
        series = [(item.name, list(item.y_values)) for item in self._series]
        return [repr(x) for x in x_values], series, number_format


__all__ += ["CategoryChartData", "CategorySeriesData", "XyChartData", "XySeriesData", "XL_CHART_TYPE"]

class XL_CHART_TYPE(IntEnum):
    AREA = 1
    COLUMN_CLUSTERED = 51
    DOUGHNUT = -4120
    LINE = 4
    LINE_MARKERS = 65
    LINE_MARKERS_STACKED = 66
    LINE_MARKERS_STACKED_100 = 67
    LINE_STACKED = 63
    LINE_STACKED_100 = 64
    PIE = 5
    RADAR = 81
    XY_SCATTER = -4169
    XY_SCATTER_LINES = 74
    XY_SCATTER_LINES_NO_MARKERS = 75
    XY_SCATTER_SMOOTH = 72
    XY_SCATTER_SMOOTH_NO_MARKERS = 73


class _StyleSnapshots(tuple[Style, ...]):
    """Immutable snapshots, with an explicit alternative to mutable lookup."""

    @_overload
    def __getitem__(self, index: _SupportsIndex) -> Style: ...

    @_overload
    def __getitem__(self, index: slice) -> tuple[Style, ...]: ...

    @_overload
    def __getitem__(self, index: str) -> _Never: ...

    def __getitem__(
        self, index: _SupportsIndex | slice | str
    ) -> Style | tuple[Style, ...]:
        if isinstance(index, str):
            raise NotImplementedError(
                "styles are snapshots: use document.set_style(name, font_name=..., font_size=...)"
            )
        return tuple.__getitem__(self, index)
