"""PowerPoint presentations: the Python API of oxoffice-pptx.

New here, or an agent: ``print(oxoffice.pptx.guide())``, the same as ``oxoffice pptx guide``.
"""

from .enum.dml import MSO_COLOR_TYPE, MSO_THEME_COLOR_INDEX, MSO_THEME_COLOR, MSO_PATTERN_TYPE, MSO_PATTERN
from .dml.color import RGBColor
from .enum.shapes import MSO_SHAPE, PP_PLACEHOLDER, PP_PLACEHOLDER_TYPE
from .enum.text import MSO_ANCHOR, MSO_AUTO_SIZE, MSO_UNDERLINE, PP_ALIGN
from .util import Inches, Length, Pt
from .._api import ApiResult as _ApiResult, GuideResult as _GuideResult, guide as _guide, search as _search_api


class PptxError(Exception):
    """Base class for errors raised by oxoffice.pptx."""


class PackageError(PptxError):
    """An OPC package, file, or presentation operation failed."""


class XmlError(PptxError, ValueError):
    """PresentationML could not be parsed or serialized.

    Also a ``ValueError``: a value holding a character XML 1.0 cannot carry is
    refused with this error, where python-docx and python-pptx raise
    ``ValueError``.
    """


class ShapeKindError(AttributeError, ValueError):
    """A property that belongs to one kind of shape was read on another.

    An ``AttributeError``, so that ``getattr(shape, "image", None)`` works as in
    python-pptx, and still a ``ValueError``, as this library raised before.
    """


class StaleElementError(PptxError):
    """A held content handle was invalidated by structural mutation."""


class ReplacementCountError(PptxError):
    """A counted replacement matched a different number of times than expected."""

    def __init__(self, message: str, expected: int, found: int) -> None:
        super().__init__(message, expected, found)
        self.expected = expected
        self.found = found
        self.index: int | None = None
        self.placeholder: str | None = None

    def __str__(self) -> str:
        return str(self.args[0])


from ._native import FontEmbeddingLicense, EmbeddedFont, EmbeddedFontFace, EmbeddedTypeface
from ._native import Element, Comment, CommentAuthor, CommentReply, Presentation, PresentationTextExport, CoreProperties, AppProperties, CustomProperties, CustomProperty, CustomFileTime, Section, MediaInfo, GradientStops, GradientStop
from ._native import NotesSlide, NotesTextFrame, SlideTransition, HeaderFooter, PlaceholderFormat, SlideMaster, SlideMasterCollection, Theme, ThemeFonts, ThemeFontSet, ThemeColors, MasterTextStyles, TextStyleList
from ._native import FitReport, FitFrameReport, FitTrial, AutofitRefreshResult, AutofitUpdate, BoundingBox, TextFrameLayout, TextLineLayout, ValidationIssue
from ._native import ClassicComment, CompatibilityItem, ConvertedComment
from ._native import FixReport, FixedIssue, LeftIssue, fix_file

def api(*words: str, doc: bool = False) -> "_ApiResult":
    """Search the public API of ``oxoffice.pptx``: the names that match all the words.

    A word matches in the name of a class, method, property or function first, then in its docstring, in any
    order (``api("comment")``, ``api("bookmark", "range")``). A class name written as it is lists the class and its
    members (``api("Paragraph")``). Each match is an ``ApiEntry`` that prints as a line with its signature and the
    first sentence of its docstring; a name given exactly (``api("Paragraph.text")``) and a single match print the
    whole docstring instead, and ``doc=True`` does so for every match shown. ``print(api(...))`` is what
    ``oxoffice pptx api`` prints (with ``--doc`` for ``doc=True``), ``.text(all=True)`` every match.
    """
    return _search_api("pptx", words, doc)


def guide(*args: str, all: bool = False) -> "_GuideResult":
    """How to do a task with this version of ``oxoffice.pptx``: the guide of ``oxoffice pptx guide``.

    No argument is the ``start`` page (the rules, the core calls, the list of pages); a page name alone is that page
    (``guide("python")``); a page name and words, the sections of the page that match every word
    (``guide("python", "errors")``); words alone, those of every page. The result is a list of ``GuideUnit``
    (``page``, ``title``, ``text``) that holds every section; ``print(guide(...))`` prints what the command prints,
    and ``print(guide(..., all=True))`` what it prints with ``--all``.
    """
    return _guide("pptx", args, all)


__all__ = [
    "api",
    "guide",
    "Element",
    "FontEmbeddingLicense",
    "EmbeddedFont",
    "EmbeddedFontFace",
    "EmbeddedTypeface",

    "MSO_PATTERN_TYPE", "MSO_PATTERN", "CoreProperties", "AppProperties", "CustomProperties", "CustomProperty", "CustomFileTime", "Section", "MediaInfo", "GradientStops", "GradientStop",
    "MSO_THEME_COLOR", "MSO_THEME_COLOR_INDEX", "MSO_COLOR_TYPE",
    "NotesSlide", "NotesTextFrame",
    "BoundingBox",
    "FitReport",
    "FitFrameReport",
    "FixReport",
    "FixedIssue",
    "LeftIssue",
    "fix_file",
    "FitTrial",
    "AutofitRefreshResult",
    "AutofitUpdate",
    "Inches",
    "Length",
    "MSO_ANCHOR",
    "MSO_AUTO_SIZE",
    "MSO_SHAPE",
    "PP_PLACEHOLDER",
    "PP_PLACEHOLDER_TYPE",
    "HeaderFooter",
    "SlideTransition",
    "PlaceholderFormat",
    "SlideMaster",
    "SlideMasterCollection",
    "Theme", "ThemeColors", "MasterTextStyles", "TextStyleList",
    "ThemeFonts",
    "ThemeFontSet",
    "MSO_UNDERLINE",
    "PP_ALIGN",
    "PackageError",
    "ClassicComment",
    "Comment",
    "CommentAuthor",
    "CompatibilityItem",
    "ConvertedComment",
    "CommentReply",
    "Presentation",
    "PresentationTextExport",
    "Pt",
    "RGBColor",
    "ReplacementCountError",
    "PptxError",
    "ShapeKindError",
    "StaleElementError",
    "TextFrameLayout",
    "TextLineLayout",
    "ValidationIssue",
    "XmlError",
]


"""Chart data for `add_chart`, mirroring python-pptx `pptx.chart.data`."""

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
        """The values of the series, one ``float`` per category."""

        return self._values

    @property
    def number_format(self) -> Optional[str]:
        """The series number format, or ``None`` to use the chart's."""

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
        """The number format of the chart, ``"General"`` by default."""

        return self._number_format

    @property
    def categories(self) -> Tuple[str, ...]:
        """The category labels, in order. Assign an iterable of ``str``, else ``TypeError``."""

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
        """The series number format, or ``None`` to use the chart's."""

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
        """The number format of the chart, ``"General"`` by default."""

        return self._number_format

    def add_series(self, name: str, number_format: Optional[str] = None) -> XySeriesData:
        """Append an empty series and return it for ``add_data_point``."""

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


from ._native import Chart, ChartSeries, Shape

GraphicFrame = Shape

__all__ += ["Chart", "ChartSeries", "GraphicFrame"]
